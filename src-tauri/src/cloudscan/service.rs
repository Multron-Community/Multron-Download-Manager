use super::*;

pub(super) fn is_local(url: &url::Url) -> bool {
    matches!(
        url.host(),
        Some(url::Host::Ipv4(ip)) if ip.is_loopback()
    ) || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || url.host_str() == Some("localhost")
}

pub const AGREEMENT: u32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct SourceReport {
    pub sha256: String,
    pub name: String,
    pub verdict: String,
    pub url: String,
    pub page: Option<String>,
}

pub(super) fn private_host(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => {
            let o = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        Some(url::Host::Ipv6(ip)) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
        }
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || !d.contains('.')
                || [
                    ".localhost",
                    ".local",
                    ".lan",
                    ".home",
                    ".internal",
                    ".intranet",
                    ".corp",
                    ".home.arpa",
                ]
                .iter()
                .any(|s| d.ends_with(s))
        }
        None => true,
    }
}

pub fn shareable_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || private_host(&url) {
        return None;
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

pub async fn report_sources(reports: Vec<SourceReport>) -> usize {
    report_sources_to(&server(), reports, &Tuning::default()).await
}

pub(super) async fn report_sources_to(
    server: &str,
    reports: Vec<SourceReport>,
    tune: &Tuning,
) -> usize {
    let reports: Vec<SourceReport> = reports
        .into_iter()
        .filter(|r| !r.sha256.is_empty())
        .filter_map(|r| {
            let url = shareable_url(&r.url)?;
            let page = r.page.as_deref().and_then(shareable_url);
            Some(SourceReport { url, page, ..r })
        })
        .collect();
    if reports.is_empty() {
        return 0;
    }
    let Ok(permit) = CONNECTIONS.acquire().await else {
        return 0;
    };
    let mut session = match Session::open(server, permit).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                "the download addresses of threats could not be sent to Multron Cloud: {e:#}"
            );
            return 0;
        }
    };
    let stop = AtomicBool::new(false);
    let with_report = session.features.contains("report_url");
    let mut sent = 0;
    for (n, r) in reports.iter().enumerate() {
        let id = n as u64 + 1;
        let message = if with_report {
            json!({ "type": "report_url", "id": id, "sha256": r.sha256, "name": r.name, "verdict": r.verdict, "url": r.url, "page": r.page })
        } else {
            json!({ "type": "scan_url", "id": id, "url": r.url })
        };
        if session.send(message).await.is_err() {
            break;
        }
        match session.answer(id, &stop, tune).await {
            Ok(reply) if reply["type"] != "error" => sent += 1,
            Ok(reply) => tracing::warn!(
                "Multron Cloud did not take the address of a threat: {}",
                reply["message"].as_str().unwrap_or("no reason")
            ),
            Err(e) => {
                tracing::warn!("Multron Cloud did not answer about the address of a threat: {e:#}");
                break;
            }
        }
    }
    session.close().await;
    sent
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub online: bool,
    pub engine: String,
    pub ms: u64,
    pub message: String,
    pub reports: bool,
}

pub(super) const STATUS_TIMEOUT: Duration = Duration::from_secs(12);
pub(super) const LINK_TIMEOUT: Duration = Duration::from_secs(8);
pub(super) const NOTE_LENGTH: usize = 500;

pub async fn server_status(accepted: bool) -> ServerStatus {
    status_unless_off(&server(), accepted).await
}

pub(super) async fn status_unless_off(server: &str, accepted: bool) -> ServerStatus {
    if !accepted {
        return ServerStatus::default();
    }
    status_of(server).await
}

pub(super) async fn status_of(server: &str) -> ServerStatus {
    let started = Instant::now();
    let ask = async {
        let permit = CONNECTIONS.acquire().await?;
        let mut session = Session::open(server, permit).await?;
        let connected = started.elapsed();
        let ms = session.ping().await.unwrap_or(connected).as_millis() as u64;
        let status = ServerStatus {
            online: true,
            engine: session.engine.clone(),
            ms: ms.max(1),
            message: String::new(),
            reports: session.features.contains("report_fp"),
        };
        session.close().await;
        anyhow::Ok(status)
    };
    match tokio::time::timeout(STATUS_TIMEOUT, ask).await {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => ServerStatus {
            message: format!("{e:#}"),
            ..Default::default()
        },
        Err(_) => ServerStatus {
            message: TIMED_OUT.into(),
            ..Default::default()
        },
    }
}

pub async fn check_link(url: &str) -> Option<FileVerdict> {
    link_verdict(&server(), url, LINK_TIMEOUT).await
}

pub(super) async fn link_verdict(server: &str, url: &str, limit: Duration) -> Option<FileVerdict> {
    let url = shareable_url(url)?;
    let ask = async {
        let permit = CONNECTIONS.acquire().await?;
        let mut session = Session::open(server, permit).await?;
        session
            .send(json!({ "type": "scan_url", "id": 1, "url": url }))
            .await?;
        let reply = session
            .answer(1, &AtomicBool::new(false), &Tuning::default())
            .await?;
        session.close().await;
        if reply["type"] != "url_result" {
            bail!("{}", reply["message"].as_str().unwrap_or("no answer"));
        }
        let av = &reply["result"]["antivirus"];
        let threat = av["human_threat"]
            .as_str()
            .or(av["reason"].as_str())
            .unwrap_or_default();
        anyhow::Ok(FileVerdict::new(
            &normalize_verdict(av["verdict"].as_str().unwrap_or("")),
            threat,
        ))
    };
    match tokio::time::timeout(limit, ask).await {
        Ok(Ok(v)) => Some(v),
        Ok(Err(e)) => {
            tracing::warn!("Multron Cloud could not check a download address: {e:#}");
            None
        }
        Err(_) => {
            tracing::warn!("Multron Cloud did not answer about a download address in time");
            None
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WrongResult {
    pub status: String,
    pub verdict: String,
}

pub async fn report_wrong(
    sha256: &str,
    name: &str,
    missed: bool,
    note: &str,
) -> Result<WrongResult> {
    report_wrong_to(&server(), sha256, name, missed, note).await
}

pub(super) async fn report_wrong_to(
    server: &str,
    sha256: &str,
    name: &str,
    missed: bool,
    note: &str,
) -> Result<WrongResult> {
    let sha256 = sha256.trim().to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("this file has no fingerprint yet; scan it again first");
    }
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    let note: String = note.trim().chars().take(NOTE_LENGTH).collect();
    let kind = if missed { "report_fn" } else { "report_fp" };
    let ask = async {
        let permit = CONNECTIONS.acquire().await?;
        let mut session = Session::open(server, permit).await?;
        if !session.features.contains(kind) {
            session.close().await;
            bail!("the cloud server does not take reports right now");
        }
        session
            .send(json!({ "type": kind, "id": 1, "sha256": sha256, "name": name, "note": note }))
            .await?;
        let reply = session
            .answer(1, &AtomicBool::new(false), &Tuning::default())
            .await?;
        session.close().await;
        if reply["type"] != "report_result" {
            bail!("{}", reply["message"].as_str().unwrap_or("no answer"));
        }
        Ok(WrongResult {
            status: reply["status"].as_str().unwrap_or("pending").to_string(),
            verdict: reply["verdict"].as_str().unwrap_or_default().to_string(),
        })
    };
    tokio::time::timeout(CONNECT_TIMEOUT * 2, ask)
        .await
        .map_err(|_| anyhow!(TIMED_OUT))?
}
