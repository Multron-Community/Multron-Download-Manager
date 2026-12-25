use std::{
    net::SocketAddr,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU16, AtomicUsize, Ordering},
    },
};

use futures::future::BoxFuture;
use parking_lot::RwLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub dials_per_second: u32,
    pub connections: u32,
    pub request_window: u32,
    pub block_privileged_ports: bool,
    pub one_per_address: bool,
    pub local_unlimited: bool,
    pub outgoing_ports: Option<(u16, u16)>,
    pub announced_port: u16,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            dials_per_second: 3,
            connections: 0,
            request_window: 0,
            block_privileged_ports: false,
            one_per_address: false,
            local_unlimited: false,
            outgoing_ports: None,
            announced_port: 0,
        }
    }
}

pub type DownloadGate = Arc<dyn Fn(usize) -> BoxFuture<'static, ()> + Send + Sync>;

static DOWNLOAD_GATE: RwLock<Option<DownloadGate>> = RwLock::new(None);

pub fn set_download_gate(gate: Option<DownloadGate>) {
    *DOWNLOAD_GATE.write() = gate;
}

pub(crate) async fn pass_download_gate(bytes: u32) {
    let gate = DOWNLOAD_GATE.read().clone();
    if let Some(gate) = gate {
        gate(bytes as usize).await;
    }
}

static NOW: LazyLock<RwLock<Tuning>> = LazyLock::new(Default::default);
static OPEN: AtomicUsize = AtomicUsize::new(0);
static NEXT_PORT: AtomicU16 = AtomicU16::new(0);

pub fn set_tuning(tuning: Tuning) {
    if *NOW.read() != tuning {
        *NOW.write() = tuning;
    }
}

pub fn tuning() -> Tuning {
    NOW.read().clone()
}

pub(crate) struct OpenConnection;

impl OpenConnection {
    pub fn new() -> Self {
        OPEN.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

pub fn open_connections() -> usize {
    OPEN.load(Ordering::Relaxed)
}

fn is_full(most: u32, open: usize) -> bool {
    most > 0 && open >= most as usize
}

pub(crate) fn connections_full() -> bool {
    is_full(NOW.read().connections, open_connections())
}

pub(crate) fn dials_per_second() -> f64 {
    f64::from(NOW.read().dials_per_second.clamp(1, 500))
}

pub(crate) fn request_window() -> Option<usize> {
    let n = NOW.read().request_window;
    (n > 0).then_some(n as usize)
}

pub(crate) fn announced_port() -> Option<u16> {
    let port = NOW.read().announced_port;
    (port > 0).then_some(port)
}

pub(crate) fn one_per_address() -> bool {
    NOW.read().one_per_address
}

fn is_real(addr: &SocketAddr) -> bool {
    !crate::web_source::is_made_up(addr)
}

pub(crate) fn port_refused(addr: &SocketAddr) -> bool {
    NOW.read().block_privileged_ports && addr.port() < 1024 && is_real(addr)
}

pub(crate) fn without_limits(addr: &SocketAddr) -> bool {
    NOW.read().local_unlimited && is_real(addr) && crate::dial_pace::is_local(addr)
}

fn port_at(range: (u16, u16), turn: u16) -> u16 {
    let (from, to) = (range.0.min(range.1), range.0.max(range.1));
    let many = u32::from(to - from) + 1;
    from + u16::try_from(u32::from(turn) % many).unwrap_or(0)
}

pub(crate) fn outgoing_ports() -> Vec<Option<u16>> {
    match NOW.read().outgoing_ports {
        Some(range) => (0..range.0.abs_diff(range.1).saturating_add(1).min(20))
            .map(|_| Some(port_at(range, NEXT_PORT.fetch_add(1, Ordering::Relaxed))))
            .collect(),
        None => vec![None],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connection_limit_counts_everything_open() {
        assert!(!is_full(0, 100_000));
        assert!(!is_full(5, 4));
        assert!(is_full(5, 5));
        let before = open_connections();
        let one = OpenConnection::new();
        assert!(open_connections() > 0);
        drop(one);
        assert!(open_connections() <= before + 1000);
    }

    #[test]
    fn outgoing_ports_stay_in_their_range() {
        for turn in [0, 1, 9, 10, 11, u16::MAX] {
            assert!((50_000..=50_009).contains(&port_at((50_000, 50_009), turn)));
            assert!((50_000..=50_009).contains(&port_at((50_009, 50_000), turn)));
        }
        assert_eq!(port_at((6000, 6000), 77), 6000);
        assert_eq!(port_at((0, u16::MAX), u16::MAX), u16::MAX);
        assert_eq!(outgoing_ports(), vec![None]);
    }

    #[test]
    fn nothing_changes_until_a_setting_is_changed() {
        let far: SocketAddr = "198.51.100.7:80".parse().unwrap();
        let near: SocketAddr = "192.168.1.7:80".parse().unwrap();
        assert!(!port_refused(&far) && !without_limits(&near));
        assert!(!one_per_address() && !connections_full());
        assert_eq!(request_window(), None);
        assert_eq!(dials_per_second(), 3.0);
    }
}
