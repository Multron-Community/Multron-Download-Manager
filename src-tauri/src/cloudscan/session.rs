use super::*;

pub(super) const KEEP_OPEN: Duration = Duration::from_secs(15);
pub(super) static PARKED: Mutex<Vec<Parked>> = Mutex::new(Vec::new());

pub(super) struct Parked {
    pub(super) server: String,
    pub(super) session: Session,
    pub(super) since: Instant,
}

pub(super) fn server() -> String {
    std::env::var("MULTRON_CLOUD_SERVER")
        .ok()
        .filter(|s| url::Url::parse(s).is_ok_and(|u| is_local(&u)))
        .unwrap_or_else(|| SERVER.to_string())
}

pub(super) async fn connect(server: &str) -> Result<Box<dyn Wire>> {
    let url = url::Url::parse(server)?;
    if url.scheme() == "ws" && is_local(&url) {
        let host = url
            .host_str()
            .unwrap_or("127.0.0.1")
            .trim_matches(['[', ']']);
        let port = url.port().unwrap_or(80);
        let tcp = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio::net::TcpStream::connect((host, port)),
        )
        .await
        .map_err(|_| anyhow!(TIMED_OUT))??;
        return Ok(Box::new(tcp));
    }
    Ok(Box::new(connect_tls(server).await?))
}

pub(super) async fn connect_tls(server: &str) -> Result<impl Wire> {
    let url = url::Url::parse(server)?;
    if url.scheme() != "wss" {
        bail!("the cloud scan server must use wss:// (ws:// only on this computer)");
    }
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("the cloud scan address has no host"))?
        .to_string();
    let port = url.port().unwrap_or(443);
    let patience = if crate::net::proxy().is_some() {
        CONNECT_TIMEOUT * 3
    } else {
        CONNECT_TIMEOUT
    };
    tokio::time::timeout(patience, async {
        let wire = crate::net::dial(&host, port).await?;
        crate::net::secure(&host, wire).await
    })
    .await
    .map_err(|_| anyhow!(TIMED_OUT))?
}

pub(super) fn stopped(stop: &AtomicBool) -> bool {
    stop.load(Ordering::Relaxed)
}

pub(super) async fn until_stopped(stop: &AtomicBool) {
    while !stopped(stop) {
        tokio::time::sleep(STOP_POLL).await;
    }
}

pub(super) async fn pause(stop: &AtomicBool, wait: Duration) -> Result<()> {
    tokio::select! {
        _ = tokio::time::sleep(wait) => Ok(()),
        _ = until_stopped(stop) => bail!(STOPPED),
    }
}

pub(super) enum Upload {
    Done(FileVerdict),
    Sent(u64),
}

pub(super) struct Session {
    pub(super) ws: WebSocketStream<Box<dyn Wire>>,
    pub(super) check: bool,
    pub(super) brotli: bool,
    pub(super) batch: usize,
    pub(super) pipeline: usize,
    pub(super) rate: f64,
    pub(super) next_check: Option<Instant>,
    pub(super) last_seen: Instant,
    pub(super) last_sent: Instant,
    pub(super) held: HashSet<u64>,
    pub(super) late: HashMap<u64, Value>,
    pub(super) features: HashSet<String>,
    pub(super) engine: String,
    pub(super) _permit: SemaphorePermit<'static>,
}

impl Session {
    pub(super) async fn open(server: &str, permit: SemaphorePermit<'static>) -> Result<Self> {
        let stream = connect(server).await?;
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let (ws, _) = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio_tungstenite::client_async_with_config(server, stream, Some(config)),
        )
        .await
        .map_err(|_| anyhow!(TIMED_OUT))??;
        let mut session = Self {
            ws,
            check: false,
            brotli: false,
            batch: MAX_CHECKS_PER_MESSAGE,
            pipeline: 1,
            rate: DEFAULT_CHECKS_PER_SECOND,
            next_check: None,
            last_seen: Instant::now(),
            last_sent: Instant::now(),
            held: HashSet::new(),
            late: HashMap::new(),
            features: HashSet::new(),
            engine: String::new(),
            _permit: permit,
        };
        session
            .send(json!({ "type": "hello", "version": PROTOCOL, "client": CLIENT, "token": "" }))
            .await?;
        let reply = tokio::time::timeout(CONNECT_TIMEOUT, session.receive())
            .await
            .map_err(|_| anyhow!(TIMED_OUT))??;
        if reply["type"] != "hello_ok" {
            let why = reply["message"]
                .as_str()
                .or(reply["type"].as_str())
                .unwrap_or("no reason");
            return Err(Rejected(format!("the server rejected the connection: {why}")).into());
        }
        session.check = reply["version"].as_u64().unwrap_or(2) >= 3;
        session.brotli = reply["encodings"]
            .as_array()
            .is_some_and(|list| list.iter().any(|e| e == "br"));
        session.batch = reply["checkBatch"]
            .as_u64()
            .map_or(MAX_CHECKS_PER_MESSAGE, |n| {
                (n as usize).clamp(1, MAX_CHECKS_PER_MESSAGE)
            });
        session.pipeline = reply["pipeline"]
            .as_u64()
            .map_or(1, |n| (n as usize).clamp(1, MAX_PIPELINE));
        session.engine = reply["engine"].as_str().unwrap_or_default().to_string();
        session.features = reply["features"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|f| f.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(rate) = reply["checksPerSec"].as_f64().filter(|r| *r > 0.0) {
            session.rate = (rate * 0.85).max(1.0);
        }
        Ok(session)
    }

    pub(super) async fn send(&mut self, value: Value) -> Result<()> {
        self.ws.send(Message::text(value.to_string())).await?;
        self.last_sent = Instant::now();
        Ok(())
    }

    pub(super) async fn ping(&mut self) -> Option<Duration> {
        let mut best = None;
        for n in 0..PINGS {
            let started = Instant::now();
            self.ws.send(Message::Ping(vec![n].into())).await.ok()?;
            let answer = async {
                while let Some(Ok(message)) = self.ws.next().await {
                    if matches!(&message, Message::Pong(p) if p[..] == [n]) {
                        return true;
                    }
                }
                false
            };
            match tokio::time::timeout(PING_TIMEOUT, answer).await {
                Ok(true) => {}
                _ => return best,
            }
            let took = started.elapsed();
            best = Some(best.map_or(took, |b: Duration| b.min(took)));
        }
        best
    }

    pub(super) async fn still_answers(&mut self) -> bool {
        let question = vec![PINGS; 2];
        if self
            .ws
            .send(Message::Ping(question.clone().into()))
            .await
            .is_err()
        {
            return false;
        }
        let answer = async {
            while let Some(Ok(message)) = self.ws.next().await {
                if matches!(&message, Message::Pong(p) if p[..] == question[..]) {
                    return true;
                }
            }
            false
        };
        let alive = tokio::time::timeout(PING_TIMEOUT, answer)
            .await
            .unwrap_or(false);
        self.last_sent = Instant::now();
        self.last_seen = Instant::now();
        alive
    }

    pub(super) async fn wait_for_turn(
        &mut self,
        bytes: usize,
        rate: u64,
        stop: &AtomicBool,
        tune: &Tuning,
    ) -> Result<()> {
        let at = {
            let Ok(mut next) = NEXT_UPLOAD.lock() else {
                return Ok(());
            };
            let at = next.map_or_else(Instant::now, |n| n.max(Instant::now()));
            *next = Some(at + Duration::from_secs_f64(bytes as f64 / rate as f64));
            at
        };
        self.last_seen = Instant::now();
        loop {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            match tokio::time::timeout(left, self.next_answer(stop, tune)).await {
                Ok(message) => self.keep_late(message?),
                Err(_) => return Ok(()),
            }
        }
    }

    pub(super) async fn receive(&mut self) -> Result<Value> {
        loop {
            let message = self
                .ws
                .next()
                .await
                .ok_or_else(|| anyhow!("the server closed the connection"))??;
            self.last_seen = Instant::now();
            match message {
                Message::Text(text) => return Ok(serde_json::from_str(text.as_str())?),
                Message::Close(_) => bail!("the server closed the connection"),
                Message::Binary(_) => bail!("unexpected binary message from the server"),
                _ => {}
            }
        }
    }

    pub(super) async fn next_answer(&mut self, stop: &AtomicBool, tune: &Tuning) -> Result<Value> {
        loop {
            let ping_in = tune.keepalive.saturating_sub(self.last_sent.elapsed());
            let silent_left = tune.silent.saturating_sub(self.last_seen.elapsed());
            let message = tokio::select! {
                m = self.receive() => m?,
                _ = tokio::time::sleep(ping_in) => {
                    self.ws.send(Message::Ping(Vec::new().into())).await?;
                    self.last_sent = Instant::now();
                    continue;
                }
                _ = tokio::time::sleep(silent_left) => bail!("the connection to the cloud server was lost"),
                _ = until_stopped(stop) => bail!(STOPPED),
            };
            match message["id"].as_u64() {
                Some(n) if n != 0 => return Ok(message),
                _ if message["type"] == "error" => bail!(
                    "server error: {}",
                    message["message"].as_str().unwrap_or("unknown")
                ),
                _ => {}
            }
        }
    }

    pub(super) async fn answer(
        &mut self,
        id: u64,
        stop: &AtomicBool,
        tune: &Tuning,
    ) -> Result<Value> {
        tokio::time::timeout(tune.result_timeout, async {
            loop {
                let message = self.next_answer(stop, tune).await?;
                if message["id"].as_u64() == Some(id) {
                    return Ok(message);
                }
                self.keep_late(message);
            }
        })
        .await
        .map_err(|_| anyhow!(TIMED_OUT))?
    }

    pub(super) fn keep_late(&mut self, message: Value) {
        if let Some(id) = message["id"].as_u64().filter(|id| self.held.contains(id)) {
            self.late.insert(id, message);
        }
    }

    pub(super) async fn send_check(&mut self, batch: &[Item], stop: &AtomicBool) -> Result<()> {
        if let Some(at) = self.next_check {
            pause(stop, at.saturating_duration_since(Instant::now())).await?;
        }
        let items: Vec<Value> = batch
            .iter()
            .map(|i| json!({ "id": i.id, "name": i.name, "size": i.size, "sha256": i.sha256, "folder": i.folder }))
            .collect();
        self.send(json!({ "type": "check", "items": items }))
            .await?;
        self.next_check =
            Some(Instant::now() + Duration::from_secs_f64(batch.len() as f64 / self.rate));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn upload(
        &mut self,
        path: &Path,
        item: &Item,
        limit: u64,
        options: &Options,
        stop: &AtomicBool,
        tune: &Tuning,
        stage: &mut (dyn FnMut(Stage) + Send),
    ) -> Result<Upload> {
        if !options.uploads.allows(&item.name) {
            let verdict = item
                .by_hash
                .clone()
                .filter(|v| v.verdict == "unknown")
                .unwrap_or_else(|| FileVerdict::new("skipped", NOT_UPLOADED));
            let route = if verdict.verdict == "skipped" {
                "local"
            } else {
                "hash"
            };
            return Ok(Upload::Done(verdict.by(route, item.size, 0)));
        }
        if let Some(kind) = crate::archive::locked(path) {
            return Ok(Upload::Done(
                FileVerdict::new(
                    "locked",
                    if kind == crate::archive::Kind::Rar {
                        "password-protected RAR archive; extract it with WinRAR or 7-Zip and scan the files"
                    } else {
                        "password-protected archive; enter its password to scan the files inside"
                    },
                )
                .by("local", item.size, 0),
            ));
        }
        let too_big = || {
            FileVerdict::new(
                "skipped",
                format!("larger than the {} MB upload limit", limit / (1024 * 1024)),
            )
        };
        if item.size > limit {
            if let Some(v) = item.by_hash.clone().filter(|v| v.verdict == "unknown") {
                return Ok(Upload::Done(v.by("hash", item.size, 0)));
            }
            return Ok(Upload::Done(too_big().by("local", item.size, 0)));
        }
        if let Some(why) = &item.missing {
            return Ok(Upload::Done(
                item.by_hash
                    .clone()
                    .filter(|v| v.verdict == "unknown")
                    .unwrap_or_else(|| FileVerdict::new("error", why.clone()))
                    .by("local", item.size, 0),
            ));
        }
        let (pack, file) = (options.compress && self.brotli, path.to_path_buf());
        let prepared = tokio::task::spawn_blocking(move || prepare(&file, limit, pack)).await??;
        let (size, sha256, payload, packed) = match prepared {
            Ok(p) => p,
            Err(size) => return Ok(Upload::Done(too_big().by("local", size, 0))),
        };
        let total = payload.len() as u64;
        let mut message = json!({
            "type": "scan", "id": item.id, "name": item.name, "size": size, "sha256": sha256, "folder": item.folder
        });
        if item.by_hash.is_some() {
            message["rescan"] = json!(true);
        }
        if packed {
            message["encoding"] = json!("br");
            message["csize"] = json!(total);
        }
        self.send(message).await?;
        let ack = self.answer(item.id, stop, tune).await?;
        if ack["type"] != "send_file" {
            return Ok(Upload::Done(verdict_of(&ack).by("hash", size, 0)));
        }
        let mut sent = 0u64;
        stage(Stage::Uploading { sent, total });
        let step = chunk_size(options.upload_limit);
        let mut left = Bytes::from(payload);
        while !left.is_empty() {
            if stopped(stop) {
                bail!(STOPPED);
            }
            let chunk = left.split_to(step.min(left.len()));
            let length = chunk.len();
            if options.upload_limit > 0 {
                self.wait_for_turn(length, options.upload_limit, stop, tune)
                    .await?;
            }
            self.ws.send(Message::Binary(chunk)).await?;
            sent += length as u64;
            stage(Stage::Uploading { sent, total });
        }
        self.last_sent = Instant::now();
        self.last_seen = Instant::now();
        stage(Stage::Analyzing);
        Ok(Upload::Sent(total))
    }

    pub(super) async fn close(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(3), self.ws.close(None)).await;
    }
}

#[derive(Debug)]
pub(super) struct Rejected(pub(super) String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

pub(super) async fn parked(server: &str, keep_open: Duration) -> Option<Session> {
    loop {
        let found = {
            let mut list = PARKED.lock().ok()?;
            let at = list
                .iter()
                .position(|p| p.server == server && p.since.elapsed() < keep_open)?;
            list.swap_remove(at).session
        };
        let mut session = found;
        if session.still_answers().await {
            session.held.clear();
            session.late.clear();
            return Some(session);
        }
    }
}

pub(super) fn park(server: &str, session: Session, keep_open: Duration) {
    if let Ok(mut list) = PARKED.lock() {
        list.push(Parked {
            server: server.to_string(),
            session,
            since: Instant::now(),
        });
    }
    tokio::spawn(async move {
        tokio::time::sleep(keep_open).await;
        close_parked(keep_open).await;
    });
}

pub(super) async fn close_parked(older_than: Duration) {
    let old: Vec<Parked> = match PARKED.lock() {
        Ok(mut list) => {
            let (old, fresh) = std::mem::take(&mut *list)
                .into_iter()
                .partition(|p| p.since.elapsed() >= older_than);
            *list = fresh;
            old
        }
        Err(_) => return,
    };
    for p in old {
        p.session.close().await;
    }
}

pub async fn disconnect() {
    close_parked(Duration::ZERO).await;
}
