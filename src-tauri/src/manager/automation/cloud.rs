use super::*;

mod files;
mod quarantine;
mod report;

pub(in crate::manager) use files::*;
pub(super) use quarantine::*;
pub use report::*;

pub(super) fn file_to_check(rec: &DownloadRecord, file: Option<&str>) -> Result<PathBuf> {
    let files = rec
        .torrent
        .as_ref()
        .map(|t| t.files.as_slice())
        .unwrap_or_default();
    match file {
        Some(name) => {
            if !files.iter().any(|f| f.included && f.name == name) {
                bail!("this file is not in the download");
            }
            let path = torrent_file_on_disk(rec, name);
            if !path.is_file() {
                bail!("the file was not found");
            }
            Ok(path)
        }
        None if rec.kind == Kind::Torrent && files.len() == 1 => {
            Ok(torrent_file_on_disk(rec, &files[0].name))
        }
        None => Ok(rec.path()),
    }
}

pub(super) struct AllJob {
    pub(super) path: PathBuf,
    pub(super) real: PathBuf,
    pub(super) shown: String,
    pub(super) id: String,
}

pub(super) struct CloudJob {
    pub(super) files: Vec<PathBuf>,
    pub(super) archives: Vec<PathBuf>,
    pub(super) wanted: Vec<String>,
    pub(super) limit_mb: u32,
    pub(super) password: Option<String>,
    pub(super) automatic: bool,
}

pub(super) struct Look {
    pub(super) report: String,
    pub(super) archives: Vec<crate::scan_inside::Archive>,
    pub(super) wanted: Vec<String>,
    pub(super) limit_mb: u32,
    pub(super) password: String,
}

pub const LINK_BLOCKED: &str = "Multron Cloud knows this address as malicious, so the download was stopped. Press Resume to download it anyway";

impl Manager {
    pub(super) async fn look_inside(
        self: &Arc<Self>,
        look: Look,
        stop: &Arc<AtomicBool>,
        changed: &Arc<AtomicBool>,
    ) -> Result<Unpacked> {
        let work = self
            .paths
            .data
            .join("cloud-scan")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&work)?;
        let mut unpacked = Unpacked {
            work: work.clone(),
            inner: Vec::new(),
        };
        let uploads = crate::cloudscan::Uploads::from_setting(&self.settings().cloud_uploads);
        let (stop, this, changed) = (stop.clone(), self.clone(), changed.clone());
        unpacked.inner = tauri::async_runtime::spawn_blocking(move || {
            crate::scan_inside::open(
                &look.archives,
                &crate::scan_inside::Rules {
                    free: crate::scan_inside::free_for(&work),
                    work: &work,
                    upload_limit: u64::from(look.limit_mb.clamp(1, crate::cloudscan::MAX_LIMIT_MB))
                        * 1024
                        * 1024,
                    uploads,
                    password: &look.password,
                    wanted: &|name| matches_extension(Path::new(name), &look.wanted),
                    stop: &stop,
                },
                |done, total, shown| {
                    if let Some(r) = this.cloud_reports.lock().get_mut(&look.report) {
                        r.stage(crate::cloudscan::Stage::Unpacking { done, total });
                        r.current = Some(shown.to_string());
                    }
                    changed.store(true, Ordering::Relaxed);
                },
            )
        })
        .await
        .map_err(|e| anyhow!("{e}"))??;
        Ok(unpacked)
    }

    pub fn file_to_check(&self, id: &str, file: Option<&str>) -> Result<PathBuf> {
        let rec = self.record(id)?;
        if file.is_none() && rec.kind != Kind::Torrent {
            return self.file_path(id);
        }
        file_to_check(&rec, file)
    }

    pub fn stop_cloud_scan(&self, id: &str) {
        if let Some(stop) = self.cloud_stops.lock().get(id) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn cloud_scanning(&self) -> HashSet<String> {
        let stops = self.cloud_stops.lock();
        let mut ids: HashSet<String> = stops.keys().cloned().collect();
        if stops.contains_key(ALL_REPORT) {
            if let Some(r) = self.cloud_reports.lock().get(ALL_REPORT) {
                ids.extend(r.ids.iter().cloned());
            }
        }
        ids
    }

    pub(super) fn cloud_options(&self) -> crate::cloudscan::Options {
        let s = self.settings();
        crate::cloudscan::Options {
            compress: s.cloud_compress_uploads,
            connections: s.cloud_connections as usize,
            readers: s.cloud_readers as usize,
            upload_limit: u64::from(s.cloud_upload_limit_kb) * 1024,
            uploads: crate::cloudscan::Uploads::from_setting(&s.cloud_uploads),
            given: HashMap::new(),
            cache: s
                .cloud_fingerprint_cache
                .then(|| self.paths.data.join("cloud-fingerprints.json")),
        }
    }

    pub fn scan_all_in_cloud(self: &Arc<Self>) -> Result<usize> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        if self.cloud_stops.lock().contains_key(ALL_REPORT) {
            bail!("Multron Cloud is already scanning all downloads");
        }
        let busy = self.cloud_scanning();
        let records: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Completed && !busy.contains(&e.rec.id))
            .map(|e| e.rec.clone())
            .collect();
        let mut seen = HashSet::new();
        let mut jobs: Vec<AllJob> = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        for rec in &records {
            let base = PathBuf::from(&rec.dir);
            let before = jobs.len();
            for path in files_of(rec, MAX_SCAN_FILES - jobs.len()) {
                if !crate::cloudscan::excluded(&path, &s.cloud_exclude) && seen.insert(path.clone())
                {
                    jobs.push(AllJob {
                        shown: all_name(&rec.name, &base, &path),
                        real: path.clone(),
                        path,
                        id: rec.id.clone(),
                    });
                }
            }
            if jobs.len() > before {
                ids.push(rec.id.clone());
            }
            if jobs.len() >= MAX_SCAN_FILES {
                break;
            }
        }
        if jobs.is_empty() {
            bail!("there are no finished downloads to scan");
        }
        Ok(self.scan_many("All downloads".into(), jobs, ids))
    }

    pub fn scan_paths_in_cloud(self: &Arc<Self>, paths: &[PathBuf]) -> Result<usize> {
        if !self.settings().cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        if self.cloud_stops.lock().contains_key(ALL_REPORT) {
            bail!("Multron Cloud is already scanning all downloads");
        }
        let mut jobs: Vec<AllJob> = Vec::new();
        for chosen in paths {
            let base = chosen.parent().unwrap_or(chosen).to_path_buf();
            let mut files = Vec::new();
            collect_files(chosen, &mut files, MAX_SCAN_FILES - jobs.len());
            jobs.extend(files.into_iter().map(|path| AllJob {
                shown: shown_name(&base, &path),
                real: path.clone(),
                path,
                id: String::new(),
            }));
        }
        if jobs.is_empty() {
            bail!("no file was found there");
        }
        let names: Vec<String> = paths
            .iter()
            .take(3)
            .map(|p| {
                p.file_name()
                    .map_or_else(|| p.to_string_lossy(), |n| n.to_string_lossy())
                    .into_owned()
            })
            .collect();
        Ok(self.scan_many(names.join(", "), jobs, Vec::new()))
    }

    pub(super) fn scan_many(
        self: &Arc<Self>,
        name: String,
        mut jobs: Vec<AllJob>,
        ids: Vec<String>,
    ) -> usize {
        let s = self.settings();
        let limit_mb = s.cloud_scan_manual_limit_mb;
        let stop = Arc::new(AtomicBool::new(false));
        self.cloud_stops
            .lock()
            .insert(ALL_REPORT.into(), stop.clone());
        self.cloud_reports.lock().insert(
            ALL_REPORT.into(),
            CloudReport {
                id: ALL_REPORT.into(),
                name: name.clone(),
                running: true,
                total: jobs.len(),
                current: jobs.first().map(|j| j.shown.clone()),
                state: "scanning".into(),
                ids: ids.clone(),
                started_ms: now_ms(),
                ..Default::default()
            },
        );
        for id in &ids {
            self.with_entry(id, |e| {
                begin_cloud(&mut e.rec);
            });
        }
        self.emit_cloud(ALL_REPORT);
        self.mark_dirty();
        let count = jobs.len();
        let this = self.clone();
        let mut options = self.cloud_options();
        let archives: Vec<usize> = if s.cloud_scan_archives {
            let of = |j: &AllJob| {
                j.path
                    .file_name()
                    .is_some_and(|n| crate::scan_inside::opens(&n.to_string_lossy()))
            };
            (0..jobs.len()).filter(|i| of(&jobs[*i])).collect()
        } else {
            Vec::new()
        };
        let sources: HashMap<String, (String, Option<String>)> = if s.cloud_send_threat_urls {
            ids.iter()
                .filter_map(|id| {
                    self.with_entry(id, |e| {
                        (id.clone(), (e.rec.url.clone(), e.rec.referrer.clone()))
                    })
                })
                .collect()
        } else {
            HashMap::new()
        };
        tauri::async_runtime::spawn(async move {
            let changed = this.emit_cloud_while(ALL_REPORT);
            let mut unpacked = None;
            if !archives.is_empty() {
                let list = archives
                    .iter()
                    .map(|i| crate::scan_inside::Archive {
                        path: jobs[*i].path.clone(),
                        shown: jobs[*i].shown.clone(),
                    })
                    .collect();
                let every = vec![crate::settings::ALL_FILES.to_string()];
                match this
                    .look_inside(
                        Look {
                            report: ALL_REPORT.into(),
                            archives: list,
                            wanted: every,
                            limit_mb,
                            password: String::new(),
                        },
                        &stop,
                        &changed,
                    )
                    .await
                {
                    Ok(mut u) => {
                        for inner in u.inner.drain(..) {
                            let root = &jobs[archives[inner.root]];
                            let job = AllJob {
                                path: inner.path.clone(),
                                real: root.real.clone(),
                                shown: inner.shown,
                                id: root.id.clone(),
                            };
                            options.given.insert(inner.path, inner.given);
                            jobs.push(job);
                        }
                        unpacked = Some(u);
                    }
                    Err(e) => tracing::warn!("the archives could not be opened: {e:#}"),
                }
                if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                    r.total = jobs.len();
                }
            }
            let files: Vec<PathBuf> = jobs.iter().map(|j| j.path.clone()).collect();
            let mut threats = Vec::new();
            let mut per: HashMap<String, Vec<(PathBuf, crate::cloudscan::FileVerdict)>> =
                HashMap::new();
            let summary = crate::cloudscan::scan(
                &files,
                limit_mb,
                &options,
                &stop,
                |index, stage| {
                    if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                        r.stage(stage);
                        r.current = jobs.get(index).map(|j| j.shown.clone());
                    }
                    changed.store(true, Ordering::Relaxed);
                },
                |index, verdict| {
                    let Some(job) = jobs.get(index) else {
                        return;
                    };
                    let known_as = options.shown(&job.path);
                    if let Some(source) = sources.get(&job.id).filter(|_| verdict.is_threat()) {
                        threats.push(threat_source(&known_as, verdict, source));
                    }
                    per.entry(job.id.clone())
                        .or_default()
                        .push((known_as, verdict.clone()));
                    if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                        r.add(&job.id, job.shown.clone(), &job.real, verdict);
                    }
                    changed.store(true, Ordering::Relaxed);
                },
            )
            .await;
            drop(unpacked);
            send_threat_sources(threats);
            let stopped = stop.load(Ordering::Relaxed);
            this.cloud_stops.lock().remove(ALL_REPORT);
            for id in &ids {
                let result = per
                    .get(id)
                    .map(|list| crate::cloudscan::summarize(list, limit_mb));
                this.with_entry(id, |e| match &result {
                    Some(r) => end_cloud(&mut e.rec, Some((r.state, r.detail.clone()))),
                    None if summary.state == "error" => {
                        end_cloud(&mut e.rec, Some(("error", summary.detail.clone())))
                    }
                    None => end_cloud(&mut e.rec, None),
                });
            }
            let done = this
                .cloud_reports
                .lock()
                .get(ALL_REPORT)
                .map(|r| r.done)
                .unwrap_or(0);
            let mut detail = summary.detail.clone();
            if stopped {
                detail = format!("{detail} (stopped after {done} of {} files)", files.len());
            }
            if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                r.running = false;
                r.finished_ms = now_ms();
                r.stopped = stopped;
                r.current = None;
                r.summary = Some(detail.clone());
                r.state = summary.state.to_string();
            }
            let s = this.settings();
            let mut moved = 0;
            if s.cloud_quarantine {
                for id in &ids {
                    moved += this.quarantine_found(ALL_REPORT, id, s.cloud_quarantine_suspicious);
                }
                if moved > 0 {
                    this.toast("warning", format!("{moved}: moved to quarantine"));
                }
            }
            this.protection.prune(s.cloud_history_days);
            if s.cloud_history && done > 0 {
                let threats = this
                    .cloud_reports
                    .lock()
                    .get(ALL_REPORT)
                    .map_or(0, |r| r.threats + r.suspicious);
                this.protection.record(crate::protection::HistoryEntry {
                    download: ALL_REPORT.into(),
                    name: name.clone(),
                    state: summary.state.to_string(),
                    detail: detail.clone(),
                    files: done,
                    threats,
                    quarantined: moved > 0,
                    ..Default::default()
                });
            }
            this.emit_cloud(ALL_REPORT);
            match summary.state {
                "clean" | "unknown" if !s.cloud_notify_clean => {}
                "threat" | "suspicious" => this.notify(None, "threat", &detail),
                "clean" | "unknown" => this.notify(None, "scan_cloud", &this.word("no_threat")),
                state => this.notify(None, "scan_cloud", &this.word(unfinished_word(state))),
            }
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
        count
    }

    pub fn scan_in_cloud(self: &Arc<Self>, id: &str) -> Result<()> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        let rec = self.record(id)?;
        if rec.status != Status::Completed {
            bail!("the download is not finished yet");
        }
        if self.cloud_scanning().contains(&rec.id) {
            bail!("Multron Cloud is already scanning this download");
        }
        let files = files_of(&rec, MAX_SCAN_FILES);
        if files.is_empty() {
            bail!("the downloaded files were not found");
        }
        self.cloud_scan(
            &rec,
            CloudJob {
                archives: archives_in(&files, s.cloud_scan_archives),
                files,
                wanted: vec![crate::settings::ALL_FILES.to_string()],
                limit_mb: s.cloud_scan_manual_limit_mb,
                password: None,
                automatic: false,
            },
        );
        Ok(())
    }

    pub async fn scan_locked_in_cloud(self: &Arc<Self>, id: &str, password: String) -> Result<()> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        let rec = self.record(id)?;
        if self.cloud_scanning().contains(&rec.id) {
            bail!("Multron Cloud is already scanning this download");
        }
        let archives: Vec<PathBuf> = files_of(&rec, MAX_SCAN_FILES)
            .into_iter()
            .filter(|f| {
                matches!(
                    crate::archive::locked(f),
                    Some(crate::archive::Kind::Zip | crate::archive::Kind::SevenZip)
                )
            })
            .collect();
        if archives.is_empty() {
            bail!("no password-protected ZIP or 7z archive was found in this download");
        }
        let (list, secret) = (archives.clone(), password.clone());
        let right = tauri::async_runtime::spawn_blocking(move || {
            list.iter()
                .all(|a| crate::unpack::password_fits(a, &secret))
        })
        .await
        .map_err(|e| anyhow!("{e}"))?;
        if !right {
            bail!("the password is wrong");
        }
        self.cloud_scan(
            &rec,
            CloudJob {
                files: Vec::new(),
                archives,
                wanted: vec![crate::settings::ALL_FILES.to_string()],
                limit_mb: s.cloud_scan_manual_limit_mb,
                password: Some(password),
                automatic: false,
            },
        );
        Ok(())
    }

    pub(super) async fn wait_for_downloads(self: &Arc<Self>, id: &str, stop: &AtomicBool) {
        let mut told = false;
        while self.settings.read().cloud_wait_for_downloads
            && !stop.load(Ordering::Relaxed)
            && self.entries.lock().iter().any(|e| {
                e.rec.id != id
                    && (e.run.is_some() || (e.rec.status == Status::Active && e.live.speed > 0))
            })
        {
            if !told {
                told = true;
                if let Some(r) = self.cloud_reports.lock().get_mut(id) {
                    r.stage = "queued".into();
                }
                self.emit_cloud(id);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    pub(super) fn cloud_scan(self: &Arc<Self>, rec: &DownloadRecord, job: CloudJob) {
        let CloudJob {
            mut files,
            archives,
            wanted,
            limit_mb,
            password,
            automatic,
        } = job;
        if files.is_empty() && archives.is_empty() {
            return;
        }
        let id = rec.id.clone();
        let name = rec.name.clone();
        let base = PathBuf::from(&rec.dir);
        let stop = Arc::new(AtomicBool::new(false));
        self.cloud_stops.lock().insert(id.clone(), stop.clone());
        self.cloud_reports.lock().insert(
            id.clone(),
            CloudReport {
                id: id.clone(),
                name: name.clone(),
                running: true,
                total: files.len(),
                state: "scanning".into(),
                started_ms: now_ms(),
                ..Default::default()
            },
        );
        self.emit_cloud(&id);
        self.with_entry(&id, |e| {
            begin_cloud(&mut e.rec);
        });
        self.mark_dirty();
        let this = self.clone();
        let mut options = self.cloud_options();
        let source = self
            .settings()
            .cloud_send_threat_urls
            .then(|| (rec.url.clone(), rec.referrer.clone()));
        tauri::async_runtime::spawn(async move {
            let changed = this.emit_cloud_while(&id);
            if automatic {
                this.wait_for_downloads(&id, &stop).await;
            }
            let with_password = password.is_some();
            let mut places: HashMap<PathBuf, (String, PathBuf)> = files
                .iter()
                .map(|p| (p.clone(), (shown_name(&base, p), p.clone())))
                .collect();
            let mut unpacked = None;
            if !archives.is_empty() {
                let list = archives
                    .iter()
                    .map(|p| crate::scan_inside::Archive {
                        path: p.clone(),
                        shown: shown_name(&base, p),
                    })
                    .collect();
                let opened = this
                    .look_inside(
                        Look {
                            report: id.clone(),
                            archives: list,
                            wanted,
                            limit_mb,
                            password: password.unwrap_or_default(),
                        },
                        &stop,
                        &changed,
                    )
                    .await;
                match opened {
                    Ok(mut u) => {
                        for inner in u.inner.drain(..) {
                            files.push(inner.path.clone());
                            places.insert(
                                inner.path.clone(),
                                (inner.shown, archives[inner.root].clone()),
                            );
                            options.given.insert(inner.path, inner.given);
                        }
                        unpacked = Some(u);
                    }
                    Err(e) => {
                        tracing::warn!("the archives of {name} could not be opened: {e:#}");
                        if files.is_empty() && with_password {
                            this.toast("error", format!("{name}: {e:#}"));
                        }
                    }
                }
                if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                    r.total = files.len();
                }
            }
            if files.is_empty() {
                drop(unpacked);
                this.cloud_stops.lock().remove(&id);
                if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                    r.running = false;
                    r.finished_ms = now_ms();
                    r.stopped = stop.load(Ordering::Relaxed);
                    r.current = None;
                    r.state = "skipped".into();
                }
                this.emit_cloud(&id);
                this.cloud_reports.lock().remove(&id);
                this.with_entry(&id, |e| end_cloud(&mut e.rec, None));
                this.mark_dirty();
                this.save_needed.store(true, Ordering::Relaxed);
                return;
            }
            let mut threats = Vec::new();
            let mut summary = crate::cloudscan::scan(
                &files,
                limit_mb,
                &options,
                &stop,
                |index, stage| {
                    if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                        r.stage(stage);
                        r.current = files
                            .get(index)
                            .and_then(|p| places.get(p))
                            .map(|(shown, _)| shown.clone());
                    }
                    changed.store(true, Ordering::Relaxed);
                },
                |index, verdict| {
                    let Some((path, (shown, real))) =
                        files.get(index).and_then(|p| Some((p, places.get(p)?)))
                    else {
                        return;
                    };
                    if let Some(source) = source.as_ref().filter(|_| verdict.is_threat()) {
                        threats.push(threat_source(&options.shown(path), verdict, source));
                    }
                    if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                        r.add(&id, shown.clone(), real, verdict);
                    }
                    changed.store(true, Ordering::Relaxed);
                },
            )
            .await;
            drop(unpacked);
            send_threat_sources(threats);
            let stopped = stop.load(Ordering::Relaxed);
            this.cloud_stops.lock().remove(&id);
            let done = this
                .cloud_reports
                .lock()
                .get(&id)
                .map(|r| r.done)
                .unwrap_or(0);
            if stopped {
                summary.detail = format!(
                    "{} (stopped after {done} of {} files)",
                    summary.detail,
                    files.len()
                );
                if done == 0 {
                    summary.state = "skipped";
                }
            }
            if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                r.running = false;
                r.finished_ms = now_ms();
                r.stopped = stopped;
                r.current = None;
                r.summary = Some(summary.detail.clone());
                r.state = summary.state.to_string();
            }
            this.emit_cloud(&id);
            if with_password {
                summary.detail = format!("{} (inside the archive)", summary.detail);
            }
            let nothing_checked = stopped && done == 0;
            this.with_entry(&id, |e| {
                let result = (!nothing_checked).then(|| (summary.state, summary.detail.clone()));
                end_cloud(&mut e.rec, result);
            });
            let s = this.settings();
            let mut moved = 0;
            if s.cloud_quarantine {
                moved = this.quarantine_found(&id, &id, s.cloud_quarantine_suspicious);
                if moved > 0 {
                    this.toast("warning", format!("{name}: moved to quarantine"));
                }
            }
            this.protection.prune(s.cloud_history_days);
            if s.cloud_history && summary.state != "locked" && !nothing_checked {
                let (files, threats) = this
                    .cloud_reports
                    .lock()
                    .get(&id)
                    .map(|r| (r.done, r.threats + r.suspicious))
                    .unwrap_or((0, 0));
                this.protection.record(crate::protection::HistoryEntry {
                    download: id.clone(),
                    name: name.clone(),
                    state: summary.state.to_string(),
                    detail: summary.detail.clone(),
                    files,
                    threats,
                    quarantined: moved > 0,
                    ..Default::default()
                });
            }
            match summary.state {
                "threat" | "suspicious" => {
                    this.notify(Some(&id), "threat", &format!("{name}: {}", summary.detail));
                    this.toast("error", format!("{name}: {}", summary.detail));
                }
                "clean" | "unknown" if !s.cloud_notify_clean => {}
                "clean" | "unknown" => {
                    this.notify(
                        Some(&id),
                        "scan_cloud",
                        &format!("{name}: {}", this.word("no_threat")),
                    );
                }
                "locked" => {}
                state => {
                    this.notify(
                        Some(&id),
                        "scan_cloud",
                        &format!("{name}: {}", this.word(unfinished_word(state))),
                    );
                }
            }
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
    }

    pub(in crate::manager) async fn link_is_safe(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        let s = self.settings();
        if !s.cloud_check_links || !s.cloud_scan_accepted || rec.link_check == "allowed" {
            return Ok(());
        }
        if rec.link_check.is_empty() {
            let Some(verdict) = crate::cloudscan::check_link(&rec.url).await else {
                return Ok(());
            };
            let state = if verdict.verdict == "malicious" {
                "blocked"
            } else {
                "checked"
            };
            self.with_entry(id, |e| e.rec.link_check = state.into());
            self.save_needed.store(true, Ordering::Relaxed);
            if state == "blocked" {
                self.notify(
                    Some(id),
                    "threat",
                    &format!("{}: {}", rec.name, verdict.detail),
                );
            }
        }
        if self.record(id)?.link_check == "blocked" {
            bail!("{LINK_BLOCKED}");
        }
        Ok(())
    }

    pub fn allow_link(&self, id: &str) {
        self.with_entry(id, |e| {
            if e.rec.link_check == "blocked" {
                e.rec.link_check = "allowed".into();
            }
        });
    }

    pub(super) fn cloud_schedule_tick(self: &Arc<Self>) {
        let s = self.settings();
        let file = self.paths.data.join("cloud-last-scan");
        let last = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.trim().parse::<i64>().ok());
        if !s.cloud_scan_accepted || !schedule_due(&s.cloud_schedule, last, now_ms()) {
            return;
        }
        if self.cloud_stops.lock().contains_key(ALL_REPORT) {
            return;
        }
        if let Err(e) = crate::util::write_safely(&file, now_ms().to_string().as_bytes()) {
            tracing::warn!("the time of the scheduled cloud scan could not be saved: {e}");
            return;
        }
        match self.scan_all_in_cloud() {
            Ok(files) => tracing::info!("scheduled Multron Cloud scan of {files} files"),
            Err(e) => tracing::info!("the scheduled Multron Cloud scan did not start: {e:#}"),
        }
    }
}
