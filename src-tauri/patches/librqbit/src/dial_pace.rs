use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tokio::sync::Notify;

const AT_ONCE: f64 = 100.0;
const MOST_OWED: f64 = 50.0;
const DIAL_ENDS: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(crate) struct DialPace {
    left: Mutex<(f64, Instant)>,
    dialing: Mutex<HashMap<SocketAddr, Instant>>,
    answer: Notify,
}

impl Default for DialPace {
    fn default() -> Self {
        Self {
            left: Mutex::new((AT_ONCE, Instant::now())),
            dialing: Default::default(),
            answer: Notify::new(),
        }
    }
}

pub(crate) fn is_local(addr: &SocketAddr) -> bool {
    match addr.ip().to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

impl DialPace {
    fn take(&self, now: Instant) -> Result<(), Duration> {
        let mut left = self.left.lock();
        let passed = now.saturating_duration_since(left.1).as_secs_f64();
        let per_sec = crate::tuning::dials_per_second();
        left.0 = (left.0 + passed * per_sec).min(AT_ONCE);
        left.1 = now;
        if left.0 >= 1.0 {
            left.0 -= 1.0;
            return Ok(());
        }
        Err(Duration::from_secs_f64((1.0 - left.0) / per_sec))
    }

    pub async fn wait(&self) {
        loop {
            let answer = self.answer.notified();
            match self.take(Instant::now()) {
                Ok(()) => return,
                Err(after) => tokio::select! {
                    _ = tokio::time::sleep(after) => {}
                    _ = answer => {}
                },
            }
        }
    }

    pub fn began(&self, addr: SocketAddr) {
        let now = Instant::now();
        let mut dialing = self.dialing.lock();
        if dialing.len() >= 1000 {
            dialing.retain(|_, at| now.saturating_duration_since(*at) < DIAL_ENDS);
        }
        dialing.insert(addr, now);
    }

    pub fn spent(&self) {
        let mut left = self.left.lock();
        left.0 = (left.0 - 1.0).max(-MOST_OWED);
    }

    pub fn began_at_once(&self, addr: SocketAddr) {
        self.spent();
        self.began(addr);
    }

    pub fn answered(&self, addr: &SocketAddr) {
        if self.dialing.lock().remove(addr).is_none() {
            return;
        }
        {
            let mut left = self.left.lock();
            left.0 = (left.0 + 1.0).min(AT_ONCE);
        }
        self.answer.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(pace: &DialPace, at: Instant) -> usize {
        std::iter::repeat_with(|| pace.take(at))
            .take_while(|r| r.is_ok())
            .count()
    }

    #[test]
    fn silent_peers_are_dialed_at_a_steady_pace() {
        let pace = DialPace::default();
        let start = Instant::now();
        assert_eq!(taken(&pace, start), AT_ONCE as usize);
        assert_eq!(taken(&pace, start + Duration::from_secs(10)), 30);
        let later = start + Duration::from_secs(3600);
        assert_eq!(taken(&pace, later), AT_ONCE as usize);
    }

    #[test]
    fn a_peer_that_answers_gives_its_turn_back() {
        let pace = DialPace::default();
        let start = Instant::now();
        taken(&pace, start);
        for n in 0..40 {
            let addr = SocketAddr::from(([198, 51, 100, 1], 1000 + n));
            pace.began(addr);
            pace.answered(&addr);
            pace.answered(&addr);
        }
        assert_eq!(taken(&pace, start), 40);
    }

    #[test]
    fn known_peers_use_turns_too() {
        let pace = DialPace::default();
        let start = Instant::now();
        taken(&pace, start);
        for n in 0..30 {
            pace.began_at_once(SocketAddr::from(([198, 51, 100, 1], 1000 + n)));
        }
        assert_eq!(taken(&pace, start + Duration::from_secs(10)), 0);
        pace.answered(&SocketAddr::from(([198, 51, 100, 1], 1000)));
        assert_eq!(taken(&pace, start + Duration::from_secs(10)), 1);
    }

    #[tokio::test]
    async fn waiting_ends_as_soon_as_somebody_answers() {
        let pace = DialPace::default();
        while pace.take(Instant::now()).is_ok() {}
        let addr = SocketAddr::from(([198, 51, 100, 1], 1000));
        pace.began(addr);
        pace.answered(&addr);
        tokio::time::timeout(Duration::from_millis(60), pace.wait())
            .await
            .unwrap();
    }

    #[test]
    fn the_own_network_is_known() {
        for (addr, local) in [
            ("127.0.0.1:1", true),
            ("192.168.1.4:1", true),
            ("[::ffff:10.0.0.1]:1", true),
            ("[fd00::1]:1", true),
            ("1.1.1.1:1", false),
            ("[2606:4700::1]:1", false),
        ] {
            assert_eq!(is_local(&addr.parse().unwrap()), local, "{addr}");
        }
    }
}
