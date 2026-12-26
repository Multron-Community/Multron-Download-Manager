use super::*;

pub(super) const SLOW_TORRENT: u64 = 100 * 1024;
pub(super) const SLOW_ASK_AFTER: Duration = Duration::from_secs(60);
pub(super) const SLOW_SAY_AFTER: Duration = Duration::from_secs(90);
pub(super) const SLOW_LOOK_EVERY: Duration = Duration::from_secs(30);

pub(super) struct SlowTorrent {
    pub(super) since: Instant,
    pub(super) looked: Option<Instant>,
    pub(super) advice: Option<crate::torrent::SlowReason>,
}

pub(super) fn normalize_sha(s: Option<&str>) -> Result<Option<String>> {
    let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let token = s
        .split_whitespace()
        .find(|t| util::is_sha256_hex(t))
        .ok_or_else(|| anyhow!("SHA-256 must be 64 hexadecimal characters"))?;
    Ok(Some(token.to_ascii_lowercase()))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

const GIVES_WAY_AFTER: Duration = Duration::from_secs(60);

pub(super) struct Elsewhere {
    pub(super) origin: String,
    pub(super) priority: i8,
    pub(super) last: i64,
}

pub(super) fn next_elsewhere(entries: &[Entry], origin: &str) -> Option<Elsewhere> {
    let mut waiting: Vec<&Entry> = entries.iter().filter(|e| is_waiting(e)).collect();
    waiting.sort_by_key(|e| e.rec.queue_key());
    let last = waiting.iter().map(|e| e.rec.queue_order).max()?;
    waiting.iter().find_map(|e| {
        let own = url::Url::parse(&e.rec.url).ok()?;
        let own = own.origin().ascii_serialization();
        (own != origin).then_some(Elsewhere {
            origin: own,
            priority: e.rec.priority,
            last,
        })
    })
}

impl Entry {
    pub(super) fn can_start(&self) -> bool {
        self.rec.status == Status::Queued && self.run.is_none()
    }

    pub(super) fn queue_again(&mut self) {
        if !matches!(self.rec.status, Status::Paused | Status::Failed) {
            return;
        }
        self.rec.status = Status::Queued;
        self.rec.error = None;
        if self.rec.hash_state == HashState::Mismatch {
            self.rec.hash_state = HashState::Pending;
            self.rec.segments.clear();
            self.rec.downloaded = 0;
        }
    }

    pub(super) fn is_torrent(&self, hash: &Option<String>) -> bool {
        let own = self.rec.torrent.as_ref().and_then(|t| t.info_hash.as_ref());
        hash.as_ref().is_some_and(|h| {
            [own, self.live.hash.as_ref()]
                .into_iter()
                .flatten()
                .any(|x| x.eq_ignore_ascii_case(h))
        })
    }

    pub(super) fn ends_first(&self) -> bool {
        self.rec.status == Status::Queued && self.run.is_some()
    }

    pub(super) fn claim(&mut self, run: Running) -> bool {
        if !self.can_start() {
            return false;
        }
        self.rec.status = Status::Active;
        self.rec.error = None;
        self.live = Live {
            placed: self.live.finished,
            finished: self.live.finished,
            rules_done: self.live.rules_done,
            ..Live::default()
        };
        self.run = Some(run);
        true
    }
}

fn has_one_link(rec: &DownloadRecord) -> bool {
    rec.kind == Kind::Http || rec.media.as_ref().is_some_and(|m| m.stream)
}

impl Manager {
    pub(super) fn start(self: &Arc<Self>, id: &str) {
        let cancel = CancellationToken::new();
        let claimed = self.with_entry(id, |e| {
            let site_kb = if e.rec.speed_limit == 0 {
                self.settings
                    .read()
                    .site_limit(&e.rec.url)
                    .map(|l| l.speed_kb)
                    .unwrap_or(0)
            } else {
                e.rec.speed_limit
            };
            let limiter = Arc::new(Limiter::new(site_kb * 1024));
            let claimed = e.claim(Running {
                cancel: cancel.clone(),
                progress: None,
                limiter: limiter.clone(),
                last_received: 0,
                last_tick: Instant::now(),
                ema: 0.0,
                handle: None,
                media_attempt: None,
                progress_base: 0,
                progress_total: None,
                peak: 0,
            });
            claimed.then_some((e.rec.kind, limiter, util::part_path(&e.rec.path())))
        });
        let Some((kind, limit, part)) = claimed.flatten() else {
            return;
        };
        let this = self.clone();
        let id2 = id.to_string();
        let handle = tauri::async_runtime::spawn(async move {
            let result = match kind {
                Kind::Http | Kind::Media => this.clone().run_resilient(&id2, cancel, limit).await,
                Kind::Torrent => Ok(false),
            };
            this.on_finished(&id2, result).await;
        });
        let mut handle = Some(handle);
        let known = self.with_entry(id, |e| {
            if let Some(r) = e.run.as_mut() {
                r.handle = handle.take();
            }
        });
        if let (None, Some(removed)) = (known, handle) {
            tauri::async_runtime::spawn(async move {
                let _ = removed.await;
                let _ = tokio::fs::remove_file(part).await;
            });
        }
        self.mark_dirty();
    }

    pub(super) async fn wait_for_host(
        &self,
        id: &str,
        secs: u64,
        cancel: &CancellationToken,
    ) -> bool {
        for left in (1..=secs.min(crate::engine::MAX_HOST_WAIT)).rev() {
            self.with_entry(id, |e| {
                e.live.phase = Some("waiting for host".into());
                e.live.speed = 0;
                e.live.eta = Some(left);
            });
            self.mark_dirty();
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
        true
    }

    pub(super) async fn run_resilient(
        self: Arc<Self>,
        id: &str,
        cancel: CancellationToken,
        limit: Arc<Limiter>,
    ) -> Result<bool> {
        const MAX_RECOVERIES: u32 = 8;
        const MAX_HOST_WAITS: u32 = 20;
        const MAX_DAMAGED: u32 = 2;
        const MAX_HELPER_REPAIRS: u32 = 2;
        const REAL_PROGRESS: u64 = 1 << 20;
        let mut recoveries = 0u32;
        let mut waits = 0u32;
        let mut refreshes = 0u32;
        let mut restarts = 0u32;
        let mut damaged = 0u32;
        let mut repairs = 0u32;
        let mut furthest = self.record(id)?.downloaded;
        tokio::select! {
            _ = cancel.cancelled() => return Ok(false),
            safe = self.link_is_safe(id) => safe?,
        }
        loop {
            if !self.wait_for_adapter(id, &cancel).await {
                return Ok(false);
            }
            let rec = self.record(id)?;
            let result = match rec.kind {
                Kind::Media => self.clone().run_media(id, cancel.clone()).await,
                _ => {
                    self.clone()
                        .run_http(id, cancel.clone(), limit.clone())
                        .await
                }
            };
            let err = match result {
                Err(e) if !cancel.is_cancelled() => e,
                other => return other,
            };
            if err.is::<engine::Changed>() {
                self.with_entry(id, |e| {
                    e.rec.segments.clear();
                    e.rec.downloaded = 0;
                });
                restarts += 1;
                if restarts > 2 {
                    return Err(err);
                }
                tracing::info!("{} changed on the server, starting it over", rec.url);
                continue;
            }
            let now = self.record(id)?.downloaded;
            if rec.kind == Kind::Http && now >= furthest + REAL_PROGRESS {
                furthest = now;
                (recoveries, waits, refreshes) = (0, 0, 0);
            }
            if crate::security::antivirus_error(&err).is_some()
                || err.is::<engine::AlwaysCutShort>()
                || recoveries >= MAX_RECOVERIES
            {
                return Err(err);
            }
            if let Some(why) = media::secure_connection_refused(&format!("{err:#}")) {
                if self.record(id)?.downloaded == 0 {
                    tracing::warn!("{}: {err:#}", rec.url);
                    return Err(anyhow!(why));
                }
            }
            let failure = media::classify_failure(&format!("{err:#}"));
            if let media::Failure::Wait(secs) = failure {
                waits += 1;
                if waits > MAX_HOST_WAITS {
                    return Err(err);
                }
                tracing::info!(
                    "{} asks to wait {secs} s ({waits}/{MAX_HOST_WAITS})",
                    rec.url
                );
                if !self.wait_for_host(id, secs, &cancel).await {
                    return Ok(false);
                }
                continue;
            }
            if failure == media::Failure::Expired {
                refreshes += 1;
                if refreshes > 2 {
                    return Err(err);
                }
            }
            if failure == media::Failure::Corrupt {
                damaged += 1;
                if damaged > MAX_DAMAGED {
                    return Err(err);
                }
            }
            if failure == media::Failure::Helper {
                repairs += 1;
                if repairs > MAX_HELPER_REPAIRS {
                    return Err(err);
                }
                self.tools.check_ffmpeg_again();
            }
            if failure == media::Failure::Other
                || (failure == media::Failure::Corrupt && rec.kind != Kind::Media)
            {
                return Err(err);
            }
            recoveries += 1;
            tracing::warn!(
                "{} failed ({failure:?}), recovering ({recoveries}/{MAX_RECOVERIES}): {err:#}",
                rec.url
            );
            if failure == media::Failure::Corrupt {
                self.discard_media_pieces(id).await;
            }
            if !self.wait_for_network(id, &rec.url, &cancel).await {
                return Ok(false);
            }
            let phase = if failure == media::Failure::Expired {
                "refreshing link"
            } else {
                "retrying"
            };
            self.with_entry(id, |e| {
                e.live.phase = Some(phase.into());
                e.live.speed = 0;
                e.live.eta = None;
            });
            self.mark_dirty();
            let pause = Duration::from_secs((2 * recoveries as u64).min(20));
            tokio::select! {
                _ = cancel.cancelled() => return Ok(false),
                _ = tokio::time::sleep(pause) => {}
            }
        }
    }

    pub(super) async fn wait_for_adapter(&self, id: &str, cancel: &CancellationToken) -> bool {
        let mut announced = false;
        loop {
            let Some(ip) = self.settings.read().bind_ip() else {
                return !cancel.is_cancelled();
            };
            if crate::net::has_address(ip) {
                return !cancel.is_cancelled();
            }
            if !announced {
                announced = true;
                tracing::info!("waiting for the network adapter with {ip}");
                self.with_entry(id, |e| {
                    e.live.phase = Some("waiting for adapter".into());
                    e.live.speed = 0;
                    e.live.eta = None;
                });
                self.mark_dirty();
            }
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            }
        }
    }

    pub(super) async fn wait_for_network(
        &self,
        id: &str,
        url: &str,
        cancel: &CancellationToken,
    ) -> bool {
        let origin = url::Url::parse(url)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.origin().ascii_serialization());
        let Some(origin) = origin else {
            return !cancel.is_cancelled();
        };
        let client = self.http.read().clone();
        let mut announced = false;
        let since = std::time::Instant::now();
        loop {
            let reachable = tokio::select! {
                _ = cancel.cancelled() => return false,
                r = client.get(&origin).timeout(Duration::from_secs(8)).send() => r.is_ok(),
            };
            if reachable {
                return true;
            }
            if !announced {
                announced = true;
                self.with_entry(id, |e| {
                    e.live.phase = Some("waiting for network".into());
                    e.live.speed = 0;
                    e.live.eta = None;
                });
                self.mark_dirty();
            }
            if since.elapsed() >= GIVES_WAY_AFTER && self.gives_way(id, &origin, &client).await {
                return false;
            }
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            }
        }
    }

    async fn gives_way(&self, id: &str, origin: &str, client: &reqwest::Client) -> bool {
        let Some(next) = next_elsewhere(&self.entries.lock(), origin) else {
            return false;
        };
        let asked = client.get(&next.origin).timeout(Duration::from_secs(8));
        if asked.send().await.is_err() {
            return false;
        }
        let went = self.with_entry(id, |e| {
            let runs = e.rec.status == Status::Active;
            if runs {
                e.rec.status = Status::Queued;
                e.rec.queue_order = next.last + 1;
                e.rec.priority = e.rec.priority.min(next.priority);
            }
            runs
        });
        if went == Some(true) {
            tracing::info!("{origin} does not answer, {} goes first", next.origin);
            self.mark_dirty();
        }
        went == Some(true)
    }

    pub(super) async fn on_finished(self: &Arc<Self>, id: &str, result: Result<bool>) {
        let mut notify: Option<(&str, String)> = None;
        let leaving = self.leaving.load(Ordering::SeqCst);
        self.with_entry(id, |e| {
            e.run = None;
            e.live.speed = 0;
            e.live.eta = None;
            e.live.connections = 0;
            match &result {
                Ok(true) => {
                    if e.rec.status != Status::Failed {
                        e.rec.status = Status::Completed;
                        e.rec.completed_at = Some(now_ms());
                        e.rec.error = None;
                        if let Some(t) = e.rec.total {
                            e.rec.downloaded = t;
                        }
                        e.rec.segments.clear();
                        e.live.phase = None;
                        notify = Some(("done", e.rec.name.clone()));
                    }
                }
                Ok(false) | Err(_) if goes_on_later(leaving, &e.rec) => {}
                Ok(false) => {
                    if e.rec.status == Status::Active {
                        e.rec.status = Status::Paused;
                    }
                }
                Err(err) => {
                    if e.rec.status == Status::Active
                        && e.rec.kind == Kind::Http
                        && !e.rec.mirrors.is_empty()
                        && (e.rec.mirror_tries as usize) < e.rec.mirrors.len()
                        && crate::security::antivirus_error(err).is_none()
                    {
                        let next = e.rec.mirrors.remove(0);
                        let old = e.rec.move_to(next);
                        e.rec.mirrors.push(old);
                        e.rec.mirror_tries += 1;
                        e.rec.link_check.clear();
                        e.rec.segments.clear();
                        e.rec.downloaded = 0;
                        e.rec.status = Status::Queued;
                        e.rec.error = Some(format!("{err:#} — trying the next mirror"));
                    } else if e.rec.status == Status::Active {
                        e.rec.status = Status::Failed;
                        e.rec.link_gone = false;
                        if let Some(why) = crate::security::antivirus_error(err) {
                            e.rec.error = Some(why.to_string());
                            e.rec.scan_state = "threat".into();
                            e.rec.scan_detail = Some(why.to_string());
                            notify = Some(("threat", format!("{}: {why}", e.rec.name)));
                        } else if crate::security::access_denied(err) {
                            let why = "access denied: the file or folder may be open in another program or protected, or your antivirus may have blocked it";
                            e.rec.error = Some(format!("{why} ({err:#})"));
                            notify = Some(("failed", format!("{}: {why}", e.rec.name)));
                        } else {
                            let words = format!("{err:#}");
                            e.rec.link_gone = has_one_link(&e.rec) && media::link_is_gone(&words);
                            e.rec.error = Some(words);
                            notify = Some(("failed", format!("{}: {err}", e.rec.name)));
                        }
                    }
                }
            }
        });
        if notify.as_ref().is_some_and(|(k, _)| *k == "done") {
            self.with_entry(id, |e| e.rec.mirror_tries = 0);
            self.finish_with_rules(id).await;
        }
        if let Some(rec) = self.with_entry(id, |e| e.rec.clone()) {
            if rec.status == Status::Completed {
                if let Some(c) = rec.media.as_ref().and_then(|m| m.cookies_file.clone()) {
                    let _ = std::fs::remove_file(c);
                }
                if notify.is_some() {
                    self.run_on_complete(&rec);
                    self.after_download(rec.clone());
                }
            }
        }
        if let Some((key, body)) = notify {
            self.one_is_done();
            self.notify(Some(id), key, &body);
            if key == "failed" {
                self.ask_for_a_link(id);
            }
        }
        self.mark_dirty();
        self.schedule();
        self.emit_now();
        self.persisted().await;
        self.forget_finished(id);
    }

    pub(super) fn fail(&self, id: &str, msg: String) {
        self.with_entry(id, |e| {
            e.rec.status = Status::Failed;
            e.rec.error = Some(msg);
            e.run = None;
        });
        self.mark_dirty();
        self.emit_now();
    }

    pub(super) async fn run_http(
        self: Arc<Self>,
        id: &str,
        cancel: CancellationToken,
        limiter: Arc<Limiter>,
    ) -> Result<bool> {
        if self.finished_before(id).await {
            return Ok(true);
        }
        let rec = self.record(id)?;
        if let Some(pick) = rec.archive.clone() {
            self.with_entry(id, |e| e.live.phase = Some("connecting".into()));
            return self.run_archive_entry(id, rec, pick, cancel, limiter).await;
        }
        let settings = self.settings();
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        self.with_entry(id, |e| e.live.phase = Some("connecting".into()));

        let resolved = resolver::resolve(&client, &rec.url).await?;
        let mut probe = engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
        if headers.get(USER_AGENT).and_then(|v| v.to_str().ok()) == Some(engine::APP_USER_AGENT) {
            self.with_entry(id, |e| {
                e.rec.user_agent = Some(engine::APP_USER_AGENT.to_string())
            });
        }
        if probe.total.is_none() {
            probe.total = resolved.size;
        }
        if probe
            .content_type
            .as_deref()
            .map(|c| c.starts_with("text/html"))
            .unwrap_or(false)
            && resolved.service.is_none()
            && !matches!(util::extension(&rec.name).as_str(), "html" | "htm")
        {
            if let Ok(resp) = client
                .get(resolved.url.as_str())
                .headers(headers.clone())
                .send()
                .await
            {
                if let Ok(html) = util::limited_text(resp, util::MAX_PAGE).await {
                    if let Some(kind) = crate::clicknload::captcha_in(&html) {
                        self.captcha_needed(&rec.url, kind, Some(id));
                        bail!("the site asks you to solve a CAPTCHA ({kind}) before it gives the file. Open the link in your browser, solve it there, and the browser extension sends the download here");
                    }
                }
            }
            bail!("the link opens a web page instead of a file (it may have expired or need a login). Try adding it from the browser extension");
        }
        if let Some(why) = crate::security::refused_by_lists(
            &settings,
            &probe.final_url,
            Some(&rec.name),
        )
        .or_else(|| {
            crate::security::refused_unencrypted(&settings, &probe.final_url, Some(&rec.name))
                .map(str::to_string)
        }) {
            bail!(why);
        }
        let rec = self.settle_place(id)?;
        if !self.place_is_clear(&rec, &cancel).await {
            return Ok(false);
        }
        let part = util::part_path(&rec.path());
        let part_ok = tokio::fs::metadata(&part)
            .await
            .map(|m| Some(m.len()) == probe.total)
            .unwrap_or(false);
        let unchanged = match (&rec.validator, &probe.validator) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        let same_file = part_ok
            && unchanged
            && probe.total.is_some()
            && probe.total == rec.total
            && probe.resumable;
        let segments = if same_file {
            rec.segments.clone()
        } else {
            Vec::new()
        };
        let site_cap = settings
            .site_limit(&rec.url)
            .map(|l| l.max_connections)
            .filter(|m| *m > 0);
        let exception = settings.server_connections(&rec.url);
        let wanted = exception.unwrap_or(rec.threads);
        let mut threads = site_cap.map_or(wanted, |m| wanted.min(m).max(1));
        let growing =
            settings.auto_connections && site_cap.is_none() && exception.is_none() && threads > 1;
        if growing
            && settings.fast_start_big_files
            && probe.resumable
            && rec.threads == settings.threads
            && !self.global_limit.limited()
            && !limiter.limited()
        {
            let done = if same_file { rec.downloaded } else { 0 };
            threads = engine::fast_start(
                threads,
                probe.total.map(|t| t.saturating_sub(done)),
                settings.fast_start_min_mb as u64 * 1024 * 1024,
            );
        }
        let progress = Progress::new(probe.total, &segments, threads);
        if growing {
            progress.allow_growth(engine::GROW_CAP.max(threads));
        }
        self.with_entry(id, |e| {
            e.rec.total = probe.total;
            e.rec.resumable = probe.resumable;
            e.rec.validator = probe.validator.clone();
            if !same_file {
                e.rec.segments.clear();
                e.rec.downloaded = 0;
            }
            e.live.phase = Some("downloading".into());
            if let Some(r) = e.run.as_mut() {
                r.progress = Some(progress.clone());
                r.peak = 0;
                r.last_received = 0;
                r.last_tick = Instant::now();
            }
        });

        if same_file && names::started(&rec) {
            engine::let_go(&resolved.url);
        }
        if !same_file && part.exists() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        let headers = engine::headers_after_redirect(headers, &resolved.url, &probe.final_url);
        let job = Arc::new(engine::Job {
            client,
            url: probe.final_url.clone(),
            headers,
            part: part.clone(),
            resumable: probe.resumable,
            progress: progress.clone(),
            cancel,
            limiters: vec![self.global_limit.clone(), limiter],
            retries: settings.retries,
            transform: resolved.transform,
            if_range: probe.validator.clone(),
            max_request: None,
            window: None,
        });
        let done = engine::run(job).await;
        engine::let_go(&resolved.url);
        self.with_entry(id, |e| {
            e.rec.segments = progress.segments();
            e.rec.downloaded = progress.downloaded();
            if e.rec.total.is_none() {
                e.rec.total = progress.total();
            }
        });
        if !done? {
            return Ok(false);
        }

        if !part.exists() {
            bail!(
                "the file was removed right after it was downloaded, most likely by your antivirus"
            );
        }
        let target = self.put_in_place(id, &rec, &part).await?;
        self.verify_hash(id, &target).await;
        Ok(true)
    }

    pub async fn verify_hash(&self, id: &str, path: &Path) {
        let (expected, ask) = match self.with_entry(id, |e| e.rec.sha256_expected.clone()) {
            Some(exp) => (exp, self.settings.read().ask_sha256),
            None => return,
        };
        if expected.is_none() && !ask {
            return;
        }
        self.with_entry(id, |e| {
            e.rec.hash_state = HashState::Verifying;
            e.live.phase = Some("verifying".into());
        });
        self.emit_now();
        let p = path.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&p)).await;
        let actual = match actual {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                self.with_entry(id, |en| {
                    en.rec.hash_state = HashState::None;
                    en.rec.error = Some(format!("could not hash the file: {e:#}"));
                });
                return;
            }
            Err(_) => return,
        };
        if self.settings.read().cloud_fingerprint_cache {
            let cache = self.paths.data.join("cloud-fingerprints.json");
            crate::cloudscan::learn_fingerprint(&cache, path, &actual);
        }
        let mut message = None;
        self.with_entry(id, |e| {
            e.live.phase = None;
            e.rec.sha256_actual = Some(actual.clone());
            match &expected {
                Some(exp) if exp.eq_ignore_ascii_case(&actual) => {
                    e.rec.hash_state = HashState::Ok;
                    message = Some(("hash_ok", e.rec.name.clone()));
                }
                Some(exp) => {
                    e.rec.hash_state = HashState::Mismatch;
                    e.rec.status = Status::Failed;
                    e.rec.error = Some(format!(
                        "SHA-256 mismatch: expected {exp}, got {actual}. The file may be corrupted or tampered with."
                    ));
                    message = Some(("hash_bad", e.rec.name.clone()));
                }
                None => e.rec.hash_state = HashState::Computed,
            }
        });
        if let Some((k, body)) = message {
            self.notify(Some(id), k, &body);
        }
        self.mark_dirty();
    }

    pub async fn set_expected_hash(self: &Arc<Self>, id: &str, hash: Option<String>) -> Result<()> {
        let sha = normalize_sha(hash.as_deref())?;
        let rec = self.record(id)?;
        self.with_entry(id, |e| {
            e.rec.sha256_expected = sha.clone();
            e.rec.hash_state = if sha.is_some() {
                HashState::Pending
            } else {
                HashState::None
            };
        });
        if rec.kind == Kind::Http && matches!(rec.status, Status::Completed | Status::Failed) {
            let path = rec.path();
            if path.is_file() {
                if rec.status == Status::Failed && rec.hash_state == HashState::Mismatch {
                    self.with_entry(id, |e| {
                        e.rec.status = Status::Completed;
                        e.rec.error = None;
                    });
                }
                self.verify_hash(id, &path).await;
            }
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }
}
