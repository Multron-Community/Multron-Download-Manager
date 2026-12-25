use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use base64::Engine;
use parking_lot::Mutex;
use sha2::Digest;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[derive(Default)]
struct Net {
    sessions: HashMap<String, String>,
    waiting: HashMap<String, Vec<TcpStream>>,
    swarm: Vec<String>,
    requests: Vec<String>,
    tracker: String,
    connects: usize,
}

type Router = Arc<Mutex<Net>>;

fn encode(raw: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD
        .encode(raw)
        .replace('+', "-")
        .replace('/', "~")
}

fn decode(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(text.replace('-', "+").replace('~', "/"))
        .unwrap()
}

fn new_destination() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let raw: Vec<u8> = (0..391)
        .map(|i| sha2::Sha256::digest(format!("{n}-{i}"))[0])
        .collect();
    encode(&raw)
}

fn b32(destination: &str) -> String {
    let hash = sha2::Sha256::digest(decode(destination));
    let bits: String = hash.iter().map(|b| format!("{b:08b}")).collect();
    let letters = b"abcdefghijklmnopqrstuvwxyz234567";
    let name: String = bits
        .as_bytes()
        .chunks(5)
        .map(|c| {
            let mut s = String::from_utf8(c.to_vec()).unwrap();
            while s.len() < 5 {
                s.push('0');
            }
            letters[usize::from_str_radix(&s, 2).unwrap()] as char
        })
        .collect();
    format!("{name}.b32.i2p")
}

async fn line(s: &mut TcpStream) -> Option<String> {
    let mut out = Vec::new();
    loop {
        match s.read_u8().await {
            Ok(b'\n') => return String::from_utf8(out).ok(),
            Ok(b) => out.push(b),
            Err(_) => return None,
        }
    }
}

fn word(l: &str, key: &str) -> String {
    l.split_whitespace()
        .find_map(|w| w.strip_prefix(&format!("{key}=")))
        .unwrap_or_default()
        .to_string()
}

async fn tracker_answer(net: &Router, mut s: TcpStream) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        match s.read_u8().await {
            Ok(b) => head.push(b),
            Err(_) => return,
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let ip = head
        .split(['&', ' ', '?'])
        .find_map(|w| w.strip_prefix("ip="))
        .unwrap()
        .trim_end_matches(".i2p")
        .to_string();
    let swarm = {
        let mut n = net.lock();
        n.requests.push(head);
        if !n.swarm.contains(&ip) {
            n.swarm.push(ip);
        }
        n.swarm.clone()
    };
    let mut body = format!("d8:intervali60e5:peers{}:", swarm.len() * 32).into_bytes();
    for d in &swarm {
        body.extend_from_slice(&sha2::Sha256::digest(decode(d)));
    }
    body.push(b'e');
    let (a, b) = body.split_at(body.len() / 2);
    let mut answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for part in [a, b] {
        answer.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
        answer.extend_from_slice(part);
        answer.extend_from_slice(b"\r\n");
    }
    answer.extend_from_slice(b"0\r\n\r\n");
    let _ = s.write_all(&answer).await;
}

async fn serve(net: Router, mut s: TcpStream) {
    let mut own = String::new();
    while let Some(l) = line(&mut s).await {
        let answer = if l.starts_with("HELLO") {
            "HELLO REPLY RESULT=OK VERSION=3.1\n".to_string()
        } else if l.starts_with("SESSION CREATE") {
            own = new_destination();
            net.lock().sessions.insert(word(&l, "ID"), own.clone());
            format!("SESSION STATUS RESULT=OK DESTINATION={own}\n")
        } else if l.starts_with("NAMING LOOKUP") {
            let name = word(&l, "NAME");
            let n = net.lock();
            let found = match name.as_str() {
                "ME" => Some(own.clone()),
                "tracker.i2p" => Some(n.tracker.clone()),
                _ => n.sessions.values().find(|d| b32(d) == name).cloned(),
            };
            match found {
                Some(d) => format!("NAMING REPLY RESULT=OK NAME={name} VALUE={d}\n"),
                None => format!("NAMING REPLY RESULT=KEY_NOT_FOUND NAME={name}\n"),
            }
        } else if l.starts_with("STREAM ACCEPT") {
            let to = net.lock().sessions[&word(&l, "ID")].clone();
            if s.write_all(b"STREAM STATUS RESULT=OK\n").await.is_ok() {
                net.lock().waiting.entry(to).or_default().push(s);
            }
            return;
        } else if l.starts_with("STREAM CONNECT") {
            let to = word(&l, "DESTINATION");
            let from = net.lock().sessions[&word(&l, "ID")].clone();
            if to == net.lock().tracker {
                s.write_all(b"STREAM STATUS RESULT=OK\n").await.unwrap();
                return tracker_answer(&net, s).await;
            }
            net.lock().connects += 1;
            for _ in 0..100 {
                let peer = net.lock().waiting.get_mut(&to).and_then(Vec::pop);
                if let Some(mut peer) = peer {
                    s.write_all(b"STREAM STATUS RESULT=OK\n").await.unwrap();
                    let hello = format!("{from} FROM_PORT=0 TO_PORT=0\n");
                    peer.write_all(hello.as_bytes()).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut peer).await;
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            "STREAM STATUS RESULT=CANT_REACH_PEER MESSAGE=\"nobody there\"\n".to_string()
        } else {
            return;
        };
        if s.write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn router() -> (Router, u16) {
    let net: Router = Arc::new(Mutex::new(Net {
        tracker: new_destination(),
        ..Default::default()
    }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shared = net.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(serve(shared.clone(), s));
        }
    });
    (net, port)
}

async fn trap() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::Relaxed);
            drop(s);
        }
    });
    (addr, hits)
}

pub(crate) async fn session(dir: &std::path::Path) -> Arc<librqbit::Session> {
    use librqbit::{ListenerMode, ListenerOptions, Session, SessionOptions};
    Session::new_with_opts(
        dir.to_path_buf(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                enable_upnp_port_forwarding: false,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

pub(crate) async fn add(
    session: &Arc<librqbit::Session>,
    bytes: &[u8],
    dir: &std::path::Path,
    peers: Vec<SocketAddr>,
    trackers: Vec<String>,
) -> Arc<librqbit::ManagedTorrent> {
    session
        .add_torrent(
            librqbit::AddTorrent::from_bytes(bytes.to_vec()),
            Some(librqbit::AddTorrentOptions {
                overwrite: true,
                output_folder: Some(dir.to_string_lossy().into_owned()),
                initial_peers: Some(peers),
                trackers: Some(trackers),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap()
}

pub(crate) async fn finished(h: &Arc<librqbit::ManagedTorrent>, secs: u64) -> bool {
    for _ in 0..secs * 20 {
        if h.stats().finished {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

pub(crate) async fn torrent(root: &std::path::Path, trackers: Vec<String>) -> (Vec<u8>, Vec<u8>) {
    let seed = root.join("seed").join("Data");
    std::fs::create_dir_all(&seed).unwrap();
    let own = sha2::Sha256::digest(root.to_string_lossy().as_bytes());
    let data: Vec<u8> = (0..600_000usize)
        .map(|i| (i % 233) as u8 ^ own[i % 32])
        .collect();
    std::fs::write(seed.join("data.bin"), &data).unwrap();
    let bytes = crate::torrent::create_torrent_file(&seed, trackers, Some(16))
        .await
        .unwrap()
        .bytes
        .to_vec();
    (bytes, data)
}

fn options(port: u16) -> librqbit::I2pOptions {
    librqbit::I2pOptions {
        host: "127.0.0.1".into(),
        port,
        inbound_quantity: 2,
        outbound_quantity: 2,
        inbound_length: 1,
        outbound_length: 1,
        inbound_variance: 0,
        outbound_variance: 0,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_i2p_torrent_never_touches_the_normal_internet() {
    let root = std::env::temp_dir().join(format!("mdm-i2p-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (net, port) = router().await;
    let (clear, hits) = trap().await;
    let outside = vec![format!("http://{clear}/announce"), format!("udp://{clear}")];
    let (bytes, data) = torrent(&root, vec!["http://tracker.i2p/announce".into()]).await;
    let data_dir = root.join("seed").join("Data");

    librqbit::set_i2p_mode(false, false);
    let seeder = session(&root.join("seed")).await;
    let seeding = add(&seeder, &bytes, &data_dir, vec![], outside.clone()).await;
    assert!(finished(&seeding, 20).await);
    let hash = seeding.info_hash();
    assert!(super::is_hidden(&hash.as_string()));
    let seed_addr = seeder.listen_addr().unwrap();
    let leecher = session(&root.join("leech")).await;
    let to = root.join("leech").join("Data");
    let leeching = add(
        &leecher,
        &bytes,
        &to,
        vec![seed_addr, clear],
        outside.clone(),
    )
    .await;
    assert!(
        !finished(&leeching, 3).await,
        "an I2P torrent was loaded over the normal internet while I2P was off"
    );
    assert_eq!(
        hits.load(Ordering::Relaxed),
        0,
        "something reached the trap"
    );

    let mut hello = vec![19u8];
    hello.extend_from_slice(b"BitTorrent protocol");
    hello.extend_from_slice(&[0; 8]);
    hello.extend_from_slice(&hash.0);
    hello.extend_from_slice(b"-XX0000-abcdefghijkl");
    let mut raw = TcpStream::connect(seed_addr).await.unwrap();
    raw.write_all(&hello).await.unwrap();
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(12), raw.read_to_end(&mut answer)).await;
    assert!(answer.is_empty(), "the seeder admitted having the torrent");
    seeder.stop().await;
    leecher.stop().await;

    librqbit::set_i2p_mode(true, false);
    let seeder = session(&root.join("seed")).await;
    seeder.start_i2p(options(port));
    let seeding = add(&seeder, &bytes, &data_dir, vec![], outside.clone()).await;
    assert!(finished(&seeding, 20).await);
    for _ in 0..600 {
        if net.lock().swarm.len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(net.lock().swarm.len(), 1, "the seeder announced over I2P");
    let leecher = session(&root.join("leech")).await;
    leecher.start_i2p(options(port));
    let leeching = add(&leecher, &bytes, &to, vec![clear], outside).await;
    assert!(finished(&leeching, 60).await, "{:?}", leeching.stats());
    assert_eq!(std::fs::read(to.join("data.bin")).unwrap(), data);
    assert_eq!(
        hits.load(Ordering::Relaxed),
        0,
        "something reached the trap"
    );
    assert!(net.lock().connects > 0);
    let requests = net.lock().requests.clone();
    let usual =
        percent_encoding::percent_encode(&leecher.peer_id().0, percent_encoding::NON_ALPHANUMERIC)
            .to_string();
    let tail = &usual[usual.len() - 12..];
    assert!(
        requests.iter().all(|r| !r.contains(tail)),
        "the usual peer id was shown inside I2P"
    );
    assert!(super::status().running);
    seeder.stop().await;
    leecher.stop().await;
    librqbit::set_i2p_mode(false, false);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_wrong_program_on_the_sam_port_is_explained() {
    let (_, port) = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                line(&mut s).await;
                let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            }
        });
        ((), port)
    };
    let e = librqbit::check_i2p(&options(port)).await.unwrap_err();
    assert!(format!("{e:#}").contains("not an I2P SAM bridge"), "{e:#}");
}
