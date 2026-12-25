use super::*;

pub struct SpreadResolver {
    pub(super) turn: std::sync::atomic::AtomicUsize,
    pub(super) spread: bool,
    pub(super) servers: Arc<Vec<std::net::IpAddr>>,
    pub(super) guard: Option<Arc<crate::home_guard::HomeGuard>>,
}

impl Default for SpreadResolver {
    fn default() -> Self {
        Self::new(true, Vec::new())
    }
}

impl SpreadResolver {
    pub fn new(spread: bool, servers: Vec<std::net::IpAddr>) -> Self {
        Self {
            turn: std::sync::atomic::AtomicUsize::new(0),
            spread,
            servers: Arc::new(servers),
            guard: None,
        }
    }

    pub fn guarded(mut self, guard: Option<Arc<crate::home_guard::HomeGuard>>) -> Self {
        self.guard = guard;
        self
    }
}

impl reqwest::dns::Resolve for SpreadResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        let host = name.as_str().to_string();
        let spread_on = self.spread;
        let servers = self.servers.clone();
        let guard = self.guard.clone();
        Box::pin(async move {
            let mut addrs = crate::net::lookup(&host, &servers)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            if let Some(guard) = guard {
                guard.found(&host, &addrs)?;
            }
            if spread_on {
                spread(&mut addrs, turn);
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(super) fn spread(addrs: &mut [std::net::SocketAddr], turn: usize) {
    let Some(first) = addrs.first().map(|a| a.is_ipv4()) else {
        return;
    };
    let same = addrs.iter().take_while(|a| a.is_ipv4() == first).count();
    if same > 1 {
        addrs[..same].rotate_left(turn % same);
    }
}
