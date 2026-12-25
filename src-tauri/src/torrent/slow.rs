use super::*;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SlowReason {
    I2p,
    Certificate,
    Limit,
    UploadLimit,
    PeerLimit,
    TrackersOff,
    Trackers,
    DhtOff,
    NoSeeds,
    Few,
}

pub struct SlowFacts {
    pub speed: u64,
    pub peers: u32,
    pub limit: Option<u64>,
    pub upload_limit: Option<u64>,
    pub peer_limit: u32,
    pub trackers_off: bool,
    pub no_trackers: bool,
    pub silent_trackers: bool,
    pub dht_off: bool,
    pub seeds: Option<u32>,
}

pub(super) const FEW_PEERS: u32 = 5;
pub(super) const LOW_PEER_LIMIT: u32 = 30;
pub(super) const LOW_UPLOAD: u64 = 10 * 1024;

pub fn slow_reason(f: &SlowFacts) -> SlowReason {
    if f.limit.is_some_and(|l| f.speed * 10 >= l * 7) {
        return SlowReason::Limit;
    }
    if f.peers < FEW_PEERS {
        if f.trackers_off {
            return SlowReason::TrackersOff;
        }
        if f.no_trackers || f.silent_trackers {
            return SlowReason::Trackers;
        }
        if f.dht_off {
            return SlowReason::DhtOff;
        }
        if f.seeds == Some(0) {
            return SlowReason::NoSeeds;
        }
    }
    if f.peer_limit <= LOW_PEER_LIMIT && f.peers + 2 >= f.peer_limit {
        return SlowReason::PeerLimit;
    }
    if f.upload_limit.is_some_and(|l| l < LOW_UPLOAD) {
        return SlowReason::UploadLimit;
    }
    SlowReason::Few
}

impl TorrentEngine {
    pub fn slow_reason(
        self: &Arc<Self>,
        hash: &str,
        extra: &[String],
        snap: &Snapshot,
    ) -> Option<SlowReason> {
        let h = self.handle(hash)?;
        let live = h.live()?;
        if crate::torrent_ssl::state(hash) == Some(false) {
            return Some(SlowReason::Certificate);
        }
        if crate::torrent_i2p::is_hidden(hash) && !librqbit::i2p_status().running {
            return Some(SlowReason::I2p);
        }
        let meta = h
            .metadata
            .load_full()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .unwrap_or_default();
        let urls = self.trackers_of(hash, &meta, extra);
        let rows = self.sources(hash, &urls, meta.private, snap.peers);
        let tracker_rows: Vec<&SourceRow> = rows.iter().filter(|r| r.kind == "tracker").collect();
        let limit = [
            self.session.ratelimits.get_download_bps(),
            live.ratelimits().get_download_bps(),
        ]
        .into_iter()
        .flatten()
        .map(|l| l.get() as u64)
        .min();
        Some(slow_reason(&SlowFacts {
            speed: snap.download_speed,
            peers: snap.peers,
            limit,
            upload_limit: self
                .session
                .ratelimits
                .get_upload_bps()
                .map(|l| l.get() as u64),
            peer_limit: self.config.peer_limit,
            trackers_off: self.config.disable_trackers,
            no_trackers: urls.is_empty() && self.public_for(meta.private).is_empty(),
            silent_trackers: !tracker_rows.is_empty()
                && tracker_rows.iter().all(|r| r.error.is_some()),
            dht_off: !self.config.dht && !meta.private,
            seeds: tracker_rows.iter().filter_map(|r| r.seeds).max(),
        }))
    }
}
