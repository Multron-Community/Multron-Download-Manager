use super::*;

impl Manager {
    pub(super) fn tool_notice(&self, id: &str, key: &str) {
        let message = self.word(key);
        self.toast("info", message.clone());
        if self.in_background() && self.settings().notifications {
            crate::notice::push(
                &self.app,
                "tool",
                self.word("tool_title"),
                &message,
                Some(id),
                true,
            );
        }
    }

    pub async fn background(self: Arc<Self>) {
        self.apply_effective_limits();
        self.check_category_language();
        crate::clipboard::watch(self.clone());
        let s = self.settings();
        if s.ip_filter_enabled {
            let stale = std::fs::metadata(&self.paths.ip_filter)
                .and_then(|m| m.modified())
                .map(|t| {
                    t.elapsed().unwrap_or_default()
                        > Duration::from_secs(s.ip_filter_reload_days.max(1) as u64 * 86_400)
                })
                .unwrap_or(true);
            if stale {
                self.reload_ip_filter(false).await;
            } else if let Ok(text) = std::fs::read_to_string(&self.paths.ip_filter) {
                *self.filter_status.lock() = FilterStatus {
                    rules: text.lines().count(),
                    loaded_at: None,
                    error: None,
                };
            }
        }
        let has_torrents = self
            .entries
            .lock()
            .iter()
            .any(|e| e.rec.kind == Kind::Torrent);
        if has_torrents && s.torrent_enabled && !s.tor_stops_torrents() {
            let _step = crate::starting::Step::new(&self.app, "torrents");
            if let Err(e) = self.torrent_engine().await {
                tracing::error!("torrent engine failed to start: {e:#}");
            }
        }
        if s.media_enabled {
            let this = self.clone();
            tauri::async_runtime::spawn(async move { this.keep_tools_updated().await });
        }
        self.schedule();
        self.go_on_unpacking();

        let mut interval = tokio::time::interval(Duration::from_millis(500));
        let mut ticks: u64 = 0;
        let mut held_back = false;
        loop {
            interval.tick().await;
            ticks += 1;
            self.tick();
            if ticks % 7200 == 10 {
                self.forget_old();
            }
            self.look_at_servers();
            if let Some(engine) = self.torrent_if_running() {
                self.torrent_tick(&engine);
                if ticks % 10 == 0 {
                    self.continue_waiting_torrents(&engine);
                }
            }
            self.automation_tick(ticks);
            let stats = self.compute_global();
            let any_active = stats.active > 0 || stats.download_speed > 0 || stats.upload_speed > 0;
            let changed = self.dirty.swap(false, Ordering::Relaxed) || any_active;
            if !crate::main_window_shown() && !crate::askwin::any_open() {
                held_back |= changed;
            } else if changed || std::mem::take(&mut held_back) {
                held_back = false;
                self.emit_now();
            }
            self.emit_stats(&stats);
            crate::tray::set_progress(&self.app, stats.progress);
            if ticks % 4 == 0 {
                crate::tray::set_tooltip(&self.app, &stats);
            }
            if ticks % 10 == 0 && self.save_needed.swap(false, Ordering::Relaxed) {
                self.persist_in_background();
            }
            if any_active && ticks % 10 == 0 {
                self.save_needed.store(true, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn look_at_servers(self: &Arc<Self>) {
        let new: Vec<(String, std::net::SocketAddr)> = self
            .entries
            .lock()
            .iter()
            .filter_map(|e| {
                let progress = e.run.as_ref()?.progress.as_ref()?;
                Some((e.rec.id.clone(), progress.new_server()?))
            })
            .collect();
        if new.is_empty() {
            return;
        }
        let s = self.settings();
        if !s.show_server_info || s.tor_enabled || s.proxy_mode != "off" {
            return;
        }
        crate::geoip::prepare(self.http.read().clone(), self.paths.data.clone());
        for (id, addr) in new {
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                let ms = crate::geoip::connect_time(addr).await;
                let show = |country: Option<String>| {
                    this.with_entry(&id, |e| {
                        e.live.server_ip = Some(addr.ip().to_canonical().to_string());
                        e.live.server_ms = ms;
                        e.live.server_country = country;
                    });
                };
                show(crate::geoip::country(addr.ip()));
                if let Some(found) = crate::geoip::country_when_ready(addr.ip()).await {
                    show(Some(found));
                }
            });
        }
    }

    pub(super) fn tick(&self) {
        let mut entries = self.entries.lock();
        for e in entries.iter_mut() {
            let Some(run) = e.run.as_mut() else { continue };
            let Some(p) = run.progress.clone() else {
                continue;
            };
            let now = Instant::now();
            let dt = now.duration_since(run.last_tick).as_secs_f64().max(0.001);
            let received = p.received.load(Ordering::Relaxed);
            let inst = received.saturating_sub(run.last_received) as f64 / dt;
            run.ema = if run.ema == 0.0 {
                inst
            } else {
                run.ema * 0.6 + inst * 0.4
            };
            run.last_received = received;
            run.last_tick = now;
            run.peak = run.peak.max(run.progress_base + p.downloaded());
            e.rec.downloaded = run.peak;
            if let Some(t) = run.progress_total.or(p.total()) {
                e.rec.total = Some(t);
            }
            e.rec.segments = p.segments();
            e.live.speed = run.ema as u64;
            e.live.connections = p.connections.load(Ordering::Relaxed);
            e.live.eta = match (e.rec.total, e.live.speed) {
                (Some(t), s) if s > 0 => Some(t.saturating_sub(e.rec.downloaded) / s),
                _ => None,
            };
        }
    }

    pub(super) fn compute_global(&self) -> GlobalStats {
        let torrent = self.torrent_if_running().map(|t| t.status());
        let (mut down, mut up, mut active, mut queued) = (0u64, 0u64, 0usize, 0usize);
        let (mut done_bytes, mut total_bytes, mut unknown) = (0u64, 0u64, false);
        for e in self.entries.lock().iter() {
            match e.rec.status {
                Status::Active => active += 1,
                Status::Queued => queued += 1,
                _ => {}
            }
            let downloading = e.rec.status == Status::Active && !e.live.seeding;
            if downloading {
                let (got, size) = if e.live.tool_name.is_some() {
                    (e.live.tool_downloaded, e.live.tool_total)
                } else {
                    (e.rec.downloaded, e.rec.total)
                };
                match size {
                    Some(t) if t > 0 => {
                        done_bytes += got.min(t);
                        total_bytes += t;
                    }
                    _ => unknown = true,
                }
            }
            if e.rec.kind != Kind::Torrent {
                down += e.live.speed;
            }
        }
        if let Some(t) = &torrent {
            down += t.download_speed;
            up += t.upload_speed;
        }
        let progress = if total_bytes > 0 {
            OverallProgress::Fraction(done_bytes as f64 / total_bytes as f64)
        } else if unknown {
            OverallProgress::Unknown
        } else {
            OverallProgress::Idle
        };
        let stats = GlobalStats {
            download_speed: down,
            upload_speed: up,
            active,
            queued,
            progress,
            torrent,
            alt_speed: self.alt_active(),
            away: self.lifting_limits(),
            plan: self.plan_hour(),
            plan_until: schedule::plan_changes_at(&self.settings.read(), &chrono::Local::now()),
        };
        *self.last_global.lock() = stats.clone();
        stats
    }

    pub(super) async fn keep_tools_updated(self: Arc<Self>) {
        crate::selfupdate::wait_for_startup_check().await;
        loop {
            let mut retry_soon = false;
            if self.settings().media_enabled {
                if self.media_busy() {
                    retry_soon = true;
                } else {
                    let s = self.settings();
                    if s.ytdlp_auto_update {
                        self.clone().auto_update_ytdlp().await;
                    }
                    if self.media_busy() {
                        retry_soon = true;
                    } else {
                        let app = self.app.clone();
                        if s.ffmpeg_auto_update {
                            match self
                                .tools
                                .update_ffmpeg(move |p| {
                                    let _ = app.emit(EVT_TOOLS, p);
                                })
                                .await
                            {
                                Ok(true) => tracing::info!("FFmpeg updated"),
                                Ok(false) => {}
                                Err(e) => {
                                    tracing::info!("FFmpeg update skipped: {e:#}");
                                    retry_soon = true;
                                }
                            }
                        }
                        let app = self.app.clone();
                        if s.deno_auto_update && !self.media_busy() {
                            match self
                                .tools
                                .update_deno(move |p| {
                                    let _ = app.emit(EVT_TOOLS, p);
                                })
                                .await
                            {
                                Ok(true) => tracing::info!("Deno updated"),
                                Ok(false) => {}
                                Err(e) => {
                                    tracing::info!("Deno update skipped: {e:#}");
                                    retry_soon = true;
                                }
                            }
                        }
                    }
                }
            }
            let wait = if retry_soon { 30 * 60 } else { 6 * 3600 };
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    }

    pub(super) fn tool_progress(
        self: &Arc<Self>,
        id: &str,
        name: &'static str,
    ) -> impl Fn(ToolProgress) {
        let app = self.app.clone();
        let this = self.clone();
        let id = id.to_string();
        let last = Mutex::new((0u64, Instant::now()));
        move |p: ToolProgress| {
            let speed = {
                let mut l = last.lock();
                let secs = l.1.elapsed().as_secs_f64();
                if secs >= 0.2 {
                    let s = (p.downloaded.saturating_sub(l.0) as f64 / secs) as u64;
                    *l = (p.downloaded, Instant::now());
                    Some(s)
                } else {
                    None
                }
            };
            this.with_entry(&id, |e| {
                e.live.tool_name = Some(name.into());
                e.live.tool_downloaded = p.downloaded;
                e.live.tool_total = p.total;
                let step = if p.done { "extracting" } else { "installing" };
                e.live.phase = Some(format!("{step} {name}"));
                if p.done {
                    e.live.speed = 0;
                    e.live.eta = None;
                } else if let Some(s) = speed {
                    e.live.speed = s;
                    e.live.eta = p
                        .total
                        .filter(|_| s > 0)
                        .map(|t| t.saturating_sub(p.downloaded) / s);
                }
            });
            this.dirty.store(true, Ordering::Relaxed);
            let _ = app.emit(EVT_TOOLS, p);
        }
    }

    pub(super) fn tool_finished(&self, id: &str) {
        self.with_entry(id, |e| {
            e.live.tool_name = None;
            e.live.tool_downloaded = 0;
            e.live.tool_total = None;
            e.live.speed = 0;
            e.live.eta = None;
            e.live.phase = Some("preparing".into());
        });
    }

    pub(super) async fn auto_update_ytdlp(self: Arc<Self>) {
        if crate::media::SYSTEM_TOOLS {
            return;
        }
        let installed = self.tools.ytdlp_installed_version().await;
        let latest = match self.tools.latest_ytdlp_version().await {
            Ok(v) => v,
            Err(e) => {
                tracing::info!("yt-dlp update check failed: {e:#}");
                return;
            }
        };
        if installed.as_deref() == Some(latest.as_str()) {
            return;
        }
        if self.media_busy() && installed.is_some() {
            return;
        }
        let app = self.app.clone();
        match self
            .tools
            .install_ytdlp(move |p| {
                let _ = app.emit(EVT_TOOLS, p);
            })
            .await
        {
            Ok(v) => tracing::info!("yt-dlp updated to {v}"),
            Err(e) => tracing::warn!("yt-dlp update failed: {e:#}"),
        }
    }
}
