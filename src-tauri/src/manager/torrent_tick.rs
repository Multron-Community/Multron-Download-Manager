use super::*;

pub(super) const FOLDER_GONE: &str = "The download folder {dir} was not found. Connect the drive it is on, the torrent then continues by itself.";
pub(super) const FILES_GONE: &str = "The files of this torrent were not found ({name}). Press Resume after you put them back, or to download them again.";

pub(super) fn missing_folder(dir: &str, language: &str) -> Option<String> {
    (!Path::new(dir).is_dir())
        .then(|| crate::i18n::text(language, FOLDER_GONE).replace("{dir}", dir))
}

pub(super) fn missing_files(error: Option<&str>, language: &str) -> Option<String> {
    let (_, name) = error?.split_once(librqbit::FILES_MISSING)?;
    Some(crate::i18n::text(language, FILES_GONE).replace("{name}", name.trim()))
}

#[derive(Default)]
pub(super) struct TorrentClock {
    pub(super) last: Option<std::time::Instant>,
    pub(super) pending: std::collections::HashMap<String, (u64, u64)>,
    pub(super) base: std::collections::HashMap<String, (u64, u64)>,
}

pub(super) const CLOCK_FLUSH_MS: u64 = 10_000;

pub(super) fn add_time(
    pending: &mut (u64, u64),
    live: bool,
    seeding: bool,
    ms: u64,
) -> Option<(u64, u64)> {
    if live {
        pending.0 += ms;
        if seeding {
            pending.1 += ms;
        }
    }
    (pending.0 >= CLOCK_FLUSH_MS).then(|| std::mem::take(pending))
}

pub(super) fn tune_engine(engine: &TorrentEngine, settings: &Settings) {
    engine.set_spare_line(settings.torrent_spare_line);
    engine.set_banned_peers(&settings.torrent_banned_peers);
    engine.set_pex(settings.torrent_pex);
    engine.set_encryption(&settings.torrent_encryption);
    engine.set_ssl_listener(
        settings
            .torrent_ssl
            .then_some((settings.torrent_ssl_port, settings.torrent_upnp)),
    );
    crate::torrent_paths::set_part_names(settings.torrent_part_extension);
    crate::torrent_paths::set_preallocate(settings.torrent_preallocate);
    crate::torrent::set_content_layout(&settings.torrent_content_layout);
    librqbit::set_tuning(engine_tuning(settings));
}

impl Manager {
    pub(super) fn torrent_tick(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let settings = self.settings();
        tune_engine(engine, &settings);
        if settings.torrent_reannounce_on_change {
            self.reannounce_after_address_change(engine);
        }
        let items: Vec<(String, String, crate::torrent::TorrentTuning, Vec<String>)> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent)
            .filter_map(|e| {
                let t = e.rec.torrent.as_ref()?;
                Some((
                    e.rec.id.clone(),
                    t.info_hash.clone()?,
                    crate::torrent::TorrentTuning {
                        down_kbps: e.rec.speed_limit,
                        up_kbps: t.upload_limit,
                        order: t.piece_order(),
                        ranks: t.file_ranks(),
                        slots: t.upload_slots.unwrap_or(settings.torrent_upload_slots),
                        super_seed: t.super_seed,
                        removed_trackers: t.removed_trackers.clone(),
                        web_sources: t.web_seeds.clone(),
                        link: t.source.starts_with("magnet:").then(|| t.source.clone()),
                    },
                    t.trackers.clone(),
                ))
            })
            .collect();
        let mut to_pause = Vec::new();
        let mut to_resume = Vec::new();
        let mut finished_now = Vec::new();
        let mut to_finish: Vec<String> = Vec::new();
        let mut to_stop: Vec<String> = Vec::new();
        let mut changed = false;
        let step_ms = {
            let mut clock = self.torrent_clock.lock();
            let now = std::time::Instant::now();
            let ms = clock
                .last
                .map(|at| now.duration_since(at).as_millis().min(10_000) as u64)
                .unwrap_or(0);
            clock.last = Some(now);
            ms
        };
        for (id, hash, tuning, extra) in items {
            let Some(snap) = engine.snapshot(&hash) else {
                continue;
            };
            let (time_add, session_base) = {
                let mut clock = self.torrent_clock.lock();
                let pending = clock.pending.entry(id.clone()).or_default();
                let add = add_time(pending, snap.state == "live", snap.finished, step_ms);
                let base = clock.base.get(&id).copied();
                (add, base)
            };
            engine.keep_up(&hash, &tuning, &extra);
            let advice = self.torrent_advice(engine, &settings, &id, &hash, &extra, &snap);
            self.with_entry(&id, |e| {
                let before = (
                    e.rec.status,
                    e.live.phase.clone(),
                    e.live.seeding,
                    e.rec.error.clone(),
                );
                let user_paused = e
                    .rec
                    .torrent
                    .as_ref()
                    .map(|t| t.user_paused)
                    .unwrap_or(false);
                e.rec.total = Some(snap.total);
                if snap.state != "error" {
                    e.rec.downloaded = snap.progress;
                }
                e.live.speed = snap.download_speed;
                e.live.upload_speed = snap.upload_speed;
                e.live.peers = snap.peers;
                e.live.seeds = snap.seeds;
                e.live.known_peers = snap.known_peers;
                e.live.availability = snap.availability.map(|a| (a * 1000.0).round() / 1000.0);
                e.live.reannounce_at = snap
                    .next_announce
                    .map(|s| (now_ms() + s as i64 * 1000) / 5000 * 5000);
                e.live.advice = advice;
                e.live.connections = snap.peers;
                e.live.eta = (snap.download_speed > 0 && !snap.finished)
                    .then(|| snap.total.saturating_sub(snap.progress) / snap.download_speed.max(1));
                if let Some(t) = e.rec.torrent.as_mut() {
                    let last = self
                        .torrent_sent
                        .lock()
                        .insert(id.clone(), snap.uploaded)
                        .unwrap_or(0);
                    let sent = newly_sent(last, snap.uploaded);
                    t.uploaded += sent;
                    let now = now_ms();
                    if let Some((active, seed)) = time_add {
                        t.active_ms += active;
                        t.seed_ms += seed;
                    }
                    if (snap.seeds > 0 || snap.finished)
                        && t.seen_complete.is_none_or(|at| now - at >= 60_000)
                    {
                        t.seen_complete = Some(now);
                    }
                    let base = session_base.unwrap_or((snap.progress, t.uploaded));
                    e.live.session_down = snap.progress.saturating_sub(base.0);
                    e.live.session_up = t.uploaded.saturating_sub(base.1);
                    if session_base.is_none() {
                        self.torrent_clock.lock().base.insert(id.clone(), base);
                    }
                    if (sent > 0 || snap.download_speed > 0)
                        && t.last_active.is_none_or(|at| now - at >= 30_000)
                    {
                        t.last_active = Some(now);
                    }
                    let stop = match t.stop_when.as_deref() {
                        Some("metadata") => !t.files.is_empty(),
                        Some("checked") => matches!(snap.state.as_str(), "live" | "paused"),
                        Some(_) => true,
                        None => false,
                    };
                    if stop {
                        t.stop_when = None;
                        to_stop.push(id.clone());
                    }
                }
                let was_complete = e.rec.completed_at.is_some();
                match snap.state.as_str() {
                    "error" => {
                        let language = &settings.language;
                        let files_gone = missing_files(snap.error.as_deref(), language);
                        e.live.phase = None;
                        match missing_folder(&e.rec.dir, language) {
                            Some(_) if user_paused => {
                                e.rec.status = Status::Paused;
                                e.rec.error = None;
                            }
                            Some(why) => {
                                e.rec.status = Status::Failed;
                                e.rec.error = Some(why);
                                self.torrent_waiting
                                    .lock()
                                    .insert(id.clone(), e.rec.dir.clone());
                            }
                            None if files_gone.is_some() && was_complete => {
                                e.rec.status = Status::Completed;
                                e.rec.error = files_gone;
                                e.live.phase = Some("missing".into());
                            }
                            None => {
                                e.rec.status = Status::Failed;
                                e.rec.error = files_gone.or_else(|| snap.error.clone());
                            }
                        }
                        e.live.seeding = false;
                    }
                    "paused" => {
                        e.live.seeding = false;
                        if e.live.phase.take().as_deref() == Some("missing") {
                            e.rec.error = None;
                        }
                        let queued = e.rec.torrent.as_ref().map(|t| t.queued).unwrap_or(false);
                        let seed_done = e.rec.torrent.as_ref().is_some_and(|t| t.seed_done);
                        let should_run = before.0 == Status::Active
                            && !snap.finished
                            && !queued
                            && !user_paused
                            && !seed_done;
                        if should_run {
                            to_resume.push(hash.clone());
                        }
                        e.rec.status = if should_run {
                            Status::Active
                        } else if snap.finished {
                            Status::Completed
                        } else if queued {
                            Status::Queued
                        } else {
                            Status::Paused
                        };
                    }
                    "live" => {
                        e.live.phase = None;
                        e.rec.error = None;
                        if snap.finished {
                            e.rec.status = Status::Completed;
                            e.live.seeding = true;
                            if !settings.seed_after_complete && !was_complete {
                                to_pause.push(hash.clone());
                                if let Some(t) = e.rec.torrent.as_mut() {
                                    t.seed_done = true;
                                }
                            }
                        } else {
                            e.rec.status = Status::Active;
                            e.live.seeding = false;
                            if was_complete {
                                e.rec.completed_at = None;
                                if let Some(t) = e.rec.torrent.as_mut() {
                                    t.seed_done = false;
                                }
                            }
                        }
                        if user_paused {
                            to_pause.push(hash.clone());
                        }
                    }
                    _ => {
                        e.live.phase = Some("checking".into());
                        if e.rec.status != Status::Paused {
                            e.rec.status = Status::Active;
                        }
                    }
                }
                if snap.finished && !was_complete {
                    e.rec.completed_at = Some(now_ms());
                    finished_now.push(e.rec.clone());
                } else if snap.finished && Self::torrent_files_pending(&e.rec) {
                    to_finish.push(e.rec.id.clone());
                }
                if before
                    != (
                        e.rec.status,
                        e.live.phase.clone(),
                        e.live.seeding,
                        e.rec.error.clone(),
                    )
                {
                    changed = true;
                }
            });
        }
        if changed {
            self.mark_dirty();
        }
        for rec in finished_now {
            self.one_is_done();
            self.save_needed.store(true, Ordering::Relaxed);
            if settings.torrent_recheck_done
                && !self.torrent_rechecking.lock().remove(&rec.id)
                && self.recheck_finished(&rec)
            {
                continue;
            }
            self.copy_finished_torrent(&rec, &settings.torrent_finished_copy_dir);
            if !Self::torrent_files_pending(&rec) {
                self.notify(Some(&rec.id), "done", &rec.name);
                self.run_on_complete(&rec);
                self.after_download(rec);
                continue;
            }
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = this.finish_torrent_files(&rec.id).await {
                    tracing::warn!("could not finish the files of {}: {e:#}", rec.id);
                    this.toast("warning", format!("{}: {e:#}", rec.name));
                }
                let rec = this.record(&rec.id).unwrap_or(rec);
                this.notify(Some(&rec.id), "done", &rec.name);
                this.run_on_complete(&rec);
                this.after_download(rec);
            });
        }
        for id in to_stop {
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = this.pause(&id).await {
                    tracing::warn!("could not stop torrent {id} as asked: {e:#}");
                }
            });
        }
        for id in to_finish {
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = this.finish_torrent_files(&id).await {
                    tracing::warn!("could not finish the files of {id}: {e:#}");
                }
            });
        }
        for hash in to_pause {
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                if engine.handle(&hash).is_some_and(|h| h.live().is_some()) {
                    let _ = engine.pause(&hash).await;
                }
            });
        }
        for hash in to_resume {
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                let _ = engine.resume(&hash).await;
            });
        }
    }
}
