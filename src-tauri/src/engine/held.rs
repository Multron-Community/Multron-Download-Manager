use super::*;

pub(super) const HOLD_FOR: Duration = Duration::from_secs(300);
pub(super) const HOLD_AT_MOST: usize = 4;

pub(super) struct Held {
    pub(super) urls: [String; 2],
    pub(super) at: Instant,
    pub(super) alive: Arc<std::sync::atomic::AtomicBool>,
    pub(super) info: ProbeResult,
    pub(super) resp: reqwest::Response,
}

impl Held {
    pub(super) fn usable(&self) -> bool {
        self.at.elapsed() < HOLD_FOR && self.alive.load(Ordering::Relaxed)
    }
}

pub(super) struct Alive(pub(super) Arc<std::sync::atomic::AtomicBool>);

impl Drop for Alive {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

pub(super) static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

pub(super) fn hold(url: &str, info: &ProbeResult, resp: reqwest::Response) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let guard = Alive(alive.clone());
    rt.spawn(async move {
        let _guard = guard;
        tokio::time::sleep(HOLD_FOR + Duration::from_secs(1)).await;
        HELD.lock().retain(Held::usable);
    });
    let mut held = HELD.lock();
    held.retain(Held::usable);
    if held.len() >= HOLD_AT_MOST {
        held.remove(0);
    }
    held.push(Held {
        urls: [url.to_string(), info.final_url.clone()],
        at: Instant::now(),
        alive,
        info: info.clone(),
        resp,
    });
}

pub(super) fn held_info(url: &str) -> Option<ProbeResult> {
    let mut held = HELD.lock();
    held.retain(Held::usable);
    held.iter()
        .find(|h| h.urls.iter().any(|u| u == url))
        .map(|h| h.info.clone())
}

pub fn let_go(url: &str) {
    HELD.lock().retain(|h| h.urls.iter().all(|u| u != url));
}

pub(super) fn take_held(url: &str) -> Option<reqwest::Response> {
    let mut held = HELD.lock();
    held.retain(Held::usable);
    let i = held.iter().position(|h| h.urls.iter().any(|u| u == url))?;
    Some(held.remove(i).resp)
}
