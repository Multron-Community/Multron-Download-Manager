#[path = "../../src/http_protocol.rs"]
mod http_protocol;

use std::io::{Read, Write};
use std::time::Duration;

use base64::Engine;
use http_protocol::{
    header_allowed, HelperError, HelperRequest, HelperResponse, MAX_REQUEST_BYTES, VERSION,
};

fn main() {
    if std::env::args().nth(1).as_deref() != Some("--stdio") {
        eprintln!(
            "multron-http-helper is started by Multron Download Manager to make one web request.\nUsage: multron-http-helper --stdio  (reads a JSON request from standard input)"
        );
        std::process::exit(2);
    }
    let response = run();
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut out, &response);
    let _ = out.flush();
}

fn failure(kind: &str, message: impl Into<String>) -> HelperResponse {
    HelperResponse {
        version: VERSION,
        error: Some(HelperError {
            kind: kind.to_string(),
            message: message.into(),
        }),
        ..Default::default()
    }
}

fn run() -> HelperResponse {
    let mut input = Vec::new();
    let read = std::io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut input);
    if read.is_err() || input.len() > MAX_REQUEST_BYTES {
        return failure("invalid", "the request could not be read");
    }
    let req: HelperRequest = match serde_json::from_slice(&input) {
        Ok(r) => r,
        Err(e) => return failure("invalid", format!("the request is not valid: {e}")),
    };
    if req.version != VERSION {
        return failure(
            "version",
            format!(
                "the helper speaks version {VERSION}, the request is version {}",
                req.version
            ),
        );
    }
    let url = match reqwest::Url::parse(&req.url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        _ => return failure("invalid", "only http and https addresses are allowed"),
    };
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt.block_on(fetch(url, &req)),
        Err(e) => failure("internal", format!("could not start: {e}")),
    }
}

fn describe(e: &(dyn std::error::Error + 'static)) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        let part = s.to_string();
        if !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        source = s.source();
    }
    text
}

fn network_failure(e: &reqwest::Error) -> HelperResponse {
    failure(
        if e.is_timeout() { "timeout" } else { "connect" },
        describe(e),
    )
}

async fn fetch(url: reqwest::Url, req: &HelperRequest) -> HelperResponse {
    let timeout = Duration::from_millis(req.timeout_ms.clamp(1_000, 300_000));
    let client = match reqwest::Client::builder()
        .user_agent("Multron-Download-Manager")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(timeout.min(Duration::from_secs(15)))
        .timeout(timeout)
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .build()
    {
        Ok(c) => c,
        Err(e) => return failure("internal", describe(&e)),
    };
    let mut request = client.get(url);
    for (name, value) in &req.headers {
        if header_allowed(name) {
            request = request.header(name.trim(), value.as_str());
        }
    }
    let mut resp = match request.send().await {
        Ok(r) => r,
        Err(e) => return network_failure(&e),
    };
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let mut out = HelperResponse {
        version: VERSION,
        status: resp.status().as_u16(),
        location: header("location"),
        content_type: header("content-type"),
        cf_mitigated: header("cf-mitigated"),
        retry_after: header("retry-after"),
        ..Default::default()
    };
    if resp.status().is_redirection() {
        return out;
    }
    let mut body = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > req.max_bytes {
                    return failure(
                        "too_large",
                        format!("the answer is larger than {} KB", req.max_bytes / 1024),
                    );
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return network_failure(&e),
        }
    }
    out.body = base64::engine::general_purpose::STANDARD.encode(body);
    out
}
