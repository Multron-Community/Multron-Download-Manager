use super::*;

pub(super) const MIN_BUDGET: u64 = 4 * 1024 * 1024 * 1024;
pub(super) const BUDGET_FACTOR: u64 = 60;
pub(super) const BOMB: &str =
    "the archive unpacks to far more than its own size, so it was stopped (possible archive bomb)";

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub files: AtomicU64,
    pub files_total: AtomicU64,
    pub(super) current: Mutex<String>,
    pub(super) written: Mutex<Vec<PathBuf>>,
}

impl Progress {
    pub(super) fn wrote(&self, path: &Path) {
        if let Ok(mut w) = self.written.lock() {
            w.push(path.to_path_buf());
        }
    }

    pub fn take_written(&self) -> Vec<PathBuf> {
        self.written
            .lock()
            .map(|mut w| std::mem::take(&mut *w))
            .unwrap_or_default()
    }

    pub(super) fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    pub(super) fn file(&self, name: &str) {
        if let Ok(mut c) = self.current.lock() {
            name.clone_into(&mut c);
        }
    }

    pub(super) fn file_done(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

pub(super) struct Budget<'a> {
    pub(super) left: u64,
    pub(super) progress: &'a Progress,
    pub(super) count_output: bool,
}

impl<'a> Budget<'a> {
    pub(super) fn new(archive_size: u64, progress: &'a Progress, count_output: bool) -> Self {
        Budget {
            left: archive_size.saturating_mul(BUDGET_FACTOR).max(MIN_BUDGET),
            progress,
            count_output,
        }
    }

    pub(super) fn check(&self, unpacked: u64) -> Result<()> {
        if unpacked > self.left {
            bail!("{BOMB}");
        }
        Ok(())
    }

    pub(super) fn copy(&mut self, from: impl Read, to: &Path, shelf: &mut Shelf) -> Result<()> {
        let place = shelf.place(to)?;
        if let Err(e) = self.write(from, &place) {
            let _ = std::fs::remove_file(&place);
            return Err(e);
        }
        self.progress.wrote(&shelf.keep(&place, to)?);
        Ok(())
    }

    fn write(&mut self, mut from: impl Read, to: &Path) -> Result<()> {
        let mut file = std::io::BufWriter::with_capacity(1024 * 1024, File::create(to)?);
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            let n = match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            };
            if n as u64 > self.left {
                bail!("{BOMB}");
            }
            self.left -= n as u64;
            file.write_all(&buf[..n])?;
            if self.count_output {
                self.progress.add(n as u64);
            }
        }
        file.flush()?;
        Ok(())
    }
}

pub(super) struct Counted<'a, R> {
    pub(super) inner: R,
    pub(super) progress: &'a Progress,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.progress.add(n as u64);
        Ok(n)
    }
}

pub(crate) fn size_text(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

pub(super) fn ensure_space(dest: &Path, need: u64) -> Result<()> {
    if need == 0 {
        return Ok(());
    }
    let Ok(free) = fs4::available_space(dest) else {
        return Ok(());
    };
    if need > free {
        bail!(
            "not enough free space: the archive unpacks to {} but only {} is free on that drive",
            size_text(need),
            size_text(free)
        );
    }
    Ok(())
}
