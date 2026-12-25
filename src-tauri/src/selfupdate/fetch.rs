use super::*;

pub(super) const MAX_UPDATE_BYTES: u64 = if cfg!(test) { 8 << 20 } else { 1 << 30 };
pub(super) const MAX_MANIFEST_BYTES: usize = 1 << 20;
pub(super) const LONGEST_DOWNLOAD: Duration = Duration::from_secs(24 * 3600);
pub(super) const STALLED_AFTER: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });
pub(super) const TRIES_WITHOUT_PROGRESS: u32 = 5;

pub async fn download(
    client: &reqwest::Client,
    version: &str,
    asset: &ReleaseAsset,
    signed: Option<Signed<'_>>,
    dir: &Path,
    mut progress: impl FnMut(u64, Option<u64>, u64),
) -> Result<ReadyUpdate> {
    let kind = kind_of(&asset.name).ok_or_else(|| anyhow!("unsupported update package"))?;
    if !safe_name(&asset.name) {
        bail!("the update package has an invalid name");
    }
    let signed = signed
        .ok_or_else(|| anyhow!("the release is not signed, so the update cannot be verified"))?;
    let manifest = small_file(client, signed.manifest_url).await?;
    let signature = small_file(client, signed.signature_url).await?;
    let m = verify_manifest(
        manifest.as_bytes(),
        &signature,
        &signed.key,
        version,
        signed.current,
    )?;
    let expected = m
        .files
        .get(&asset.name)
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .cloned()
        .ok_or_else(|| anyhow!("{} is not in the signed update manifest", asset.name))?;

    private_dir(dir)?;
    let path = dir.join(&asset.name);
    let part = dir.join(format!("{}.part", asset.name));
    let ready = ReadyUpdate {
        version: version.to_string(),
        path: path.clone(),
        kind,
        sha256: expected.to_ascii_lowercase(),
    };
    let kept = ready.clone();
    if tokio::task::spawn_blocking(move || verify_ready(&kept).is_ok()).await? {
        return Ok(ready);
    }
    let _ = tokio::fs::remove_file(&path).await;
    let _ = tokio::fs::remove_file(&part).await;
    let mut package = Package::create(&part).await?;
    let fetched = package
        .fetch(
            client,
            &asset.browser_download_url,
            asset.size,
            &mut progress,
        )
        .await;
    let actual = package.finish().await;
    let checked = fetched.and(actual).and_then(|actual| {
        if actual.eq_ignore_ascii_case(&expected) {
            Ok(())
        } else {
            Err(anyhow!("the update failed its SHA-256 check"))
        }
    });
    if let Err(e) = checked {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    tokio::fs::rename(&part, &path).await?;
    Ok(ready)
}

pub(super) async fn small_file(client: &reqwest::Client, url: &str) -> Result<String> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await?
        .error_for_status()?;
    crate::util::limited_text(resp, MAX_MANIFEST_BYTES).await
}

pub(super) enum Interrupted {
    Again(anyhow::Error),
    Never(anyhow::Error),
}

pub(super) fn again(e: impl Into<anyhow::Error>) -> Interrupted {
    Interrupted::Again(e.into())
}

pub(super) struct Package {
    pub(super) file: tokio::fs::File,
    pub(super) hasher: Sha256,
    pub(super) done: u64,
    pub(super) total: Option<u64>,
    pub(super) meter: crate::media::SpeedMeter,
}

impl Package {
    pub(super) async fn create(path: &Path) -> Result<Self> {
        Ok(Self {
            file: tokio::fs::File::create(path).await?,
            hasher: Sha256::new(),
            done: 0,
            total: None,
            meter: Default::default(),
        })
    }

    pub(super) async fn fetch(
        &mut self,
        client: &reqwest::Client,
        url: &str,
        size: u64,
        progress: &mut impl FnMut(u64, Option<u64>, u64),
    ) -> Result<()> {
        self.total = Some(size).filter(|s| *s > 0);
        progress(0, self.total, 0);
        let mut left = TRIES_WITHOUT_PROGRESS;
        loop {
            let before = self.done;
            let e = match self.continue_from_here(client, url, progress).await {
                Ok(()) => return Ok(()),
                Err(Interrupted::Never(e)) => return Err(e),
                Err(Interrupted::Again(e)) => e,
            };
            left = match self.done > before {
                true => TRIES_WITHOUT_PROGRESS,
                false => left - 1,
            };
            if left == 0 {
                return Err(e.context("could not download the update"));
            }
            tracing::info!("the update stopped at {} bytes, going on: {e:#}", self.done);
            progress(self.done, self.total, 0);
            let pause = u64::from(TRIES_WITHOUT_PROGRESS - left + 1);
            tokio::time::sleep(STALLED_AFTER / 30 * 2 * pause as u32).await;
        }
    }

    pub(super) async fn continue_from_here(
        &mut self,
        client: &reqwest::Client,
        url: &str,
        progress: &mut impl FnMut(u64, Option<u64>, u64),
    ) -> Result<(), Interrupted> {
        let mut request = client.get(url).timeout(LONGEST_DOWNLOAD);
        if self.done > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={}-", self.done));
        }
        let resp = tokio::time::timeout(STALLED_AFTER, request.send())
            .await
            .map_err(again)?
            .map_err(again)?;
        let status = resp.status();
        if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            self.start_over().await.map_err(Interrupted::Never)?;
            return Err(again(anyhow!("the server did not continue the download")));
        }
        if status.is_client_error() && !matches!(status.as_u16(), 403 | 408 | 425 | 429) {
            return Err(Interrupted::Never(anyhow!(
                "could not download the update: {status}"
            )));
        }
        let resp = resp.error_for_status().map_err(again)?;
        if self.done > 0 && resumed_at(&resp) != Some(self.done) {
            self.start_over().await.map_err(Interrupted::Never)?;
        }
        if let Some(length) = resp.content_length() {
            self.total = Some(self.done + length);
        }
        let too_large = || Interrupted::Never(anyhow!("the update package is too large"));
        if self.total.is_some_and(|t| t > MAX_UPDATE_BYTES) {
            return Err(too_large());
        }
        let mut reported = Instant::now();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = tokio::time::timeout(STALLED_AFTER, stream.next())
            .await
            .map_err(|_| again(anyhow!("the server stopped sending")))?
        {
            let chunk = chunk.map_err(again)?;
            self.file
                .write_all(&chunk)
                .await
                .map_err(|e| Interrupted::Never(anyhow!(e).context("could not save the update")))?;
            self.hasher.update(&chunk);
            self.done += chunk.len() as u64;
            if self.done > MAX_UPDATE_BYTES {
                return Err(too_large());
            }
            let speed = self.meter.sample(self.done);
            if reported.elapsed() >= Duration::from_millis(250) {
                reported = Instant::now();
                progress(self.done, self.total, speed);
            }
        }
        if self.total.is_some_and(|t| self.done < t) {
            return Err(again(anyhow!("the connection was closed too early")));
        }
        progress(self.done, self.total, self.meter.sample(self.done));
        Ok(())
    }

    pub(super) async fn start_over(&mut self) -> Result<()> {
        self.file.flush().await?;
        self.file.set_len(0).await?;
        self.file.rewind().await?;
        self.hasher = Sha256::new();
        self.done = 0;
        self.total = None;
        self.meter = Default::default();
        Ok(())
    }

    pub(super) async fn finish(mut self) -> Result<String> {
        self.file.flush().await?;
        self.file.sync_all().await?;
        Ok(hex(&self.hasher.finalize()))
    }
}

pub(super) fn resumed_at(resp: &reqwest::Response) -> Option<u64> {
    (resp.status() == reqwest::StatusCode::PARTIAL_CONTENT)
        .then(|| resp.headers().get(reqwest::header::CONTENT_RANGE))
        .flatten()?
        .to_str()
        .ok()?
        .trim()
        .strip_prefix("bytes ")?
        .split('-')
        .next()?
        .trim()
        .parse()
        .ok()
}
