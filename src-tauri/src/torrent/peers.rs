use super::*;

#[derive(Default)]
pub(super) struct Asked {
    pub(super) run: usize,
    pub(super) trackers: HashSet<String>,
    pub(super) since: Option<Instant>,
    pub(super) retries: usize,
}

pub(super) const PEERS_TO_REMEMBER: usize = 60;
pub(super) const LONELY_PEERS: u32 = 3;
pub(super) const LONELY_ASK_AFTER: [Duration; 3] = [
    Duration::from_secs(4),
    Duration::from_secs(12),
    Duration::from_secs(30),
];
pub(super) const LONELY_ASK_FOR: Duration = Duration::from_secs(25);
pub(super) const ASK_AGAIN_FOR: Duration = Duration::from_secs(60);

pub(super) fn parse_peers(v: &Value) -> Vec<PeerRow> {
    let Some(map) = v.get("peers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut rows: Vec<PeerRow> = map
        .iter()
        .map(|(addr, p)| {
            let c = |k: &str| {
                p.pointer(&format!("/counters/{k}"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            PeerRow {
                country: None,
                addr: addr
                    .parse()
                    .ok()
                    .and_then(|a| {
                        librqbit::webrtc_name(&a)
                            .map(|real| real.to_string())
                            .or_else(|| librqbit::web_source_name(&a))
                    })
                    .unwrap_or_else(|| addr.clone()),
                name: addr.parse().ok().and_then(|a| librqbit::i2p_name(&a)),
                client: p
                    .get("client_name")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                state: p
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                connection: p.get("conn_kind").and_then(|k| match k {
                    Value::String(s) => Some(s.clone()),
                    Value::Null => None,
                    other => Some(other.to_string()),
                }),
                downloaded: c("fetched_bytes"),
                uploaded: c("uploaded_bytes"),
                errors: c("errors"),
            }
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.downloaded));
    rows
}

impl TorrentEngine {
    pub(super) fn peers_file(&self, hash: &str) -> PathBuf {
        self.config
            .state_dir
            .join("peers")
            .join(format!("{hash}.json"))
    }

    pub(super) fn remembered_peers(&self, hash: &str) -> Vec<std::net::SocketAddr> {
        std::fs::read(self.peers_file(hash))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub(super) fn remember_peers(&self, h: &Arc<ManagedTorrent>) {
        let hash = h.info_hash().as_string();
        let Some(live) = h.live() else { return };
        let stats = live.per_peer_stats_snapshot(PeerStatsFilter {
            state: PeerStatsFilterState::All,
        });
        let mut good: Vec<(u64, std::net::SocketAddr)> = stats
            .peers
            .iter()
            .filter(|(_, p)| p.counters.fetched_bytes > 0 && p.counters.connections > 0)
            .filter_map(|(addr, p)| Some((p.counters.fetched_bytes, addr.parse().ok()?)))
            .filter(|(_, addr)| {
                !librqbit::is_i2p_address(addr)
                    && !librqbit::is_webrtc_address(addr)
                    && !librqbit::is_web_source_address(addr)
            })
            .collect();
        if good.is_empty() {
            return;
        }
        good.sort_by(|a, b| b.cmp(a));
        let mut keep: Vec<std::net::SocketAddr> = good.into_iter().map(|g| g.1).collect();
        for old in self.remembered_peers(&hash) {
            if !keep.contains(&old) {
                keep.push(old);
            }
        }
        keep.truncate(PEERS_TO_REMEMBER);
        let file = self.peers_file(&hash);
        let tmp = file.with_extension("tmp");
        let saved = std::fs::create_dir_all(file.parent().unwrap_or(&self.config.state_dir))
            .and_then(|()| std::fs::write(&tmp, serde_json::to_vec(&keep).unwrap_or_default()))
            .and_then(|()| std::fs::rename(&tmp, &file));
        if let Err(e) = saved {
            tracing::debug!("could not save the peers of {hash}: {e}");
        }
    }

    pub fn remember_all_peers(&self) {
        let all: Vec<_> = self
            .session
            .with_torrents(|t| t.map(|(_, h)| h.clone()).collect());
        for h in &all {
            self.remember_peers(h);
        }
    }

    pub(super) fn meet_all_remembered_peers(&self) {
        let all: Vec<_> = self
            .session
            .with_torrents(|t| t.map(|(_, h)| h.clone()).collect());
        for h in all.iter().filter(|h| !h.is_paused()) {
            self.meet_remembered_peers(h);
        }
    }

    pub(super) fn meet_remembered_peers(&self, h: &Arc<ManagedTorrent>) {
        let peers = self.remembered_peers(&h.info_hash().as_string());
        if peers.is_empty() {
            return;
        }
        let h = Arc::downgrade(h);
        tokio::spawn(async move {
            loop {
                let Some(h) = h.upgrade() else { return };
                if let Some(live) = h.live() {
                    live.add_remembered_peers(&peers);
                    return;
                }
                if !is_checking(&h) {
                    return;
                }
                drop(h);
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
    }

    pub fn set_banned_peers(&self, list: &[String]) {
        self.session
            .set_banned_ips(list.iter().filter_map(|p| crate::settings::ban_ip(p)));
    }

    pub fn keep_up(self: &Arc<Self>, hash: &str, tuning: &TorrentTuning, extra: &[String]) {
        let limit_kbps = tuning.down_kbps;
        let upload_kbps = tuning.up_kbps;
        self.keep_web_sources(
            hash,
            tuning.web_sources.as_deref(),
            tuning.link.as_deref().unwrap_or_default(),
        );
        if let Some(h) = self.handle(hash) {
            h.shared()
                .piece_order
                .store(tuning.order, std::sync::atomic::Ordering::Relaxed);
            h.set_file_ranks(&tuning.ranks);
            h.set_upload_slots(tuning.slots);
            h.set_super_seed(tuning.super_seed);
            {
                let mut removed = self.removed.lock();
                if tuning.removed_trackers.is_empty() {
                    removed.remove(&hash.to_ascii_lowercase());
                } else {
                    removed.insert(hash.to_ascii_lowercase(), tuning.removed_trackers.clone());
                }
            }
            let skipped: HashSet<url::Url> = tuning
                .removed_trackers
                .iter()
                .filter_map(|t| url::Url::parse(t.trim()).ok())
                .collect();
            if h.set_skipped_trackers(skipped) && h.live().is_some() {
                let this = self.clone();
                let hash = hash.to_string();
                tokio::spawn(async move {
                    if let Err(e) = this.while_paused(&hash, || Ok(())).await {
                        tracing::warn!(
                            "could not restart {hash} after its trackers changed: {e:#}"
                        );
                    }
                });
            }
        }
        let Some((h, live)) = self.handle(hash).and_then(|h| h.live().map(|l| (h, l))) else {
            self.asked.lock().remove(hash);
            return;
        };
        let limit = kbps(limit_kbps);
        if live.ratelimits().get_download_bps() != limit {
            live.ratelimits().set_download_bps(limit);
        }
        let up = kbps(upload_kbps);
        if live.ratelimits().get_upload_bps() != up {
            live.ratelimits().set_upload_bps(up);
        }
        let run = Arc::as_ptr(&live) as usize;
        let lonely = !h.stats().finished && live.stats_snapshot().peer_stats.live < LONELY_PEERS;
        let mut retry = false;
        let new: Vec<url::Url> = {
            let mut all = self.asked.lock();
            let asked = all.entry(hash.to_string()).or_default();
            if asked.run != run {
                *asked = Asked {
                    run,
                    ..Default::default()
                };
            }
            let since = *asked.since.get_or_insert_with(Instant::now);
            if let Some(after) = LONELY_ASK_AFTER.get(asked.retries) {
                if since.elapsed() >= *after {
                    asked.retries += 1;
                    retry = lonely;
                }
            }
            extra
                .iter()
                .filter(|t| asked.trackers.insert(t.to_string()))
                .filter_map(|t| url::Url::parse(t.trim()).ok())
                .filter(|t| !h.shared().trackers.contains(t))
                .collect()
        };
        if let Some(peers) = self.session.ask_trackers(h.info_hash(), new) {
            live.add_peers_from(peers, None);
        }
        if retry {
            let urls = self.lonely_trackers(&h, extra);
            if let Some(peers) = self.session.ask_trackers(h.info_hash(), urls) {
                tracing::debug!("{hash}: nearly nobody found, asking the trackers again");
                live.add_peers_from(peers, Some(LONELY_ASK_FOR));
            }
        }
    }

    pub(super) fn lonely_trackers(&self, h: &ManagedTorrent, extra: &[String]) -> Vec<url::Url> {
        let Some(meta) = h
            .metadata
            .load_full()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .filter(|m| !m.private)
        else {
            return Vec::new();
        };
        let mut all = self.trackers_of(&h.info_hash().as_string(), &meta, extra);
        all.extend(self.public_for(false));
        trackers::dedup(&mut all);
        all.iter()
            .filter_map(|t| url::Url::parse(t.trim()).ok())
            .collect()
    }

    pub fn ask_again(&self, hash: &str) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let live = h
            .live()
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        if !self.reannounce(hash) {
            if let Some(peers) = self.session.make_peer_rx_managed_torrent(&h, true) {
                live.add_peers_from(peers, Some(ASK_AGAIN_FOR));
            }
        }
        self.asked.lock().remove(hash);
        if let Some(rows) = self.sources.lock().get_mut(hash) {
            for row in rows.values_mut() {
                row.next_at = 0;
            }
        }
        Ok(())
    }

    pub fn add_peers(&self, hash: &str, peers: &[SocketAddr]) -> Result<usize> {
        let live = self
            .handle(hash)
            .and_then(|h| h.live())
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let mut added = 0;
        for peer in peers {
            added += live.add_peer(*peer)? as usize;
        }
        Ok(added)
    }
}
