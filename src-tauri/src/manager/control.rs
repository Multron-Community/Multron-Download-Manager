use super::*;

pub(super) fn goes_on_later(leaving: bool, rec: &DownloadRecord) -> bool {
    leaving && rec.status == Status::Active
}

pub(super) async fn recycle_paths(
    paths: Vec<PathBuf>,
    recycle: fn(&Path) -> std::io::Result<()>,
) -> Vec<PathBuf> {
    let mut failed = Vec::new();
    for path in paths {
        let mut attempt = 0;
        loop {
            let target = path.clone();
            let result = tokio::task::spawn_blocking(move || recycle(&target)).await;
            match result {
                Ok(Ok(())) => break,
                result if attempt >= 6 => {
                    tracing::warn!(
                        "could not move {} to the Recycle Bin: {result:?}",
                        path.display()
                    );
                    failed.push(path);
                    break;
                }
                _ => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    failed
}

pub(super) async fn delete_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut failed = Vec::new();
    for path in paths {
        let mut attempt = 0;
        loop {
            let result = match tokio::fs::symlink_metadata(&path).await {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
                Ok(m) if m.is_dir() => tokio::fs::remove_dir_all(&path).await,
                Ok(_) => tokio::fs::remove_file(&path).await,
            };
            match result {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if attempt >= 12 => {
                    tracing::warn!("could not delete {}: {e}", path.display());
                    failed.push(path);
                    break;
                }
                Err(_) => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    failed
}

impl Manager {
    pub async fn stop_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| {
                matches!(e.rec.status, Status::Active | Status::Queued)
                    || (e.rec.kind == Kind::Torrent
                        && e.live.seeding
                        && !e.rec.torrent.as_ref().is_some_and(|t| t.user_paused))
            })
            .map(|e| e.rec.id.clone())
            .collect();
        for id in ids {
            let _ = self.pause(&id).await;
        }
    }

    pub async fn pause(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Torrent {
            self.with_entry(id, |e| {
                if let Some(t) = e.rec.torrent.as_mut() {
                    t.user_paused = true;
                    t.forced = false;
                }
                if e.rec.status != Status::Completed {
                    e.rec.status = Status::Paused;
                }
            });
            let waits = self.turns.wish(id, false);
            let hash = rec.torrent.and_then(|t| t.info_hash);
            if let (Some(hash), Some(engine), false) = (hash, self.torrent_if_running(), waits) {
                if engine.handle(&hash).is_some() {
                    engine.pause(&hash).await?;
                }
            }
        } else {
            self.with_entry(id, |e| {
                self.turns.wish(id, false);
                if matches!(e.rec.status, Status::Active | Status::Queued) {
                    e.rec.status = Status::Paused;
                }
                if let Some(r) = &e.run {
                    r.cancel.cancel();
                }
            });
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub async fn resume(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Torrent && self.settings.read().tor_stops_torrents() {
            bail!("torrents are blocked while downloads go through Tor, because BitTorrent would reveal your real IP address. Settings → Privacy");
        }
        if rec.start_at.is_some() {
            self.with_entry(id, |e| e.rec.start_at = None);
        }
        if rec.kind == Kind::Torrent {
            make_folder_again(Path::new(&rec.dir));
            self.with_entry(id, |e| {
                let finished = e.rec.completed_at.is_some();
                if let Some(t) = e.rec.torrent.as_mut() {
                    t.user_paused = false;
                    t.queued = false;
                    if finished && t.seed_done {
                        t.seed_override = true;
                    }
                    t.seed_done = false;
                }
                if e.rec.status != Status::Completed {
                    e.rec.status = Status::Active;
                }
                e.rec.error = None;
            });
            if self.turns.wish(id, true) {
                self.save_soon();
                self.emit_now();
                return Ok(());
            }
            let known = !self.never_added(&rec);
            match rec
                .torrent
                .as_ref()
                .and_then(|t| t.info_hash.clone())
                .filter(|_| known)
            {
                Some(hash) => {
                    let engine = self.torrent_engine().await?;
                    if engine.handle(&hash).is_none() {
                        self.restore_torrents(&engine).await;
                        if engine.handle(&hash).is_none() {
                            if let Some(why) = self.record(id)?.error {
                                bail!(why);
                            }
                        }
                    }
                    engine.resume(&hash).await?;
                }
                None => self.start_adding(id.to_string()),
            }
        } else {
            self.with_entry(id, |e| {
                if !self.turns.wish(id, true) {
                    e.queue_again();
                }
            });
            self.schedule();
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub async fn remove(self: &Arc<Self>, id: &str, delete_files: bool) -> Result<()> {
        self.remove_with(id, delete_files, None, false).await
    }

    pub async fn remove_with(
        self: &Arc<Self>,
        id: &str,
        delete_files: bool,
        shred: Option<bool>,
        recycle: bool,
    ) -> Result<()> {
        self.take_out(id, delete_files, shred, recycle).await?;
        self.persisted().await;
        Ok(())
    }

    pub async fn remove_many(
        self: &Arc<Self>,
        ids: &[String],
        delete_files: bool,
        shred: Option<bool>,
        recycle: bool,
    ) -> (usize, Vec<(String, anyhow::Error)>) {
        let mut errors = Vec::new();
        for id in ids {
            match self.take_out(id, delete_files, shred, recycle).await {
                Ok(()) => self.save_soon(),
                Err(e) => errors.push((id.clone(), e)),
            }
        }
        self.persisted().await;
        (ids.len() - errors.len(), errors)
    }

    pub async fn switch_many(
        self: &Arc<Self>,
        ids: &[String],
        on: bool,
    ) -> (usize, Vec<(String, anyhow::Error)>) {
        let mut errors = Vec::new();
        for id in ids {
            let result = match on {
                true => self.resume(id).await,
                false => self.pause(id).await,
            };
            if let Err(e) = result {
                errors.push((id.clone(), e));
            }
        }
        self.persisted().await;
        (ids.len() - errors.len(), errors)
    }

    async fn take_out(
        self: &Arc<Self>,
        id: &str,
        delete_files: bool,
        shred: Option<bool>,
        recycle: bool,
    ) -> Result<()> {
        let settings = self.settings();
        let recycle = delete_files && recycle;
        let shred = (delete_files && !recycle && shred.unwrap_or(settings.shred_downloads))
            .then_some(settings.shred_passes);
        let follows_a_rule = self.moving.lock().contains_key(id);
        let _turn = match follows_a_rule {
            true => None,
            false => Some(self.turns.take(id).await),
        };
        let (entry, cleared) = {
            let mut entries = self.entries.lock();
            let idx = entries
                .iter()
                .position(|e| e.rec.id == id)
                .ok_or_else(|| anyhow!("download not found"))?;
            let cleared = self.clearing.begin(&entries[idx].rec);
            if let Some(wish) = self.moving.lock().get_mut(id) {
                *wish = delete_files.then_some(super::clearing::Farewell { shred, recycle });
            }
            (entries.remove(idx), cleared)
        };
        if let Some(run) = &entry.run {
            run.cancel.cancel();
        }
        let rec = entry.rec.clone();
        if rec.kind == Kind::Torrent {
            let mut engine_deleted = false;
            let shared = match delete_files {
                true => self.shared_with_others(&rec),
                false => Default::default(),
            };
            if let Some(hash) = rec.torrent.as_ref().and_then(|t| t.info_hash.clone()) {
                if let Ok(engine) = self.torrent_engine().await {
                    engine_deleted = engine
                        .remove(
                            &hash,
                            delete_files && shred.is_none() && !recycle && shared.is_empty(),
                        )
                        .await
                        .is_ok();
                }
                let _ = std::fs::remove_file(self.paths.torrents.join(format!("{hash}.torrent")));
                crate::torrent_ssl::remove(&self.ssl_dir(), &hash);
            }
            let own_way = shred.is_some() || recycle || !engine_deleted;
            let left: Vec<PathBuf> = if delete_files && !(own_way && shared.is_empty()) {
                super::torrents::torrent_places(&rec)
                    .into_iter()
                    .map(|(path, _)| path)
                    .filter(|path| !shared.contains(path))
                    .flat_map(|path| [crate::torrent_paths::with_part_extension(&path), path])
                    .filter(|path| path.exists())
                    .collect()
            } else {
                Vec::new()
            };
            if delete_files && (own_way || !left.is_empty()) && !rec.name.trim().is_empty() {
                let this = self.clone();
                let targets = if own_way && shared.is_empty() {
                    vec![rec.path()]
                } else {
                    tracing::info!(
                        "{}: {} file(s) stay for another torrent",
                        rec.name,
                        shared.len()
                    );
                    left
                };
                tauri::async_runtime::spawn(async move {
                    if recycle {
                        this.recycle(targets).await;
                    } else {
                        this.erase(targets, shred).await;
                    }
                    drop(cleared);
                });
            }
        } else {
            let placed = entry.live.placed;
            let handle = entry.run.and_then(|r| r.handle);
            let cookies = rec.media.as_ref().and_then(|m| m.cookies_file.clone());
            let this = self.clone();
            let part = util::part_path(&rec.path());
            if handle.is_some() || part.exists() {
                super::finishing::note_leaving(&self.paths.data, id, &[part]);
            }
            tauri::async_runtime::spawn(async move {
                if let Some(h) = handle {
                    let _ = h.await;
                }
                if let Some(c) = cookies {
                    let _ = tokio::fs::remove_file(c).await;
                }
                let path = rec.path();
                let mut targets = vec![util::part_path(&path)];
                let mut finished = Vec::new();
                if rec.archive.is_some() {
                    targets.push(inside::packed_path(&path));
                }
                if let Some(m) = rec.media.as_ref() {
                    for p in &m.partials {
                        targets.extend(media_leftovers(Path::new(p)));
                    }
                    if delete_files {
                        finished.extend(m.files.iter().map(PathBuf::from));
                    }
                }
                if delete_files
                    && super::names::owns_final(&rec, placed)
                    && !rec.name.trim().is_empty()
                {
                    finished.push(path);
                }
                if recycle {
                    finished.sort();
                    finished.dedup();
                    targets.retain(|p| !finished.contains(p));
                    this.recycle(finished).await;
                } else {
                    targets.extend(finished);
                }
                targets.sort();
                targets.dedup();
                this.erase(targets, shred).await;
                super::finishing::forget_leaving(&this.paths.data, &rec.id);
                drop(cleared);
            });
        }
        self.mark_dirty();
        self.schedule();
        self.emit_now();
        Ok(())
    }

    pub(super) async fn recycle(&self, targets: Vec<PathBuf>) {
        let failed = recycle_paths(targets, crate::shred::to_recycle_bin).await;
        self.report_undeleted(&failed);
    }

    pub(super) async fn erase(&self, targets: Vec<PathBuf>, shred: Option<u32>) {
        let Some(passes) = shred else {
            let failed = delete_paths(targets).await;
            self.report_undeleted(&failed);
            return;
        };
        let (done, failed) = crate::shred::shred_paths(targets, passes).await;
        if done.files > 0 {
            self.toast(
                "success",
                format!(
                    "Shredded {} file(s), {}, with {} pass(es). They cannot be recovered.",
                    done.files,
                    crate::unpack::size_text(done.bytes),
                    done.passes
                ),
            );
        }
        self.report_undeleted(&failed);
    }

    pub(super) fn report_undeleted(&self, failed: &[PathBuf]) {
        if failed.is_empty() {
            return;
        }
        let names: Vec<String> = failed
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .take(3)
            .collect();
        self.toast(
            "warning",
            format!(
                "Could not delete {} file(s) from disk: {} — close any program using it and delete it by hand.",
                failed.len(),
                names.join(", ")
            ),
        );
    }

    pub async fn pause_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| matches!(e.rec.status, Status::Active | Status::Queued))
            .map(|e| e.rec.id.clone())
            .collect();
        self.switch_many(&ids, false).await;
    }

    pub async fn resume_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Paused)
            .map(|e| e.rec.id.clone())
            .collect();
        self.switch_many(&ids, true).await;
    }

    pub fn clear_finished(&self) {
        self.entries.lock().retain(|e| {
            !(e.rec.status == Status::Completed && !(e.rec.kind == Kind::Torrent && e.live.seeding))
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
    }

    pub fn set_threads(self: &Arc<Self>, id: &str, threads: u32) -> Result<()> {
        let threads = threads.clamp(1, MAX_THREADS);
        let relaunch = self
            .with_entry(id, |e| {
                e.rec.threads = threads;
                if let Some(p) = e.run.as_ref().and_then(|r| r.progress.as_ref()) {
                    p.set_target(threads);
                }
                e.run
                    .as_ref()
                    .and_then(|r| r.media_attempt.as_ref())
                    .is_some_and(|(_, n)| *n != threads)
            })
            .ok_or_else(|| anyhow!("download not found"))?;
        if relaunch {
            let this = self.clone();
            let id = id.to_string();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                this.with_entry(&id, |e| {
                    let wanted = e.rec.threads;
                    if let Some((attempt, n)) =
                        e.run.as_ref().and_then(|r| r.media_attempt.as_ref())
                    {
                        let downloading = e.live.phase.as_deref() == Some("downloading");
                        if *n != wanted && wanted == threads && downloading {
                            attempt.cancel();
                        }
                    }
                });
            });
        }
        self.save_soon();
        Ok(())
    }

    pub async fn force_start(self: &Arc<Self>, id: &str, on: bool) -> Result<()> {
        self.with_entry(id, |e| e.rec.torrent.as_mut().map(|t| t.forced = on))
            .flatten()
            .ok_or_else(|| anyhow!("torrent not found"))?;
        self.save_soon();
        if on {
            self.resume(id).await
        } else {
            self.emit_now();
            Ok(())
        }
    }

    pub fn set_speed_limit(self: &Arc<Self>, id: &str, kib: u64) -> Result<()> {
        self.with_entry(id, |e| {
            e.rec.speed_limit = kib;
            if let Some(r) = &e.run {
                r.limiter.set_rate(kib * 1024);
            }
        })
        .ok_or_else(|| anyhow!("download not found"))?;
        self.save_soon();
        Ok(())
    }

    pub fn file_path(&self, id: &str) -> Result<PathBuf> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Media {
            if let Some(f) = rec.media.as_ref().and_then(|m| m.files.last()) {
                let f = PathBuf::from(f);
                if f.exists() {
                    return Ok(f);
                }
                if let Some(found) = automation::find_by_media_id(&f) {
                    return Ok(found);
                }
            }
            if let Some(found) = automation::find_by_media_id(&rec.path()) {
                return Ok(found);
            }
        }
        let p = rec.path();
        if p.exists() {
            Ok(p)
        } else if util::part_path(&p).exists() {
            Ok(util::part_path(&p))
        } else {
            Ok(PathBuf::from(&rec.dir))
        }
    }
}
