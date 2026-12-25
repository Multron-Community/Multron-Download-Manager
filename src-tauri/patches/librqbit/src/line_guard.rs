use std::{
    collections::HashMap,
    num::NonZeroU32,
    pin::Pin,
    sync::{
        Arc, LazyLock, Once,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use parking_lot::Mutex;

use metrics::{Counter, Gauge, Histogram, Key, KeyName, Metadata, SharedString, Unit};
use tokio::{io::AsyncWrite, net::TcpStream, net::tcp::OwnedWriteHalf};

const LOOK_EVERY: Duration = Duration::from_millis(500);
const WINDOW_SECS: f64 = 2.0;
const IDLE_SECS: f64 = 10.0;
const ENOUGH_BYTES: u64 = 96 * 1024;
const LOSSY: f64 = 0.025;
const KEEP: f64 = 0.85;
const NEAR_FULL: f64 = 0.9;
const LEAST_BPS: f64 = 24.0 * 1024.0;
const LOSSY_WINDOWS_AT_FIRST: u32 = 3;
const LONGEST_DRAIN_SECS: f64 = 15.0;
const PEER_ENOUGH_BYTES: u64 = 24 * 1024;
const PEERS_TO_COMPARE: usize = 3;
const BEST_PEERS: f64 = 0.2;
const HEAVY: f64 = 0.08;
const HEAVY_WINDOWS: u32 = 3;
const USUAL_FOLLOWS: f64 = 0.1;
const FIRST_WAIT: f64 = 30.0;
const LONGEST_WAIT: f64 = 240.0;
const USED: f64 = 0.9;
const TRY_FASTER: f64 = 1.25;
const GOT_FASTER: f64 = 0.92;
const TRY_WINDOWS: u32 = 2;
const CLEARLY: f64 = 0.06;
const SLIGHTLY: f64 = 0.015;
const SLIGHTLY_LESS: f64 = 0.95;
const TOO_MUCH: f64 = 0.045;
const ABOVE_CAP: f64 = 1.08;
const OLD_LOOK: Duration = Duration::from_secs(3);
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
static WAITING_BYTES: i32 = 128 * 1024;

static TCP_SENT: AtomicU64 = AtomicU64::new(0);
static TCP_RESENT: AtomicU64 = AtomicU64::new(0);
static TCP_LOOKS: AtomicU64 = AtomicU64::new(0);
static TCP_LOSSY_LOOKS: AtomicU64 = AtomicU64::new(0);
static NEXT_PEER: AtomicU64 = AtomicU64::new(0);
static PEERS: Mutex<Vec<(u64, u64, u64)>> = Mutex::new(Vec::new());
static UTP_SENT: LazyLock<Arc<AtomicU64>> = LazyLock::new(Default::default);
static UTP_RESENT: LazyLock<Arc<AtomicU64>> = LazyLock::new(Default::default);

struct UtpRecorder;

impl metrics::Recorder for UtpRecorder {
    fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

    fn register_counter(&self, key: &Key, _: &Metadata<'_>) -> Counter {
        match key.name() {
            "utp_sent_bytes" => Counter::from_arc(UTP_SENT.clone()),
            "utp_retransmitted_bytes" => Counter::from_arc(UTP_RESENT.clone()),
            _ => Counter::noop(),
        }
    }

    fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
        Gauge::noop()
    }

    fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
        Histogram::noop()
    }
}

pub(crate) fn count_utp() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if metrics::set_global_recorder(UtpRecorder).is_err() {
            tracing::debug!("another metrics recorder is set, uTP resends are not counted");
        }
    });
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sent {
    pub bytes: u64,
    pub resent: u64,
    pub looks: u64,
    pub lossy_looks: u64,
    pub peers: Vec<(u64, u64, u64)>,
}

impl Sent {
    fn add(&mut self, o: Sent) {
        self.bytes += o.bytes;
        self.resent += o.resent;
        self.looks += o.looks;
        self.lossy_looks += o.lossy_looks;
        self.peers.extend(o.peers);
    }

    fn loss(&self) -> f64 {
        self.resent as f64 / self.bytes.max(1) as f64
    }

    fn line_loss(&self) -> Option<f64> {
        let mut by_peer: HashMap<u64, (u64, u64)> = HashMap::new();
        for (id, bytes, resent) in &self.peers {
            let p = by_peer.entry(*id).or_default();
            p.0 += bytes;
            p.1 += resent;
        }
        let mut peers: Vec<(f64, u64)> = by_peer
            .into_values()
            .filter(|p| p.0 >= PEER_ENOUGH_BYTES)
            .map(|(bytes, resent)| (resent as f64 / bytes as f64, bytes))
            .collect();
        if peers.len() < PEERS_TO_COMPARE {
            return None;
        }
        peers.sort_by(|a, b| a.0.total_cmp(&b.0));
        let part = peers.iter().map(|p| p.1).sum::<u64>() as f64 * BEST_PEERS;
        let mut seen = 0.0;
        peers.iter().find_map(|(loss, bytes)| {
            seen += *bytes as f64;
            (seen >= part).then_some(*loss)
        })
    }
}

fn is_lossy(bytes: u64, resent: u64) -> bool {
    bytes > 0 && resent as f64 >= bytes as f64 * LOSSY
}

#[derive(Default)]
pub(crate) struct SentReader {
    tcp: Sent,
    utp: (u64, u64),
}

impl SentReader {
    pub fn new() -> Self {
        let mut r = Self::default();
        r.since_last();
        r
    }

    pub fn since_last(&mut self) -> Sent {
        let tcp = Sent {
            bytes: TCP_SENT.load(Relaxed),
            resent: TCP_RESENT.load(Relaxed),
            looks: TCP_LOOKS.load(Relaxed),
            lossy_looks: TCP_LOSSY_LOOKS.load(Relaxed),
            peers: Vec::new(),
        };
        let resent = UTP_RESENT.load(Relaxed);
        let utp = (UTP_SENT.load(Relaxed) + resent, resent);
        let mut out = Sent {
            bytes: tcp.bytes - self.tcp.bytes,
            resent: tcp.resent - self.tcp.resent,
            looks: tcp.looks - self.tcp.looks,
            lossy_looks: tcp.lossy_looks - self.tcp.lossy_looks,
            peers: std::mem::take(&mut *PEERS.lock()),
        };
        let (bytes, resent) = (
            utp.0.saturating_sub(self.utp.0),
            utp.1.saturating_sub(self.utp.1),
        );
        if bytes > 0 {
            out.add(Sent {
                bytes,
                resent,
                looks: 2,
                lossy_looks: if is_lossy(bytes, resent) { 2 } else { 0 },
                peers: Vec::new(),
            });
        }
        self.tcp = tcp;
        self.utp = utp;
        out
    }
}

pub(crate) struct WatchedWriter {
    inner: OwnedWriteHalf,
    id: u64,
    seen: (u64, u64),
    look_at: Instant,
}

impl WatchedWriter {
    pub fn new(inner: OwnedWriteHalf) -> Self {
        keep_queue_short(inner.as_ref());
        Self {
            inner,
            id: NEXT_PEER.fetch_add(1, Relaxed),
            seen: (0, 0),
            look_at: Instant::now() + LOOK_EVERY,
        }
    }

    fn look(&mut self) {
        let now = Instant::now();
        if now < self.look_at {
            return;
        }
        let late = now.duration_since(self.look_at) > OLD_LOOK;
        self.look_at = now + LOOK_EVERY;
        let Some((sent, resent)) = tcp_sent(self.inner.as_ref()) else {
            return;
        };
        let bytes = sent.saturating_sub(self.seen.0);
        let again = resent.saturating_sub(self.seen.1);
        self.seen = (sent, resent);
        if bytes == 0 || late {
            return;
        }
        TCP_SENT.fetch_add(bytes, Relaxed);
        TCP_RESENT.fetch_add(again, Relaxed);
        TCP_LOOKS.fetch_add(1, Relaxed);
        PEERS.lock().push((self.id, bytes, again));
        if is_lossy(bytes, again) {
            TCP_LOSSY_LOOKS.fetch_add(1, Relaxed);
        }
    }
}

impl AsyncWrite for WatchedWriter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.look();
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        self.look();
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn keep_queue_short(stream: &TcpStream) {
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "macos")]
    const TCP_NOTSENT_LOWAT: i32 = 0x201;
    #[cfg(not(target_os = "macos"))]
    const TCP_NOTSENT_LOWAT: i32 = 25;
    let res = unsafe {
        nix::libc::setsockopt(
            stream.as_raw_fd(),
            nix::libc::IPPROTO_TCP,
            TCP_NOTSENT_LOWAT,
            (&raw const WAITING_BYTES).cast(),
            size_of::<i32>() as nix::libc::socklen_t,
        )
    };
    if res != 0 {
        tracing::debug!("could not shorten the send queue");
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn keep_queue_short(_: &TcpStream) {}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn tcp_option(
    stream: &TcpStream,
    name: i32,
    sent_at: usize,
    resent_at: usize,
) -> Option<(u64, u64)> {
    use std::os::fd::AsRawFd;
    let mut buf = [0u64; 64];
    let mut len = std::mem::size_of_val(&buf) as nix::libc::socklen_t;
    let res = unsafe {
        nix::libc::getsockopt(
            stream.as_raw_fd(),
            nix::libc::IPPROTO_TCP,
            name,
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    let whole = (sent_at.max(resent_at) + 8) as nix::libc::socklen_t;
    (res == 0 && len >= whole).then(|| (buf[sent_at / 8], buf[resent_at / 8]))
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn tcp_sent(stream: &TcpStream) -> Option<(u64, u64)> {
    tcp_option(stream, nix::libc::TCP_INFO, 200, 208)
}

#[cfg(target_os = "macos")]
fn tcp_sent(stream: &TcpStream) -> Option<(u64, u64)> {
    const TCP_CONNECTION_INFO: i32 = 0x106;
    tcp_option(stream, TCP_CONNECTION_INFO, 64, 72)
}

#[cfg(windows)]
fn tcp_sent(stream: &TcpStream) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{SIO_TCP_INFO, SOCKET, TCP_INFO_v0, WSAIoctl};
    let version = 0u32;
    let mut info = TCP_INFO_v0::default();
    let mut got = 0u32;
    let res = unsafe {
        WSAIoctl(
            SOCKET(stream.as_raw_socket() as usize),
            SIO_TCP_INFO,
            Some((&raw const version).cast()),
            size_of::<u32>() as u32,
            Some((&raw mut info).cast()),
            size_of::<TCP_INFO_v0>() as u32,
            &mut got,
            None,
            None,
        )
    };
    (res == 0 && got as usize >= size_of::<TCP_INFO_v0>())
        .then(|| (info.BytesOut, info.BytesRetrans as u64))
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    windows
)))]
fn tcp_sent(_: &TcpStream) -> Option<(u64, u64)> {
    None
}

#[derive(Debug, Clone, Copy)]
struct Try {
    from: f64,
    usual: f64,
    settled: bool,
    seen: (u64, u64, f64),
    windows: u32,
}

#[derive(Default, Debug)]
pub(crate) struct LineGuard {
    cap: Option<f64>,
    window: Sent,
    window_secs: f64,
    settling: bool,
    drain_secs: f64,
    lossy: (u32, f64),
    usual: Option<f64>,
    held_secs: f64,
    wait: f64,
    trying: Option<Try>,
}

impl LineGuard {
    pub fn cap_bps(&self) -> Option<NonZeroU32> {
        NonZeroU32::new(self.cap?.min(u32::MAX as f64) as u32)
    }

    pub fn tick(&mut self, secs: f64, sent: Sent) {
        if sent.bytes == 0 && self.window.bytes == 0 {
            return;
        }
        self.window.add(sent);
        self.window_secs += secs;
        let enough = self.window.bytes >= ENOUGH_BYTES;
        if self.window_secs < WINDOW_SECS || (!enough && self.window_secs < IDLE_SECS) {
            return;
        }
        let w = std::mem::take(&mut self.window);
        let secs = std::mem::take(&mut self.window_secs);
        if !enough {
            return;
        }
        let arrived = w.bytes.saturating_sub(w.resent) as f64 / secs;
        let Some(cap) = self.cap else {
            self.watch(&w, arrived);
            return;
        };
        if arrived > cap * ABOVE_CAP && self.drain_secs < LONGEST_DRAIN_SECS {
            self.drain_secs += secs;
            self.settling = true;
            return;
        }
        self.drain_secs = 0.0;
        if std::mem::take(&mut self.settling) {
            return;
        }
        if self.trying.is_some() {
            self.judge(&w, secs);
        } else {
            self.hold(cap, &w, secs, arrived);
        }
    }

    fn watch(&mut self, w: &Sent, arrived: f64) {
        let of_best = w.line_loss();
        let widespread = of_best.is_some() || w.lossy_looks * 3 >= w.looks;
        if !widespread || of_best.unwrap_or(w.loss()) < LOSSY {
            self.lossy = (0, 0.0);
            return;
        }
        self.lossy.0 += 1;
        if self.lossy.0 > 1 {
            self.lossy.1 += arrived;
        }
        if self.lossy.0 >= LOSSY_WINDOWS_AT_FIRST {
            let mean = self.lossy.1 / (self.lossy.0 - 1) as f64;
            self.slow_down(mean * KEEP, FIRST_WAIT);
        }
    }

    fn slow_down(&mut self, cap: f64, wait: f64) {
        self.cap = Some(cap.max(LEAST_BPS));
        self.lossy = (0, 0.0);
        self.settling = true;
        self.held_secs = 0.0;
        self.wait = wait;
    }

    fn hold(&mut self, cap: f64, w: &Sent, secs: f64, arrived: f64) {
        let loss = w.loss();
        let usual = *self.usual.get_or_insert(loss);
        if loss >= usual + HEAVY {
            self.lossy.0 += 1;
            self.lossy.1 += arrived;
            if self.lossy.0 >= HEAVY_WINDOWS {
                let mean = self.lossy.1 / self.lossy.0 as f64;
                self.slow_down(cap.min(mean) * KEEP, FIRST_WAIT);
            }
            return;
        }
        self.lossy = (0, 0.0);
        self.usual = Some(usual + (loss - usual) * USUAL_FOLLOWS);
        self.held_secs += secs;
        if self.held_secs >= self.wait && w.bytes as f64 / secs >= cap * USED {
            self.trying = Some(Try {
                from: cap,
                usual: self.usual.unwrap_or_default(),
                settled: false,
                seen: (0, 0, 0.0),
                windows: 0,
            });
            self.cap = Some(cap * TRY_FASTER);
        }
    }

    fn judge(&mut self, w: &Sent, secs: f64) {
        let Some(mut t) = self.trying.take() else {
            return;
        };
        let clearly = w.loss() >= t.usual + CLEARLY;
        if !t.settled && !clearly {
            t.settled = true;
            self.trying = Some(t);
            return;
        }
        t.seen.0 += w.bytes;
        t.seen.1 += w.resent;
        t.seen.2 += secs;
        t.windows += 1;
        if t.windows < TRY_WINDOWS && !clearly {
            self.trying = Some(t);
            return;
        }
        let (bytes, resent, secs) = t.seen;
        let loss = resent as f64 / bytes as f64;
        self.held_secs = 0.0;
        let arrived = bytes.saturating_sub(resent) as f64 / secs;
        let wait = (self.wait.max(FIRST_WAIT) * 2.0).min(LONGEST_WAIT);
        if loss < t.usual + TOO_MUCH {
            let reached = bytes as f64 / secs;
            if reached >= t.from * TRY_FASTER * GOT_FASTER {
                self.cap = Some(reached.min(t.from * TRY_FASTER));
                self.wait = 0.0;
                return;
            }
            let from = if loss >= t.usual + SLIGHTLY {
                t.from * SLIGHTLY_LESS
            } else {
                t.from
            };
            self.slow_down((arrived * NEAR_FULL).max(from), wait);
            return;
        }
        self.slow_down(
            (arrived * KEEP).clamp(t.from * SLIGHTLY_LESS, t.from * TRY_FASTER),
            wait,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn run(line_bps: f64, wanted_bps: f64, secs: u32, g: &mut LineGuard) -> (f64, f64) {
        let (mut arrived, mut lost) = (0.0, 0.0);
        for _ in 0..secs {
            let rate = g.cap.map_or(wanted_bps, |c| c.min(wanted_bps));
            let gone = (rate - line_bps).max(0.0);
            arrived += rate - gone;
            lost += gone;
            g.tick(
                1.0,
                Sent {
                    bytes: rate as u64,
                    resent: gone as u64,
                    looks: 10,
                    lossy_looks: if gone > rate * LOSSY { 9 } else { 0 },
                    ..Default::default()
                },
            );
        }
        (arrived / secs as f64, lost / (arrived + lost))
    }

    #[test]
    fn uploads_stay_just_below_a_full_line() {
        let line = 650.0 * 1024.0;
        let mut g = LineGuard::default();
        run(line, 900.0 * 1024.0, 10, &mut g);
        let (arrived, lost) = run(line, 900.0 * 1024.0, 600, &mut g);
        assert!(arrived > line * 0.85, "{arrived} of {line}");
        assert!(lost < 0.005, "{lost}");
    }

    #[test]
    fn data_that_was_already_queued_does_not_count_as_a_second_full_line() {
        let line = 600_000.0;
        let mut g = LineGuard::default();
        let mut queued = 1_000_000.0;
        for _ in 0..60 {
            queued += g.cap.unwrap_or(1_000_000.0);
            let out = f64::min(queued, line);
            queued -= out;
            let full = out >= line;
            g.tick(
                1.0,
                Sent {
                    bytes: out as u64,
                    resent: if full { (out * 0.06) as u64 } else { 0 },
                    looks: 10,
                    lossy_looks: if full { 9 } else { 0 },
                    ..Default::default()
                },
            );
        }
        assert!(g.cap.unwrap() > line * 0.7, "{:?}", g.cap);
    }

    #[test]
    fn a_quiet_time_before_the_uploads_does_not_make_the_line_look_slow() {
        let mut g = LineGuard::default();
        for _ in 0..7 {
            g.tick(1.0, Sent::default());
        }
        run(600_000.0, 900_000.0, 7, &mut g);
        assert!(g.cap.unwrap() > 500_000.0, "{:?}", g.cap);
    }

    #[test]
    fn a_line_with_room_is_left_alone() {
        let mut g = LineGuard::default();
        run(10_000_000.0, 5_000_000.0, 120, &mut g);
        assert_eq!(g.cap_bps(), None);
    }

    #[test]
    fn uploads_rise_again_when_the_line_gets_room() {
        let mut g = LineGuard::default();
        run(200_000.0, 2_000_000.0, 60, &mut g);
        assert!(g.cap.unwrap() < 200_000.0);
        run(2_500_000.0, 2_000_000.0, 600, &mut g);
        assert!(g.cap.unwrap() > 1_500_000.0, "{:?}", g.cap);
    }

    #[test]
    fn one_far_peer_with_a_bad_line_changes_nothing() {
        let mut g = LineGuard::default();
        for _ in 0..60 {
            g.tick(
                1.0,
                Sent {
                    bytes: 500_000,
                    resent: 20_000,
                    looks: 10,
                    lossy_looks: 1,
                    ..Default::default()
                },
            );
        }
        assert_eq!(g.cap_bps(), None);
    }

    #[test]
    fn loss_that_slowing_down_does_not_cure_is_not_held_against_uploads() {
        let mut g = LineGuard::default();
        for _ in 0..120 {
            let rate = g.cap.unwrap_or(800_000.0).min(800_000.0);
            g.tick(
                1.0,
                Sent {
                    bytes: rate as u64,
                    resent: (rate * 0.06) as u64,
                    looks: 4,
                    lossy_looks: 4,
                    ..Default::default()
                },
            );
        }
        assert!(g.cap.unwrap() > 760_000.0, "{:?}", g.cap);
    }

    fn noisy(line: f64, wanted: impl Fn(u32) -> f64, secs: u32, g: &mut LineGuard) -> (f64, f64) {
        let mut seed = 7u32;
        let (mut arrived, mut over) = (0.0, 0);
        for second in 0..secs {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let own = 0.06 * (seed >> 16) as f64 / 65536.0;
            let rate = g.cap.unwrap_or(f64::MAX).min(wanted(second));
            let gone = (rate - line).max(0.0) + rate.min(line) * own;
            arrived += rate - gone;
            over += u32::from(rate > line);
            g.tick(
                1.0,
                Sent {
                    bytes: rate as u64,
                    resent: gone as u64,
                    looks: 10,
                    lossy_looks: 8,
                    ..Default::default()
                },
            );
        }
        (arrived / secs as f64, over as f64 / secs as f64)
    }

    #[test]
    fn far_peers_that_lose_some_do_not_drag_uploads_down() {
        let mut g = LineGuard::default();
        noisy(
            600_000.0,
            |s| if s < 30 { 170_000.0 } else { 900_000.0 },
            180,
            &mut g,
        );
        let (arrived, over) = noisy(600_000.0, |_| 900_000.0, 1800, &mut g);
        assert!(arrived > 600_000.0 * 0.8, "{arrived}");
        assert!(over < 0.1, "{over}");
    }

    #[test]
    fn a_line_that_only_queues_is_not_filled() {
        let line = 600_000.0;
        let mut g = LineGuard::default();
        g.cap = Some(450_000.0);
        let mut seed = 3u32;
        let mut full = 0;
        for second in 0..1800 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let own = 0.04 + 0.03 * (seed >> 16) as f64 / 65536.0;
            let rate = g.cap.unwrap().min(line);
            let lost = own + if g.cap.unwrap() > line { 0.02 } else { 0.0 };
            if second > 120 {
                full += u32::from(g.cap.unwrap() > line);
            }
            g.tick(
                1.0,
                Sent {
                    bytes: rate as u64,
                    resent: (rate * lost) as u64,
                    looks: 10,
                    lossy_looks: 8,
                    ..Default::default()
                },
            );
        }
        assert!(g.cap.unwrap() > line * 0.75, "{:?}", g.cap);
        assert!(full < 1680 / 10, "{full}");
    }

    #[test]
    fn far_peers_that_lose_some_do_not_hold_a_fast_line() {
        let mut g = LineGuard::default();
        noisy(9_000_000.0, |_| 900_000.0, 120, &mut g);
        let (arrived, _) = noisy(9_000_000.0, |_| 900_000.0, 600, &mut g);
        assert!(arrived > 900_000.0 * 0.93, "{arrived}");
    }

    #[test]
    fn the_best_peers_tell_whether_the_line_is_full() {
        let of = |losses: &[u64]| {
            Sent {
                peers: losses
                    .iter()
                    .enumerate()
                    .map(|(i, l)| (i as u64, 100_000, l * 1000))
                    .collect(),
                ..Default::default()
            }
            .line_loss()
        };
        assert_eq!(of(&[0, 1, 6, 15, 22]), Some(0.0));
        assert_eq!(of(&[7, 8, 13, 13, 16]), Some(0.07));
        assert_eq!(of(&[7, 8]), None);
    }

    #[tokio::test]
    async fn the_system_counts_what_a_connection_sends() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let out = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let (mut other, _) = l.accept().await.unwrap();
        let (_r, w) = out.into_split();
        let mut w = WatchedWriter::new(w);
        let reader = tokio::spawn(async move {
            let mut all = vec![0u8; 300_000];
            other.read_exact(&mut all).await.unwrap();
            other
        });
        let before = TCP_SENT.load(Relaxed);
        w.write_all(&vec![7u8; 300_000]).await.unwrap();
        let _other = reader.await.unwrap();
        tokio::time::sleep(LOOK_EVERY + Duration::from_millis(50)).await;
        w.write_all(b"x").await.unwrap();
        assert!(TCP_SENT.load(Relaxed) - before >= 300_000);
        assert!(w.seen.0 >= 300_000, "{:?}", w.seen);
        assert!(w.seen.1 < 30_000, "{:?}", w.seen);
    }
}
