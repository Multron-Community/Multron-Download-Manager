use std::{
    io::{IoSliceMut, Result},
    pin::Pin,
    task::{Context, Poll, ready},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, ReadBuf},
    sync::mpsc,
    task::AbortHandle,
};

use crate::{type_aliases::BoxAsyncReadVectored, vectored_traits::AsyncReadVectored};

const FAST_AFTER: u64 = 8 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;
const BLOCKS: usize = 16;

struct Ahead {
    blocks: mpsc::Receiver<Result<Vec<u8>>>,
    now: Vec<u8>,
    at: usize,
    task: AbortHandle,
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.task.abort();
    }
}

enum Source {
    Direct(BoxAsyncReadVectored),
    Ahead(Ahead),
    Ended,
}

pub(crate) struct ReadAhead {
    source: Source,
    left: u64,
}

impl ReadAhead {
    pub fn new(reader: BoxAsyncReadVectored) -> Self {
        Self::after(reader, FAST_AFTER)
    }

    fn after(reader: BoxAsyncReadVectored, left: u64) -> Self {
        Self {
            source: Source::Direct(reader),
            left,
        }
    }

    fn start_when_fast(&mut self) {
        if self.left > 0 || !matches!(self.source, Source::Direct(_)) {
            return;
        }
        let Source::Direct(reader) = std::mem::replace(&mut self.source, Source::Ended) else {
            return;
        };
        let (to, blocks) = mpsc::channel(BLOCKS);
        let task = tokio::spawn(fill(reader, to)).abort_handle();
        self.source = Source::Ahead(Ahead {
            blocks,
            now: Vec::new(),
            at: 0,
            task,
        });
    }

    fn count(&mut self, n: usize) {
        self.left = self.left.saturating_sub(n as u64);
    }
}

async fn fill(mut reader: BoxAsyncReadVectored, to: mpsc::Sender<Result<Vec<u8>>>) {
    loop {
        let Ok(place) = to.reserve().await else {
            return;
        };
        let mut block = Vec::with_capacity(BLOCK);
        match reader.read_buf(&mut block).await {
            Ok(0) => return,
            Ok(_) => place.send(Ok(block)),
            Err(e) => {
                place.send(Err(e));
                return;
            }
        }
    }
}

impl Ahead {
    fn poll_block(&mut self, cx: &mut Context<'_>) -> Poll<Result<&[u8]>> {
        if self.at == self.now.len() {
            let next = ready!(self.blocks.poll_recv(cx));
            self.at = 0;
            self.now = Vec::new();
            match next {
                Some(Ok(block)) => self.now = block,
                Some(Err(e)) => return Poll::Ready(Err(e)),
                None => {}
            }
        }
        Poll::Ready(Ok(&self.now[self.at..]))
    }
}

impl AsyncRead for ReadAhead {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<Result<()>> {
        self.start_when_fast();
        let before = buf.filled().len();
        match &mut self.source {
            Source::Direct(reader) => ready!(Pin::new(reader).poll_read(cx, buf))?,
            Source::Ahead(ahead) => {
                let block = ready!(ahead.poll_block(cx))?;
                let n = block.len().min(buf.remaining());
                buf.put_slice(&block[..n]);
                ahead.at += n;
            }
            Source::Ended => {}
        }
        let n = buf.filled().len() - before;
        self.count(n);
        Poll::Ready(Ok(()))
    }
}

impl AsyncReadVectored for ReadAhead {
    fn poll_read_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        vec: &mut [IoSliceMut<'_>],
    ) -> Poll<Result<usize>> {
        self.start_when_fast();
        let n = match &mut self.source {
            Source::Direct(reader) => ready!(Pin::new(reader).poll_read_vectored(cx, vec))?,
            Source::Ahead(ahead) => {
                let block = ready!(ahead.poll_block(cx))?;
                let mut n = 0;
                for part in vec.iter_mut() {
                    let some = (block.len() - n).min(part.len());
                    part[..some].copy_from_slice(&block[n..n + some]);
                    n += some;
                }
                ahead.at += n;
                n
            }
            Source::Ended => 0,
        };
        self.count(n);
        Poll::Ready(Ok(n))
    }
}

#[cfg(test)]
mod ahead_tests {
    use super::*;
    use crate::vectored_traits::{AsyncReadVectoredExt, AsyncReadVectoredIntoCompat};
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 + i / 251) as u8).collect()
    }

    fn pair(after: u64) -> (ReadAhead, tokio::io::DuplexStream) {
        let (ours, theirs) = tokio::io::duplex(100_000);
        let reader: BoxAsyncReadVectored = Box::new(ours.into_vectored_compat());
        (ReadAhead::after(reader, after), theirs)
    }

    #[tokio::test]
    async fn every_byte_arrives_in_order_before_and_after_the_change() {
        for after in [0, 1, 70_000, 1 << 40] {
            let (mut reader, mut peer) = pair(after);
            let sent = data(3_000_000);
            let copy = sent.clone();
            let writer = tokio::spawn(async move {
                for part in copy.chunks(17_003) {
                    peer.write_all(part).await.unwrap();
                }
            });
            let mut got = Vec::new();
            let (mut a, mut b) = (vec![0u8; 9_001], vec![0u8; 777]);
            loop {
                let n = reader
                    .read_vectored(&mut [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)])
                    .await
                    .unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&a[..n.min(a.len())]);
                got.extend_from_slice(&b[..n.saturating_sub(a.len())]);
                let more = reader.read(&mut b).await.unwrap();
                got.extend_from_slice(&b[..more]);
            }
            writer.await.unwrap();
            assert!(
                got == sent,
                "after {after}: {} of {}",
                got.len(),
                sent.len()
            );
            assert_eq!(reader.read(&mut b).await.unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn a_reader_that_stops_holds_back_the_peer() {
        let (mut reader, mut peer) = pair(0);
        let mut one = [0u8; 1];
        peer.write_all(&[7]).await.unwrap();
        assert_eq!(reader.read(&mut one).await.unwrap(), 1);
        let block = vec![1u8; 1000];
        let mut sent = 0usize;
        while tokio::time::timeout(Duration::from_millis(300), peer.write_all(&block))
            .await
            .is_ok()
        {
            sent += block.len();
            assert!(sent < 4 * BLOCK * BLOCKS, "{sent} bytes were taken");
        }
    }

    #[tokio::test]
    async fn a_dropped_reader_closes_the_connection() {
        let (mut reader, mut peer) = pair(0);
        let mut one = [0u8; 1];
        peer.write_all(&[7]).await.unwrap();
        assert_eq!(reader.read(&mut one).await.unwrap(), 1);
        drop(reader);
        tokio::time::timeout(Duration::from_secs(5), async {
            while peer.write_all(&[1]).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
}
