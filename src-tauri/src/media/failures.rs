pub fn site_name(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
        .unwrap_or_else(|| "this site".into())
}

pub fn is_youtube(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| {
            h == "youtu.be"
                || h == "youtube.com"
                || h.ends_with(".youtube.com")
                || h == "youtube-nocookie.com"
        })
}

pub fn needs_sign_in(error: &str) -> bool {
    let e = error.to_lowercase();
    [
        "sign in",
        "private video",
        "members-only",
        "join this channel",
        "not a bot",
        "age-restricted",
        "inappropriate for some users",
        "login required",
        "need to log in",
        "log in to access",
    ]
    .iter()
    .any(|k| e.contains(k))
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    Wait(u64),
    Expired,
    Network,
    Corrupt,
    Helper,
    Other,
}

pub fn classify_failure(error: &str) -> Failure {
    let e = error.to_lowercase();
    if let Some(at) = e.find("the site asks to wait ") {
        let digits: String = e[at + "the site asks to wait ".len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(secs) = digits.parse::<u64>() {
            return Failure::Wait(secs.max(1));
        }
    }
    const FINAL: [&str; 2] = ["too many redirects", "refused a redirect"];
    if FINAL.iter().any(|k| e.contains(k)) {
        return Failure::Other;
    }
    const EXPIRED: [&str; 5] = [
        "http 403",
        "http 410",
        "link has expired",
        "link expired",
        "url has expired",
    ];
    if EXPIRED.iter().any(|k| e.contains(k)) {
        return Failure::Expired;
    }
    if e.contains("ffmpeg not found") || e.contains("ffprobe not found") {
        return Failure::Helper;
    }
    const CORRUPT: [&str; 7] = [
        "invalid data found",
        "error opening input",
        "postprocessing:",
        "moov atom not found",
        "conversion failed",
        "unable to merge",
        "could not find codec parameters",
    ];
    const NETWORK: [&str; 30] = [
        "unable to download",
        "http error 403",
        "http error 5",
        "timed out",
        "timeout",
        "connection reset",
        "connection aborted",
        "connection refused",
        "connection closed",
        "connection interrupted",
        "remote end closed",
        "eof occurred",
        "ssl",
        "tls",
        "certificate",
        "getaddrinfo",
        "name resolution",
        "name or service not known",
        "no route",
        "network is unreachable",
        "could not connect",
        "error sending request",
        "incompleteread",
        "giving up after",
        "got error",
        "download stalled",
        "os error 10053",
        "os error 10054",
        "os error 10060",
        "os error 10051",
    ];
    if CORRUPT.iter().any(|k| e.contains(k)) {
        Failure::Corrupt
    } else if NETWORK.iter().any(|k| e.contains(k)) {
        Failure::Network
    } else {
        Failure::Other
    }
}

pub fn link_is_gone(error: &str) -> bool {
    const GONE: [&str; 5] = [
        "opens a web page instead of a file",
        "link may work only once",
        "link has expired",
        "link expired",
        "url has expired",
    ];
    let e = error.to_lowercase();
    if e.contains("captcha") || e.contains("drm") {
        return false;
    }
    let refused = [400, 403, 404, 410, 451].iter().any(|code| {
        e.contains(&format!("http {code}")) || e.contains(&format!("http error {code}"))
    });
    refused || GONE.iter().any(|k| e.contains(k))
}

pub fn secure_connection_refused(error: &str) -> Option<&'static str> {
    let e = error.to_lowercase();
    if e.contains("invalid peer certificate") || e.contains("certificate verify failed") {
        Some("the security certificate of this site is not valid, so nothing was downloaded")
    } else if e.contains("invalidcontenttype") || e.contains("wrong version number") {
        Some("this server does not offer secure connections here. Try the link with http:// instead of https://")
    } else if [
        "protocolversion",
        "handshakefailure",
        "peer is incompatible",
        "unsupported protocol",
    ]
    .iter()
    .any(|k| e.contains(k))
    {
        Some("this server only offers an older kind of encryption, which is refused. If \"Only use TLS 1.3\" is on in Settings → Security, turn it off for such servers")
    } else {
        None
    }
}

pub fn cookies_rejected(error: &str) -> bool {
    let e = error.to_lowercase();
    e.contains("page needs to be reloaded") || e.contains("cookies are no longer valid")
}

pub(super) fn last_error(stderr: &str) -> String {
    stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
        .unwrap_or_else(|| "yt-dlp failed".to_string())
}
