use super::*;

pub(super) const FLUSH_AT: usize = 1024 * 1024;
pub(super) const SLOW_AFTER: f64 = 6.0;
pub(super) const SLOW_SHARE: f64 = 0.3;
pub(super) const SLOW_MIN_LEFT: u64 = 4 * 1024 * 1024;
pub(super) const SLOW_CHECK_EVERY: Duration = Duration::from_secs(2);

pub(super) async fn run_segmented(job: Arc<Job>, total: u64) -> Result<bool> {
    let part = job.part.clone();
    let file = tokio::task::spawn_blocking(move || -> std::io::Result<File> {
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part)?;
        if f.metadata()?.len() != total {
            preallocate(&f, total)?;
        }
        Ok(f)
    })
    .await?
    .with_context(|| format!("could not open {}", job.part.display()))?;
    let file = Arc::new(file);
    job.progress.init_segments(total);

    let workers_cancel = job.cancel.child_token();
    let mut set: JoinSet<Result<()>> = JoinSet::new();
    let mut failures = 0u32;
    let mut gave_up = 0u32;
    let mut failed_at = 0u64;
    let mut last_error: Option<anyhow::Error> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let mut grower = Grower::new(job.progress.received.load(Ordering::Relaxed));
    let mut moved_at = (
        Instant::now(),
        job.progress.received.load(Ordering::Relaxed),
    );

    loop {
        let received = job.progress.received.load(Ordering::Relaxed);
        if received != moved_at.1 {
            moved_at = (Instant::now(), received);
        } else if moved_at.0.elapsed() >= ALL_QUIET {
            moved_at.0 = Instant::now();
            if let Some(next) = job.progress.ease_off(set.len() as u32) {
                tracing::warn!(
                    "no data from any of {} connections for {} s; going on with {next}",
                    set.len(),
                    ALL_QUIET.as_secs()
                );
            }
        }
        let target = job.progress.target.load(Ordering::Relaxed).max(1);
        let fail_limit = (target * 2).max(4);
        let mut spawned = 0;
        while (set.len() as u32) < target
            && spawned < target
            && failures < fail_limit
            && job.progress.has_work()
        {
            set.spawn(worker(job.clone(), file.clone(), workers_cancel.clone()));
            spawned += 1;
        }
        let running = set.len() as u32;
        if running > target && job.progress.retire.load(Ordering::Relaxed) == 0 {
            job.progress
                .retire
                .store(running - target, Ordering::Relaxed);
        }
        job.progress.connections.store(running, Ordering::Relaxed);
        grower.tick(&job, running, gave_up);

        if set.is_empty() {
            if job.progress.is_complete() {
                break;
            }
            if job.cancel.is_cancelled() {
                return Ok(false);
            }
            return Err(last_error.unwrap_or_else(|| anyhow!("download stalled")));
        }

        tokio::select! {
            _ = job.cancel.cancelled() => {
                while set.join_next().await.is_some() {}
                let f = file.clone();
                let _ = tokio::task::spawn_blocking(move || f.sync_data()).await;
                return Ok(false);
            }
            Some(res) = set.join_next() => {
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(e))
                        if e.is::<DiskError>() || e.is::<RangeIgnored>() || e.is::<Changed>() =>
                    {
                        workers_cancel.cancel();
                        while set.join_next().await.is_some() {}
                        return Err(e);
                    }
                    Ok(Err(e)) if e.is::<Spent>() => {
                        tracing::debug!("{e:#}");
                        failures += 1;
                        last_error = Some(e);
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("connection gave up: {e:#}");
                        let received = job.progress.received.load(Ordering::Relaxed);
                        if received >= failed_at + KEEP_TRYING_AFTER {
                            failures = 0;
                        }
                        failed_at = received;
                        failures += 1;
                        gave_up += 1;
                        last_error = Some(e);
                    }
                    Err(join) => {
                        failures += 1;
                        gave_up += 1;
                        last_error = Some(anyhow!("worker crashed: {join}"));
                    }
                }
            }
            _ = tick.tick() => {}
        }
    }

    workers_cancel.cancel();
    let f = file.clone();
    tokio::task::spawn_blocking(move || f.sync_all()).await??;
    Ok(true)
}

pub(super) enum SegEnd {
    Done,
    More,
    Cancelled,
    Retired,
}

pub(super) struct Working<'a>(pub(super) &'a Progress, pub(super) bool);

pub(super) struct Streaming<'a>(pub(super) &'a Progress);

impl Drop for Streaming<'_> {
    fn drop(&mut self) {
        self.0.streaming.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        if self.1 {
            self.0.stopped_working();
        }
    }
}

pub(super) async fn worker(
    job: Arc<Job>,
    file: Arc<File>,
    cancel: CancellationToken,
) -> Result<()> {
    let mut errors = 0u32;
    let mut misplaced = false;
    let mut speed = None;
    let mut worked = Working(&job.progress, false);
    loop {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let Some(idx) = job.progress.claim(speed) else {
            return Ok(());
        };
        let started_at = job.progress.segs.lock()[idx].pos;
        let outcome = loop {
            let outcome = fetch_segment(&job, &file, idx, &cancel).await;
            if matches!(outcome, Ok(SegEnd::More)) && !cancel.is_cancelled() {
                continue;
            }
            break outcome;
        };
        let moved = job.progress.segs.lock()[idx].pos.saturating_sub(started_at);
        speed = job.progress.release(idx).or(speed);
        if moved > 0 && !worked.1 {
            worked.1 = true;
            job.progress.started_working();
        }
        match outcome {
            Ok(SegEnd::Done) | Ok(SegEnd::More) => errors = 0,
            Ok(SegEnd::Cancelled) | Ok(SegEnd::Retired) => return Ok(()),
            Err(e) if e.is::<Refused>() && !worked.1 && job.progress.give_way() => {
                tracing::debug!("the site refused one more connection: {e:#}");
                return Ok(());
            }
            Err(e) if e.is::<DiskError>() || e.is::<Changed>() => return Err(e),
            Err(e) if e.is::<Spent>() => {
                job.progress.give_way();
                return Err(e);
            }
            Err(e) if e.is::<RangeIgnored>() && job.window.is_none() => return Err(e),
            Err(e)
                if misplaced
                    && e.is::<WrongRange>()
                    && job.window.is_none()
                    && !job.progress.ranges_work.load(Ordering::Relaxed) =>
            {
                tracing::warn!("{e:#}");
                return Err(RangeIgnored(StatusCode::PARTIAL_CONTENT).into());
            }
            Err(e) => {
                misplaced = e.is::<WrongRange>();
                if moved >= MIN_SPLIT {
                    errors = 0;
                }
                errors += 1;
                if errors > retries_for(&e, job.retries) {
                    return Err(e);
                }
                tracing::debug!("segment error (retry {errors}): {e:#}");
                let backoff = Duration::from_millis(400 * 2u64.pow(errors.min(5)));
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
        }
    }
}

pub(super) struct SegWriter<'a> {
    pub(super) job: &'a Job,
    pub(super) file: &'a File,
    pub(super) idx: usize,
    pub(super) buf: Vec<u8>,
    pub(super) offset: u64,
}

impl SegWriter<'_> {
    pub(super) fn flush(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        tokio::task::block_in_place(|| util::write_all_at(self.file, &self.buf, self.offset))?;
        self.offset += self.buf.len() as u64;
        self.buf.clear();
        self.job.progress.segs.lock()[self.idx].written = self.offset;
        Ok(())
    }
}

pub(super) async fn fetch_segment(
    job: &Job,
    file: &File,
    idx: usize,
    cancel: &CancellationToken,
) -> Result<SegEnd> {
    let (start, end) = {
        let segs = job.progress.segs.lock();
        (segs[idx].pos, segs[idx].end)
    };
    if start >= end {
        return Ok(SegEnd::Done);
    }
    let request_end = job
        .max_request
        .map_or(end, |m| end.min(start + m.max(MIN_STEAL)));
    let (base, remote_total) = match job.window {
        Some((base, size)) => (base, Some(size)),
        None => (0, job.progress.total()),
    };
    let held = if start == 0 && job.window.is_none() {
        take_held(&job.url).filter(|r| {
            r.status() == StatusCode::PARTIAL_CONTENT
                && r.headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range)
                    .is_some_and(|(s, _, t)| s == 0 && t == remote_total)
        })
    } else {
        None
    };
    let held_stream = held.is_some();
    let resp = match held {
        Some(resp) => {
            job.progress.held.store(true, Ordering::Relaxed);
            resp
        }
        None => {
            let range = format!("bytes={}-{}", base + start, base + request_end - 1);
            let mut request = job
                .client
                .get(&job.url)
                .headers(job.headers_now())
                .header(RANGE, range.as_str());
            if let Some(v) = &job.if_range {
                request = request.header(IF_RANGE, v.as_str());
            }
            let request = request.send();
            tokio::pin!(request);
            let asked_at = Instant::now();
            let others_then = job.progress.received.load(Ordering::Relaxed);
            let resp = loop {
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(SegEnd::Cancelled),
                    r = &mut request => break r?,
                    _ = tokio::time::sleep(STALL_AFTER) => {
                        if job.progress.should_retire() {
                            return Ok(SegEnd::Retired);
                        }
                        if asked_at.elapsed() >= RECONNECT_QUIET
                            && job.progress.received.load(Ordering::Relaxed) == others_then
                        {
                            bail!("the server did not answer; reconnecting");
                        }
                    }
                }
            };
            job.progress.answered_by(&resp);
            match job.as_the_app(resp, Some(range), cancel).await {
                Some(resp) => resp,
                None => return Ok(SegEnd::Cancelled),
            }
        }
    };
    let status = resp.status();
    let others_work = job.progress.held.load(Ordering::Relaxed)
        || job.progress.received.load(Ordering::Relaxed) > 0;
    let whole_file = status == StatusCode::OK
        && remote_total.is_some()
        && resp.content_length() == remote_total
        && !resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/"));
    if status.is_success() && !job.progress.same_file(resp.headers()) {
        return Err(Changed.into());
    }
    if status != StatusCode::PARTIAL_CONTENT
        && others_work
        && !whole_file
        && host_wait(status, resp.headers()).is_none()
    {
        return Err(Spent(status).into());
    }
    if status != StatusCode::PARTIAL_CONTENT {
        if status.is_success() {
            if job
                .if_range
                .as_deref()
                .is_some_and(|v| validator(resp.headers()).as_deref() != Some(v))
            {
                bail!("the file changed on the server; restart the download");
            }
            return Err(RangeIgnored(status).into());
        }
        if let Some(wait) = host_wait(status, resp.headers()) {
            return Err(Refused(format!("HTTP {status}; the site asks to wait {wait} s")).into());
        }
        return Err(Rejected(status).into());
    }
    if wrapped_parts(&resp) {
        return Err(RangeIgnored(status).into());
    }
    let _streaming = job.progress.streaming();
    let served = resp
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range);
    match (served, remote_total) {
        (Some((s, _, _)), _) if s != base + start => {
            return Err(WrongRange {
                asked: base + start,
                got: s,
            }
            .into());
        }
        (Some((_, _, Some(t))), Some(total)) if t != total => {
            tracing::warn!("the file size changed on the server ({total} → {t} bytes)");
            return Err(Changed.into());
        }
        _ => {}
    }
    if start > 0 {
        job.progress.ranges_work.store(true, Ordering::Relaxed);
    }

    let stream_end = served.map_or(base + request_end, |(_, e, _)| e + 1) - base;
    let mut writer = SegWriter {
        job,
        file,
        idx,
        buf: Vec::with_capacity(FLUSH_AT + 64 * 1024),
        offset: start,
    };
    let mut stream = resp.bytes_stream();
    let replace_slow =
        REPLACE_SLOW.load(Ordering::Relaxed) && !job.limiters.iter().any(|l| l.limited());
    let mut slow_check = Instant::now();
    let result: Result<SegEnd> = async {
        let mut quiet_since = Instant::now();
        let mut last_data = Instant::now();
        let mut others = job.progress.received.load(Ordering::Relaxed);
        loop {
            let item = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Ok(SegEnd::Cancelled),
                i = stream.next() => i,
                _ = tokio::time::sleep_until((quiet_since + STALL_AFTER).into()) => {
                    let now = job.progress.received.load(Ordering::Relaxed);
                    if now > others {
                        bail!("connection stalled while the others kept downloading");
                    }
                    if !held_stream && job.progress.should_retire() {
                        return Ok(SegEnd::Retired);
                    }
                    if last_data.elapsed() >= RECONNECT_QUIET {
                        bail!("the server stopped sending; reconnecting");
                    }
                    quiet_since = Instant::now();
                    continue;
                }
            };
            let Some(chunk) = item else {
                let segs = job.progress.segs.lock();
                if segs[idx].pos >= segs[idx].end {
                    return Ok(SegEnd::Done);
                }
                if segs[idx].pos >= request_end {
                    return Ok(SegEnd::More);
                }
                bail!("connection closed early");
            };
            let chunk = chunk.context("connection interrupted")?;
            job.throttle(chunk.len()).await;
            let (take, chunk_offset, reached_end) = {
                let mut segs = job.progress.segs.lock();
                while segs[idx].end.saturating_sub(segs[idx].pos) <= chunk.len() as u64
                    && stream_end > segs[idx].end
                {
                    let end = segs[idx].end;
                    let Some(j) = segs.iter().position(|s| {
                        s.start == end
                            && s.end > s.start
                            && s.end <= stream_end
                            && s.pos == s.start
                            && s.written == s.start
                    }) else {
                        break;
                    };
                    let next_end = segs[j].end;
                    segs[j].end = segs[j].start;
                    segs[idx].end = next_end;
                }
                let seg = &mut segs[idx];
                let take = (chunk.len() as u64).min(seg.end.saturating_sub(seg.pos)) as usize;
                let offset = seg.pos;
                seg.pos += take as u64;
                (take, offset, seg.pos >= seg.end)
            };
            let appended_at = writer.buf.len();
            writer.buf.extend_from_slice(&chunk[..take]);
            if let Some(t) = &job.transform {
                t.apply(&mut writer.buf[appended_at..], chunk_offset);
            }
            others = job
                .progress
                .received
                .fetch_add(take as u64, Ordering::Relaxed)
                + take as u64;
            quiet_since = Instant::now();
            last_data = quiet_since;
            if writer.buf.len() >= FLUSH_AT || reached_end {
                writer.flush().map_err(DiskError)?;
            }
            if reached_end {
                return Ok(SegEnd::Done);
            }
            if !held_stream && job.progress.should_retire() {
                return Ok(SegEnd::Retired);
            }
            if !held_stream && replace_slow && slow_check.elapsed() >= SLOW_CHECK_EVERY {
                slow_check = Instant::now();
                if job.progress.lagging(idx) {
                    tracing::debug!(
                        "connection {idx} is much slower than the others; reconnecting it"
                    );
                    return Ok(SegEnd::More);
                }
            }
        }
    }
    .await;
    writer.flush().map_err(DiskError)?;
    result
}
