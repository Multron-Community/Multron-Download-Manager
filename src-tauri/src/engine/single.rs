use super::*;

const SAME_END: u32 = 4;

pub(super) async fn run_single(job: Arc<Job>) -> Result<bool> {
    let mut attempt = 0;
    let mut ended = (0, 0);
    loop {
        let result = single_attempt(&job).await;
        let got = job.progress.single_pos.load(Ordering::Relaxed);
        let total = job.progress.total().unwrap_or(0);
        ended = if got > 0 && got == ended.0 {
            (got, ended.1 + 1)
        } else {
            (got, 1)
        };
        match result {
            Ok(done) => return Ok(done),
            Err(e)
                if ended.1 >= SAME_END
                    && got < total
                    && e.to_string().starts_with("connection ")
                    && !job.cancel.is_cancelled() =>
            {
                return Err(AlwaysCutShort { got, total }.into());
            }
            Err(e) if attempt < job.retries && !job.cancel.is_cancelled() => {
                attempt += 1;
                tracing::warn!("single-stream download failed (attempt {attempt}): {e:#}");
                let backoff = Duration::from_millis(500 * 2u64.pow(attempt.min(5)));
                tokio::select! {
                    _ = job.cancel.cancelled() => return Ok(false),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
            Err(e) => return Err(e),
        }
    }
}

pub(super) async fn single_attempt(job: &Job) -> Result<bool> {
    job.progress.single_pos.store(0, Ordering::Relaxed);
    let resp = match take_held(&job.url) {
        Some(resp) => resp,
        None => tokio::select! {
            _ = job.cancel.cancelled() => return Ok(false),
            r = job.client.get(&job.url).headers(job.headers_now()).send() => r?,
        },
    };
    job.progress.answered_by(&resp);
    let Some(resp) = job.as_the_app(resp, None, &job.cancel).await else {
        return Ok(false);
    };
    let resp = resp.error_for_status()?;
    if let (Some(total), Some(len)) = (job.progress.total(), resp.content_length()) {
        let text = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/"));
        if text && len < total && len <= 4096 {
            let message = resp.text().await.unwrap_or_default();
            let message: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
            bail!(
                "the server sent a short message instead of the file: \"{}\". Links that work only once must be opened from Multron Download Manager or sent by the browser extension before the browser opens them",
                message.chars().take(300).collect::<String>()
            );
        }
    }
    if job.progress.total().is_none() {
        if let Some(len) = resp.content_length() {
            job.progress.total.store(len, Ordering::Relaxed);
        }
    }
    let file = tokio::fs::File::create(&job.part)
        .await
        .with_context(|| format!("could not create {}", job.part.display()))?;
    let mut writer = tokio::io::BufWriter::with_capacity(FLUSH_AT, file);
    let mut stream = resp.bytes_stream();
    job.progress.connections.store(1, Ordering::Relaxed);
    loop {
        let next = tokio::select! {
            _ = job.cancel.cancelled() => {
                writer.flush().await?;
                return Ok(false);
            }
            n = stream.next() => n,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.context("connection interrupted")?;
        job.throttle(chunk.len()).await;
        if let Some(t) = &job.transform {
            let mut data = chunk.to_vec();
            t.apply(&mut data, job.progress.single_pos.load(Ordering::Relaxed));
            writer.write_all(&data).await?;
        } else {
            writer.write_all(&chunk).await?;
        }
        job.progress
            .single_pos
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
        job.progress
            .received
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    writer.flush().await?;
    writer.into_inner().sync_all().await?;
    let got = job.progress.single_pos.load(Ordering::Relaxed);
    if let Some(total) = job.progress.total() {
        if got < total {
            bail!("connection closed after {got} of {total} bytes");
        }
    }
    Ok(true)
}
