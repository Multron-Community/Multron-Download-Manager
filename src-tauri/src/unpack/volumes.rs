use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub set: String,
    pub first: bool,
}

pub fn volume(name: &str) -> Option<Volume> {
    let lower = name.to_ascii_lowercase();
    let numbered = |stem: &str, num: &str| -> Option<Volume> {
        let n: u32 = num.parse().ok()?;
        Some(Volume {
            set: stem.to_string(),
            first: n == 1,
        })
    };
    if let Some(stem) = lower.strip_suffix(".rar") {
        if let Some((base, part)) = stem.rsplit_once(".part") {
            if !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()) {
                return numbered(&format!("{base}.rar"), part);
            }
        }
        return Some(Volume {
            set: lower.clone(),
            first: true,
        });
    }
    if let Some((stem, ext)) = lower.rsplit_once('.') {
        if ext.len() == 3 && ext.starts_with('r') && ext[1..].chars().all(|c| c.is_ascii_digit()) {
            return Some(Volume {
                set: format!("{stem}.rar"),
                first: false,
            });
        }
        if ext.len() == 3
            && ext.chars().all(|c| c.is_ascii_digit())
            && (stem.ends_with(".7z") || stem.ends_with(".zip"))
        {
            return numbered(stem, ext);
        }
        if ext == "zip" || ext == "7z" || STREAM_EXTS.contains(&ext) {
            return Some(Volume {
                set: lower.clone(),
                first: true,
            });
        }
    }
    None
}

pub fn parts_of(first: &Path) -> Vec<PathBuf> {
    let Some(name) = first.file_name().and_then(|n| n.to_str()) else {
        return vec![first.to_path_buf()];
    };
    let Some(v) = volume(name) else {
        return vec![first.to_path_buf()];
    };
    let dir = first.parent().unwrap_or(Path::new("."));
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(volume)
                        .is_some_and(|o| o.set == v.set)
                })
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        out.push(first.to_path_buf());
    }
    out.sort();
    out
}

pub(super) struct Parts {
    pub(super) files: Vec<(File, u64)>,
    pub(super) len: u64,
    pub(super) pos: u64,
}

impl Parts {
    pub(super) fn open(paths: &[PathBuf]) -> Result<Self> {
        let mut files = Vec::with_capacity(paths.len());
        let mut len = 0u64;
        for p in paths {
            let f = File::open(p).with_context(|| format!("cannot open {}", p.display()))?;
            let size = f.metadata()?.len();
            len += size;
            files.push((f, size));
        }
        Ok(Parts { files, len, pos: 0 })
    }
}

impl Read for Parts {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut start = 0u64;
        for (file, size) in &mut self.files {
            if self.pos < start + *size {
                let offset = self.pos - start;
                file.seek(SeekFrom::Start(offset))?;
                let want = buf.len().min((*size - offset) as usize);
                let n = file.read(&mut buf[..want])?;
                self.pos += n as u64;
                return Ok(n);
            }
            start += *size;
        }
        Ok(0)
    }
}

impl Seek for Parts {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        if next < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}
