use super::*;

pub struct Limits<'a> {
    pub left: u64,
    pub stop: &'a AtomicBool,
    pub fatal: Option<&'static str>,
}

pub const STOPPED: &str = "the scan was stopped";

pub(super) struct Limited<'a, 'b, R: ?Sized> {
    pub(super) inner: &'a mut R,
    pub(super) limits: &'a mut Limits<'b>,
}

impl<R: Read + ?Sized> Read for Limited<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.limits.stop.load(Ordering::Relaxed) {
            self.limits.fatal = Some(STOPPED);
            return Err(std::io::Error::other(STOPPED));
        }
        let n = self.inner.read(buf)?;
        if n as u64 > self.limits.left {
            self.limits.fatal = Some(BOMB);
            return Err(std::io::Error::other(BOMB));
        }
        self.limits.left -= n as u64;
        Ok(n)
    }
}

pub trait Visitor {
    fn wants(&mut self, name: &str) -> bool;
    fn file(&mut self, name: &str, data: &mut dyn Read) -> Result<()>;
    fn full(&self) -> bool;
}

pub(super) fn hand_over(
    visitor: &mut dyn Visitor,
    limits: &mut Limits<'_>,
    name: &str,
    mut data: &mut dyn Read,
) -> Result<()> {
    visitor.file(
        name,
        &mut Limited {
            inner: &mut data,
            limits,
        },
    )
}

pub(super) fn end_of(limits: &Limits<'_>, result: Result<()>, damaged: &str) -> Result<()> {
    if let Some(why) = limits.fatal {
        bail!("{why}");
    }
    result.map_err(|e| {
        if is_wrong_password(&e) {
            e
        } else {
            anyhow!("{damaged}: {e:#}")
        }
    })
}

pub(super) fn walk_zip(
    parts: &[PathBuf],
    password: &str,
    limits: &mut Limits<'_>,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Parts::open(parts)?)?;
    let mut locked = false;
    let mut damaged: Option<anyhow::Error> = None;
    for i in 0..zip.len() {
        if visitor.full() {
            break;
        }
        let (is_dir, encrypted, name) = {
            let raw = zip.by_index_raw(i)?;
            (
                raw.is_dir(),
                raw.encrypted(),
                raw.name().map(|n| n.into_owned()).unwrap_or_default(),
            )
        };
        if is_dir || !visitor.wants(&name) {
            continue;
        }
        if encrypted && password.is_empty() {
            locked = true;
            continue;
        }
        let entry = if encrypted {
            zip.by_index_decrypt(i, password.as_bytes())
        } else {
            zip.by_index(i)
        };
        let done = match entry {
            Ok(mut entry) => hand_over(visitor, limits, &name, &mut entry),
            Err(zip::result::ZipError::InvalidPassword) => return Err(WrongPassword.into()),
            Err(e) => Err(e.into()),
        };
        if let Err(e) = done {
            if limits.fatal.is_some() {
                return Err(e);
            }
            if encrypted {
                return Err(WrongPassword.into());
            }
            damaged.get_or_insert(e.context(name));
        }
    }
    match damaged {
        Some(e) => Err(e),
        None if locked => Err(WrongPassword.into()),
        None => Ok(()),
    }
}

pub(super) fn walk_seven_zip(
    parts: &[PathBuf],
    password: &str,
    limits: &mut Limits<'_>,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let wrong = |e: &sevenz_rust2::Error| {
        matches!(
            e,
            sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)
        ) || e.to_string().to_ascii_lowercase().contains("password")
    };
    let mut reader = match sevenz_rust2::ArchiveReader::new(
        Parts::open(parts)?,
        sevenz_rust2::Password::from(password),
    ) {
        Ok(r) => r,
        Err(e) if wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("{e}")),
    };
    let mut failure: Option<anyhow::Error> = None;
    let result = reader.for_each_entries(|entry, mut data| {
        if entry.is_directory || !entry.has_stream {
            return Ok(true);
        }
        if visitor.full() {
            return Ok(false);
        }
        let done = if visitor.wants(&entry.name) {
            hand_over(visitor, limits, &entry.name, &mut data)
        } else {
            std::io::copy(
                &mut Limited {
                    inner: &mut data,
                    limits,
                },
                &mut std::io::sink(),
            )
            .map(|_| ())
            .map_err(Into::into)
        };
        match done {
            Ok(()) => Ok(true),
            Err(e) => {
                failure = Some(e);
                Ok(false)
            }
        }
    });
    match result {
        Err(e) if wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("{e}")),
        Ok(()) => {}
    }
    match failure {
        Some(_) if limits.fatal.is_none() && !password.is_empty() => Err(WrongPassword.into()),
        Some(e) => Err(e),
        None => Ok(()),
    }
}

pub(super) fn walk_tar(
    path: &Path,
    codec: Codec,
    limits: &mut Limits<'_>,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let input = std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?);
    let mut data = decoder(codec, Box::new(input))?;
    let shared = std::cell::RefCell::new(limits);
    let mut archive = tar::Archive::new(TarInput {
        inner: &mut data,
        limits: &shared,
    });
    for entry in archive.entries()? {
        if visitor.full() {
            break;
        }
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let regular = matches!(
            entry.header().entry_type(),
            tar::EntryType::Regular | tar::EntryType::Continuous | tar::EntryType::GNUSparse
        );
        if regular && visitor.wants(&name) {
            visitor.file(&name, &mut entry)?;
        }
    }
    Ok(())
}

pub(super) struct TarInput<'a, 'b, 'c> {
    pub(super) inner: &'a mut dyn Read,
    pub(super) limits: &'a std::cell::RefCell<&'b mut Limits<'c>>,
}

impl Read for TarInput<'_, '_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        Limited {
            inner: &mut self.inner,
            limits: &mut self.limits.borrow_mut(),
        }
        .read(buf)
    }
}

#[cfg(not(feature = "rar"))]
pub(super) fn walk_rar(
    _: &Path,
    _: &str,
    _: &Path,
    _: &mut Limits<'_>,
    _: &mut dyn Visitor,
) -> Result<()> {
    bail!("this build of Multron Download Manager cannot open RAR archives")
}

#[cfg(feature = "rar")]
pub(super) fn walk_rar(
    first: &Path,
    password: &str,
    tmp: &Path,
    limits: &mut Limits<'_>,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let archive = if password.is_empty() {
        unrar_ng::Archive::new(first)
    } else {
        unrar_ng::Archive::with_password(first, password)
    };
    let mut cursor = match archive.open_for_processing() {
        Ok(p) => p,
        Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("{e}")),
    };
    loop {
        if visitor.full() {
            return Ok(());
        }
        if limits.stop.load(Ordering::Relaxed) {
            limits.fatal = Some(STOPPED);
            bail!(STOPPED);
        }
        let header = match cursor.read_header() {
            Ok(Some(h)) => h,
            Ok(None) => return Ok(()),
            Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(anyhow!("{e}")),
        };
        let (name, size, is_file, encrypted) = {
            let entry = header.entry();
            (
                entry.filename.to_string_lossy().into_owned(),
                entry.unpacked_size,
                entry.is_file(),
                entry.is_encrypted(),
            )
        };
        let next = if is_file && visitor.wants(&name) {
            if size > limits.left {
                limits.fatal = Some(BOMB);
                bail!("{BOMB}");
            }
            ensure_space(tmp, size)?;
            let out = tmp.join("rar-entry");
            let next = header.extract_to(&out);
            if next.is_ok() {
                let done = File::open(&out)
                    .map_err(Into::into)
                    .and_then(|mut f| hand_over(visitor, limits, &name, &mut f));
                let _ = std::fs::remove_file(&out);
                done?;
            } else {
                let _ = std::fs::remove_file(&out);
            }
            next
        } else {
            header.skip()
        };
        cursor = match next {
            Ok(c) => c,
            Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
            Err(e) if encrypted && e.code == unrar_ng::error::Code::BadData => {
                return Err(WrongPassword.into())
            }
            Err(e) => return Err(anyhow!("{e}")),
        };
    }
}

pub fn walk(
    path: &Path,
    password: &str,
    tmp: &Path,
    limits: &mut Limits<'_>,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let parts = parts_of(path);
    let result = match detect(path)? {
        Format::Zip => walk_zip(&parts, password, limits, visitor),
        Format::SevenZip => walk_seven_zip(&parts, password, limits, visitor),
        Format::Rar => walk_rar(path, password, tmp, limits, visitor),
        Format::Tar(codec) => walk_tar(path, codec, limits, visitor),
        Format::Stream(codec) => {
            let name = stream_name(path);
            if visitor.wants(&name) {
                let input = std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?);
                decoder(codec, Box::new(input))
                    .and_then(|mut data| hand_over(visitor, limits, &name, &mut data))
            } else {
                Ok(())
            }
        }
    };
    end_of(limits, result, "the archive is damaged or not complete")
}

pub(super) struct FirstFile {
    pub(super) seen: bool,
}

impl Visitor for FirstFile {
    fn wants(&mut self, _: &str) -> bool {
        !self.seen
    }

    fn file(&mut self, _: &str, data: &mut dyn Read) -> Result<()> {
        let n = std::io::copy(data, &mut std::io::sink())?;
        self.seen |= n > 0;
        Ok(())
    }

    fn full(&self) -> bool {
        self.seen
    }
}

pub fn password_fits(path: &Path, password: &str) -> bool {
    let stop = AtomicBool::new(false);
    let mut limits = Limits {
        left: MIN_BUDGET,
        stop: &stop,
        fatal: None,
    };
    let tmp = std::env::temp_dir();
    !walk(
        path,
        password,
        &tmp,
        &mut limits,
        &mut FirstFile { seen: false },
    )
    .is_err_and(|e| is_wrong_password(&e))
}
