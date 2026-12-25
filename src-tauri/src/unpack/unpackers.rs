use super::*;

pub(super) fn zip_native(
    parts: &[PathBuf],
    password: &str,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let source = Parts::open(parts)?;
    let archive_size = source.len;
    let mut zip = zip::ZipArchive::new(source).context("the ZIP archive is damaged")?;
    let mut total = 0u64;
    let mut files = 0u64;
    for i in 0..zip.len() {
        let raw = zip.by_index_raw(i)?;
        if !raw.is_dir() {
            total = total.saturating_add(raw.size());
            files += 1;
        }
    }
    let mut budget = Budget::new(archive_size, progress, true);
    budget.check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut shelf = Shelf::new(dest, &parts[0]);
    let mut count = 0;
    for i in 0..zip.len() {
        let (is_dir, encrypted, name) = {
            let raw = zip.by_index_raw(i)?;
            (
                raw.is_dir(),
                raw.encrypted(),
                raw.name().map(|n| n.into_owned()).unwrap_or_default(),
            )
        };
        let Some(out) = safe_join(dest, &name) else {
            continue;
        };
        if is_dir {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        progress.file(&name);
        let entry = if encrypted {
            match zip.by_index_decrypt(i, password.as_bytes()) {
                Ok(e) => e,
                Err(zip::result::ZipError::InvalidPassword) => return Err(WrongPassword.into()),
                Err(e) => return Err(e.into()),
            }
        } else {
            zip.by_index(i)?
        };
        match budget.copy(entry, &out, &mut shelf) {
            Ok(()) => {
                count += 1;
                progress.file_done();
            }
            Err(e) if encrypted && !trouble_here(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(e),
        }
    }
    Ok(count)
}

pub(super) fn seven_zip_native(
    parts: &[PathBuf],
    password: &str,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let wrong = |e: &sevenz_rust2::Error| {
        let s = e.to_string().to_ascii_lowercase();
        matches!(
            e,
            sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)
        ) || s.contains("password")
    };
    let source = Parts::open(parts)?;
    let archive_size = source.len;
    let mut reader =
        match sevenz_rust2::ArchiveReader::new(source, sevenz_rust2::Password::from(password)) {
            Ok(r) => r,
            Err(e) if wrong(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(anyhow!("the 7z archive cannot be opened: {e}")),
        };
    let (total, files) = reader
        .archive()
        .files
        .iter()
        .filter(|f| !f.is_directory && f.has_stream)
        .fold((0u64, 0u64), |(t, n), f| (t.saturating_add(f.size), n + 1));
    let mut budget = Budget::new(archive_size, progress, true);
    budget.check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut shelf = Shelf::new(dest, &parts[0]);
    let mut count = 0;
    let mut failure: Option<anyhow::Error> = None;
    let result = reader.for_each_entries(|entry, data| {
        let Some(out) = safe_join(dest, &entry.name) else {
            std::io::copy(data, &mut std::io::sink())?;
            return Ok(true);
        };
        if entry.is_directory {
            let _ = std::fs::create_dir_all(&out);
            return Ok(true);
        }
        if !entry.has_stream {
            return Ok(true);
        }
        progress.file(&entry.name);
        match budget.copy(data, &out, &mut shelf) {
            Ok(()) => {
                count += 1;
                progress.file_done();
                Ok(true)
            }
            Err(e) => {
                failure = Some(e);
                Ok(false)
            }
        }
    });
    match result {
        Err(e) if wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the 7z archive cannot be read: {e}")),
        Ok(()) => {}
    }
    if let Some(e) = failure {
        if !password.is_empty() || trouble_here(&e) {
            return Err(e);
        }
        return Err(WrongPassword.into());
    }
    Ok(count)
}

#[cfg(feature = "rar")]
pub(super) fn rar_wrong(e: &unrar_ng::error::UnrarError) -> bool {
    matches!(
        e.code,
        unrar_ng::error::Code::MissingPassword | unrar_ng::error::Code::BadPassword
    )
}

pub fn can_open(path: &Path) -> bool {
    cfg!(feature = "rar") || !matches!(detect(path), Ok(Format::Rar))
}

#[cfg(not(feature = "rar"))]
pub(super) fn rar_native(_: &Path, _: &str, _: &Path, _: &Progress) -> Result<usize> {
    bail!("this build of Multron Download Manager cannot open RAR archives; open it with your system's unrar tool")
}

#[cfg(feature = "rar")]
pub(super) fn rar_native(
    first: &Path,
    password: &str,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let archive_size: u64 = parts_of(first)
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    let archive = || {
        if password.is_empty() {
            unrar_ng::Archive::new(first)
        } else {
            unrar_ng::Archive::with_password(first, password)
        }
    };
    let listing = match archive().open_for_listing() {
        Ok(l) => l,
        Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the RAR archive cannot be opened: {e}")),
    };
    let mut total = 0u64;
    let mut files = 0u64;
    for entry in listing {
        match entry {
            Ok(h) if h.is_file() => {
                total = total.saturating_add(h.unpacked_size);
                files += 1;
            }
            Ok(_) => {}
            Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(anyhow!("the RAR archive cannot be read: {e}")),
        }
    }
    Budget::new(archive_size, progress, false).check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut cursor = match archive().open_for_processing() {
        Ok(p) => p,
        Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the RAR archive cannot be opened: {e}")),
    };
    let watching: std::sync::Arc<Mutex<Option<(PathBuf, u64)>>> = Default::default();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::scope(move |scope| {
        let (w, s) = (watching.clone(), stop.clone());
        scope.spawn(move || {
            while !s.load(Ordering::Relaxed) {
                if let Some((path, base)) = w.lock().ok().and_then(|g| g.clone()) {
                    if let Ok(m) = std::fs::metadata(&path) {
                        progress.done.store(base + m.len(), Ordering::Relaxed);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        });
        let mut shelf = Shelf::new(dest, first);
        let mut count = 0usize;
        let mut written = 0u64;
        let result: Result<usize> = loop {
            let header = match cursor.read_header() {
                Ok(Some(h)) => h,
                Ok(None) => break Ok(count),
                Err(e) if rar_wrong(&e) => break Err(WrongPassword.into()),
                Err(e) => break Err(anyhow!("the RAR archive cannot be read: {e}")),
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
            let next = match safe_join(dest, &name) {
                Some(out) if is_file => {
                    let place = match shelf.place(&out) {
                        Ok(p) => p,
                        Err(e) => break Err(e),
                    };
                    progress.file(&name);
                    if let Ok(mut g) = watching.lock() {
                        *g = Some((place.clone(), written));
                    }
                    let r = header.extract_to(&place);
                    if let Ok(mut g) = watching.lock() {
                        *g = None;
                    }
                    if r.is_err() {
                        let _ = std::fs::remove_file(&place);
                    } else {
                        match shelf.keep(&place, &out) {
                            Ok(kept) => progress.wrote(&kept),
                            Err(e) => break Err(e),
                        }
                        written = written.saturating_add(size);
                        progress.done.store(written, Ordering::Relaxed);
                        progress.file_done();
                        count += 1;
                    }
                    r
                }
                Some(out) => {
                    let _ = std::fs::create_dir_all(&out);
                    header.skip()
                }
                None => header.skip(),
            };
            cursor = match next {
                Ok(c) => c,
                Err(e) if rar_wrong(&e) => break Err(WrongPassword.into()),
                Err(e) if encrypted && e.code == unrar_ng::error::Code::BadData => {
                    break Err(WrongPassword.into())
                }
                Err(e) => break Err(anyhow!("the RAR archive cannot be extracted: {e}")),
            };
        };
        stop.store(true, Ordering::Relaxed);
        result
    })
}

pub(super) fn tar_native(
    path: &Path,
    codec: Codec,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let size = std::fs::metadata(path)?.len();
    progress.total.store(size, Ordering::Relaxed);
    let input = Counted {
        inner: std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?),
        progress,
    };
    let mut archive = tar::Archive::new(decoder(codec, Box::new(input))?);
    let mut budget = Budget::new(size, progress, false);
    let mut shelf = Shelf::new(dest, path);
    let mut count = 0;
    for entry in archive.entries().context("the tar archive is damaged")? {
        let mut entry = entry.context("the tar archive is damaged")?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let Some(out) = safe_join(dest, &name) else {
            continue;
        };
        match entry.header().entry_type() {
            tar::EntryType::Directory => {
                std::fs::create_dir_all(&out)?;
            }
            tar::EntryType::Regular | tar::EntryType::Continuous | tar::EntryType::GNUSparse => {
                progress.file(&name);
                budget.copy(&mut entry, &out, &mut shelf)?;
                progress.file_done();
                count += 1;
            }
            _ => {}
        }
    }
    progress.done.store(size, Ordering::Relaxed);
    Ok(count)
}

pub(super) fn stream_native(
    path: &Path,
    codec: Codec,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let size = std::fs::metadata(path)?.len();
    progress.total.store(size, Ordering::Relaxed);
    progress.files_total.store(1, Ordering::Relaxed);
    let name = stream_name(path);
    let out = safe_join(dest, &name).ok_or_else(|| anyhow!("the file name is not usable"))?;
    let input = Counted {
        inner: std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?),
        progress,
    };
    progress.file(&name);
    Budget::new(size, progress, false).copy(
        decoder(codec, Box::new(input))?,
        &out,
        &mut Shelf::new(dest, path),
    )?;
    progress.file_done();
    progress.done.store(size, Ordering::Relaxed);
    Ok(1)
}
