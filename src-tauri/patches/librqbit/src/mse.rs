use std::{
    io::{Error, ErrorKind, IoSliceMut, Result},
    pin::Pin,
    sync::LazyLock,
    task::{Context, Poll, ready},
};

use num_bigint::BigUint;
use sha1w::{ISha1, Sha1};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::{
    type_aliases::{BoxAsyncReadVectored, BoxAsyncWrite},
    vectored_traits::AsyncReadVectored,
};

const KEY_LEN: usize = 96;
const MAX_PAD: usize = 512;
const VC: [u8; 8] = [0; 8];
const PLAIN: u32 = 1;
const RC4: u32 = 2;
const PLAIN_START: &[u8] = b"\x13BitTorrent protocol";
const WRITE_CHUNK: usize = 32 * 1024;

pub const ALLOW: u8 = 0;
pub const REQUIRE: u8 = 1;
pub const OFF: u8 = 2;

static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(ALLOW);

pub fn set_mode(mode: u8) {
    MODE.store(mode.min(OFF), std::sync::atomic::Ordering::Relaxed);
}

pub fn mode() -> u8 {
    MODE.load(std::sync::atomic::Ordering::Relaxed)
}

static PRIME: LazyLock<BigUint> = LazyLock::new(|| {
    BigUint::parse_bytes(
        b"FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A63A36210000000000090563",
        16,
    )
    .expect("the prime is valid")
});

#[derive(Clone)]
struct Cipher {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Cipher {
    fn new(name: &[u8], secret: &[u8], skey: &[u8]) -> Self {
        let key = hash(&[name, secret, skey]);
        let mut s = [0u8; 256];
        for (i, v) in s.iter_mut().enumerate() {
            *v = i as u8;
        }
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        let mut cipher = Self { s, i: 0, j: 0 };
        cipher.apply(&mut [0u8; 1024]);
        cipher
    }

    fn apply(&mut self, data: &mut [u8]) {
        let (mut i, mut j) = (self.i, self.j);
        for b in data {
            i = i.wrapping_add(1);
            let a = self.s[i as usize];
            j = j.wrapping_add(a);
            let c = self.s[j as usize];
            self.s[i as usize] = c;
            self.s[j as usize] = a;
            *b ^= self.s[a.wrapping_add(c) as usize];
        }
        (self.i, self.j) = (i, j);
    }
}

fn hash(parts: &[&[u8]]) -> [u8; 20] {
    let mut h = Sha1::new();
    for p in parts {
        h.update(p);
    }
    h.finish()
}

fn fixed(n: &BigUint) -> [u8; KEY_LEN] {
    let bytes = n.to_bytes_be();
    let mut out = [0u8; KEY_LEN];
    out[KEY_LEN - bytes.len()..].copy_from_slice(&bytes);
    out
}

struct Keys {
    private: BigUint,
    public: [u8; KEY_LEN],
}

impl Keys {
    fn new() -> Self {
        let private = BigUint::from_bytes_be(&rand::random::<[u8; 20]>());
        let public = fixed(&BigUint::from(2u8).modpow(&private, &PRIME));
        Self { private, public }
    }

    fn secret(&self, other: &[u8]) -> Result<[u8; KEY_LEN]> {
        let other = BigUint::from_bytes_be(other);
        if other <= BigUint::from(1u8) || other >= &*PRIME - 1u8 {
            return Err(bad("the peer sent a bad public key"));
        }
        Ok(fixed(&other.modpow(&self.private, &PRIME)))
    }

    fn hello(&self) -> Vec<u8> {
        let mut out = self.public.to_vec();
        let pad = rand::random::<u16>() as usize % (MAX_PAD + 1);
        out.extend((0..pad).map(|_| rand::random::<u8>()));
        out
    }
}

fn bad(text: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, text)
}

struct Incoming {
    reader: BoxAsyncReadVectored,
    data: Vec<u8>,
}

impl Incoming {
    async fn fill(&mut self, len: usize) -> Result<()> {
        while self.data.len() < len {
            let mut buf = [0u8; 4096];
            let n = self.reader.read(&mut buf).await?;
            if n == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            self.data.extend_from_slice(&buf[..n]);
        }
        Ok(())
    }

    async fn take(&mut self, len: usize) -> Result<Vec<u8>> {
        self.fill(len).await?;
        let rest = self.data.split_off(len);
        Ok(std::mem::replace(&mut self.data, rest))
    }

    async fn take_decrypted(&mut self, len: usize, cipher: &mut Cipher) -> Result<Vec<u8>> {
        let mut out = self.take(len).await?;
        cipher.apply(&mut out);
        Ok(out)
    }

    async fn skip_to(&mut self, mark: &[u8]) -> Result<()> {
        let mut at = 0;
        loop {
            self.fill(at + mark.len()).await?;
            if self.data[at..].starts_with(mark) {
                self.data.drain(..at + mark.len());
                return Ok(());
            }
            at += 1;
            if at > MAX_PAD {
                return Err(bad("the peer does not answer the encrypted handshake"));
            }
        }
    }

    fn into_stream(
        mut self,
        writer: BoxAsyncWrite,
        mut first: Vec<u8>,
        method: u32,
        mut decrypt: Cipher,
        encrypt: Cipher,
    ) -> (BoxAsyncReadVectored, BoxAsyncWrite) {
        if method == PLAIN {
            first.extend(self.data);
            return (Box::new(Reader::new(self.reader, first, None)), writer);
        }
        decrypt.apply(&mut self.data);
        first.extend(self.data);
        (
            Box::new(Reader::new(self.reader, first, Some(decrypt))),
            Box::new(Writer {
                inner: writer,
                cipher: encrypt,
                pending: Vec::new(),
                sent: 0,
            }),
        )
    }
}

pub(crate) async fn connect(
    reader: BoxAsyncReadVectored,
    writer: BoxAsyncWrite,
    info_hash: &[u8; 20],
    handshake: &[u8],
) -> Result<(BoxAsyncReadVectored, BoxAsyncWrite)> {
    connect_as(mode(), reader, writer, info_hash, handshake).await
}

async fn connect_as(
    mode: u8,
    reader: BoxAsyncReadVectored,
    mut writer: BoxAsyncWrite,
    info_hash: &[u8; 20],
    handshake: &[u8],
) -> Result<(BoxAsyncReadVectored, BoxAsyncWrite)> {
    let mut input = Incoming {
        reader,
        data: Vec::new(),
    };
    let keys = Keys::new();
    writer.write_all(&keys.hello()).await?;
    writer.flush().await?;
    let secret = keys.secret(&input.take(KEY_LEN).await?)?;
    let mut encrypt = Cipher::new(b"keyA", &secret, info_hash);
    let mut decrypt = Cipher::new(b"keyB", &secret, info_hash);

    let mut out = hash(&[b"req1", &secret]).to_vec();
    let who = hash(&[b"req2", info_hash]);
    let mask = hash(&[b"req3", &secret]);
    out.extend(who.iter().zip(mask).map(|(a, b)| a ^ b));
    let mut body = VC.to_vec();
    let offer = if mode == REQUIRE { RC4 } else { PLAIN | RC4 };
    body.extend(offer.to_be_bytes());
    body.extend(0u16.to_be_bytes());
    let len = u16::try_from(handshake.len()).map_err(|_| bad("the first message is too long"))?;
    body.extend(len.to_be_bytes());
    body.extend(handshake);
    encrypt.apply(&mut body);
    out.extend(body);
    writer.write_all(&out).await?;
    writer.flush().await?;

    let mut mark = VC;
    decrypt.apply(&mut mark);
    input.skip_to(&mark).await?;
    let head = input.take_decrypted(6, &mut decrypt).await?;
    let method = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if method != PLAIN && method != RC4 {
        return Err(bad("the peer chose an unknown encryption"));
    }
    if method == PLAIN && mode == REQUIRE {
        return Err(bad("the peer does not encrypt"));
    }
    let pad = u16::from_be_bytes([head[4], head[5]]) as usize;
    if pad > MAX_PAD {
        return Err(bad("the peer sent too much padding"));
    }
    input.take_decrypted(pad, &mut decrypt).await?;
    Ok(input.into_stream(writer, Vec::new(), method, decrypt, encrypt))
}

pub(crate) async fn accept(
    reader: BoxAsyncReadVectored,
    writer: BoxAsyncWrite,
    known: impl Fn() -> Vec<[u8; 20]>,
) -> Result<(BoxAsyncReadVectored, BoxAsyncWrite)> {
    accept_as(mode(), reader, writer, known).await
}

pub(crate) async fn accept_as(
    mode: u8,
    reader: BoxAsyncReadVectored,
    mut writer: BoxAsyncWrite,
    known: impl Fn() -> Vec<[u8; 20]>,
) -> Result<(BoxAsyncReadVectored, BoxAsyncWrite)> {
    let mut input = Incoming {
        reader,
        data: Vec::new(),
    };
    input.fill(PLAIN_START.len()).await?;
    let plain = input.data.starts_with(PLAIN_START);
    match (plain, mode) {
        (true, REQUIRE) => return Err(bad("plain connections are turned off")),
        (false, OFF) => return Err(bad("encrypted connections are turned off")),
        _ => {}
    }
    if plain {
        return Ok((
            Box::new(Reader::new(input.reader, input.data, None)),
            writer,
        ));
    }

    let other = input.take(KEY_LEN).await?;
    let keys = Keys::new();
    let secret = keys.secret(&other)?;
    writer.write_all(&keys.hello()).await?;
    writer.flush().await?;
    input.skip_to(&hash(&[b"req1", &secret])).await?;
    let mask = hash(&[b"req3", &secret]);
    let who: Vec<u8> = input
        .take(20)
        .await?
        .iter()
        .zip(mask)
        .map(|(a, b)| a ^ b)
        .collect();
    let info_hash = known()
        .into_iter()
        .find(|h| hash(&[b"req2", h])[..] == who[..])
        .ok_or_else(|| bad("the peer wants an unknown torrent"))?;
    let mut decrypt = Cipher::new(b"keyA", &secret, &info_hash);
    let mut encrypt = Cipher::new(b"keyB", &secret, &info_hash);

    let head = input.take_decrypted(14, &mut decrypt).await?;
    if head[..8] != VC {
        return Err(bad("the encrypted handshake does not match"));
    }
    let offered = u32::from_be_bytes([head[8], head[9], head[10], head[11]]);
    let method = if offered & RC4 != 0 {
        RC4
    } else if offered & PLAIN != 0 && mode != REQUIRE {
        PLAIN
    } else {
        return Err(bad("the peer offers an unknown encryption"));
    };
    let pad = u16::from_be_bytes([head[12], head[13]]) as usize;
    if pad > MAX_PAD {
        return Err(bad("the peer sent too much padding"));
    }
    input.take_decrypted(pad, &mut decrypt).await?;
    let len = input.take_decrypted(2, &mut decrypt).await?;
    let len = u16::from_be_bytes([len[0], len[1]]) as usize;
    let first = input.take_decrypted(len, &mut decrypt).await?;

    let mut answer = VC.to_vec();
    answer.extend(method.to_be_bytes());
    answer.extend(0u16.to_be_bytes());
    encrypt.apply(&mut answer);
    writer.write_all(&answer).await?;
    writer.flush().await?;
    Ok(input.into_stream(writer, first, method, decrypt, encrypt))
}

struct Reader {
    inner: BoxAsyncReadVectored,
    first: Vec<u8>,
    at: usize,
    cipher: Option<Cipher>,
}

impl Reader {
    fn new(inner: BoxAsyncReadVectored, first: Vec<u8>, cipher: Option<Cipher>) -> Self {
        Self {
            inner,
            first,
            at: 0,
            cipher,
        }
    }

    fn take_first(&mut self, out: &mut [u8]) -> usize {
        let left = &self.first[self.at..];
        let n = left.len().min(out.len());
        out[..n].copy_from_slice(&left[..n]);
        self.at += n;
        if self.at == self.first.len() {
            self.first = Vec::new();
            self.at = 0;
        }
        n
    }
}

impl AsyncRead for Reader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<Result<()>> {
        if !self.first.is_empty() {
            let n = self.take_first(buf.initialize_unfilled());
            buf.advance(n);
            return Poll::Ready(Ok(()));
        }
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        if let Some(cipher) = self.cipher.as_mut() {
            cipher.apply(&mut buf.filled_mut()[before..]);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncReadVectored for Reader {
    fn poll_read_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        vec: &mut [IoSliceMut<'_>],
    ) -> Poll<Result<usize>> {
        if !self.first.is_empty() {
            let mut total = 0;
            for part in vec.iter_mut() {
                if self.first.is_empty() {
                    break;
                }
                total += self.take_first(part);
            }
            return Poll::Ready(Ok(total));
        }
        if self.cipher.is_none() {
            return Pin::new(&mut self.inner).poll_read_vectored(cx, vec);
        }
        let Some(part) = vec.iter_mut().find(|p| !p.is_empty()) else {
            return Poll::Ready(Ok(0));
        };
        let mut buf = ReadBuf::new(part);
        ready!(self.poll_read(cx, &mut buf))?;
        Poll::Ready(Ok(buf.filled().len()))
    }
}

struct Writer {
    inner: BoxAsyncWrite,
    cipher: Cipher,
    pending: Vec<u8>,
    sent: usize,
}

impl Writer {
    fn poll_drain(&mut self, cx: &mut Context<'_>) -> Poll<Result<()>> {
        while self.sent < self.pending.len() {
            let n = ready!(Pin::new(&mut self.inner).poll_write(cx, &self.pending[self.sent..]))?;
            if n == 0 {
                return Poll::Ready(Err(ErrorKind::WriteZero.into()));
            }
            self.sent += n;
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Writer {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.pending.is_empty() {
            let this = &mut *self;
            this.pending
                .extend_from_slice(&buf[..buf.len().min(WRITE_CHUNK)]);
            this.cipher.apply(&mut this.pending);
            this.sent = 0;
        }
        ready!(self.poll_drain(cx))?;
        let n = self.pending.len();
        self.pending.clear();
        Poll::Ready(Ok(n))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        ready!(self.poll_drain(cx))?;
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        ready!(self.poll_drain(cx))?;
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vectored_traits::AsyncReadVectoredIntoCompat;

    type Side = (BoxAsyncReadVectored, BoxAsyncWrite);

    fn pair() -> (Side, Side) {
        let (a, b) = tokio::io::duplex(1000);
        let split = |s| {
            let (r, w) = tokio::io::split(s);
            (
                Box::new(r.into_vectored_compat()) as BoxAsyncReadVectored,
                Box::new(w) as BoxAsyncWrite,
            )
        };
        (split(a), split(b))
    }

    #[tokio::test]
    async fn both_sides_understand_each_other() {
        for _ in 0..20 {
            let ((ar, aw), (br, bw)) = pair();
            let hash = [7u8; 20];
            let (a, b) = tokio::join!(
                connect(ar, aw, &hash, b"first message"),
                accept(br, bw, || vec![[1; 20], [7; 20]])
            );
            let ((mut ar, mut aw), (mut br, mut bw)) = (a.unwrap(), b.unwrap());
            let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
            let sent = data.clone();
            let send = async move {
                aw.write_all(&sent).await.unwrap();
                bw.write_all(b"answer").await.unwrap();
            };
            let mut first = [0u8; 13];
            let mut got = vec![0u8; data.len()];
            let mut answer = [0u8; 6];
            tokio::join!(send, async {
                br.read_exact(&mut first).await.unwrap();
                br.read_exact(&mut got).await.unwrap();
                ar.read_exact(&mut answer).await.unwrap();
            });
            assert_eq!(&first, b"first message");
            assert_eq!(got, data);
            assert_eq!(&answer, b"answer");
        }
    }

    #[tokio::test]
    async fn plain_peers_are_passed_through() {
        let ((_ar, mut aw), (br, bw)) = pair();
        aw.write_all(b"\x13BitTorrent protocol and more")
            .await
            .unwrap();
        let (mut r, _w) = accept(br, bw, Vec::new).await.unwrap();
        let mut got = [0u8; 29];
        r.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"\x13BitTorrent protocol and more");
    }

    #[tokio::test]
    async fn require_refuses_plain_peers_and_off_refuses_encrypted_ones() {
        let ((_ar, mut aw), (br, bw)) = pair();
        aw.write_all(b"\x13BitTorrent protocol and more")
            .await
            .unwrap();
        assert!(accept_as(REQUIRE, br, bw, Vec::new).await.is_err());

        let ((ar, aw), (br, bw)) = pair();
        let (a, b) = tokio::join!(
            connect_as(ALLOW, ar, aw, &[7; 20], b"hi"),
            accept_as(OFF, br, bw, || vec![[7; 20]])
        );
        assert!(
            b.is_err(),
            "an encrypted peer is refused when encryption is off"
        );
        drop(a);

        let ((ar, aw), (br, bw)) = pair();
        let (a, b) = tokio::join!(
            connect_as(REQUIRE, ar, aw, &[7; 20], b"hi"),
            accept_as(REQUIRE, br, bw, || vec![[7; 20]])
        );
        assert!(
            a.is_ok() && b.is_ok(),
            "two peers that both require encryption connect"
        );
    }

    #[tokio::test]
    async fn unknown_torrents_are_refused() {
        let ((ar, aw), (br, bw)) = pair();
        let (a, b) = tokio::join!(
            connect(ar, aw, &[7; 20], b""),
            accept(br, bw, || vec![[1; 20]])
        );
        assert!(a.is_err() && b.is_err());
    }
}
