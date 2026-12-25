use super::*;

pub(super) const PUBLIC_TRACKERS_FILE: &str = "public-trackers.txt";
pub(super) const LISTED_TRACKERS_FILE: &str = "listed-trackers.txt";
pub(super) const PUBLIC_TRACKERS_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
pub(super) const LIST_RETRY_AFTER: [Duration; 3] = [
    Duration::from_secs(20),
    Duration::from_secs(120),
    Duration::from_secs(900),
];
pub(super) const FIRST_TRACKERS: [&str; 5] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
];
pub(super) const ENOUGH_TRACKERS: usize = 5;

pub(super) async fn refresh_public_trackers(
    client: &reqwest::Client,
    measure: bool,
    parallel: u32,
) -> Result<Vec<String>> {
    if measure {
        match trackers::find_fastest(client, parallel).await {
            Ok(found) if found.fastest.len() >= ENOUGH_TRACKERS => {
                tracing::info!(
                    "{} of {} public trackers answered",
                    found.answered,
                    found.checked
                );
                return Ok(found.fastest.into_iter().map(|t| t.url).collect());
            }
            Ok(_) => {}
            Err(e) => return Err(e),
        }
    }
    trackers::fetch_public_trackers(client).await
}

pub(super) fn load_public_trackers(
    cfg: &EngineConfig,
    client: &reqwest::Client,
    into: Arc<Mutex<Vec<String>>>,
) {
    let file = cfg.state_dir.join(PUBLIC_TRACKERS_FILE);
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < PUBLIC_TRACKERS_MAX_AGE);
    if let Ok(text) = std::fs::read_to_string(&file) {
        *into.lock() = trackers::parse_list(&text);
    }
    if into.lock().is_empty() {
        *into.lock() = FIRST_TRACKERS.map(String::from).to_vec();
    }
    if fresh {
        return;
    }
    let client = client.clone();
    let measure = cfg.proxy.trim().is_empty() && cfg.bind_interface.trim().is_empty();
    let parallel = cfg.tracker_parallel;
    tokio::spawn(async move {
        for wait in LIST_RETRY_AFTER.map(Some).into_iter().chain([None]) {
            match refresh_public_trackers(&client, measure, parallel).await {
                Ok(list) if !list.is_empty() => {
                    let _ = std::fs::write(&file, list.join("\n"));
                    *into.lock() = list;
                    return;
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("could not refresh the public tracker list: {e:#}"),
            }
            let Some(wait) = wait else { return };
            tokio::time::sleep(wait).await;
        }
    });
}

pub(super) fn load_listed_trackers(
    cfg: &EngineConfig,
    client: &reqwest::Client,
    into: &Arc<Mutex<Vec<String>>>,
) {
    let file = cfg.state_dir.join(LISTED_TRACKERS_FILE);
    let url = cfg.tracker_url.trim().to_string();
    if let Ok(text) = std::fs::read_to_string(&file) {
        if text.lines().next() == Some(url.as_str()) {
            *into.lock() = trackers::parse_list(text.split_once('\n').map_or("", |(_, l)| l));
        }
    }
    let client = client.clone();
    let into = Arc::downgrade(into);
    tokio::spawn(async move {
        loop {
            let wait = match trackers::fetch_list(&client, &url).await {
                Ok(list) => {
                    let Some(into) = into.upgrade() else { return };
                    let _ = std::fs::write(&file, format!("{url}\n{}", list.join("\n")));
                    *into.lock() = list;
                    PUBLIC_TRACKERS_MAX_AGE
                }
                Err(e) => {
                    tracing::warn!("could not read the tracker list {url}: {e:#}");
                    Duration::from_secs(1800)
                }
            };
            if into.strong_count() == 0 {
                return;
            }
            tokio::time::sleep(wait).await;
        }
    });
}

impl TorrentEngine {
    pub(super) fn public_for(&self, private: bool) -> Vec<String> {
        if private || self.config.disable_trackers {
            return Vec::new();
        }
        let mut all = self.public.lock().clone();
        all.extend(self.listed.lock().iter().cloned());
        trackers::dedup(&mut all);
        all
    }
}
