use super::*;
use crate::torrent::tests::{quiet_config, Rng};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Debug, PartialEq)]
enum Way {
    Right,
    WholeFiles,
    WholeFilesCut(usize),
    Wrong,
    WrongAtFirst(u32),
    Without(&'static str),
    Cut(usize),
    BusyAtFirst(u32),
    OtherLength,
    OtherStart,
    LoginPage,
    Circles,
    Late(u64),
    Endless,
}

struct Web {
    url: String,
    asked: Arc<AtomicU32>,
    sent: Arc<AtomicU64>,
    sent_whole: Arc<AtomicU64>,
    most: Arc<AtomicU32>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Web {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type Files = Vec<(String, Vec<u8>)>;

async fn answer(
    stream: &mut tokio::net::TcpStream,
    path: &str,
    range: Option<(usize, usize)>,
    files: &Files,
    way: &Way,
    nth: u32,
) -> std::io::Result<(u64, bool)> {
    let found = files.iter().find(|(name, _)| name == path);
    let plain = |status: &str, more: &str, body: &str| {
        format!(
            "HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let missing = matches!(way, Way::Without(name) if path.ends_with(name));
    let found = found.or(files.first().filter(|_| *way == Way::Circles));
    let (Some((_, data)), false) = (found, missing) else {
        let gone = plain("404 Not Found", "", "gone");
        stream.write_all(gone.as_bytes()).await?;
        return Ok((0, true));
    };
    match way {
        Way::BusyAtFirst(n) if nth <= *n => {
            let busy = plain("503 Busy", "Retry-After: 1\r\n", "");
            stream.write_all(busy.as_bytes()).await?;
            return Ok((0, true));
        }
        Way::LoginPage => {
            let page = plain(
                "200 OK",
                "Content-Type: text/html\r\n",
                "<html>log in</html>",
            );
            stream.write_all(page.as_bytes()).await?;
            return Ok((0, true));
        }
        Way::Circles => {
            let again = plain("302 Found", "Location: again\r\n", "");
            stream.write_all(again.as_bytes()).await?;
            return Ok((0, true));
        }
        Way::Late(ms) => tokio::time::sleep(Duration::from_millis(*ms)).await,
        _ => {}
    }
    let whole = matches!(way, Way::WholeFiles | Way::WholeFilesCut(_));
    let (from, to) = range.filter(|_| !whole).unwrap_or((0, data.len()));
    let mut body = data[from.min(data.len())..to.min(data.len())].to_vec();
    if *way == Way::Wrong || matches!(way, Way::WrongAtFirst(n) if nth <= *n) {
        for b in body.iter_mut().step_by(1000) {
            *b ^= 0x5a;
        }
    }
    let total = data.len() + usize::from(*way == Way::OtherLength);
    let start = from + usize::from(*way == Way::OtherStart && from > 0);
    let head = if range.is_some() && !whole {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\n\r\n",
            to - 1,
            body.len()
        )
    } else if *way == Way::Endless {
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
    } else {
        let length = body.len() + usize::from(*way == Way::OtherLength);
        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n")
    };
    stream.write_all(head.as_bytes()).await?;
    let most = match way {
        Way::Cut(n) | Way::WholeFilesCut(n) => *n,
        _ => usize::MAX,
    };
    let now = body.len().min(most);
    stream.write_all(&body[..now]).await?;
    Ok((now as u64, now == body.len() && *way != Way::Endless))
}

async fn web(files: &Files, way: Way) -> Web {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/files/", listener.local_addr().unwrap());
    let (asked, sent) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU64::new(0)));
    let sent_whole = Arc::new(AtomicU64::new(0));
    let most = Arc::new(AtomicU32::new(0));
    let open = Arc::new(AtomicU32::new(0));
    let files = Arc::new(files.clone());
    let task = {
        let (asked, sent, most) = (asked.clone(), sent.clone(), most.clone());
        let sent_whole = sent_whole.clone();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (files, way, open) = (files.clone(), way.clone(), open.clone());
                let (asked, sent, most) = (asked.clone(), sent.clone(), most.clone());
                let sent_whole = sent_whole.clone();
                tokio::spawn(async move {
                    let mut held = Vec::new();
                    loop {
                        let mut buf = [0u8; 4096];
                        let end = loop {
                            if let Some(at) = held.windows(4).position(|w| w == b"\r\n\r\n") {
                                break at + 4;
                            }
                            match stream.read(&mut buf).await {
                                Ok(n) if n > 0 => held.extend_from_slice(&buf[..n]),
                                _ => return,
                            }
                        };
                        let head = String::from_utf8_lossy(&held[..end]).into_owned();
                        held.drain(..end);
                        let raw = head.split(' ').nth(1).unwrap_or("").to_string();
                        let path = urlencoding(&raw);
                        let range = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("range: bytes=")
                                    .map(String::from)
                            })
                            .and_then(|r| {
                                let (a, b) = r.split_once('-')?;
                                Some((a.parse().ok()?, b.trim().parse::<usize>().ok()? + 1))
                            });
                        let nth = asked.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(open.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        let done = answer(&mut stream, &path, range, &files, &way, nth).await;
                        open.fetch_sub(1, Ordering::SeqCst);
                        match done {
                            Ok((n, stay)) => {
                                sent.fetch_add(n, Ordering::SeqCst);
                                if range.is_none() {
                                    sent_whole.fetch_add(n, Ordering::SeqCst);
                                }
                                if !stay {
                                    let _ = stream.shutdown().await;
                                    return;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                });
            }
        })
    };
    Web {
        url,
        asked,
        sent,
        sent_whole,
        most,
        task,
    }
}

fn urlencoding(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| raw.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Case {
    base: PathBuf,
    engine: Arc<TorrentEngine>,
    hash: String,
    data: Vec<(PathBuf, Vec<u8>)>,
    served: Files,
    torrent: Vec<u8>,
}

impl Case {
    async fn new(name: &str, sizes: &[(&str, usize)], piece_kib: u32) -> Self {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
        let base = std::env::temp_dir().join(format!("mdm-web-{name}-{}", uuid::Uuid::new_v4()));
        let shared = base.join("shared");
        let mut rng = Rng::new(name.len() as u64 * 7919 + sizes.len() as u64);
        let single = sizes.len() == 1;
        let title = if single { sizes[0].0 } else { "Paket çğ 1" };
        let (mut data, mut served) = (Vec::new(), Files::new());
        for (path, size) in sizes {
            let bytes = rng.bytes(*size);
            let rel = match single {
                true => PathBuf::from(path),
                false => Path::new(title).join(path),
            };
            let at = shared.join(&rel);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, &bytes).unwrap();
            let address = format!("/files/{}", rel.to_string_lossy().replace('\\', "/"));
            served.push((address, bytes.clone()));
            data.push((rel, bytes));
        }
        let made = create_torrent_file(&shared.join(title), Vec::new(), Some(piece_kib))
            .await
            .unwrap();
        let mut case = Self {
            engine: Self::engine(&base).await,
            base,
            hash: made.info_hash.clone(),
            data,
            served,
            torrent: made.bytes.to_vec(),
        };
        case.add(None).await;
        case
    }

    async fn engine(base: &Path) -> Arc<TorrentEngine> {
        let engine = TorrentEngine::start(quiet_config(base), reqwest::Client::new())
            .await
            .unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .http1_only()
            .read_timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        engine.set_web_client(Some(client), Some(Default::default()));
        Arc::new(engine)
    }

    async fn add(&mut self, only: Option<Vec<usize>>) {
        let file = self.base.join("case.torrent");
        std::fs::write(&file, &self.torrent).unwrap();
        let fetched = self.base.join("fetched");
        std::fs::create_dir_all(&fetched).unwrap();
        self.engine
            .add(
                &TorrentSource::File(file),
                None,
                &fetched,
                only,
                false,
                Vec::new(),
            )
            .await
            .unwrap();
    }

    fn keep(&self, urls: &[&str]) {
        let tuning = TorrentTuning {
            web_sources: Some(urls.iter().map(|u| u.to_string()).collect()),
            ..Default::default()
        };
        self.engine.keep_up(&self.hash, &tuning, &[]);
    }

    async fn ends(&self, urls: &[&str], seconds: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            self.keep(urls);
            if self.engine.snapshot(&self.hash).is_some_and(|s| s.finished) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        false
    }

    fn state(&self) -> Vec<(String, Option<String>)> {
        let rows = self.engine.web_source_rows(&self.hash);
        rows.into_iter().map(|r| (r.status, r.error)).collect()
    }

    async fn is_right(&self) {
        for (rel, bytes) in &self.data {
            let at = self.base.join("fetched").join(rel);
            let got = std::fs::read(&at).unwrap_or_else(|e| panic!("{}: {e}", at.display()));
            assert!(got == *bytes, "{} differs", rel.display());
        }
    }

    async fn over(self) {
        self.engine.stop().await;
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

const FOLDER: [(&str, usize); 9] = [
    ("oku beni.txt", 900),
    ("boş.txt", 0),
    ("a/bir.bin", 65_536),
    ("a/iki 100%.bin", 65_537),
    ("b/üç#1 +&.bin", 1_300_000),
    ("b/dört.txt", 1),
    ("b/beş.txt", 5000),
    ("c/altı.bin", 700_001),
    ("son.nfo", 40),
];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_torrent_without_any_peer_comes_from_the_web_checked() {
    for (name, way) in [
        ("right", Way::Right),
        ("cut", Way::Cut(50_000)),
        ("busy", Way::BusyAtFirst(3)),
        ("late", Way::Late(60)),
        ("whole", Way::WholeFiles),
        ("endless", Way::Endless),
        ("start", Way::OtherStart),
        ("wrongfirst", Way::WrongAtFirst(2)),
    ] {
        let case = Case::new(name, &FOLDER, 64).await;
        let site = web(&case.served, way.clone()).await;
        let done = case.ends(&[&site.url], 60).await;
        let asked = site.asked.load(Ordering::SeqCst);
        assert!(done, "{name}: {:?}, {asked} requests", case.state());
        case.is_right().await;
        assert_eq!(case.engine.snapshot(&case.hash).unwrap().state, "live");
        case.keep(&[&site.url]);
        assert!(
            case.state().is_empty(),
            "{name}: finished torrents ask nobody"
        );
        let most = site.most.load(Ordering::SeqCst);
        assert!(most <= 16, "{name}: {most} requests at the same time");
        let size: usize = case.data.iter().map(|d| d.1.len()).sum();
        let sent = site.sent.load(Ordering::SeqCst);
        println!("{name}: {asked} requests, {most} at once, {sent} of {size} bytes sent");
        if way == Way::Right {
            assert!(sent < size as u64 * 11 / 10, "{name}: {sent} for {size}");
        }
        case.over().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wrong_data_from_the_web_never_ends_as_done() {
    let one = [("tek dosya.iso", 2_000_000)];
    for (name, way) in [
        ("wrong", Way::Wrong),
        ("length", Way::OtherLength),
        ("login", Way::LoginPage),
        ("gone", Way::Without(".iso")),
        ("circles", Way::Circles),
    ] {
        let case = Case::new(name, &one, 64).await;
        let site = web(&case.served, way).await;
        assert!(!case.ends(&[&site.url], 12).await, "{name}");
        let asked = site.asked.load(Ordering::SeqCst);
        let whole_file = 2_000_000usize.div_ceil(16_384);
        let most = match name {
            "wrong" => whole_file * WRONG_ANSWERS_ALLOWED as usize,
            _ => whole_file,
        };
        println!("{name}: {asked} requests, at most {most}");
        assert!(
            (1..most).contains(&(asked as usize)),
            "{name}: {asked} requests"
        );
        let state = case.state();
        assert!(
            state.len() == 1 && state[0].0 != "Connected",
            "{name}: {state:?}"
        );
        let id = librqbit::api::TorrentIdOrHash::parse(&case.hash).unwrap();
        let (have, _) = case.engine.api.api_dump_haves(id).unwrap();
        assert_eq!(have.count_ones(), 0, "{name}: pieces taken for right");
        case.over().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_web_sources_help_each_other() {
    let case = Case::new("several", &FOLDER, 32).await;
    let sites = [
        web(&case.served, Way::Wrong).await,
        web(&case.served, Way::Without("üç#1 +&.bin")).await,
        web(&case.served, Way::Without("bir.bin")).await,
        web(&case.served, Way::LoginPage).await,
    ];
    let mut urls: Vec<&str> = sites.iter().map(|s| s.url.as_str()).collect();
    urls.push("http://127.0.0.1:9/");
    urls.push("ftp://a.example/x");
    let end = Instant::now() + Duration::from_secs(60);
    let mut last = Vec::new();
    while !case.engine.snapshot(&case.hash).is_some_and(|s| s.finished) {
        assert!(Instant::now() < end, "{last:?}");
        case.keep(&urls);
        last = case.state();
        for honest in [1, 2] {
            let state = last.get(honest).map(|s| s.0.as_str());
            assert_ne!(state, Some("Failed"), "blamed for another source: {last:?}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    case.is_right().await;
    case.over().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_chosen_files_are_fetched_and_a_pause_holds() {
    let mut case = Case::new("chosen", &FOLDER, 64).await;
    for way in [Way::Right, Way::WholeFiles] {
        let site = web(&case.served, way.clone()).await;
        case.engine.remove(&case.hash, true).await.unwrap();
        case.add(Some(vec![0])).await;
        let files = case.engine.files(&case.hash);
        let at = files.iter().position(|f| f.name.contains("altı")).unwrap();
        case.engine.set_only_files(&case.hash, &[at]).await.unwrap();
        case.engine.pause(&case.hash).await.unwrap();
        assert!(!case.ends(&[&site.url], 2).await);
        assert_eq!(
            site.asked.load(Ordering::SeqCst),
            0,
            "paused: nobody is asked"
        );
        case.engine.resume(&case.hash).await.unwrap();
        assert!(
            case.ends(&[&site.url], 40).await,
            "{way:?} {:?}",
            case.state()
        );
        let (sent, most) = match way {
            Way::Right => (&site.sent, 900_000),
            _ => (&site.sent_whole, 2_700_000),
        };
        let sent = sent.load(Ordering::SeqCst);
        println!("{way:?}: {sent} bytes, at most {most}");
        assert!(sent < most, "{way:?}: {sent} bytes for a file of 700001");
        let (rel, bytes) = &case.data[7];
        let got = std::fs::read(case.base.join("fetched").join(rel)).unwrap();
        assert!(got == *bytes, "{way:?}");
    }
    case.over().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_goes_on_from_the_pieces_that_are_there() {
    let one = [("büyük.bin", 6_000_000)];
    let mut case = Case::new("restart", &one, 128).await;
    let site = web(&case.served, Way::Late(150)).await;
    let end = Instant::now() + Duration::from_secs(30);
    while case.engine.snapshot(&case.hash).unwrap().progress < 1_500_000 {
        assert!(Instant::now() < end, "{:?}", case.state());
        case.keep(&[&site.url]);
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    case.engine.pause(&case.hash).await.unwrap();
    case.engine.stop().await;
    let before = site.sent.load(Ordering::SeqCst);
    assert!(before < 6_000_000, "it was stopped in the middle");
    case.engine = Case::engine(&case.base).await;
    case.add(None).await;
    case.engine.resume(&case.hash).await.ok();
    assert!(case.ends(&[&site.url], 40).await, "{:?}", case.state());
    case.is_right().await;
    let all = site.sent.load(Ordering::SeqCst);
    assert!(all < 8_500_000, "{all} bytes sent for 6000000");
    case.over().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_only_sends_whole_files_may_break_off() {
    let case = Case::new("breaks", &FOLDER, 64).await;
    let site = web(&case.served, Way::WholeFilesCut(1_000_000)).await;
    let other = web(&case.served, Way::Without("oku beni.txt")).await;
    assert!(!case.ends(&[&site.url], 10).await);
    assert!(case.engine.snapshot(&case.hash).unwrap().progress > 0);
    assert!(
        case.ends(&[&site.url, &other.url], 40).await,
        "{:?}",
        case.state()
    );
    case.is_right().await;
    case.over().await;
}

#[test]
fn a_torrent_cannot_send_commands_into_the_local_network() {
    let ask = |url: &str, from_user| may_ask(&url::Url::parse(url).unwrap(), from_user);
    assert!(ask("https://a.example/x?y=1", false));
    assert!(ask("http://192.168.1.5/files/", false));
    assert!(!ask("http://192.168.1.1/reboot?now=1", false));
    assert!(!ask("http://127.0.0.1:8080/api?do=delete", false));
    assert!(ask("http://192.168.1.1/get?file=1", true));
    assert!(!ask("ftp://a.example/x", true));
}

#[test]
fn pauses_grow_and_have_an_end() {
    let all: Vec<u64> = (0..12).map(|n| pause_after(n).as_secs()).collect();
    assert_eq!(all, [0, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300, 300]);
    assert_eq!(pause_after(u32::MAX), LONGEST_PAUSE);
    let busy = |told, failures| busy_pause(Duration::from_secs(told), failures).as_secs();
    assert_eq!([busy(0, 0), busy(0, 20)], [2, 300]);
    assert_eq!([busy(2, 0), busy(2, 1), busy(2, 20)], [2, 4, 8]);
    assert_eq!([busy(90, 0), busy(90, 20), busy(99_999, 0)], [90, 90, 3600]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_far_web_server_is_used_fully() {
    let one = [("uzak.bin", 64 << 20)];
    let case = Case::new("far", &one, 1024).await;
    let site = web(&case.served, Way::Late(100)).await;
    let since = Instant::now();
    assert!(case.ends(&[&site.url], 60).await, "{:?}", case.state());
    let took = since.elapsed().as_secs_f64();
    println!("far: 64 MB in {took:.1} s");
    assert!(took < 20.0, "64 MB took {took:.1} s");
    case.over().await;
}
