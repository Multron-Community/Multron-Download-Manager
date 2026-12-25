use super::*;
use std::collections::HashSet;

pub(super) fn dht_nodes(list: &str) -> Vec<String> {
    list.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|n| {
            n.rsplit_once(':')
                .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok())
        })
        .map(String::from)
        .collect()
}

pub(super) fn copy_torrent_file(
    dir: &str,
    name: &str,
    hash: &str,
    bytes: &[u8],
) -> Option<PathBuf> {
    if dir.trim().is_empty() {
        return None;
    }
    let dir = Path::new(dir.trim());
    std::fs::create_dir_all(dir).ok()?;
    let mut stem = util::sanitize_filename(name);
    if name.trim().is_empty() || stem.trim().is_empty() {
        stem = hash.to_string();
    }
    let stem: String = stem.chars().take(150).collect();
    let mut path = dir.join(format!("{stem}.torrent"));
    if path.exists() {
        if std::fs::read(&path).ok().as_deref() == Some(bytes) {
            return Some(path);
        }
        path = dir.join(format!("{stem} [{}].torrent", &hash[..hash.len().min(8)]));
    }
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

pub(super) fn torrent_places(rec: &DownloadRecord) -> Vec<(PathBuf, u64)> {
    let Some(t) = rec.torrent.as_ref() else {
        return Vec::new();
    };
    let dir = Path::new(&rec.dir);
    let later = t.move_when_done.as_deref().map(|end| {
        match dir.file_name().filter(|_| t.own_folder == Some(true)) {
            Some(folder) => Path::new(end).join(folder),
            None => PathBuf::from(end),
        }
    });
    let mut places = Vec::new();
    for (i, file) in t.files.iter().enumerate() {
        let name = t.renames.get(&i).unwrap_or(&file.name);
        let file_path = crate::torrent_paths::disk_relative(name);
        places.extend(later.iter().map(|l| (l.join(&file_path), file.length)));
        places.push((dir.join(file_path), file.length));
    }
    places
}

impl Manager {
    pub(super) fn torrent_if_running(&self) -> Option<Arc<TorrentEngine>> {
        self.torrent_ready.read().clone()
    }

    pub(super) fn engine_config(&self) -> EngineConfig {
        let s = self.settings();
        let filter = (s.ip_filter_enabled && self.paths.ip_filter.is_file())
            .then(|| self.paths.ip_filter.clone());
        EngineConfig {
            default_dir: PathBuf::from(&s.download_dir),
            state_dir: self.paths.torrent_state.clone(),
            port: s.torrent_port,
            dht: s.torrent_dht,
            upnp: s.torrent_upnp,
            utp: s.torrent_utp,
            lsd: s.torrent_lsd,
            ipv4_only: s.torrent_ipv4_only,
            peer_limit: s.torrent_peer_limit,
            download_kbps: self.effective_limits().0,
            upload_kbps: self.effective_limits().1,
            trackers: s.extra_trackers.clone(),
            proxy: s.torrent_proxy.clone(),
            proxy_only: s.torrent_proxy_only,
            bind_interface: s.torrent_bind_interface.clone(),
            blocklist: if s.ip_filter_allow_mode {
                None
            } else {
                filter.clone()
            },
            allowlist: if s.ip_filter_allow_mode { filter } else { None },
            disable_trackers: s.torrent_disable_trackers,
            hide_client: s.torrent_hide_client,
            scrape: s.torrent_scrape,
            public_trackers: s.torrent_public_trackers,
            tracker_parallel: s.torrent_tracker_parallel,
            i2p: s.torrent_i2p.then(|| librqbit::I2pOptions {
                host: s.torrent_i2p_host.clone(),
                port: s.torrent_i2p_port,
                inbound_quantity: s.torrent_i2p_tunnels_in,
                outbound_quantity: s.torrent_i2p_tunnels_out,
                inbound_length: s.torrent_i2p_hops_in,
                outbound_length: s.torrent_i2p_hops_out,
                inbound_variance: s.torrent_i2p_variance_in,
                outbound_variance: s.torrent_i2p_variance_out,
            }),
            i2p_mixed: s.torrent_i2p_mixed,
            webtorrent: s.torrent_webtorrent,
            stun: s.torrent_stun.clone(),
            tcp: s.torrent_tcp,
            dht_nodes: dht_nodes(&s.torrent_dht_nodes),
            max_checking: s.torrent_max_checking,
            check_tracker_cert: s.torrent_check_tracker_cert,
            guard_trackers: s.torrent_guard_trackers,
            filter_trackers: s.torrent_filter_trackers && s.ip_filter_enabled,
            announce_ip: s.torrent_announce_ip.clone(),
            tracker_url: s.torrent_tracker_url.clone(),
        }
    }

    pub async fn torrent_engine(self: &Arc<Self>) -> Result<Arc<TorrentEngine>> {
        if !self.settings.read().torrent_enabled {
            bail!("the torrent engine is disabled in Settings → Components");
        }
        if self.settings.read().tor_stops_torrents() {
            bail!("torrents are blocked while downloads go through Tor, because BitTorrent would reveal your real IP address. Settings → Privacy");
        }
        let mut guard = self.torrent.lock().await;
        if let Some(e) = guard.as_ref() {
            return Ok(e.clone());
        }
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.finish_interrupted_moves()).await?;
        self.remember_torrent_places();
        self.remember_torrent_sources();
        crate::torrent_ssl::load_all(&self.ssl_dir());
        {
            let s = self.settings.read();
            librqbit::expect_ssl_port(s.torrent_ssl.then_some(s.torrent_ssl_port));
            crate::torrent_paths::set_part_names(s.torrent_part_extension);
            crate::torrent_paths::set_preallocate(s.torrent_preallocate);
            crate::torrent::set_content_layout(&s.torrent_content_layout);
            librqbit::set_dscp(s.torrent_dscp);
            librqbit::set_tuning(engine_tuning(&s));
            let shared = self.global_limit.clone();
            librqbit::set_download_gate(Some(Arc::new(move |bytes| {
                let shared = shared.clone();
                Box::pin(async move { shared.acquire(bytes).await })
            })));
            librqbit::set_encryption_mode(match s.torrent_encryption.as_str() {
                "require" => librqbit::ENCRYPTION_REQUIRE,
                "off" => librqbit::ENCRYPTION_OFF,
                _ => librqbit::ENCRYPTION_ALLOW,
            });
        }
        let engine = TorrentEngine::start(self.engine_config(), self.api_client())
            .await
            .map_err(|e| {
                *self.torrent_error.lock() = Some(format!("{e:#}"));
                e
            })?;
        self.set_web_source_client(&engine);
        super::torrent_tick::tune_engine(&engine, &self.settings());
        let engine = Arc::new(engine);
        if let Some(w) = &engine.warning {
            self.toast("warning", w.clone());
        }
        *self.torrent_error.lock() = None;
        *guard = Some(engine.clone());
        *self.torrent_ready.write() = Some(engine.clone());
        drop(guard);
        self.purge_playback_cache(&engine).await;
        self.let_go_of_strays(&engine).await;
        self.restore_torrents(&engine).await;
        self.add_waiting_torrents();
        Ok(engine)
    }

    pub fn torrent_error(&self) -> Option<String> {
        self.torrent_error.lock().clone()
    }

    pub(super) async fn stop_torrent_engine(&self) {
        let mut guard = self.torrent.lock().await;
        if let Some(e) = guard.take() {
            *self.torrent_ready.write() = None;
            e.stop().await;
        }
    }

    pub async fn restart_torrent_engine(self: &Arc<Self>) {
        let was_running = self.torrent.lock().await.is_some();
        self.stop_torrent_engine().await;
        if was_running {
            if let Err(e) = self.torrent_engine().await {
                self.toast("error", format!("Torrent engine: {e:#}"));
            }
        }
    }

    pub(super) fn never_added(&self, rec: &DownloadRecord) -> bool {
        rec.torrent.as_ref().is_some_and(|t| {
            t.files.is_empty()
                && t.info_hash.as_deref().is_none_or(|hash| {
                    let file = self.paths.torrents.join(format!("{hash}.torrent"));
                    !file.is_file()
                })
        })
    }

    async fn let_go_of_strays(&self, engine: &Arc<TorrentEngine>) {
        let listed: HashSet<String> = self
            .entries
            .lock()
            .iter()
            .filter_map(|e| e.rec.torrent.as_ref()?.info_hash.as_deref())
            .map(str::to_ascii_lowercase)
            .collect();
        engine.let_go_of_strays(&listed).await;
    }

    fn add_waiting_torrents(self: &Arc<Self>) {
        let waiting: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Active && self.never_added(&e.rec))
            .map(|e| e.rec.id.clone())
            .collect();
        for id in waiting {
            self.start_adding(id);
        }
    }

    pub(super) fn start_adding(self: &Arc<Self>, id: String) {
        let mut first = false;
        self.with_entry(&id, |e| {
            first = !std::mem::replace(&mut e.live.adding, true)
        });
        if !first {
            return;
        }
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = this.add_torrent_task(&id).await;
            let paused = this.with_entry(&id, |e| {
                e.live.adding = false;
                e.rec.status == Status::Paused
            });
            match result {
                Err(e) if paused == Some(true) => {
                    tracing::info!("a paused torrent was not added: {e:#}");
                }
                Err(e) => this.fail(&id, format!("{e:#}")),
                Ok(()) => {}
            }
        });
    }

    pub(super) async fn restore_torrents(&self, engine: &Arc<TorrentEngine>) {
        let recs: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent)
            .map(|e| e.rec.clone())
            .collect();
        for rec in recs {
            let Some(t) = rec.torrent.as_ref() else {
                continue;
            };
            let Some(hash) = t.info_hash.as_deref() else {
                continue;
            };
            if engine.handle(hash).is_some() || self.never_added(&rec) {
                continue;
            }
            let file = self.paths.torrents.join(format!("{hash}.torrent"));
            let paused = t.user_paused || rec.status == Status::Paused;
            if let Err(e) = engine
                .restore(
                    Some(&file),
                    &t.source,
                    Path::new(&rec.dir),
                    t.only_files.clone(),
                    paused,
                )
                .await
            {
                tracing::warn!("could not restore torrent {hash}: {e:#}");
                if paused || !matches!(rec.status, Status::Active | Status::Queued) {
                    continue;
                }
                let missing = missing_folder(&rec.dir, &self.settings().language);
                if missing.is_some() {
                    self.torrent_waiting
                        .lock()
                        .insert(rec.id.clone(), rec.dir.clone());
                }
                self.fail(&rec.id, missing.unwrap_or_else(|| format!("{e:#}")));
            }
        }
    }

    pub(super) fn continue_waiting_torrents(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let back: Vec<String> = {
            let mut waiting = self.torrent_waiting.lock();
            let back: Vec<String> = waiting
                .iter()
                .filter(|(_, dir)| missing_folder(dir, "en").is_none())
                .map(|(id, _)| id.clone())
                .collect();
            for id in &back {
                waiting.remove(id);
            }
            back
        };
        let mut hashes = Vec::new();
        for id in back {
            self.with_entry(&id, |e| {
                let user_paused = e.rec.torrent.as_ref().is_some_and(|t| t.user_paused);
                if e.rec.status == Status::Failed && !user_paused {
                    e.rec.status = Status::Active;
                    e.rec.error = None;
                    hashes.extend(e.rec.torrent.as_ref().and_then(|t| t.info_hash.clone()));
                }
            });
        }
        if !hashes.is_empty() {
            let this = self.clone();
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                this.restore_torrents(&engine).await;
                for hash in hashes {
                    if let Err(e) = engine.resume(&hash).await {
                        tracing::warn!("could not continue torrent {hash}: {e:#}");
                    }
                }
                this.mark_dirty();
                this.emit_now();
            });
        }
    }

    pub(super) fn shared_with_others(&self, rec: &DownloadRecord) -> HashSet<PathBuf> {
        let others: HashSet<String> = self
            .places_of_others(&rec.id, [None, None])
            .iter()
            .map(|(path, _)| crate::torrent::path_key(path))
            .collect();
        torrent_places(rec)
            .into_iter()
            .map(|(path, _)| path)
            .filter(|path| others.contains(&crate::torrent::path_key(path)))
            .collect()
    }

    fn places_of_others(&self, id: &str, near: [Option<&Path>; 2]) -> Vec<(PathBuf, u64)> {
        let near = |dir: &Path| near.iter().flatten().any(|root| dir.starts_with(root));
        let mut places = Vec::new();
        let mut finished = Vec::new();
        for e in self.entries.lock().iter().filter(|e| e.rec.id != id) {
            let rec = &e.rec;
            if rec.torrent.is_none() {
                let size = rec.total.unwrap_or(u64::MAX);
                match rec.status {
                    _ if rec.name.trim().is_empty() || !near(Path::new(&rec.dir)) => {}
                    Status::Completed => finished.push((rec.path(), size)),
                    _ => places.push((rec.path(), size)),
                }
            }
            places.extend(torrent_places(rec));
        }
        finished.retain(|(path, _)| path.exists());
        places.extend(finished);
        places
    }

    async fn add_torrent_task(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        let opts = rec.torrent.clone().unwrap_or_default();
        let src = match &opts.torrent_file {
            Some(f) => TorrentSource::File(PathBuf::from(f)),
            None => TorrentSource::Url(opts.source.clone()),
        };
        self.with_entry(id, |e| e.live.phase = Some("metadata".into()));
        self.emit_now();
        let (engine, hash) = loop {
            let engine = self.torrent_engine().await?;
            tokio::select! {
                biased;
                _ = engine.stopped() => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    if self.leaving.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                }
                hash = engine.resolve_hash(&src, opts.info_hash.as_deref()) => {
                    break (engine, hash?);
                }
            }
        };
        let Ok(rec) = self.record(id) else {
            return Ok(());
        };
        let opts = rec.torrent.clone().unwrap_or_default();
        self.end_temporary_playback(&engine, &hash).await;
        let incomplete = self.settings().torrent_incomplete_dir.trim().to_string();
        let stop_condition = match self.settings().torrent_stop_condition.as_str() {
            c @ ("metadata" | "checked") => c.to_string(),
            _ => String::new(),
        };
        let park = (!incomplete.is_empty()
            && opts.move_when_done.is_none()
            && !Path::new(&rec.dir).starts_with(&incomplete))
        .then(|| PathBuf::from(&incomplete));
        if let Some(p) = &park {
            std::fs::create_dir_all(p)
                .with_context(|| format!("could not create {}", p.display()))?;
        }
        self.clearing.over(&hash, None).await;
        let placing = self.placing.lock().await;
        let mut taken = self.places_of_others(id, [Some(Path::new(&rec.dir)), park.as_deref()]);
        taken.extend(self.clearing.places().into_iter().map(|p| (p, u64::MAX)));
        let added = engine
            .add(
                &src,
                Some(&hash),
                crate::torrent::Place {
                    dir: park.as_deref().unwrap_or(Path::new(&rec.dir)),
                    end: park.is_some().then_some(Path::new(&rec.dir)),
                    taken: &taken,
                },
                opts.only_files.clone(),
                opts.user_paused,
                opts.trackers.clone(),
            )
            .await?;
        let torrent_file = match &added.torrent_bytes {
            Some(bytes) => {
                std::fs::create_dir_all(&self.paths.torrents).ok();
                let p = self
                    .paths
                    .torrents
                    .join(format!("{}.torrent", added.info_hash));
                std::fs::write(&p, bytes).ok();
                let copy_dir = self.settings().torrent_copy_dir.clone();
                if copy_torrent_file(&copy_dir, &added.name, &added.info_hash, bytes).is_none()
                    && !copy_dir.trim().is_empty()
                {
                    tracing::warn!("could not copy the .torrent file to {copy_dir}");
                }
                Some(p.to_string_lossy().into_owned())
            }
            None => opts.torrent_file.clone(),
        };
        self.with_entry(id, |e| {
            e.rec.name = added.name.clone();
            e.rec.total = Some(added.total);
            e.rec.dir = added.output_folder.to_string_lossy().into_owned();
            e.live.phase = None;
            if let Some(t) = e.rec.torrent.as_mut() {
                t.renames = engine.renamed_files(&added.info_hash);
                t.info_hash = Some(added.info_hash.clone());
                t.files = added.files.clone();
                if let Some(bytes) = added.torrent_bytes.as_ref() {
                    let meta = crate::trackers::read_metainfo(bytes);
                    t.private = meta.private;
                    t.created_on = meta.creation_date;
                    t.info_hash_v2 = meta.info_hash_v2;
                }
                if t.info_hash_v2.is_none() {
                    t.info_hash_v2 = crate::trackers::magnet_v2_hash(&t.source);
                }
                t.torrent_file = torrent_file;
                if t.own_folder.is_none() && !stop_condition.is_empty() {
                    t.stop_when = Some(stop_condition.clone());
                }
                t.own_folder = Some(added.own_folder);
                if park.is_some() {
                    t.move_when_done = Some(rec.dir.clone());
                }
            }
        });
        drop(placing);
        self.mark_dirty();
        self.persisted().await;
        self.emit_now();
        let Ok(now) = self.record(id) else {
            engine.remove(&added.info_hash, true).await.ok();
            return Ok(());
        };
        let paused = now.torrent.as_ref().is_some_and(|t| t.user_paused);
        if paused != opts.user_paused {
            if paused {
                engine.pause(&added.info_hash).await?;
            } else {
                engine.resume(&added.info_hash).await?;
            }
        }
        if engine.has_stopped() && !self.leaving.load(Ordering::SeqCst) {
            let engine = self.torrent_engine().await?;
            self.restore_torrents(&engine).await;
        }
        Ok(())
    }

    pub async fn torrent_details(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<crate::torrent::TorrentDetails> {
        let rec = self.record(id)?;
        let t = rec.torrent.ok_or_else(|| anyhow!("not a torrent"))?;
        let hash = t
            .info_hash
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        let mut details = engine.details(&hash, &t.trackers)?;
        details.uploaded = t.uploaded;
        let settings = self.settings();
        if settings.show_server_info {
            crate::geoip::prepare(self.http.read().clone(), self.paths.data.clone());
            engine.locate_trackers(&hash);
            for peer in &mut details.peers {
                peer.country = peer
                    .addr
                    .parse::<std::net::SocketAddr>()
                    .ok()
                    .filter(|_| peer.name.is_none())
                    .and_then(|a| crate::geoip::country(a.ip()));
            }
        }
        details.web_seeds = match t.web_seeds {
            Some(own) => own,
            None => {
                let mut listed = match t.torrent_file {
                    Some(file) => crate::util::read_chosen(file, crate::util::LARGEST_TORRENT_FILE)
                        .map(|b| crate::trackers::web_seeds(&b))
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
                listed.extend(crate::trackers::magnet_web_sources(&t.source));
                crate::trackers::dedup(&mut listed);
                listed
            }
        };
        Ok(details)
    }

    pub async fn torrent_set_files(self: &Arc<Self>, id: &str, files: Vec<usize>) -> Result<()> {
        let rec = self.record(id)?;
        let hash = rec
            .torrent
            .as_ref()
            .and_then(|t| t.info_hash.clone())
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        engine.set_only_files(&hash, &files).await?;
        let list = engine.files(&hash);
        self.with_entry(id, |e| {
            let completed = e.rec.status == Status::Completed;
            if let Some(t) = e.rec.torrent.as_mut() {
                t.only_files = Some(files.clone());
                t.files = list;
                if completed {
                    t.seed_done = false;
                }
            }
            if completed {
                e.rec.status = Status::Active;
                e.rec.completed_at = None;
            }
        });
        self.save_soon();
        Ok(())
    }

    pub(super) fn torrent_advice(
        &self,
        engine: &Arc<TorrentEngine>,
        settings: &Settings,
        id: &str,
        hash: &str,
        extra: &[String],
        snap: &crate::torrent::Snapshot,
    ) -> Option<crate::torrent::SlowReason> {
        let mut all = self.torrent_slow.lock();
        if !settings.torrent_advice
            || snap.state != "live"
            || snap.finished
            || snap.download_speed >= SLOW_TORRENT
        {
            all.remove(id);
            return None;
        }
        let now = Instant::now();
        let slow = all.entry(id.to_string()).or_insert(SlowTorrent {
            since: now,
            looked: None,
            advice: None,
        });
        let age = now.duration_since(slow.since);
        let due = match slow.looked {
            None => age >= SLOW_ASK_AFTER,
            Some(at) => now.duration_since(at) >= SLOW_LOOK_EVERY,
        };
        if due {
            slow.looked = Some(now);
            let reason = engine.slow_reason(hash, extra, snap);
            if age >= SLOW_SAY_AFTER {
                slow.advice = reason;
            }
        }
        slow.advice
    }

    pub(super) fn running_torrent(&self, id: &str) -> Result<(Arc<TorrentEngine>, String)> {
        let hash = self
            .record(id)?
            .torrent
            .and_then(|t| t.info_hash)
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self
            .torrent_if_running()
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        Ok((engine, hash))
    }

    pub fn torrent_ask_again(&self, id: &str) -> Result<()> {
        let (engine, hash) = self.running_torrent(id)?;
        engine.ask_again(&hash)
    }

    pub fn torrent_add_peers(&self, id: &str, peers: &[String]) -> Result<usize> {
        let peers = peers
            .iter()
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.parse()
                    .map_err(|_| anyhow!("{p} is not an address like 203.0.113.5:6881"))
            })
            .collect::<Result<Vec<std::net::SocketAddr>>>()?;
        let (engine, hash) = self.running_torrent(id)?;
        engine.add_peers(&hash, &peers)
    }

    pub fn torrent_add_trackers(self: &Arc<Self>, id: &str, list: &[String]) -> Result<usize> {
        let new = crate::trackers::parse_list(&list.join("\n"));
        let added = self
            .with_entry(id, |e| {
                let t = e.rec.torrent.as_mut()?;
                let before = t.trackers.len();
                t.removed_trackers
                    .retain(|r| !new.iter().any(|n| n.trim() == r.trim()));
                t.trackers.extend(new);
                crate::trackers::dedup(&mut t.trackers);
                Some(t.trackers.len() - before)
            })
            .flatten()
            .ok_or_else(|| anyhow!("download not found"))?;
        self.save_soon();
        Ok(added)
    }

    pub fn torrent_edit_tracker(&self, id: &str, old: &str, new: Option<&str>) -> Result<()> {
        let old = old.trim().to_string();
        let new = new.map(crate::trackers::parse_list).unwrap_or_default();
        if new.len() > 1 {
            bail!("enter one tracker address");
        }
        if old.is_empty() {
            bail!("no tracker given");
        }
        self.with_entry(id, |e| {
            let t = e.rec.torrent.as_mut()?;
            t.trackers.retain(|x| x.trim() != old);
            if !t.removed_trackers.iter().any(|x| x.trim() == old) {
                t.removed_trackers.push(old.clone());
            }
            for n in &new {
                t.removed_trackers.retain(|x| x.trim() != n.trim());
                t.trackers.push(n.clone());
            }
            crate::trackers::dedup(&mut t.trackers);
            Some(())
        })
        .flatten()
        .ok_or_else(|| anyhow!("download not found"))?;
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub(super) fn recheck_finished(self: &Arc<Self>, rec: &DownloadRecord) -> bool {
        if rec.torrent.as_ref().is_none_or(|t| t.info_hash.is_none()) {
            return false;
        }
        self.torrent_rechecking.lock().insert(rec.id.clone());
        let this = self.clone();
        let rec = rec.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = this.torrent_recheck(&rec.id).await {
                this.toast("error", format!("{}: {e:#}", rec.name));
            }
        });
        true
    }

    pub(super) fn copy_finished_torrent(&self, rec: &DownloadRecord, dir: &str) {
        let Some(t) = rec.torrent.as_ref().filter(|_| !dir.trim().is_empty()) else {
            return;
        };
        let hash = t.info_hash.as_deref().unwrap_or_default();
        let Ok(bytes) = std::fs::read(self.paths.torrents.join(format!("{hash}.torrent"))) else {
            return;
        };
        if copy_torrent_file(dir, &rec.name, hash, &bytes).is_none() {
            tracing::warn!("could not copy the .torrent file to {dir}");
        }
    }

    pub(super) fn reannounce_after_address_change(&self, engine: &TorrentEngine) {
        let mut last = self.own_address.lock();
        if last
            .0
            .is_some_and(|at| at.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        last.0 = Some(Instant::now());
        let Some(now) = own_address() else {
            return;
        };
        if last.1.replace(now).is_some_and(|before| before != now) {
            tracing::info!("the network address changed, asking all trackers again");
            engine.reannounce_all();
        }
    }

    pub fn merge_duplicate_trackers(self: &Arc<Self>, req: &AddRequest) -> usize {
        if !self.settings.read().torrent_merge_trackers {
            return 0;
        }
        let bytes = req
            .torrent_file
            .as_deref()
            .and_then(|f| crate::util::read_chosen(f, crate::util::LARGEST_TORRENT_FILE).ok());
        let Some((hash, list)) =
            shared_trackers(&req.url, bytes.as_deref(), req.info_hash.as_deref())
        else {
            return 0;
        };
        let same = self.entries.lock().iter().find_map(|e| {
            let t = e.rec.torrent.as_ref()?;
            (!t.private
                && t.info_hash
                    .as_deref()
                    .is_some_and(|h| h.eq_ignore_ascii_case(&hash)))
            .then(|| (e.rec.id.clone(), t.removed_trackers.clone()))
        });
        let Some((id, removed)) = same else {
            return 0;
        };
        let list: Vec<String> = list
            .into_iter()
            .filter(|l| !removed.iter().any(|r| r.trim() == l.trim()))
            .collect();
        self.torrent_add_trackers(&id, &list).unwrap_or(0)
    }

    pub(super) async fn pause_torrents(self: &Arc<Self>) {
        let running: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| {
                e.rec.kind == Kind::Torrent
                    && e.rec.torrent.as_ref().is_some_and(|t| !t.user_paused)
            })
            .map(|e| e.rec.id.clone())
            .collect();
        for id in running {
            if let Err(e) = self.pause(&id).await {
                tracing::warn!("a torrent could not be paused for Tor: {e:#}");
            }
        }
    }

    pub fn set_torrent_upload_limit(self: &Arc<Self>, id: &str, kib: u64) -> Result<()> {
        self.with_entry(id, |e| e.rec.torrent.as_mut().map(|t| t.upload_limit = kib))
            .flatten()
            .ok_or_else(|| anyhow!("torrent not found"))?;
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub fn set_piece_order(
        self: &Arc<Self>,
        id: &str,
        sequential: bool,
        first_last: bool,
    ) -> Result<()> {
        let (hash, order) = self
            .with_entry(id, |e| {
                e.rec.torrent.as_mut().map(|t| {
                    t.sequential = sequential;
                    t.first_last = first_last;
                    (t.info_hash.clone(), t.piece_order())
                })
            })
            .flatten()
            .ok_or_else(|| anyhow!("torrent not found"))?;
        if let (Some(hash), Some(engine)) = (hash, self.torrent_if_running()) {
            if let Some(h) = engine.handle(&hash) {
                h.shared()
                    .piece_order
                    .store(order, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub async fn reload_ip_filter(self: &Arc<Self>, restart: bool) -> FilterStatus {
        let s = self.settings();
        let sources = vec![s.ip_filter_source.clone(), s.ip_filter_source_v6.clone()];
        let result = ipfilter::build(
            &self.api_client(),
            &sources,
            &s.ip_filter_manual,
            &self.paths.ip_filter,
        )
        .await;
        let status = match result {
            Ok(rules) => FilterStatus {
                rules,
                loaded_at: Some(now_ms()),
                error: None,
            },
            Err(e) => {
                let before = self.filter_status.lock().clone();
                FilterStatus {
                    error: Some(format!("{e:#}")),
                    ..before
                }
            }
        };
        *self.filter_status.lock() = status.clone();
        if restart && status.error.is_none() && s.ip_filter_enabled {
            self.restart_torrent_engine().await;
        }
        status
    }
}
