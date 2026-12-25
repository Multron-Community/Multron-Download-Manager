use super::*;

pub(super) fn turned_away(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::FORBIDDEN
}

pub const MAX_HOST_WAIT: u64 = 900;

#[derive(Debug)]
pub(super) struct Refused(pub(super) String);

#[derive(Debug)]
pub(super) struct Spent(pub(super) StatusCode);

impl std::fmt::Display for Spent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the server answered HTTP {} to one more connection; the link may work only once, so open it again on the site and download it from there",
            self.0
        )
    }
}

impl std::error::Error for Spent {}

#[derive(Debug)]
pub(super) struct Rejected(pub(super) StatusCode);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}", self.0)
    }
}

impl std::error::Error for Rejected {}

const TRIES_ON_A_SPENT_LINK: u32 = 5;

pub(super) fn retries_for(e: &anyhow::Error, retries: u32) -> u32 {
    match e.downcast_ref::<Rejected>() {
        Some(Rejected(StatusCode::FORBIDDEN | StatusCode::GONE)) => {
            retries.min(TRIES_ON_A_SPENT_LINK)
        }
        _ => retries,
    }
}

#[derive(Debug)]
pub struct Busy {
    pub(super) status: StatusCode,
    pub(super) wait: u64,
}

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "server answered HTTP {}; the site asks to wait {} s",
            self.status, self.wait
        )
    }
}

impl std::error::Error for Busy {}

#[derive(Debug)]
pub struct Changed;

impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the file changed on the server; restart the download")
    }
}

impl std::error::Error for Changed {}

#[derive(Debug)]
pub struct AlwaysCutShort {
    pub got: u64,
    pub total: u64,
}

impl std::fmt::Display for AlwaysCutShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the server ends the file after {} of {} bytes every time",
            self.got, self.total
        )
    }
}

impl std::error::Error for AlwaysCutShort {}

#[derive(Debug)]
pub(super) struct RangeIgnored(pub(super) StatusCode);

impl std::fmt::Display for RangeIgnored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "server ignored the range request (HTTP {})", self.0)
    }
}

impl std::error::Error for RangeIgnored {}

#[derive(Debug)]
pub(super) struct WrongRange {
    pub(super) asked: u64,
    pub(super) got: u64,
}

impl std::fmt::Display for WrongRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "server sent bytes from {} instead of {}",
            self.got, self.asked
        )
    }
}

impl std::error::Error for WrongRange {}

#[derive(Debug)]
pub struct DiskError(pub std::io::Error);

impl std::fmt::Display for DiskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.kind() == std::io::ErrorKind::StorageFull {
            f.write_str("the drive is full; free some space and resume the download")
        } else {
            write!(f, "could not write the file: {}", self.0)
        }
    }
}

impl std::error::Error for DiskError {}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

pub(super) fn host_wait(status: StatusCode, headers: &HeaderMap) -> Option<u64> {
    if status != StatusCode::TOO_MANY_REQUESTS && status != StatusCode::SERVICE_UNAVAILABLE {
        return None;
    }
    let asked = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    Some(asked.unwrap_or(30).clamp(1, MAX_HOST_WAIT))
}
