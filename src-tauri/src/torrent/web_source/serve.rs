use super::fetch::{worth_skipping, Failure, Layout, Reader, Site};
use super::*;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;

const PROTOCOL: &[u8; 19] = b"BitTorrent protocol";
const LARGEST_MESSAGE: u32 = 4 * 1024 * 1024;
const LARGEST_BLOCK: u32 = 128 * 1024;
const KEEP_ALIVE: Duration = Duration::from_secs(60);
const REQUESTS_AT_ONCE: usize = 2000;
const NOT_WANTED_AFTER: Duration = Duration::from_secs(120);
const LANE_IDLE: Duration = Duration::from_millis(250);

const UNCHOKE: u8 = 1;
const HAVE: u8 = 4;
const BITFIELD: u8 = 5;
const REQUEST: u8 = 6;
const PIECE: u8 = 7;
const CANCEL: u8 = 8;
const EXTENDED: u8 = 20;

pub(super) struct Job {
    pub(super) site: Arc<Site>,
    pub(super) hash: [u8; 20],
    pub(super) whole_files: bool,
    pub(super) lanes: usize,
    pub(super) needed: BTreeSet<usize>,
    pub(super) started: Box<dyn Fn() + Send + Sync>,
}

pub(super) struct Served {
    pub(super) sent: HashMap<u32, u64>,
    pub(super) why: Failure,
}

type Block = (u32, u32, u32);

struct Out {
    head: Vec<u8>,
    data: Bytes,
}

fn message(id: u8, body: &[u8]) -> Out {
    let mut head = Vec::with_capacity(5 + body.len());
    head.extend_from_slice(&(body.len() as u32 + 1).to_be_bytes());
    head.push(id);
    head.extend_from_slice(body);
    Out {
        head,
        data: Bytes::new(),
    }
}

fn piece_message(piece: u32, begin: u32, data: Bytes) -> Out {
    let mut head = Vec::with_capacity(13);
    head.extend_from_slice(&(data.len() as u32 + 9).to_be_bytes());
    head.push(PIECE);
    head.extend_from_slice(&piece.to_be_bytes());
    head.extend_from_slice(&begin.to_be_bytes());
    Out { head, data }
}

fn number(body: &[u8], at: usize) -> Option<u32> {
    let four = body.get(at * 4..at * 4 + 4)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

fn block(body: &[u8], layout: &Layout) -> Option<Block> {
    let (piece, begin, length) = (number(body, 0)?, number(body, 1)?, number(body, 2)?);
    let fits = piece < layout.pieces()
        && (1..=LARGEST_BLOCK).contains(&length)
        && u64::from(begin) + u64::from(length) <= layout.piece_size(piece);
    fits.then_some((piece, begin, length))
}

#[derive(Default)]
struct Shared {
    wanted: Mutex<HashSet<(u32, u32)>>,
    theirs: Mutex<Vec<u8>>,
    sent: Mutex<HashMap<u32, u64>>,
    wide: AtomicBool,
    waiting: AtomicUsize,
    news: tokio::sync::Notify,
}

impl Shared {
    fn has(&self, piece: u32) -> bool {
        self.theirs
            .lock()
            .get(piece as usize / 8)
            .is_some_and(|b| b & (0x80 >> (piece % 8)) != 0)
    }

    fn now_has(&self, piece: u32) {
        let mut theirs = self.theirs.lock();
        let at = piece as usize / 8;
        if theirs.len() <= at {
            theirs.resize(at + 1, 0);
        }
        theirs[at] |= 0x80 >> (piece % 8);
        self.news.notify_one();
    }

    fn note_sent(&self, piece: u32, length: u32) {
        *self.sent.lock().entry(piece).or_default() += u64::from(length);
    }

    fn take(&self, piece: u32, begin: u32) -> bool {
        self.wanted.lock().remove(&(piece, begin))
    }
}

async fn read_messages(
    mut from: impl AsyncRead + Unpin,
    layout: &Layout,
    shared: &Shared,
    asks: mpsc::UnboundedSender<Block>,
) -> std::io::Result<()> {
    let mut body = Vec::new();
    loop {
        let length = from.read_u32().await?;
        if length == 0 {
            continue;
        }
        if length > LARGEST_MESSAGE {
            return Ok(());
        }
        body.resize(length as usize, 0);
        from.read_exact(&mut body).await?;
        let (id, body) = (body[0], &body[1..]);
        match id {
            HAVE => {
                if let Some(piece) = number(body, 0).filter(|p| *p < layout.pieces()) {
                    shared.now_has(piece);
                }
            }
            BITFIELD => *shared.theirs.lock() = body.to_vec(),
            REQUEST => {
                let Some(ask) = block(body, layout) else {
                    return Ok(());
                };
                shared.wanted.lock().insert((ask.0, ask.1));
                if asks.send(ask).is_err() {
                    return Ok(());
                }
            }
            CANCEL => {
                if let Some((piece, begin, _)) = block(body, layout) {
                    shared.take(piece, begin);
                }
            }
            _ => {}
        }
    }
}

async fn write_messages(
    mut to: impl AsyncWrite + Unpin,
    mut said: mpsc::Receiver<Out>,
) -> std::io::Result<()> {
    loop {
        match tokio::time::timeout(KEEP_ALIVE, said.recv()).await {
            Ok(Some(out)) => {
                to.write_all(&out.head).await?;
                if !out.data.is_empty() {
                    to.write_all(&out.data).await?;
                }
            }
            Ok(None) => return Ok(()),
            Err(_) => to.write_all(&[0; 4]).await?,
        }
    }
}

async fn one_piece(
    site: Arc<Site>,
    shared: Arc<Shared>,
    lanes: Arc<tokio::sync::Semaphore>,
    most: usize,
    mut asks: mpsc::UnboundedReceiver<Block>,
    say: mpsc::Sender<Out>,
) -> std::result::Result<(), Failure> {
    let mut lane = None;
    let mut open: Option<(Reader, u32)> = None;
    loop {
        let ask = match tokio::time::timeout(LANE_IDLE, asks.recv()).await {
            Ok(ask) => ask,
            Err(_) => {
                if lane.is_some() && shared.waiting.load(Ordering::SeqCst) > 0 {
                    open = None;
                    lane = None;
                }
                continue;
            }
        };
        let Some((piece, begin, length)) = ask else {
            return Ok(());
        };
        if !shared.wanted.lock().contains(&(piece, begin)) {
            continue;
        }
        if lane.is_none() {
            shared.waiting.fetch_add(1, Ordering::SeqCst);
            lane = lanes.clone().acquire_owned().await.ok();
            shared.waiting.fetch_sub(1, Ordering::SeqCst);
        }
        let reader = match open.as_mut() {
            Some((reader, at)) if *at <= begin && worth_skipping(u64::from(begin - *at)) => {
                reader.skip(u64::from(begin - *at)).await?;
                *at = begin + length;
                reader
            }
            _ => {
                let from = u64::from(piece) * site.layout.piece_length + u64::from(begin);
                let rest = site.layout.piece_size(piece) - u64::from(begin);
                let reader = Reader::new(site.clone(), from, rest, most);
                &mut open.insert((reader, begin + length)).0
            }
        };
        let data = reader.read(length as usize).await?;
        if site.proven.load(Ordering::Relaxed) && !shared.wide.swap(true, Ordering::Relaxed) {
            lanes.add_permits(most - 1);
        }
        if shared.take(piece, begin) {
            shared.note_sent(piece, length);
            if say.send(piece_message(piece, begin, data)).await.is_err() {
                return Ok(());
            }
        }
    }
}

async fn as_asked(
    job: &Job,
    shared: &Arc<Shared>,
    mut asks: mpsc::UnboundedReceiver<Block>,
    say: mpsc::Sender<Out>,
) -> Failure {
    let most = job.lanes.max(1);
    let proven = job.site.proven.load(Ordering::Relaxed);
    shared.wide.store(proven, Ordering::Relaxed);
    let lanes = Arc::new(tokio::sync::Semaphore::new(if proven { most } else { 1 }));
    let mut jobs = tokio::task::JoinSet::new();
    let mut open: Option<(u32, u32, mpsc::UnboundedSender<Block>)> = None;
    loop {
        tokio::select! {
            ask = asks.recv() => {
                let Some((piece, begin, length)) = ask else {
                    return Failure::Closed;
                };
                let end = begin + length;
                if let Some((now, at, line)) = open.as_mut() {
                    if *now == piece && *at <= begin && line.send((piece, begin, length)).is_ok() {
                        *at = end;
                        continue;
                    }
                }
                let (line, blocks) = mpsc::unbounded_channel();
                let _ = line.send((piece, begin, length));
                open = Some((piece, end, line));
                jobs.spawn(one_piece(
                    job.site.clone(),
                    shared.clone(),
                    lanes.clone(),
                    most,
                    blocks,
                    say.clone(),
                ));
            }
            Some(done) = jobs.join_next() => {
                if let Ok(Err(why)) = done {
                    return why;
                }
            }
        }
    }
}

fn runs(layout: &Layout, usable: impl Fn(usize) -> bool) -> Vec<(u64, u64)> {
    let mut runs: Vec<(u64, u64)> = Vec::new();
    let mut open = false;
    for (i, f) in layout.files.iter().enumerate() {
        if f.length == 0 {
            continue;
        }
        let usable = f.there() && usable(i);
        match runs.last_mut() {
            Some(run) if usable && open => run.1 += f.length,
            _ if usable => runs.push((f.start, f.length)),
            _ => {}
        }
        open = usable;
    }
    runs
}

enum Handed {
    Over,
    NotWanted,
    Gone,
}

async fn hand_over(
    shared: &Shared,
    asks: &mut mpsc::UnboundedReceiver<Block>,
    say: &mpsc::Sender<Out>,
    piece: u32,
    data: Bytes,
) -> Handed {
    if say.send(message(HAVE, &piece.to_be_bytes())).await.is_err() {
        return Handed::Gone;
    }
    while !shared.has(piece) {
        let ask = tokio::select! {
            ask = asks.recv() => ask,
            _ = shared.news.notified() => continue,
            _ = tokio::time::sleep(NOT_WANTED_AFTER) => return Handed::NotWanted,
        };
        let Some((wanted, begin, length)) = ask else {
            return Handed::Gone;
        };
        if !shared.take(wanted, begin) {
            continue;
        }
        if wanted != piece {
            return Handed::Gone;
        }
        let block = data.slice(begin as usize..(begin + length) as usize);
        shared.note_sent(piece, length);
        if say.send(piece_message(piece, begin, block)).await.is_err() {
            return Handed::Gone;
        }
    }
    Handed::Over
}

async fn one_run(
    job: &Job,
    shared: &Shared,
    asks: &mut mpsc::UnboundedReceiver<Block>,
    say: &mpsc::Sender<Out>,
    (start, length): (u64, u64),
) -> std::result::Result<(), (Failure, Option<usize>)> {
    let layout = &job.site.layout;
    let mut reader = Reader::new(job.site.clone(), start, length, job.lanes.max(1));
    let mut at = start;
    for piece in start.div_ceil(layout.piece_length)..u64::from(layout.pieces()) {
        let from = piece * layout.piece_length;
        let piece = piece as u32;
        let size = layout.piece_size(piece);
        if from + size > start + length {
            break;
        }
        let spans = layout.spans(from, size);
        if shared.has(piece) || spans.iter().all(|s| !job.needed.contains(&s.file)) {
            continue;
        }
        let read = async {
            reader.skip(from - at).await?;
            reader.read(size as usize).await
        };
        let data = match read.await {
            Ok(data) => data,
            Err(why) => return Err((why, reader.file())),
        };
        at = from + size;
        if let Handed::Gone = hand_over(shared, asks, say, piece, data).await {
            return Err((Failure::Closed, None));
        }
    }
    Ok(())
}

async fn in_order(
    job: &Job,
    shared: &Shared,
    mut asks: mpsc::UnboundedReceiver<Block>,
    say: mpsc::Sender<Out>,
) -> Failure {
    let layout = &job.site.layout;
    let missing = job.site.missing.lock().clone();
    let spare = layout.not_needed(|i| job.needed.contains(&i));
    let mut result = Failure::Useless;
    let mut broken = BTreeSet::new();
    let mut from = 0;
    loop {
        let next = runs(layout, |i| {
            !missing.contains(&i) && !spare.contains(&i) && !broken.contains(&i)
        })
        .into_iter()
        .find(|run| run.0 >= from);
        let Some(run) = next else {
            return result;
        };
        match one_run(job, shared, &mut asks, &say, run).await {
            Ok(()) => from = run.0 + run.1,
            Err((why @ (Failure::NoRanges | Failure::Broken(_)), Some(file))) => {
                broken.insert(file);
                from = layout.files[file].start + layout.files[file].length;
                result = why;
            }
            Err((why, _)) => return why,
        }
    }
}

async fn shake_hands(stream: &mut DuplexStream, hash: &[u8; 20]) -> std::io::Result<bool> {
    let mut hello = Vec::with_capacity(68);
    hello.push(PROTOCOL.len() as u8);
    hello.extend_from_slice(PROTOCOL);
    hello.extend_from_slice(&[0, 0, 0, 0, 0, 0x10, 0, 0]);
    hello.extend_from_slice(hash);
    hello.extend_from_slice(b"-MWWEB1-");
    hello.extend_from_slice(&uuid::Uuid::new_v4().simple().to_string().as_bytes()[..12]);
    stream.write_all(&hello).await?;
    let mut answer = [0u8; 68];
    stream.read_exact(&mut answer).await?;
    Ok(answer[1..20] == PROTOCOL[..] && answer[28..48] == hash[..])
}

pub(super) async fn serve(mut stream: DuplexStream, job: Job) -> Served {
    let shared = Arc::new(Shared::default());
    if !shake_hands(&mut stream, &job.hash).await.unwrap_or(false) {
        return Served {
            sent: HashMap::new(),
            why: Failure::Closed,
        };
    }
    (job.started)();
    let layout = job.site.layout.clone();
    let (from, to) = tokio::io::split(stream);
    let (say, said) = mpsc::channel(32);
    let (ask, asks) = mpsc::unbounded_channel();
    let offered = if job.whole_files {
        vec![0u8; (layout.pieces() as usize).div_ceil(8)]
    } else {
        layout.bitfield(&job.site.missing.lock())
    };
    let hello = format!("\0d1:mde4:reqqi{REQUESTS_AT_ONCE}e1:v4:HTTPe");
    for first in [
        message(EXTENDED, hello.as_bytes()),
        message(BITFIELD, &offered),
        message(UNCHOKE, &[]),
    ] {
        let _ = say.send(first).await;
    }
    let work = async {
        if job.whole_files {
            in_order(&job, &shared, asks, say).await
        } else {
            as_asked(&job, &shared, asks, say).await
        }
    };
    let why = tokio::select! {
        why = work => why,
        _ = read_messages(from, &layout, &shared, ask) => Failure::Closed,
        _ = write_messages(to, said) => Failure::Closed,
    };
    let sent = std::mem::take(&mut *shared.sent.lock());
    Served { sent, why }
}

#[cfg(test)]
mod tests {
    use super::super::fetch::SourceFile;
    use super::*;

    fn layout(piece_length: u64, files: &[u64]) -> Layout {
        let mut start = 0;
        let files = files
            .iter()
            .map(|length| {
                let f = SourceFile {
                    start,
                    length: *length,
                    url: Some("http://a.example/x".into()),
                    pad: false,
                };
                start += length;
                f
            })
            .collect();
        Layout {
            piece_length,
            total: start,
            files,
        }
    }

    #[test]
    fn requests_outside_the_torrent_are_refused() {
        let l = layout(32768, &[40000]);
        let ask = |a: u32, b: u32, c: u32| {
            let mut body = a.to_be_bytes().to_vec();
            body.extend(b.to_be_bytes());
            body.extend(c.to_be_bytes());
            block(&body, &l)
        };
        assert_eq!(ask(0, 16384, 16384), Some((0, 16384, 16384)));
        assert_eq!(ask(1, 0, 40000 - 32768), Some((1, 0, 40000 - 32768)));
        for bad in [
            (2, 0, 1),
            (0, 16385, 16384),
            (1, 0, 16384),
            (0, 0, 0),
            (u32::MAX, u32::MAX, u32::MAX),
            (0, u32::MAX, 1),
        ] {
            assert_eq!(ask(bad.0, bad.1, bad.2), None, "{bad:?}");
        }
        assert_eq!(block(&[0; 11], &l), None);
    }

    async fn small_server() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/x", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut asked = vec![0u8; 4096];
                    let n = stream.read(&mut asked).await.unwrap_or(0);
                    let text = String::from_utf8_lossy(&asked[..n]).to_lowercase();
                    let span = text.split("range: bytes=").nth(1).unwrap();
                    let span = span.split_whitespace().next().unwrap();
                    let (from, last) = span.split_once('-').unwrap();
                    let (from, last): (usize, usize) =
                        (from.parse().unwrap(), last.parse().unwrap());
                    let head = format!(
                        "HTTP/1.1 206 OK\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{last}/65536\r\nConnection: close\r\n\r\n",
                        last - from + 1
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&vec![7u8; last - from + 1]).await;
                });
            }
        });
        address
    }

    #[tokio::test]
    async fn a_piece_that_waits_for_requests_does_not_hold_up_the_others() {
        let mut layout = layout(16384, &[65536]);
        layout.files[0].url = Some(small_server().await);
        let site = Arc::new(Site {
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            guard: None,
            layout: Arc::new(layout),
            missing: Mutex::new(BTreeSet::new()),
            proven: AtomicBool::new(false),
        });
        let shared = Arc::new(Shared::default());
        let lanes = Arc::new(tokio::sync::Semaphore::new(1));
        let (say, mut said) = mpsc::channel(32);
        let mut lines = Vec::new();
        for piece in [3u32, 0, 2, 1] {
            let (line, blocks) = mpsc::unbounded_channel();
            shared.wanted.lock().insert((piece, 0));
            line.send((piece, 0, 16384)).unwrap();
            lines.push(line);
            tokio::spawn(one_piece(
                site.clone(),
                shared.clone(),
                lanes.clone(),
                1,
                blocks,
                say.clone(),
            ));
        }
        for _ in 0..4 {
            let out = tokio::time::timeout(Duration::from_secs(10), said.recv()).await;
            assert_eq!(out.expect("a piece never came").unwrap().data.len(), 16384);
        }
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn whole_files_are_read_in_runs_without_the_unwanted_ones() {
        let l = layout(10, &[10, 5, 0, 20, 7, 8]);
        assert_eq!(runs(&l, |_| true), [(0, 50)]);
        assert_eq!(runs(&l, |i| i != 1), [(0, 10), (15, 35)]);
        assert_eq!(runs(&l, |i| i != 0 && i != 4), [(10, 25), (42, 8)]);
        assert_eq!(runs(&l, |_| false), []);
    }
}
