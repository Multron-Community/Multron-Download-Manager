use super::*;

pub(super) const SCRAPE_INTERVAL_SECS: u64 = 300;
pub(super) const LOCATE_INTERVAL_MS: i64 = 5 * 60 * 1000;
pub(super) const LOCATED_AT_ONCE: usize = 6;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    pub kind: String,
    pub details: String,
    pub status: String,
    pub peers: Option<u32>,
    pub seeds: Option<u32>,
    pub leechers: Option<u32>,
    pub completed: Option<u32>,
    pub next: Option<u64>,
    pub interval: Option<u64>,
    pub error: Option<String>,
    pub ip: Option<String>,
    pub country: Option<String>,
    pub ms: Option<u32>,
    #[serde(skip)]
    pub(super) located_at: i64,
    #[serde(skip)]
    pub(super) next_at: i64,
    #[serde(skip)]
    pub(super) in_flight: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PeerRow {
    pub addr: String,
    pub country: Option<String>,
    pub name: Option<String>,
    pub client: Option<String>,
    pub state: String,
    pub connection: Option<String>,
    pub downloaded: u64,
    pub uploaded: u64,
    pub errors: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub index: usize,
    pub name: String,
    pub length: u64,
    pub included: bool,
    pub progress: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PiecesInfo {
    pub count: u32,
    pub have: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct InfoTab {
    pub info_hash: String,
    pub name: String,
    pub total: u64,
    pub piece_length: Option<u64>,
    pub pieces: u32,
    pub private: bool,
    pub comment: Option<String>,
    pub created_by: Option<String>,
    pub creation_date: Option<i64>,
    pub save_path: String,
    pub magnet: String,
    pub trackers: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TorrentDetails {
    pub ssl: Option<bool>,
    pub web_seeds: Vec<String>,
    pub info: InfoTab,
    pub files: Vec<FileRow>,
    pub peers: Vec<PeerRow>,
    pub pieces: Option<PiecesInfo>,
    pub sources: Vec<SourceRow>,
    pub state: String,
    pub error: Option<String>,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub uploaded: u64,
    pub progress: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatus {
    pub running: bool,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub peers: u64,
    pub dht_enabled: bool,
    pub dht_nodes: Option<usize>,
    pub listen_port: Option<u16>,
    pub warning: Option<String>,
}

pub(crate) fn announce_id(hash: &str) -> Option<librqbit_core::hash_id::Id20> {
    use std::str::FromStr;
    librqbit_core::hash_id::Id20::from_str(hash).ok()
}

pub(super) fn hex_hash(hash: &str) -> Option<[u8; 20]> {
    let raw = hex::decode(hash).ok()?;
    raw.try_into().ok()
}

pub(super) fn urlencode(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

impl TorrentEngine {
    pub(super) fn trackers_of(
        &self,
        hash: &str,
        meta: &trackers::TorrentMetaInfo,
        extra: &[String],
    ) -> Vec<String> {
        let mut tr = meta.trackers.clone();
        tr.extend(extra.iter().cloned());
        tr.extend(self.config.trackers.iter().cloned());
        trackers::dedup(&mut tr);
        if let Some(raw) = hex_hash(hash) {
            tr.retain(|t| {
                trackers::is_i2p(t)
                    || url::Url::parse(t.trim())
                        .map_or(true, |u| librqbit::i2p_allows_tracker(&raw, &u))
            });
        }
        let removed = self.removed.lock();
        if let Some(gone) = removed.get(&hash.to_ascii_lowercase()) {
            tr.retain(|t| !gone.iter().any(|g| g.trim() == t.trim()));
        }
        tr
    }

    pub fn status(&self) -> SessionStatus {
        let snap = serde_json::to_value(self.session.stats_snapshot()).unwrap_or(Value::Null);
        let count = |k: &str| {
            snap.pointer(&format!("/counters/{k}"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let (download_speed, upload_speed) =
            self.rate("", count("fetched_bytes"), count("uploaded_bytes"));
        let dht = self.session.get_dht();
        SessionStatus {
            running: true,
            download_speed,
            upload_speed,
            peers: snap
                .pointer("/peers/live")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            dht_enabled: dht.is_some(),
            dht_nodes: dht.map(|d| {
                let s = d.stats();
                s.routing_table_size + s.routing_table_size_v6
            }),
            listen_port: self.session.announce_port(),
            warning: self.warning.clone(),
        }
    }

    pub fn details(
        self: &Arc<Self>,
        hash: &str,
        extra_trackers: &[String],
    ) -> Result<TorrentDetails> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let id = TorrentIdOrHash::parse(hash)?;
        let stats = h.stats();
        let snap = self.snapshot_with_rate(hash, &stats);

        let meta = h.metadata.load_full();
        let tmeta = meta
            .as_ref()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .unwrap_or_default();
        let tr = self.trackers_of(hash, &tmeta, extra_trackers);

        let only = h.only_files();
        let renamed = crate::torrent_paths::renames_of(hash);
        let files: Vec<FileRow> = meta
            .as_ref()
            .map(|m| {
                m.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(i, d)| FileRow {
                        index: i,
                        name: renamed
                            .get(&i)
                            .cloned()
                            .unwrap_or_else(|| d.filename.to_string()),
                        length: d.len,
                        included: only.as_ref().map(|o| o.contains(&i)).unwrap_or(true),
                        progress: stats.file_progress.get(i).copied().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let peers = self
            .api
            .api_peer_stats(
                id,
                serde_json::from_value(serde_json::json!({ "state": "live" }))?,
            )
            .ok()
            .and_then(|p| serde_json::to_value(p).ok())
            .map(|v| parse_peers(&v))
            .unwrap_or_default();

        let pieces = self
            .api
            .api_dump_haves(id)
            .ok()
            .map(|(bf, count)| PiecesInfo {
                count,
                have: base64::engine::general_purpose::STANDARD.encode(bf.as_raw_slice()),
            });

        let name = h.name().unwrap_or_else(|| hash.to_string());
        let mut magnet = format!("magnet:?xt=urn:btih:{hash}&dn={}", urlencode(&name));
        for t in &tr {
            magnet.push_str("&tr=");
            magnet.push_str(&urlencode(t));
        }
        let info = InfoTab {
            info_hash: hash.to_string(),
            name,
            total: stats.total_bytes,
            piece_length: tmeta.piece_length,
            pieces: meta
                .as_ref()
                .map(|m| m.info.lengths().total_pieces())
                .unwrap_or(0),
            private: tmeta.private,
            comment: tmeta.comment.clone(),
            created_by: tmeta.created_by.clone(),
            creation_date: tmeta.creation_date,
            save_path: self
                .api
                .api_torrent_details(id)
                .map(|d| d.output_folder)
                .unwrap_or_default(),
            magnet,
            trackers: tr.clone(),
        };

        Ok(TorrentDetails {
            ssl: crate::torrent_ssl::state(hash),
            web_seeds: Vec::new(),
            sources: self.sources(hash, &tr, tmeta.private, snap.peers),
            info,
            files,
            peers,
            pieces,
            state: snap.state,
            error: snap.error,
            download_speed: snap.download_speed,
            upload_speed: snap.upload_speed,
            uploaded: snap.uploaded,
            progress: snap.progress,
        })
    }

    pub(super) fn webtorrent_works(&self) -> bool {
        self.config.webtorrent
            && self.config.proxy.trim().is_empty()
            && self.config.bind_interface.trim().is_empty()
    }

    pub(super) fn sources(
        self: &Arc<Self>,
        hash: &str,
        tracker_urls: &[String],
        private: bool,
        peers: u32,
    ) -> Vec<SourceRow> {
        let now = now_ms();
        let mut to_scrape = Vec::new();
        let announces: HashMap<String, u64> = announce_id(hash)
            .map(|id| librqbit_tracker_comms::next_announces(&id))
            .unwrap_or_default()
            .into_iter()
            .map(|(url, d)| (url, d.as_secs()))
            .collect();
        let rows: Vec<SourceRow> = {
            let mut all = self.sources.lock();
            let map = all.entry(hash.to_string()).or_default();
            map.retain(|k, _| tracker_urls.contains(k));
            tracker_urls
                .iter()
                .map(|t| {
                    let row = map.entry(t.clone()).or_insert_with(|| SourceRow {
                        kind: "tracker".into(),
                        details: t.clone(),
                        status: if self.config.disable_trackers
                            || (self.config.proxy_only
                                && t.to_ascii_lowercase().starts_with("udp:"))
                        {
                            "Disabled".into()
                        } else if trackers::is_i2p(t) {
                            "I2P".into()
                        } else if trackers::is_web(t) {
                            if self.webtorrent_works() {
                                "WebTorrent".into()
                            } else {
                                "Disabled".into()
                            }
                        } else if self.config.scrape {
                            "Scraping…".into()
                        } else {
                            "Scrape disabled".into()
                        },
                        interval: Some(SCRAPE_INTERVAL_SECS),
                        ..Default::default()
                    });
                    if self.config.scrape
                        && !self.config.disable_trackers
                        && !trackers::is_i2p(t)
                        && !trackers::is_web(t)
                        && !row.in_flight
                        && row.next_at <= now
                    {
                        row.in_flight = true;
                        to_scrape.push(t.clone());
                    }
                    let mut out = row.clone();
                    out.next = (row.next_at > now).then_some(((row.next_at - now) / 1000) as u64);
                    let key = reqwest::Url::parse(t)
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| t.clone());
                    if let Some(secs) = announces.get(&key).or_else(|| announces.get(t)) {
                        out.next = Some(*secs);
                    }
                    out
                })
                .collect()
        };
        for t in to_scrape {
            let this = self.clone();
            let hash = hash.to_string();
            tokio::spawn(async move {
                let result = match hex_hash(&hash) {
                    Some(raw) => trackers::scrape(&this.client, &t, &raw).await,
                    None => Err(anyhow!("invalid info hash")),
                };
                this.store_scrape(&hash, &t, result);
            });
        }
        let mut rows = rows;
        let hidden = crate::torrent_i2p::is_hidden(hash);
        let dht = self.session.get_dht();
        rows.push(SourceRow {
            kind: "dht".into(),
            details: "Mainline DHT".into(),
            status: if hidden {
                "Disabled (I2P torrent)".into()
            } else if private {
                "Disabled (private torrent)".into()
            } else {
                match dht {
                    Some(d) => {
                        let s = d.stats();
                        format!(
                            "Online · {} nodes",
                            s.routing_table_size + s.routing_table_size_v6
                        )
                    }
                    None => "Disabled".into(),
                }
            },
            ..Default::default()
        });
        rows.push(SourceRow {
            kind: "lsd".into(),
            details: "Local Service Discovery".into(),
            status: if self.config.lsd && !private && !hidden {
                "Enabled".into()
            } else {
                "Disabled".into()
            },
            ..Default::default()
        });
        rows.push(SourceRow {
            kind: "incoming".into(),
            details: match self.session.announce_port() {
                Some(p) => format!("Listening on port {p}"),
                None => "Not listening".into(),
            },
            status: if self.config.upnp {
                "UPnP enabled".into()
            } else {
                "UPnP disabled".into()
            },
            peers: Some(peers),
            ..Default::default()
        });
        rows.extend(self.web_source_rows(hash));
        rows
    }

    pub fn locate_trackers(self: &Arc<Self>, hash: &str) {
        if self.config.disable_trackers
            || !self.config.proxy.trim().is_empty()
            || !self.config.bind_interface.trim().is_empty()
            || crate::torrent_i2p::is_hidden(hash)
        {
            return;
        }
        let now = now_ms();
        let due: Vec<String> = {
            let mut all = self.sources.lock();
            let Some(rows) = all.get_mut(hash) else {
                return;
            };
            rows.iter_mut()
                .filter(|(url, row)| row.located_at <= now && !trackers::is_i2p(url))
                .map(|(url, row)| {
                    row.located_at = now + LOCATE_INTERVAL_MS;
                    url.clone()
                })
                .collect()
        };
        if due.is_empty() {
            return;
        }
        let this = self.clone();
        let hash = hash.to_string();
        tokio::spawn(async move {
            use futures_util::StreamExt;
            futures_util::stream::iter(due)
                .for_each_concurrent(LOCATED_AT_ONCE, |url| {
                    let (this, hash) = (&this, &hash);
                    async move {
                        let found = trackers::locate(&url).await;
                        let country = match found {
                            Some((ip, _)) => crate::geoip::country_when_ready(ip).await,
                            None => None,
                        };
                        let mut all = this.sources.lock();
                        let row = all.get_mut(hash).and_then(|m| m.get_mut(&url));
                        if let Some(row) = row {
                            row.ip = found.map(|(ip, _)| ip.to_string());
                            row.ms = found.and_then(|(_, ms)| ms);
                            row.country = country;
                        }
                    }
                })
                .await;
        });
    }

    pub(super) fn store_scrape(&self, hash: &str, tracker: &str, result: Result<ScrapeStats>) {
        let mut all = self.sources.lock();
        let Some(row) = all.get_mut(hash).and_then(|m| m.get_mut(tracker)) else {
            return;
        };
        row.in_flight = false;
        match result {
            Ok(s) => {
                row.status = "OK".into();
                row.error = None;
                row.seeds = Some(s.seeds);
                row.leechers = Some(s.leechers);
                row.completed = Some(s.completed);
                row.peers = Some(s.seeds + s.leechers);
                row.next_at = now_ms() + (SCRAPE_INTERVAL_SECS * 1000) as i64;
            }
            Err(e) => {
                row.status = "No statistics from this tracker".into();
                row.error = Some(format!("{e:#}"));
                row.next_at = now_ms() + (SCRAPE_INTERVAL_SECS * 2000) as i64;
            }
        }
    }
}
