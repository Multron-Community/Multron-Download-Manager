use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use anyhow::{bail, Result};
use futures_util::future::BoxFuture;
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};

use crate::torrent::ReadSeek;

pub const MIN_MB: u32 = 64;
pub const MAX_MB: u32 = 16384;
const MIN_PIECES: u64 = 8;
const BEHIND_WEIGHT: u64 = 4;
const MAX_REOPENS: u32 = 8;

#[derive(Default)]
struct Inner {
    piece: u64,
    total: u64,
    offsets: Vec<u64>,
    pieces: HashMap<u32, Box<[u8]>>,
    complete: HashSet<u32>,
    stale: HashSet<u32>,
    used: u64,
    readers: HashMap<u64, u32>,
    wakers: HashMap<u64, Waker>,
    next_reader: u64,
    generation: u64,
}

impl Inner {
    fn count(&self) -> u32 {
        if self.piece == 0 {
            0
        } else {
            self.total.div_ceil(self.piece) as u32
        }
    }

    fn piece_len(&self, index: u32) -> u64 {
        let start = index as u64 * self.piece;
        self.piece.min(self.total.saturating_sub(start))
    }

    fn piece_at(&self, abs: u64) -> u32 {
        if self.piece == 0 {
            return 0;
        }
        (abs.min(self.total.saturating_sub(1)) / self.piece) as u32
    }

    fn score(&self, p: u32) -> u64 {
        let one = |r: u32| {
            if p >= r {
                (p - r) as u64
            } else {
                (r - p) as u64 * BEHIND_WEIGHT
            }
        };
        if self.readers.is_empty() {
            one(0)
        } else {
            self.readers.values().map(|r| one(*r)).min().unwrap_or(0)
        }
    }

    fn make_room(&mut self, limit: u64) {
        while self.used > limit {
            let victim = self
                .complete
                .iter()
                .copied()
                .filter(|p| self.pieces.contains_key(p))
                .max_by_key(|p| (self.score(*p), *p));
            let Some(v) = victim else { break };
            if let Some(buf) = self.pieces.remove(&v) {
                self.used = self.used.saturating_sub(buf.len() as u64);
            }
            self.complete.remove(&v);
            self.stale.insert(v);
        }
    }
}

pub struct MemoryCache {
    limit_bytes: u64,
    inner: Mutex<Inner>,
}

impl MemoryCache {
    pub fn new(limit_mb: u32) -> Arc<Self> {
        Arc::new(Self {
            limit_bytes: limit_mb.clamp(MIN_MB, MAX_MB) as u64 * 1024 * 1024,
            inner: Mutex::new(Inner::default()),
        })
    }

    pub fn factory(self: &Arc<Self>) -> BoxStorageFactory {
        Box::new(MemoryFactory(self.clone()))
    }

    fn limit(&self, inner: &Inner) -> u64 {
        self.limit_bytes.max(inner.piece * MIN_PIECES)
    }

    pub fn limit_bytes(&self) -> u64 {
        let g = self.inner.lock();
        self.limit(&g)
    }

    #[cfg(test)]
    fn used(&self) -> u64 {
        self.inner.lock().used
    }

    fn set_layout(&self, piece: u64, total: u64, offsets: Vec<u64>) {
        let mut g = self.inner.lock();
        if g.piece == piece && g.total == total && g.offsets == offsets {
            return;
        }
        let readers = std::mem::take(&mut g.readers);
        let wakers = std::mem::take(&mut g.wakers);
        let next_reader = g.next_reader;
        let generation = g.generation;
        *g = Inner {
            piece,
            total,
            offsets,
            readers,
            wakers,
            next_reader,
            generation,
            ..Default::default()
        };
    }

    pub fn file_offset(&self, file: usize) -> Option<u64> {
        self.inner.lock().offsets.get(file).copied()
    }

    pub fn has_at(&self, abs: u64) -> bool {
        let g = self.inner.lock();
        let p = g.piece_at(abs);
        g.complete.contains(&p) && g.pieces.contains_key(&p)
    }

    pub fn is_stale_at(&self, abs: u64) -> bool {
        let g = self.inner.lock();
        let p = g.piece_at(abs);
        g.stale.contains(&p)
    }

    pub fn has_stale(&self) -> bool {
        !self.inner.lock().stale.is_empty()
    }

    pub fn have_bits(&self) -> Vec<u8> {
        let mut g = self.inner.lock();
        g.stale.clear();
        let count = g.count() as usize;
        let mut bits = vec![0u8; count.div_ceil(8)];
        for p in g.complete.iter().copied() {
            let p = p as usize;
            if p < count && g.pieces.contains_key(&(p as u32)) {
                bits[p / 8] |= 0x80 >> (p % 8);
            }
        }
        bits
    }

    pub fn add_reader(&self, abs: u64) -> u64 {
        let mut g = self.inner.lock();
        g.next_reader += 1;
        let id = g.next_reader;
        let p = g.piece_at(abs);
        g.readers.insert(id, p);
        id
    }

    pub fn move_reader(&self, id: u64, abs: u64) {
        let mut g = self.inner.lock();
        let p = g.piece_at(abs);
        if let Some(r) = g.readers.get_mut(&id) {
            *r = p;
        }
    }

    pub fn remove_reader(&self, id: u64) {
        let mut g = self.inner.lock();
        g.readers.remove(&id);
        g.wakers.remove(&id);
    }

    pub fn generation(&self) -> u64 {
        self.inner.lock().generation
    }

    pub fn next_generation(&self) {
        let wakers: Vec<Waker> = {
            let mut g = self.inner.lock();
            g.generation += 1;
            g.wakers.drain().map(|(_, w)| w).collect()
        };
        for w in wakers {
            w.wake();
        }
    }

    fn park(&self, id: u64, waker: &Waker) {
        self.inner.lock().wakers.insert(id, waker.clone());
    }

    pub fn ahead_bytes(&self) -> u64 {
        let g = self.inner.lock();
        let from = g.readers.values().copied().min().unwrap_or(0);
        g.complete
            .iter()
            .filter(|p| **p >= from)
            .filter_map(|p| g.pieces.get(p))
            .map(|b| b.len() as u64)
            .sum()
    }

    pub fn reader_waiting(&self) -> bool {
        let g = self.inner.lock();
        g.readers
            .values()
            .any(|p| !(g.complete.contains(p) && g.pieces.contains_key(p)))
    }

    fn spans(
        &self,
        g: &Inner,
        file: usize,
        offset: u64,
        len: usize,
    ) -> Result<Vec<(u32, usize, usize)>> {
        let base = *g
            .offsets
            .get(file)
            .ok_or_else(|| anyhow::anyhow!("unknown file {file}"))?;
        if g.piece == 0 {
            bail!("the memory cache has no torrent");
        }
        let mut out = Vec::new();
        let mut abs = base + offset;
        let mut done = 0usize;
        while done < len {
            let index = (abs / g.piece) as u32;
            let at = (abs % g.piece) as usize;
            let room = (g.piece_len(index) as usize).saturating_sub(at);
            if room == 0 {
                bail!("write past the end of the torrent");
            }
            let n = room.min(len - done);
            out.push((index, at, n));
            done += n;
            abs += n as u64;
        }
        Ok(out)
    }

    fn read(&self, file: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        let g = self.inner.lock();
        let spans = self.spans(&g, file, offset, buf.len())?;
        let mut done = 0;
        for (index, at, n) in spans {
            let Some(piece) = g.pieces.get(&index) else {
                bail!("piece {index} is not in the memory cache");
            };
            buf[done..done + n].copy_from_slice(&piece[at..at + n]);
            done += n;
        }
        Ok(())
    }

    fn write(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        let mut g = self.inner.lock();
        let spans = self.spans(&g, file, offset, buf.len())?;
        let limit = self.limit(&g);
        let mut done = 0;
        for (index, at, n) in spans {
            if !g.pieces.contains_key(&index) {
                let len = g.piece_len(index) as usize;
                g.pieces.insert(index, vec![0u8; len].into_boxed_slice());
                g.used += len as u64;
                g.stale.remove(&index);
                g.make_room(limit);
            }
            if let Some(piece) = g.pieces.get_mut(&index) {
                piece[at..at + n].copy_from_slice(&buf[done..done + n]);
            }
            done += n;
        }
        Ok(())
    }

    fn completed(&self, index: u32) {
        let mut g = self.inner.lock();
        if g.pieces.contains_key(&index) {
            g.complete.insert(index);
            g.stale.remove(&index);
        }
        let limit = self.limit(&g);
        g.make_room(limit);
    }
}

#[derive(Clone)]
struct MemoryFactory(Arc<MemoryCache>);

impl StorageFactory for MemoryFactory {
    type Storage = Box<dyn TorrentStorage>;

    fn create(
        &self,
        _shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<Box<dyn TorrentStorage>> {
        let lengths = metadata.lengths();
        self.0.set_layout(
            lengths.default_piece_length() as u64,
            lengths.total_length(),
            metadata
                .file_infos
                .iter()
                .map(|f| f.offset_in_torrent)
                .collect(),
        );
        Ok(Box::new(MemoryStorage(self.0.clone())))
    }

    fn is_type_id(&self, type_id: TypeId) -> bool {
        type_id == TypeId::of::<FilesystemStorageFactory>() || type_id == TypeId::of::<Self>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        Box::new(self.clone())
    }
}

struct MemoryStorage(Arc<MemoryCache>);

impl TorrentStorage for MemoryStorage {
    fn init(&mut self, _shared: &ManagedTorrentShared, _metadata: &TorrentMetadata) -> Result<()> {
        Ok(())
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.0.read(file_id, offset, buf)
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.0.write(file_id, offset, buf)
    }

    fn remove_file(&self, _file_id: usize, _filename: &Path) -> Result<()> {
        Ok(())
    }

    fn remove_directory_if_empty(&self, _path: &Path) -> Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, _file_id: usize, _length: u64) -> Result<()> {
        Ok(())
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(MemoryStorage(self.0.clone())))
    }

    fn on_piece_completed(
        &self,
        piece_index: librqbit_core::lengths::ValidPieceIndex,
    ) -> Result<()> {
        self.0.completed(piece_index.get());
        Ok(())
    }
}

pub type Reopen =
    Arc<dyn Fn(u64) -> BoxFuture<'static, io::Result<Box<dyn ReadSeek>>> + Send + Sync>;

pub struct CacheStream {
    inner: Box<dyn ReadSeek>,
    cache: Arc<MemoryCache>,
    reader: u64,
    base: u64,
    pos: u64,
    len: u64,
    reopen: Reopen,
    pending: Option<BoxFuture<'static, io::Result<Box<dyn ReadSeek>>>>,
    reopens: u32,
    generation: u64,
}

impl CacheStream {
    pub fn new(
        inner: Box<dyn ReadSeek>,
        cache: Arc<MemoryCache>,
        file: usize,
        len: u64,
        reopen: Reopen,
    ) -> Self {
        let base = cache.file_offset(file).unwrap_or(0);
        let reader = cache.add_reader(base);
        let generation = cache.generation();
        Self {
            inner,
            cache,
            reader,
            base,
            pos: 0,
            len,
            reopen,
            pending: None,
            reopens: 0,
            generation,
        }
    }
}

impl Drop for CacheStream {
    fn drop(&mut self) {
        self.cache.remove_reader(self.reader);
    }
}

impl AsyncRead for CacheStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        loop {
            if let Some(fut) = this.pending.as_mut() {
                match fut.as_mut().poll(cx) {
                    Poll::Ready(Ok(stream)) => {
                        this.inner = stream;
                        this.pending = None;
                        this.generation = this.cache.generation();
                    }
                    Poll::Ready(Err(e)) => {
                        this.pending = None;
                        return Poll::Ready(Err(e));
                    }
                    Poll::Pending => return Poll::Pending,
                }
            }
            if this.generation != this.cache.generation() {
                this.generation = this.cache.generation();
                this.pending = Some((this.reopen)(this.pos));
                continue;
            }
            let before = buf.filled().len();
            match Pin::new(&mut this.inner).poll_read(cx, buf) {
                Poll::Ready(Ok(())) => {
                    let read = buf.filled().len() - before;
                    if read > 0 {
                        this.reopens = 0;
                    }
                    this.pos += read as u64;
                    this.cache.move_reader(this.reader, this.base + this.pos);
                    return Poll::Ready(Ok(()));
                }
                Poll::Ready(Err(e)) => {
                    let abs = this.base + this.pos;
                    if this.pos < this.len && this.reopens < MAX_REOPENS && !this.cache.has_at(abs)
                    {
                        this.reopens += 1;
                        this.pending = Some((this.reopen)(this.pos));
                        continue;
                    }
                    return Poll::Ready(Err(e));
                }
                Poll::Pending => {
                    this.cache.park(this.reader, cx.waker());
                    if this.generation != this.cache.generation() {
                        continue;
                    }
                    return Poll::Pending;
                }
            }
        }
    }
}

impl AsyncSeek for CacheStream {
    fn start_seek(mut self: Pin<&mut Self>, position: io::SeekFrom) -> io::Result<()> {
        if self.pending.is_some() {
            return Err(io::Error::other("the stream is being reopened"));
        }
        Pin::new(&mut self.inner).start_seek(position)
    }

    fn poll_complete(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<u64>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_complete(cx) {
            Poll::Ready(Ok(p)) => {
                this.pos = p;
                this.cache.move_reader(this.reader, this.base + p);
                Poll::Ready(Ok(p))
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests;
