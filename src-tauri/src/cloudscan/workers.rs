use super::*;

#[derive(Debug, Clone)]
pub(super) struct Item {
    pub(super) index: usize,
    pub(super) id: u64,
    pub(super) sha256: String,
    pub(super) size: u64,
    pub(super) name: String,
    pub(super) folder: String,
    pub(super) missing: Option<String>,
    pub(super) by_hash: Option<FileVerdict>,
    pub(super) attempts: u32,
}

pub(super) fn known_by_hash(answer: &Value) -> bool {
    answer["type"] == "result" && verdict_of(answer).verdict != "unknown"
}

pub(super) type Callback<'a, T> = Mutex<Box<dyn FnMut(usize, T) + Send + 'a>>;

pub(super) type FileCallback<'a> = Mutex<Box<dyn FnMut(usize, &FileVerdict) + Send + 'a>>;

pub(super) struct Shared<'a> {
    pub(super) server: &'a str,
    pub(super) files: &'a [PathBuf],
    pub(super) limit: u64,
    pub(super) options: &'a Options,
    pub(super) stop: &'a AtomicBool,
    pub(super) tune: &'a Tuning,
    pub(super) on_stage: Callback<'a, Stage>,
    pub(super) on_file: FileCallback<'a>,
    pub(super) results: Mutex<Vec<(usize, FileVerdict)>>,
    pub(super) queue: Mutex<Vec<Item>>,
    pub(super) checking: AtomicBool,
    pub(super) wake: Notify,
    pub(super) unreachable: Mutex<Option<Instant>>,
    pub(super) gave_up: Mutex<Option<String>>,
    pub(super) hashes: Mutex<HashMap<usize, String>>,
}

impl Shared<'_> {
    pub(super) fn stage(&self, index: usize, stage: Stage) {
        if let Ok(mut f) = self.on_stage.lock() {
            f(index, stage);
        }
    }

    pub(super) fn done(&self, index: usize, mut verdict: FileVerdict) {
        if verdict.sha256.is_empty() {
            if let Some(sha) = self.hashes.lock().ok().and_then(|h| h.get(&index).cloned()) {
                verdict.sha256 = sha.to_ascii_lowercase();
            }
        }
        if let Ok(mut f) = self.on_file.lock() {
            f(index, &verdict);
        }
        if let Ok(mut r) = self.results.lock() {
            r.push((index, verdict));
        }
    }

    pub(super) fn fail(&self, item: &Item, why: &str) {
        self.done(
            item.index,
            FileVerdict::new("error", why).by("hash", item.size, 0),
        );
    }

    pub(super) fn enqueue(&self, item: Item) {
        if let Ok(mut q) = self.queue.lock() {
            q.push(item);
        }
        self.wake.notify_waiters();
    }

    pub(super) fn retry(&self, mut item: Item, why: &str) {
        item.attempts += 1;
        if item.attempts >= MAX_ATTEMPTS {
            self.fail(&item, why);
        } else {
            self.enqueue(item);
        }
    }

    pub(super) fn take(&self) -> Option<Item> {
        let mut q = self.queue.lock().ok()?;
        let at = (0..q.len()).min_by_key(|&i| q[i].size)?;
        Some(q.swap_remove(at))
    }

    pub(super) fn queued(&self) -> usize {
        self.queue.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub(super) fn gave_up(&self) -> Option<String> {
        self.gave_up.lock().ok()?.clone()
    }

    pub(super) fn item(&self, index: usize, path: &Path, sha256: String, size: u64) -> Item {
        if let Ok(mut h) = self.hashes.lock() {
            h.insert(index, sha256.clone());
        }
        let given = self.options.given.get(path);
        Item {
            index,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1,
            sha256,
            size,
            name: given.map(|g| g.name.clone()).unwrap_or_else(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }),
            folder: given
                .map(|g| g.folder.clone())
                .unwrap_or_else(|| normalize_folder(path)),
            missing: given.and_then(|g| g.missing.clone()),
            by_hash: None,
            attempts: 0,
        }
    }

    pub(super) async fn open(
        &self,
        index: usize,
        permit: Option<SemaphorePermit<'static>>,
    ) -> Result<Session> {
        let mut permit = permit;
        let mut failures = 0usize;
        if !self.tune.keep_open.is_zero() && !stopped(self.stop) {
            if let Some(session) = parked(self.server, self.tune.keep_open).await {
                return Ok(session);
            }
        }
        loop {
            if stopped(self.stop) {
                bail!(STOPPED);
            }
            if let Some(why) = self.gave_up() {
                bail!(why);
            }
            let ticket = match permit.take() {
                Some(p) => p,
                None => tokio::select! {
                    p = CONNECTIONS.acquire() => p?,
                    _ = until_stopped(self.stop) => bail!(STOPPED),
                },
            };
            match Session::open(self.server, ticket).await {
                Ok(session) => {
                    if let Ok(mut u) = self.unreachable.lock() {
                        *u = None;
                    }
                    return Ok(session);
                }
                Err(e) if e.downcast_ref::<Rejected>().is_some() => {
                    let why = format!("{e:#}");
                    if let Ok(mut g) = self.gave_up.lock() {
                        *g = Some(why.clone());
                    }
                    bail!(why);
                }
                Err(e) => {
                    let since = self
                        .unreachable
                        .lock()
                        .map(|mut u| *u.get_or_insert_with(Instant::now))
                        .unwrap_or_else(|_| Instant::now());
                    if since.elapsed() >= self.tune.give_up {
                        let why = format!("could not reach the Multron Cloud server: {e:#}");
                        if let Ok(mut g) = self.gave_up.lock() {
                            *g = Some(why.clone());
                        }
                        bail!(why);
                    }
                    let wait = self.tune.delays[failures.min(self.tune.delays.len() - 1)];
                    failures += 1;
                    self.stage(index, Stage::Reconnecting);
                    pause(self.stop, wait).await?;
                }
            }
        }
    }
}

pub(super) async fn hash_one(sh: &Shared<'_>, index: usize) -> (usize, Result<(String, u64)>) {
    let total = sh.files.len();
    sh.stage(index, Stage::Hashing { done: index, total });
    let hashed = fingerprint(&sh.files[index], sh.options, sh.stop).await;
    (index, hashed)
}

pub(super) async fn checker(sh: &Shared<'_>) {
    let total = sh.files.len();
    let mut session: Option<Session> = None;
    let mut held: Vec<Item> = Vec::new();
    let mut start = 0;
    while start < total && !stopped(sh.stop) {
        if let Some(why) = sh.gave_up() {
            for index in start..total {
                sh.done(index, FileVerdict::new("error", why.clone()));
            }
            break;
        }
        let end = (start + session.as_ref().map_or(MAX_CHECKS_PER_MESSAGE, |s| s.batch)).min(total);
        let mut batch = Vec::new();
        let mut own: Vec<usize> = Vec::new();
        for (index, path) in sh.files.iter().enumerate().take(end).skip(start) {
            match sh.options.given.get(path) {
                Some(given) => match &given.problem {
                    Some(why) => sh.done(index, FileVerdict::new("error", why.clone())),
                    None => batch.push(sh.item(index, path, given.sha256.clone(), given.size)),
                },
                None => own.push(index),
            }
        }
        let mut hashing = futures_util::stream::iter(own)
            .map(|index| hash_one(sh, index))
            .buffered(sh.options.at_once());
        while let Some((index, hashed)) = hashing.next().await {
            let path = &sh.files[index];
            match hashed {
                Ok((sha256, size)) => batch.push(sh.item(index, path, sha256, size)),
                Err(_) if stopped(sh.stop) => break,
                Err(e) => sh.done(
                    index,
                    FileVerdict::new("error", format!("cannot read {}: {e:#}", path.display())),
                ),
            }
        }
        drop(hashing);
        start = end;
        while !batch.is_empty() && !stopped(sh.stop) {
            if session.is_none() {
                match sh.open(batch[0].index, None).await {
                    Ok(s) => session = Some(s),
                    Err(e) => {
                        let why = format!("{e:#}");
                        if !stopped(sh.stop) {
                            for item in batch.drain(..).chain(held.drain(..)) {
                                sh.fail(&item, &why);
                            }
                        }
                        break;
                    }
                }
            }
            let Some(s) = session.as_mut() else { break };
            if !s.check {
                for item in batch.drain(..) {
                    sh.enqueue(item);
                }
                break;
            }
            sh.stage(batch[0].index, Stage::Checking { count: batch.len() });
            match check(sh, s, &mut batch).await {
                Ok(()) => {
                    for item in batch.drain(..) {
                        s.held.insert(item.id);
                        held.push(item);
                    }
                    settle_held(sh, s, &mut held);
                }
                Err(_) if stopped(sh.stop) => break,
                Err(e) => {
                    if let Some(old) = session.take() {
                        drop(old);
                    }
                    let why = format!("{e:#}");
                    let mut again = Vec::new();
                    for mut item in batch.drain(..).chain(held.drain(..)) {
                        item.attempts += 1;
                        if item.attempts >= MAX_ATTEMPTS {
                            sh.fail(&item, &why);
                        } else {
                            again.push(item);
                        }
                    }
                    batch = again;
                }
            }
        }
    }
    let held_since = Instant::now();
    while !held.is_empty() && !stopped(sh.stop) {
        let Some(s) = session.as_mut() else {
            let mut again = std::mem::take(&mut held);
            match sh.open(again[0].index, None).await {
                Ok(new) => {
                    session = Some(new);
                    let s = session.as_mut().expect("just opened");
                    sh.stage(again[0].index, Stage::Checking { count: again.len() });
                    match check(sh, s, &mut again).await {
                        Ok(()) => {
                            for item in again.drain(..) {
                                s.held.insert(item.id);
                                held.push(item);
                            }
                        }
                        Err(e) => {
                            session = None;
                            let why = format!("{e:#}");
                            for mut item in again {
                                item.attempts += 1;
                                if item.attempts >= MAX_ATTEMPTS {
                                    sh.fail(&item, &why);
                                } else {
                                    held.push(item);
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    if !stopped(sh.stop) {
                        let why = format!("{e:#}");
                        for item in &again {
                            sh.fail(item, &why);
                        }
                    }
                }
            }
            continue;
        };
        settle_held(sh, s, &mut held);
        if held.is_empty() {
            break;
        }
        sh.stage(held[0].index, Stage::Waiting { count: held.len() });
        let left = sh.tune.held_timeout.saturating_sub(held_since.elapsed());
        match tokio::time::timeout(left, s.next_answer(sh.stop, sh.tune)).await {
            Ok(Ok(message)) => s.keep_late(message),
            Ok(Err(_)) if stopped(sh.stop) => break,
            Ok(Err(_)) => {
                session = None;
                for item in held.iter_mut() {
                    item.attempts += 1;
                }
                let (dead, live): (Vec<Item>, Vec<Item>) =
                    held.drain(..).partition(|i| i.attempts >= MAX_ATTEMPTS);
                for item in &dead {
                    sh.fail(item, "the connection to the cloud server was lost");
                }
                held = live;
            }
            Err(_) => {
                for item in held.drain(..) {
                    sh.fail(&item, STILL_ANALYZING);
                }
            }
        }
    }
    sh.checking.store(false, Ordering::Relaxed);
    sh.wake.notify_waiters();
    uploader(sh, session, None).await;
}

pub(super) fn dispatch(sh: &Shared<'_>, mut item: Item, answer: &Value) {
    let reuse = answer["type"] == "result"
        && sh
            .options
            .cache
            .as_deref()
            .is_some_and(|c| recently_analyzed(c, &item.sha256));
    if known_by_hash(answer) || reuse {
        sh.done(item.index, verdict_of(answer).by("hash", item.size, 0));
    } else {
        item.by_hash = (answer["type"] != "need_upload").then(|| verdict_of(answer));
        sh.enqueue(item);
    }
}

pub(super) async fn check(sh: &Shared<'_>, s: &mut Session, batch: &mut Vec<Item>) -> Result<()> {
    s.send_check(batch, sh.stop).await?;
    while !batch.is_empty() {
        let Ok(message) =
            tokio::time::timeout(sh.tune.check_idle, s.next_answer(sh.stop, sh.tune)).await
        else {
            break;
        };
        let message = message?;
        let id = message["id"].as_u64();
        match batch.iter().position(|i| Some(i.id) == id) {
            Some(p) => {
                let item = batch.swap_remove(p);
                dispatch(sh, item, &message);
            }
            None => s.keep_late(message),
        }
    }
    Ok(())
}

pub(super) fn settle_held(sh: &Shared<'_>, s: &mut Session, held: &mut Vec<Item>) {
    let mut waiting = Vec::new();
    for item in held.drain(..) {
        match s.late.remove(&item.id) {
            Some(a) => {
                s.held.remove(&item.id);
                dispatch(sh, item, &a);
            }
            None => waiting.push(item),
        }
    }
    *held = waiting;
}

pub(super) async fn uploader(
    sh: &Shared<'_>,
    session: Option<Session>,
    permit: Option<SemaphorePermit<'static>>,
) {
    let mut session = session;
    let mut permit = permit;
    let mut inflight: Vec<(Item, u64, Instant)> = Vec::new();
    while !stopped(sh.stop) {
        if let Some(s) = session.as_mut() {
            if let Some(p) = inflight
                .iter()
                .position(|(i, _, _)| s.late.contains_key(&i.id))
            {
                let (item, total, _) = inflight.swap_remove(p);
                s.held.remove(&item.id);
                let reply = s.late.remove(&item.id).unwrap_or_default();
                if reply["type"] == "result" {
                    if let Some(c) = sh.options.cache.as_deref() {
                        remember_analyzed(c, &item.sha256);
                    }
                }
                sh.done(
                    item.index,
                    verdict_of(&reply).by("upload", item.size, total),
                );
                continue;
            }
            if let Some(p) = inflight
                .iter()
                .position(|(_, _, at)| at.elapsed() >= sh.tune.result_timeout)
            {
                let (item, total, _) = inflight.swap_remove(p);
                s.held.remove(&item.id);
                sh.done(
                    item.index,
                    FileVerdict::new(
                        "error",
                        format!(
                            "Multron Cloud did not finish analyzing it within {} minutes; scan it again later",
                            sh.tune.result_timeout.as_secs() / 60
                        ),
                    )
                    .by("upload", item.size, total),
                );
                continue;
            }
        }
        let room = session.as_ref().map_or(1, |s| s.pipeline);
        if inflight.len() < room {
            if let Some(item) = sh.take() {
                if session.is_none() {
                    match sh.open(item.index, permit.take()).await {
                        Ok(s) => session = Some(s),
                        Err(e) => {
                            if stopped(sh.stop) {
                                break;
                            }
                            sh.fail(&item, &format!("{e:#}"));
                            continue;
                        }
                    }
                }
                let Some(s) = session.as_mut() else { continue };
                let path = &sh.files[item.index];
                let index = item.index;
                let mut stage = |st: Stage| sh.stage(index, st);
                match s
                    .upload(
                        path, &item, sh.limit, sh.options, sh.stop, sh.tune, &mut stage,
                    )
                    .await
                {
                    Ok(Upload::Done(v)) => sh.done(index, v),
                    Ok(Upload::Sent(total)) => {
                        s.held.insert(item.id);
                        inflight.push((item, total, Instant::now()));
                    }
                    Err(_) if stopped(sh.stop) => break,
                    Err(e) => {
                        let why = format!("{e:#}");
                        if why.starts_with("cannot read") {
                            sh.done(index, FileVerdict::new("error", why));
                            continue;
                        }
                        session = None;
                        sh.stage(index, Stage::Reconnecting);
                        sh.retry(item, &why);
                        for (item, _, _) in inflight.drain(..) {
                            sh.retry(item, &why);
                        }
                    }
                }
                continue;
            }
        }
        if inflight.is_empty() {
            if !sh.checking.load(Ordering::Relaxed) && sh.queued() == 0 {
                break;
            }
            tokio::select! {
                _ = sh.wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
            continue;
        }
        let Some(s) = session.as_mut() else { continue };
        if let Some((item, _, _)) = inflight.first() {
            sh.stage(item.index, Stage::Analyzing);
        }
        let deadline = inflight
            .iter()
            .map(|(_, _, at)| sh.tune.result_timeout.saturating_sub(at.elapsed()))
            .min()
            .unwrap_or(sh.tune.result_timeout);
        match tokio::time::timeout(deadline, s.next_answer(sh.stop, sh.tune)).await {
            Ok(Ok(message)) => s.keep_late(message),
            Ok(Err(_)) if stopped(sh.stop) => break,
            Ok(Err(e)) => {
                let why = format!("{e:#}");
                session = None;
                for (item, _, _) in inflight.drain(..) {
                    sh.stage(item.index, Stage::Reconnecting);
                    sh.retry(item, &why);
                }
            }
            Err(_) => {}
        }
    }
    if let Some(s) = session {
        if stopped(sh.stop) || sh.tune.keep_open.is_zero() || sh.gave_up().is_some() {
            s.close().await;
        } else {
            park(sh.server, s, sh.tune.keep_open);
        }
    }
}

pub(super) struct StopOnDrop(pub(super) Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}
