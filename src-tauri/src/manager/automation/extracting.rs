use super::*;

pub(super) struct Unpacked {
    pub(super) work: PathBuf,
    pub(super) inner: Vec<crate::scan_inside::Inner>,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

pub(in crate::manager) fn clean_unpacked(data: &Path) {
    let left: Vec<PathBuf> = std::fs::read_dir(data.join("cloud-scan"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    if !left.is_empty() {
        std::thread::spawn(move || {
            for dir in left {
                let _ = std::fs::remove_dir_all(dir);
            }
        });
    }
}

const UNPACKING: &str = "extracting";
const BROKEN_OFF: &str = "interrupted";
const MOST_BREAKS: i8 = 2;

static OPEN: Mutex<std::collections::BTreeMap<PathBuf, bool>> =
    Mutex::new(std::collections::BTreeMap::new());

pub(super) struct Opened(Vec<PathBuf>);

impl Opened {
    fn ask_again(
        open: &mut std::collections::BTreeMap<PathBuf, bool>,
        archives: &[PathBuf],
    ) -> bool {
        let mut busy = false;
        for archive in archives {
            if let Some(asked_again) = open.get_mut(archive) {
                *asked_again = true;
                busy = true;
            }
        }
        busy
    }

    pub(super) fn busy(archives: &[PathBuf]) -> bool {
        Self::ask_again(&mut OPEN.lock(), archives)
    }

    pub(super) fn new(archives: &[PathBuf]) -> Option<Self> {
        let mut open = OPEN.lock();
        if Self::ask_again(&mut open, archives) {
            return None;
        }
        open.extend(archives.iter().map(|a| (a.clone(), false)));
        Some(Opened(archives.to_vec()))
    }

    pub(super) fn close(mut self) -> bool {
        let own = std::mem::take(&mut self.0);
        let mut open = OPEN.lock();
        own.iter().filter(|a| open.remove(*a) == Some(true)).count() > 0
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        OPEN.lock().retain(|a, _| !self.0.contains(a));
    }
}

pub(in crate::manager) fn note_broken_unpacking(rec: &mut DownloadRecord) {
    if rec.extract_state != UNPACKING {
        return;
    }
    rec.extract_breaks = rec.extract_breaks.saturating_add(1);
    if rec.extract_breaks <= MOST_BREAKS {
        rec.extract_state = BROKEN_OFF.into();
        return;
    }
    rec.extract_breaks = 0;
    rec.extract_state = "failed".into();
    rec.extract_detail =
        Some("the app was closed several times while it was extracting this archive".into());
}

pub(super) fn archives_in(files: &[PathBuf], on: bool) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|f| {
            on && f
                .file_name()
                .is_some_and(|n| crate::scan_inside::opens(&n.to_string_lossy()))
        })
        .cloned()
        .collect()
}

pub(super) fn quick_to_open(archive: &Path, most: u64) -> bool {
    crate::unpack::parts_of(archive)
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .fold(0, u64::saturating_add)
        <= most
}

impl Manager {
    pub fn extract_with_password(
        self: &Arc<Self>,
        id: &str,
        password: Option<String>,
    ) -> Result<()> {
        let all = self.settings().extract_passwords.clone();
        let chosen = match password.map(|p| p.trim().to_string()) {
            Some(p) if !p.is_empty() => {
                if !all.contains(&p) {
                    self.remember_extract_passwords(std::slice::from_ref(&p));
                }
                vec![p]
            }
            _ => all,
        };
        self.with_entry(id, |e| e.rec.extract_with = Some(chosen.clone()))
            .ok_or_else(|| anyhow!("download not found"))?;
        self.extract_download(id)
    }

    pub(in crate::manager) fn go_on_unpacking(self: &Arc<Self>) {
        let left: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| [BROKEN_OFF, "waiting"].contains(&e.rec.extract_state.as_str()))
            .map(|e| e.rec.clone())
            .collect();
        for rec in left {
            if !self.start_extract(&rec, rec.extract_state == BROKEN_OFF) {
                self.with_entry(&rec.id, |e| e.rec.extract_state.clear());
            }
        }
    }

    pub fn extract_download(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if !self.start_extract(&rec, true) {
            bail!("this download has no archive to extract");
        }
        Ok(())
    }

    pub(super) fn start_extract(self: &Arc<Self>, rec: &DownloadRecord, forced: bool) -> bool {
        let s = self.settings();
        let mut archives: Vec<PathBuf> = Vec::new();
        for f in downloaded_files(rec) {
            let Some(name) = f.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(v) = crate::unpack::volume(name) else {
                continue;
            };
            let first = if v.first {
                f.clone()
            } else {
                match crate::unpack::parts_of(&f).into_iter().find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(crate::unpack::volume)
                        .is_some_and(|o| o.first)
                }) {
                    Some(p) => p,
                    None => continue,
                }
            };
            if !archives.contains(&first) {
                archives.push(first);
            }
        }
        if !forced {
            archives.retain(|a| crate::unpack::can_open(a));
        }
        if archives.is_empty() {
            return false;
        }
        let busy: Vec<PathBuf> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.id != rec.id && e.rec.status != Status::Completed)
            .map(|e| e.rec.path())
            .collect();
        let being_opened = !forced && Opened::busy(&archives);
        let owner = archives.iter().find_map(|a| {
            let parts = crate::unpack::parts_of(a);
            let others = self
                .entries
                .lock()
                .iter()
                .find(|e| {
                    ["done", UNPACKING].contains(&e.rec.extract_state.as_str())
                        && e.rec.id != rec.id
                        && parts.contains(&e.rec.path())
                })
                .map(|e| e.rec.id.clone());
            others
        });
        if !forced && (being_opened || owner.is_some()) {
            self.with_entry(&rec.id, |e| e.rec.extract_state.clear());
            self.mark_dirty();
            return true;
        }
        let ready: Vec<PathBuf> = archives
            .into_iter()
            .filter(|a| {
                let parts = crate::unpack::parts_of(a);
                let name = a
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                let set = crate::unpack::volume(&name).map(|v| v.set);
                !busy.iter().any(|b| {
                    parts.contains(b)
                        || b.file_name()
                            .and_then(|n| n.to_str())
                            .and_then(crate::unpack::volume)
                            .map(|v| Some(v.set) == set && b.parent() == a.parent())
                            .unwrap_or(false)
                })
            })
            .collect();
        if ready.is_empty() {
            self.with_entry(&rec.id, |e| {
                e.rec.extract_state = "waiting".into();
                e.rec.extract_detail = None;
            });
            self.mark_dirty();
            return true;
        }
        let Some(opened) = Opened::new(&ready) else {
            return true;
        };
        let chosen = self
            .with_entry(&rec.id, |e| {
                (e.rec.extract_state != UNPACKING).then(|| {
                    e.rec.extract_state = UNPACKING.into();
                    e.rec.extract_detail = None;
                    e.rec.extract_with.take()
                })
            })
            .flatten();
        let Some(chosen) = chosen else {
            return true;
        };
        self.forget_failed_parts(&rec.id, &ready);
        let saved: Vec<String> = s
            .extract_passwords
            .iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let ask = chosen.is_none() && s.extract_ask_password && saved.len() > 1;
        let passwords: Vec<String> = match chosen {
            Some(list) => list,
            None if ask => Vec::new(),
            None => saved.clone(),
        };
        self.mark_dirty();
        let this = self.clone();
        let id = rec.id.clone();
        let (url, referrer) = (rec.url.clone(), rec.referrer.clone());
        let going_on = rec.extract_breaks > 0;
        tauri::async_runtime::spawn_blocking(move || {
            let mark = s.mark_downloads
                && !cfg!(all(unix, not(target_os = "macos")))
                && crate::security::smartscreen_status() == "on";
            let with_address = !s.privacy_no_address_in_file;
            let mut files = 0usize;
            let mut error: Option<(String, String)> = None;
            let mut dests: Vec<String> = Vec::new();
            let count = ready.len() as u32;
            for (index, archive) in ready.iter().enumerate() {
                let dest = crate::unpack::target_dir(archive, s.extract_subfolder);
                let fresh = s.extract_subfolder && (going_on || !dest.exists());
                let progress = Arc::new(crate::unpack::Progress::default());
                let finished = Arc::new(AtomicBool::new(false));
                let ticker = {
                    let (progress, finished, this, id) =
                        (progress.clone(), finished.clone(), this.clone(), id.clone());
                    std::thread::spawn(move || {
                        let mut last = (0u64, std::time::Instant::now());
                        let mut speed = 0f64;
                        while !finished.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let done = progress.done.load(Ordering::Relaxed);
                            let total = progress.total.load(Ordering::Relaxed);
                            let secs = last.1.elapsed().as_secs_f64().max(0.001);
                            let now = done.saturating_sub(last.0) as f64 / secs;
                            speed = if speed == 0.0 {
                                now
                            } else {
                                speed * 0.7 + now * 0.3
                            };
                            last = (done, std::time::Instant::now());
                            let eta = (total > done && speed > 1.0)
                                .then(|| ((total - done) as f64 / speed) as u64);
                            let file = progress.current();
                            this.with_entry(&id, |e| {
                                e.live.extract_done = done;
                                e.live.extract_total = total;
                                e.live.extract_files = progress.files.load(Ordering::Relaxed);
                                e.live.extract_files_total =
                                    progress.files_total.load(Ordering::Relaxed);
                                e.live.extract_file = (!file.is_empty()).then_some(file);
                                e.live.extract_speed = speed as u64;
                                e.live.extract_eta = eta;
                                e.live.extract_index = index as u32 + 1;
                                e.live.extract_count = count;
                            });
                            this.mark_dirty();
                        }
                    })
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::unpack::extract(archive, &dest, &passwords, &progress)
                }))
                .unwrap_or_else(|_| Err(anyhow!("the archive is damaged")));
                finished.store(true, Ordering::Relaxed);
                let _ = ticker.join();
                if mark {
                    for f in progress.take_written() {
                        crate::security::mark_from_internet(
                            &f,
                            &url,
                            referrer.as_deref(),
                            with_address,
                        );
                    }
                }
                match result {
                    Ok(out) => {
                        files += out.files;
                        let dest = if fresh && s.extract_skip_single_folder {
                            crate::unpack::lift_single_folder(&dest)
                        } else {
                            dest
                        };
                        dests.push(dest.to_string_lossy().into_owned());
                        for p in crate::unpack::parts_of(archive) {
                            let done = match s.archive_after_extract.as_str() {
                                "delete" => std::fs::remove_file(&p),
                                "recycle" => crate::shred::to_recycle_bin(&p),
                                "shred" => crate::shred::shred_path(&p, s.shred_passes).map(|_| ()),
                                _ => Ok(()),
                            };
                            if let Err(e) = done {
                                tracing::warn!(
                                    "could not remove {} after extracting: {e}",
                                    p.display()
                                );
                            }
                        }
                    }
                    Err(e) if crate::unpack::is_wrong_password(&e) && ask => {
                        error = Some((
                            "choose".into(),
                            "the archive is locked. Choose which saved password to use".into(),
                        ));
                    }
                    Err(e) if crate::unpack::is_wrong_password(&e) => {
                        error = Some(("password".into(), "the archive needs a password that is not in Settings → Files → Passwords for archives".into()));
                    }
                    Err(e) => error = Some(("failed".into(), format!("{e:#}"))),
                }
            }
            this.with_entry(&id, |e| {
                e.live.extract_done = 0;
                e.live.extract_total = 0;
                e.live.extract_files = 0;
                e.live.extract_files_total = 0;
                e.live.extract_file = None;
                e.live.extract_speed = 0;
                e.live.extract_eta = None;
                e.live.extract_index = 0;
                e.live.extract_count = 0;
            });
            this.with_entry(&id, |e| {
                e.rec.extract_breaks = 0;
                match &error {
                    Some((state, why)) => {
                        e.rec.extract_state = state.clone();
                        e.rec.extract_detail = Some(why.clone());
                    }
                    None => {
                        e.rec.extract_state = "done".into();
                        e.rec.extract_detail = Some(format!("{files}\n{}", dests.join("\n")));
                    }
                }
            });
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
            let more_came = opened.close();
            if more_came && error.is_some() {
                if let Ok(rec) = this.record(&id) {
                    this.start_extract(&rec, false);
                }
            }
        });
        true
    }

    fn forget_failed_parts(&self, id: &str, archives: &[PathBuf]) {
        let parts: Vec<PathBuf> = archives
            .iter()
            .flat_map(|a| crate::unpack::parts_of(a))
            .collect();
        for e in self.entries.lock().iter_mut() {
            if e.rec.id != id
                && ["failed", "waiting"].contains(&e.rec.extract_state.as_str())
                && parts.contains(&e.rec.path())
            {
                e.rec.extract_state.clear();
                e.rec.extract_detail = None;
            }
        }
    }
}
