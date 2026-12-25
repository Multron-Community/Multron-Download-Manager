use std::{collections::HashMap, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::{net::TcpListener, sync::mpsc};
use tokio_tungstenite::tungstenite::Message;

use crate::torrent_i2p::tests::{add, finished, session, torrent};

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct Swarm {
    peers: HashMap<String, mpsc::UnboundedSender<Value>>,
    offers: usize,
    answers: usize,
}

async fn tracker() -> (String, Arc<Mutex<Swarm>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    let swarm: Arc<Mutex<Swarm>> = Default::default();
    let shared = swarm.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let swarm = shared.clone();
            tokio::spawn(async move {
                let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                let (mut out, mut inp) = ws.split();
                let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
                loop {
                    tokio::select! {
                        v = rx.recv() => {
                            let text = v.unwrap().to_string();
                            if out.send(Message::text(text)).await.is_err() { return; }
                        }
                        m = inp.next() => {
                            let Some(Ok(m)) = m else { return };
                            let Message::Text(text) = m else { continue };
                            let v: Value = serde_json::from_str(&text).unwrap();
                            let hash = v["info_hash"].clone();
                            assert_eq!(hash.as_str().unwrap().chars().count(), 20);
                            let from = v["peer_id"].as_str().unwrap().to_string();
                            let mut s = swarm.lock();
                            if v["answer"].is_object() {
                                s.answers += 1;
                                let to = v["to_peer_id"].as_str().unwrap();
                                let _ = s.peers[to].send(json!({
                                    "action": "announce", "info_hash": hash, "peer_id": from,
                                    "offer_id": v["offer_id"], "answer": v["answer"],
                                }));
                                continue;
                            }
                            s.peers.insert(from.clone(), tx.clone());
                            let _ = tx.send(json!({
                                "action": "announce", "info_hash": hash, "interval": 60,
                                "complete": 1, "incomplete": 1,
                            }));
                            let offers = v["offers"].as_array().cloned().unwrap_or_default();
                            let others: Vec<_> = s
                                .peers
                                .iter()
                                .filter(|(id, _)| **id != from)
                                .map(|(_, t)| t.clone())
                                .collect();
                            for (offer, to) in offers.iter().zip(others) {
                                s.offers += 1;
                                let _ = to.send(json!({
                                    "action": "announce", "info_hash": hash, "peer_id": from,
                                    "offer_id": offer["offer_id"], "offer": offer["offer"],
                                }));
                            }
                        }
                    }
                }
            });
        }
    });
    (url, swarm)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_downloads_from_a_webtorrent_peer() {
    let _one = ONE_AT_A_TIME.lock().await;
    let root = std::env::temp_dir().join(format!("mdm-web-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (url, swarm) = tracker().await;
    let (bytes, data) = torrent(&root, vec![url]).await;
    let data_dir = root.join("seed").join("Data");
    let to = root.join("leech").join("Data");

    librqbit::set_webtorrent(false, "");
    let seeder = session(&root.join("seed")).await;
    seeder.start_webtorrent();
    let seeding = add(&seeder, &bytes, &data_dir, vec![], vec![]).await;
    assert!(finished(&seeding, 20).await);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        swarm.lock().peers.is_empty(),
        "a WebTorrent tracker was asked although it is turned off"
    );
    seeder.stop().await;

    librqbit::set_webtorrent(true, "");
    let seeder = session(&root.join("seed")).await;
    seeder.start_webtorrent();
    let seeding = add(&seeder, &bytes, &data_dir, vec![], vec![]).await;
    assert!(finished(&seeding, 20).await);
    for _ in 0..300 {
        if swarm.lock().peers.len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(swarm.lock().peers.len(), 1);
    let leecher = session(&root.join("leech")).await;
    leecher.start_webtorrent();
    let leeching = add(&leecher, &bytes, &to, vec![], vec![]).await;
    assert!(finished(&leeching, 45).await, "{:?}", leeching.stats());
    assert_eq!(std::fs::read(to.join("data.bin")).unwrap(), data);
    {
        let s = swarm.lock();
        assert!(s.offers > 0 && s.answers > 0);
    }
    leecher.stop().await;

    seeder.set_banned_ips(
        std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| s.connect("8.8.8.8:53").and_then(|_| s.local_addr()))
            .map(|a| a.ip())
            .into_iter()
            .chain([std::net::Ipv4Addr::LOCALHOST.into()]),
    );
    std::fs::remove_dir_all(&to).unwrap();
    let again = session(&root.join("again")).await;
    again.start_webtorrent();
    let blocked = add(&again, &bytes, &to, vec![], vec![]).await;
    assert!(
        !finished(&blocked, 8).await,
        "a banned address got in through WebRTC"
    );
    again.stop().await;
    seeder.stop().await;
    librqbit::set_webtorrent(false, "");
    let _ = std::fs::remove_dir_all(&root);
}

const PAGE: &str = r#"<!doctype html><script>
const q = new URLSearchParams(location.search);
const hash = q.get('hash'), size = +q.get('size'), piece = +q.get('piece'), offering = q.get('mode') === 'offer';
const bin = (hex) => hex.match(/../g).map((x) => String.fromCharCode(parseInt(x, 16))).join('');
const me = '-BR0001-' + Array.from({ length: 12 }, () => 'abcdefghij'[Math.floor(Math.random() * 10)]).join('');
const report = (t) => fetch('/done', { method: 'POST', body: t });
const got = new Uint8Array(size);
let have = 0, buf = new Uint8Array(0), greeted = false, sent = false;
const u32 = (n) => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
function use(ch) {
  ch.binaryType = 'arraybuffer';
  const hello = () => {
    const h = [19, ...[...'BitTorrent protocol'].map((c) => c.charCodeAt(0)), 0, 0, 0, 0, 0, 0, 0, 0, ...hash.match(/../g).map((x) => parseInt(x, 16)), ...[...me].map((c) => c.charCodeAt(0))];
    ch.send(new Uint8Array(h));
    ch.send(new Uint8Array([0, 0, 0, 1, 2]));
  };
  if (ch.readyState === 'open') hello(); else ch.onopen = hello;
  ch.onmessage = async (e) => {
    const d = new Uint8Array(e.data), next = new Uint8Array(buf.length + d.length);
    next.set(buf); next.set(d, buf.length); buf = next;
    if (!greeted) { if (buf.length < 68) return; greeted = true; buf = buf.slice(68); }
    for (;;) {
      if (buf.length < 4) return;
      const v = new DataView(buf.buffer, buf.byteOffset), n = v.getUint32(0);
      if (buf.length < 4 + n) return;
      const m = buf.slice(4, 4 + n); buf = buf.slice(4 + n);
      if (m[0] === 1 && !sent) {
        sent = true;
        for (let at = 0; at < size; at += 16384) {
          ch.send(new Uint8Array([0, 0, 0, 13, 6, ...u32(Math.floor(at / piece)), ...u32(at % piece), ...u32(Math.min(16384, size - at))]));
        }
      }
      if (m[0] === 7) {
        const p = new DataView(m.buffer), at = p.getUint32(1) * piece + p.getUint32(5);
        got.set(m.slice(9), at); have += m.length - 9;
        if (have === size) {
          const sum = new Uint8Array(await crypto.subtle.digest('SHA-256', got));
          report([...sum].map((b) => b.toString(16).padStart(2, '0')).join(''));
        }
      }
    }
  };
}
const gathered = (pc) => new Promise((r) => {
  if (pc.iceGatheringState === 'complete') return r();
  pc.onicegatheringstatechange = () => pc.iceGatheringState === 'complete' && r();
  setTimeout(r, 3000);
});
const ws = new WebSocket(q.get('tracker'));
let mine = null, taken = false;
ws.onopen = async () => {
  const m = { action: 'announce', info_hash: bin(hash), peer_id: me, numwant: 1, uploaded: 0, downloaded: 0, left: size, event: 'started', offers: [] };
  if (offering) {
    mine = new RTCPeerConnection();
    use(mine.createDataChannel('x'));
    await mine.setLocalDescription(await mine.createOffer());
    await gathered(mine);
    m.offers = [{ offer: { type: 'offer', sdp: mine.localDescription.sdp }, offer_id: 'abcdefghijklmnopqrst' }];
  }
  ws.send(JSON.stringify(m));
};
ws.onmessage = async (e) => {
  const m = JSON.parse(e.data);
  if (m.answer && mine) return mine.setRemoteDescription(m.answer);
  if (!m.offer || offering || taken) return;
  taken = true;
  const pc = new RTCPeerConnection();
  window.pc = pc;
  pc.ondatachannel = (c) => use(c.channel);
  await pc.setRemoteDescription(m.offer);
  await pc.setLocalDescription(await pc.createAnswer());
  await gathered(pc);
  ws.send(JSON.stringify({ action: 'announce', info_hash: bin(hash), peer_id: me, to_peer_id: m.peer_id, offer_id: m.offer_id, answer: { type: 'answer', sdp: pc.localDescription.sdp } }));
};
window.onerror = (m) => report('error ' + m);
window.onunhandledrejection = (e) => report('error ' + e.reason);
</script>"#;

async fn page() -> (String, mpsc::UnboundedReceiver<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut all = Vec::new();
                let mut buf = [0u8; 4096];
                while let Ok(n) = s.read(&mut buf).await {
                    all.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&all);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        if n == 0 {
                            return;
                        }
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")?
                                .trim()
                                .parse()
                                .ok()
                        })
                        .unwrap_or(0usize);
                    if body.len() >= length {
                        if head.starts_with("POST") {
                            let _ = tx.send(body.to_string());
                        }
                        break;
                    }
                }
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{PAGE}",
                    PAGE.len()
                );
                let _ = s.write_all(answer.as_bytes()).await;
            });
        }
    });
    (url, rx)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a browser: set MULTRON_BROWSER to Edge or Chrome"]
async fn a_real_browser_downloads_over_webtorrent() {
    use sha2::Digest;
    let browser = std::env::var("MULTRON_BROWSER").expect("MULTRON_BROWSER");
    let _one = ONE_AT_A_TIME.lock().await;
    let root = std::env::temp_dir().join(format!("mdm-browser-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (tracker, _swarm) = tracker().await;
    let (bytes, data) = torrent(&root, vec![tracker.clone()]).await;
    librqbit::set_webtorrent(true, "");
    let seeder = session(&root.join("seed")).await;
    seeder.start_webtorrent();
    let seeding = add(
        &seeder,
        &bytes,
        &root.join("seed").join("Data"),
        vec![],
        vec![],
    )
    .await;
    assert!(finished(&seeding, 20).await);
    let hash = seeding.info_hash().as_string();
    let piece = seeding
        .with_metadata(|m| m.info.info().piece_length)
        .unwrap();
    let (page, mut done) = page().await;
    let expected = hex::encode(sha2::Sha256::digest(&data));
    for mode in ["offer", "answer"] {
        let url = format!(
            "{page}?mode={mode}&hash={hash}&size={}&piece={piece}&tracker={tracker}",
            data.len()
        );
        let mut child = tokio::process::Command::new(&browser)
            .args([
                "--headless=new",
                "--no-first-run",
                "--disable-gpu",
                "--no-sandbox",
            ])
            .arg(format!("--user-data-dir={}", root.join(mode).display()))
            .arg(&url)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut got = None;
        for _ in 0..12 {
            if let Ok(text) = tokio::time::timeout(Duration::from_secs(8), done.recv()).await {
                got = text;
                break;
            }
            if mode == "answer" {
                ask_again(&hash);
            }
        }
        let _ = child.kill().await;
        assert_eq!(got.expect(mode), expected, "{mode}");
        println!("browser, {mode}: {} bytes match", data.len());
    }
    seeder.stop().await;
    librqbit::set_webtorrent(false, "");
    let _ = std::fs::remove_dir_all(&root);
}

fn ask_again(hash: &str) {
    use std::str::FromStr;
    let id = librqbit_core::hash_id::Id20::from_str(hash).unwrap();
    librqbit_tracker_comms::reannounce(&id);
}
