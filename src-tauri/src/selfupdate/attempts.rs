use super::*;

pub(super) const MAX_ATTEMPTS: u32 = 2;
pub(super) const ATTEMPT_PAUSE_SECS: i64 = 12 * 3600;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Attempt {
    pub(super) version: String,
    pub(super) count: u32,
    pub(super) at: i64,
}

pub(super) static ATTEMPT_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(super) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn init(data_dir: &Path) {
    let file = data_dir.join("update-attempt.json");
    forget_settled(&file, env!("CARGO_PKG_VERSION"));
    let _ = ATTEMPT_FILE.set(file);
}

pub(super) fn forget_settled(file: &Path, current: &str) {
    if read_attempt(file).is_some_and(|a| settled(&a, current)) {
        let _ = std::fs::remove_file(file);
    }
}

pub(super) fn read_attempt(file: &Path) -> Option<Attempt> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

pub(super) fn settled(a: &Attempt, current: &str) -> bool {
    match (
        semver::Version::parse(&a.version),
        semver::Version::parse(current),
    ) {
        (Ok(tried), Ok(current)) => current >= tried,
        _ => true,
    }
}

pub(super) fn paused(a: Option<&Attempt>, version: &str, now: i64) -> bool {
    a.is_some_and(|a| {
        a.version == version && a.count >= MAX_ATTEMPTS && now - a.at < ATTEMPT_PAUSE_SECS
    })
}

pub(super) fn next_attempt(a: Option<Attempt>, version: &str, now: i64) -> Attempt {
    match a {
        Some(a) if a.version == version => Attempt {
            version: a.version,
            count: a.count + 1,
            at: now,
        },
        _ => Attempt {
            version: version.to_string(),
            count: 1,
            at: now,
        },
    }
}

pub(super) fn install_paused(version: &str) -> bool {
    ATTEMPT_FILE
        .get()
        .is_some_and(|f| paused_at(f, version, now_secs()))
}

pub(super) fn paused_at(file: &Path, version: &str, now: i64) -> bool {
    paused(read_attempt(file).as_ref(), version, now)
}

pub(super) fn note_attempt(version: &str) {
    if let Some(file) = ATTEMPT_FILE.get() {
        record_at(file, version, now_secs());
    }
}

pub(super) fn record_at(file: &Path, version: &str, now: i64) {
    let next = next_attempt(read_attempt(file), version, now);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(&next) {
        let _ = std::fs::write(file, bytes);
    }
}
