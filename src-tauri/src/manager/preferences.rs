use super::*;

pub(super) fn system_download_dir(app: &AppHandle) -> String {
    app.path()
        .download_dir()
        .or_else(|_| app.path().home_dir().map(|h| h.join("Downloads")))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn fill_download_dir(app: &AppHandle, s: &mut Settings) {
    let dir = s.download_dir.trim();
    if dir.is_empty() || !Path::new(dir).is_absolute() {
        s.download_dir = system_download_dir(app);
    }
    let torrent = s.torrent_dir.trim();
    if torrent.is_empty() || !Path::new(torrent).is_absolute() {
        s.torrent_dir = default_torrent_dir(&s.download_dir);
    }
    let copy = s.torrent_copy_dir.trim();
    if !copy.is_empty() && !Path::new(copy).is_absolute() {
        s.torrent_copy_dir.clear();
    }
}

pub(super) fn merge_setting_changes(
    current: &Settings,
    base: &serde_json::Value,
    next: &serde_json::Value,
) -> Result<Settings> {
    let mut merged = serde_json::to_value(current)?;
    let (Some(into), Some(next)) = (merged.as_object_mut(), next.as_object()) else {
        bail!("settings must be an object");
    };
    for (key, value) in next {
        if base.get(key) != Some(value) {
            into.insert(key.clone(), value.clone());
        }
    }
    Ok(serde_json::from_value(merged)?)
}

impl Manager {
    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().clone()
    }

    pub fn settings_copy(&self) -> Settings {
        Settings::clone(&self.settings.read())
    }

    fn store_settings(
        &self,
        change: impl FnOnce(&Settings) -> Result<Settings>,
    ) -> Result<(Arc<Settings>, Settings)> {
        let _turn = self.changing_settings.lock();
        let old = self.settings();
        let mut new = change(&old)?.normalized();
        fill_download_dir(&self.app, &mut new);
        new.save(&self.paths.settings)?;
        *self.settings.write() = Arc::new(new.clone());
        self.follow_network(&old, &new);
        Ok((old, new))
    }

    fn follow_network(&self, old: &Settings, new: &Settings) {
        if old.network_differs(new) {
            *self.http.write() = build_engine_client(new);
            let side = build_api_client(new);
            self.tools.set_client(side.clone());
            *self.api.write() = side;
            if let Some(engine) = self.torrent_if_running() {
                self.set_web_source_client(&engine);
            }
        }
        engine::REPLACE_SLOW.store(new.replace_slow_connections, Ordering::Relaxed);
        crate::net::set_route(new.media_proxy(), new.tor_enabled);
        self.tools.set_verify(new.verify_tools);
        crate::media::set_source_address(new.bind_ip());
        crate::net::set_bind(new.bind_ip());
    }

    pub async fn save_settings(self: &Arc<Self>, new: Settings) -> Result<Settings> {
        self.apply_settings(move |_| Ok(new)).await
    }

    pub async fn change_settings(
        self: &Arc<Self>,
        change: impl FnOnce(&mut Settings) + Send + 'static,
    ) -> Result<Settings> {
        self.apply_settings(move |now| {
            let mut next = now.clone();
            change(&mut next);
            Ok(next)
        })
        .await
    }

    async fn apply_settings(
        self: &Arc<Self>,
        change: impl FnOnce(&Settings) -> Result<Settings> + Send + 'static,
    ) -> Result<Settings> {
        let this = self.clone();
        let (old, new) = tokio::task::spawn_blocking(move || this.store_settings(change)).await??;
        crate::wallpaper::cleanup(&self.paths.data, &new.background_image);
        self.reset_applied_limits();
        self.apply_effective_limits();
        if old.launch_at_startup != new.launch_at_startup && crate::msix::packaged() {
            crate::msix::set_autostart(new.launch_at_startup);
        } else if old.launch_at_startup != new.launch_at_startup {
            use tauri_plugin_autostart::ManagerExt;
            let auto = self.app.autolaunch();
            let _ = if new.launch_at_startup {
                auto.enable()
            } else {
                auto.disable()
            };
        }
        if old.trusted_extensions != new.trusted_extensions {
            let data = self.paths.data.clone();
            let trusted = new.trusted_extensions.clone();
            std::thread::spawn(move || crate::nativehost::sync(&data, &trusted));
        }
        if old.language != new.language {
            crate::tray::refresh(&self.app, &new.language);
        }
        if old.language != new.language || (new.organize_by_category && !old.organize_by_category) {
            self.check_category_language();
        }
        if old.bridge_enabled != new.bridge_enabled || old.bridge_port != new.bridge_port {
            crate::bridge::restart(self.clone());
        }
        if old.history_keep_days != new.history_keep_days {
            let this = self.clone();
            tauri::async_runtime::spawn(async move { this.forget_old() });
        }
        let choice = crate::updates::Choice::from_settings(&new);
        if choice != crate::updates::Choice::from_settings(&old) {
            crate::selfupdate::drop_refused(&choice);
        }
        if old.cloud_scan_accepted && !new.cloud_scan_accepted {
            tauri::async_runtime::spawn(crate::cloudscan::disconnect());
        }
        if old.remote_differs(&new) {
            crate::remote::restart(self.clone());
        }
        if old.torrent_embedded_tracker != new.torrent_embedded_tracker
            || old.torrent_tracker_port != new.torrent_tracker_port
            || old.torrent_tracker_forward != new.torrent_tracker_forward
        {
            crate::tracker_server::restart(self.clone());
        }
        let torrent_changed = old.torrent_port != new.torrent_port
            || old.torrent_dht != new.torrent_dht
            || old.torrent_upnp != new.torrent_upnp
            || old.torrent_utp != new.torrent_utp
            || old.torrent_tcp != new.torrent_tcp
            || old.torrent_dscp != new.torrent_dscp
            || old.torrent_dht_nodes != new.torrent_dht_nodes
            || old.torrent_max_checking != new.torrent_max_checking
            || old.torrent_check_tracker_cert != new.torrent_check_tracker_cert
            || old.torrent_guard_trackers != new.torrent_guard_trackers
            || old.torrent_filter_trackers != new.torrent_filter_trackers
            || old.torrent_announce_ip != new.torrent_announce_ip
            || old.torrent_announce_port != new.torrent_announce_port
            || old.torrent_tracker_url != new.torrent_tracker_url
            || old.torrent_webtorrent != new.torrent_webtorrent
            || (new.torrent_webtorrent && old.torrent_stun != new.torrent_stun)
            || old.torrent_i2p != new.torrent_i2p
            || (new.torrent_i2p
                && (old.torrent_i2p_mixed != new.torrent_i2p_mixed
                    || old.torrent_i2p_host != new.torrent_i2p_host
                    || old.torrent_i2p_port != new.torrent_i2p_port
                    || old.torrent_i2p_tunnels_in != new.torrent_i2p_tunnels_in
                    || old.torrent_i2p_tunnels_out != new.torrent_i2p_tunnels_out
                    || old.torrent_i2p_hops_in != new.torrent_i2p_hops_in
                    || old.torrent_i2p_variance_in != new.torrent_i2p_variance_in
                    || old.torrent_i2p_variance_out != new.torrent_i2p_variance_out
                    || old.torrent_i2p_hops_out != new.torrent_i2p_hops_out))
            || old.torrent_lsd != new.torrent_lsd
            || old.torrent_ipv4_only != new.torrent_ipv4_only
            || old.torrent_peer_limit != new.torrent_peer_limit
            || old.torrent_proxy != new.torrent_proxy
            || (old.torrent_proxy_only != new.torrent_proxy_only
                && !new.torrent_proxy.trim().is_empty())
            || old.torrent_bind_interface != new.torrent_bind_interface
            || old.torrent_disable_trackers != new.torrent_disable_trackers
            || old.torrent_hide_client != new.torrent_hide_client
            || old.extra_trackers != new.extra_trackers
            || old.ip_filter_enabled != new.ip_filter_enabled
            || old.ip_filter_allow_mode != new.ip_filter_allow_mode
            || old.torrent_scrape != new.torrent_scrape
            || old.torrent_public_trackers != new.torrent_public_trackers;
        let filter_changed = old.ip_filter_source != new.ip_filter_source
            || old.ip_filter_source_v6 != new.ip_filter_source_v6
            || old.ip_filter_manual != new.ip_filter_manual;
        if filter_changed && new.ip_filter_enabled {
            let _ = self.reload_ip_filter(false).await;
        }
        if new.tor_stops_torrents() && !old.tor_stops_torrents() {
            self.pause_torrents().await;
            self.stop_torrent_engine().await;
        } else if torrent_changed || (filter_changed && new.ip_filter_enabled) {
            self.restart_torrent_engine().await;
        }
        if !new.torrent_enabled && old.torrent_enabled {
            self.stop_torrent_engine().await;
        }
        self.schedule();
        let now = self.settings();
        let _ = self.app.emit(EVT_SETTINGS, &*now);
        Ok(Settings::clone(&now))
    }

    pub async fn save_settings_changes(
        self: &Arc<Self>,
        base: serde_json::Value,
        next: serde_json::Value,
    ) -> Result<Settings> {
        static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _turn = ONE_AT_A_TIME.lock().await;
        self.apply_settings(move |now| merge_setting_changes(now, &base, &next))
            .await
    }

    pub fn export_backup(&self, path: &std::path::Path, secrets: bool) -> Result<()> {
        let mut s = self.settings_copy();
        if !secrets {
            crate::extras::strip_secrets(&mut s);
        }
        s.virustotal_key_protected.clear();
        let backup = crate::extras::Backup {
            app: "multron-download-manager".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            created: now_ms(),
            settings: Some(serde_json::to_value(&s)?),
            downloads: self.entries.lock().iter().map(|e| e.rec.clone()).collect(),
            history: self.history.list(),
        };
        let bytes = serde_json::to_vec_pretty(&backup)?;
        std::fs::write(path, bytes)?;
        crate::secret::restrict_file(path);
        Ok(())
    }

    pub fn auto_backup_dir(&self) -> PathBuf {
        let s = self.settings();
        if s.auto_backup_dir.trim().is_empty() {
            self.paths.data.join("backups")
        } else {
            PathBuf::from(s.auto_backup_dir.trim())
        }
    }

    pub fn auto_backup_now(&self) -> Result<crate::extras::BackupFile> {
        let dir = self.auto_backup_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(crate::extras::auto_backup_name(chrono::Local::now()));
        self.export_backup(&path, false)?;
        crate::extras::prune_backups(&dir, self.settings().auto_backup_keep);
        crate::extras::auto_backups(&dir)
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("the backup could not be saved"))
    }

    pub fn import_backup(self: &Arc<Self>, path: &std::path::Path) -> Result<(usize, Settings)> {
        let bytes = crate::util::read_chosen(path, crate::util::LARGEST_BACKUP)?;
        let backup: crate::extras::Backup = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow!("this is not a Multron Download Manager backup"))?;
        if backup.app != "multron-download-manager" {
            bail!("this is not a Multron Download Manager backup");
        }
        let wanted = backup.settings;
        let (_, settings) = self.store_settings(move |current| {
            let mut settings = match wanted {
                Some(v) => serde_json::from_value(v).unwrap_or_else(|_| current.clone()),
                None => current.clone(),
            };
            crate::extras::keep_secrets(&mut settings, current);
            settings.virustotal_key_protected.clear();
            Ok(settings)
        })?;
        let mut added = 0;
        {
            let mut entries = self.entries.lock();
            for mut rec in backup.downloads {
                if entries.iter().any(|e| e.rec.id == rec.id) {
                    continue;
                }
                if matches!(rec.status, Status::Active | Status::Queued) {
                    rec.status = Status::Paused;
                }
                entries.push(Entry {
                    rec,
                    live: Live::default(),
                    run: None,
                });
                added += 1;
            }
        }
        for h in backup.history.into_iter().rev() {
            if self.history.find(&h.url).is_none() {
                let rec = DownloadRecord {
                    id: h.id.clone(),
                    name: h.name.clone(),
                    url: h.url.clone(),
                    dir: h.dir.clone(),
                    total: h.size,
                    ..blank_record(&h.url)
                };
                self.history.record(&rec, h.at);
            }
        }
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok((added, settings))
    }

    pub(super) fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let (_, new) = self.store_settings(|now| {
            let mut next = now.clone();
            change(&mut next);
            Ok(next)
        })?;
        Ok(new)
    }

    pub fn check_category_language(&self) {
        let s = self.settings();
        let lang = crate::i18n::resolve(&s.language);
        if s.category_folder_language.is_empty() {
            let _ = self.update_settings(|s| s.category_folder_language = lang);
            return;
        }
        if !s.organize_by_category
            || s.category_folder_language == lang
            || s.category_language_asked == lang
        {
            return;
        }
        let folders: Vec<(String, String)> = CATEGORIES
            .iter()
            .filter(|c| !s.category_folders.contains_key(category_key(**c)))
            .map(|c| {
                (
                    category_folder_name(*c, &s.category_folder_language),
                    category_folder_name(*c, &lang),
                )
            })
            .filter(|(a, b)| a != b)
            .collect();
        if folders.is_empty() {
            let _ = self.update_settings(|s| s.category_folder_language = lang);
            return;
        }
        self.push_pending(Pending::CategoryLanguage {
            from: s.category_folder_language.clone(),
            to: lang,
            folders,
        });
    }

    pub fn apply_category_language(self: &Arc<Self>, rename: bool) -> Result<usize> {
        let s = self.settings();
        let to = crate::i18n::resolve(&s.language);
        let from = s.category_folder_language.clone();
        let mut moved = 0;
        if rename {
            let base = PathBuf::from(&s.download_dir);
            for cat in CATEGORIES {
                if s.category_folders.contains_key(category_key(cat)) {
                    continue;
                }
                let old = base.join(category_folder_name(cat, &from));
                let new = base.join(category_folder_name(cat, &to));
                if old == new || !old.is_dir() || new.exists() {
                    continue;
                }
                let busy = self
                    .entries
                    .lock()
                    .iter()
                    .any(|e| e.run.is_some() && Path::new(&e.rec.dir).starts_with(&old));
                if busy || std::fs::rename(&old, &new).is_err() {
                    continue;
                }
                moved += 1;
                let swap = |p: &str| -> Option<String> {
                    Path::new(p)
                        .strip_prefix(&old)
                        .ok()
                        .map(|rest| new.join(rest).to_string_lossy().into_owned())
                };
                for e in self.entries.lock().iter_mut() {
                    if let Some(d) = swap(&e.rec.dir) {
                        e.rec.dir = d;
                    }
                    if let Some(m) = e.rec.media.as_mut() {
                        for f in m.files.iter_mut().chain(m.partials.iter_mut()) {
                            if let Some(n) = swap(f) {
                                *f = n;
                            }
                        }
                    }
                }
            }
            self.save_soon();
        }
        self.update_settings(|s| {
            if rename {
                s.category_folder_language = to.clone();
            }
            s.category_language_asked = to;
        })?;
        Ok(moved)
    }
}
