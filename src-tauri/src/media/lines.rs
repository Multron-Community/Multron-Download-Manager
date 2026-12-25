use super::*;
use tokio::io::AsyncRead;

const LONGEST: usize = 1 << 20;

pub(super) const LEFT_OPEN: Duration = Duration::from_secs(3);

pub(super) async fn until(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(super) struct Lines<R> {
    from: BufReader<R>,
    line: Vec<u8>,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub(super) fn new(from: R) -> Self {
        Self {
            from: BufReader::new(from),
            line: Vec::new(),
        }
    }

    pub(super) async fn next(&mut self) -> Option<String> {
        loop {
            let got = self.from.fill_buf().await.ok()?;
            if got.is_empty() {
                return (!self.line.is_empty()).then(|| self.take());
            }
            let end = got.iter().position(|b| *b == b'\n');
            let part = &got[..end.unwrap_or(got.len())];
            let room = LONGEST.saturating_sub(self.line.len()).min(part.len());
            self.line.extend_from_slice(&part[..room]);
            let used = end.map_or(got.len(), |at| at + 1);
            self.from.consume(used);
            if end.is_some() {
                return Some(self.take());
            }
        }
    }

    fn take(&mut self) -> String {
        let mut line = std::mem::take(&mut self.line);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        String::from_utf8_lossy(&line).into_owned()
    }
}

pub(super) struct LastLines {
    kept: Arc<parking_lot::Mutex<std::collections::VecDeque<String>>>,
    reader: tokio::task::JoinHandle<()>,
}

pub(super) fn last_lines(from: impl AsyncRead + Unpin + Send + 'static, most: usize) -> LastLines {
    let kept = Arc::new(parking_lot::Mutex::new(std::collections::VecDeque::new()));
    let keep = kept.clone();
    let reader = tokio::spawn(async move {
        let mut lines = Lines::new(from);
        while let Some(line) = lines.next().await {
            let mut keep = keep.lock();
            keep.push_back(line);
            if keep.len() > most {
                keep.pop_front();
            }
        }
    });
    LastLines { kept, reader }
}

impl LastLines {
    pub(super) async fn text(mut self) -> String {
        if tokio::time::timeout(LEFT_OPEN, &mut self.reader)
            .await
            .is_err()
        {
            self.reader.abort();
        }
        let kept = self.kept.lock();
        kept.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn all(bytes: &[u8]) -> Vec<String> {
        let mut lines = Lines::new(bytes);
        let mut out = Vec::new();
        while let Some(line) = lines.next().await {
            out.push(line);
        }
        out
    }

    #[tokio::test]
    async fn broken_letters_do_not_end_the_output() {
        assert_eq!(
            all(b"one\n\xff\xfe\xc3 two\r\n\nlast").await,
            ["one", "\u{fffd}\u{fffd}\u{fffd} two", "", "last"]
        );
        assert!(all(b"").await.is_empty());
    }

    #[tokio::test]
    async fn a_line_without_an_end_is_cut() {
        let mut bytes = vec![b'x'; 3 * LONGEST];
        bytes.extend_from_slice(b"\nnext\n");
        let got = all(&bytes).await;
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].len(), LONGEST);
        assert_eq!(got[1], "next");
    }

    #[tokio::test]
    async fn only_the_last_lines_are_kept() {
        let text = (0..100).map(|n| format!("{n}\n")).collect::<String>();
        let kept = last_lines(std::io::Cursor::new(text), 3).text().await;
        assert_eq!(kept, "97\n98\n99");
    }

    #[tokio::test]
    async fn an_output_that_stays_open_is_not_waited_for() {
        let (mut write, read) = tokio::io::duplex(64);
        tokio::io::AsyncWriteExt::write_all(&mut write, b"known\n")
            .await
            .unwrap();
        let began = std::time::Instant::now();
        assert_eq!(last_lines(read, 3).text().await, "known");
        assert!(began.elapsed() < LEFT_OPEN * 3);
        drop(write);
    }
}
