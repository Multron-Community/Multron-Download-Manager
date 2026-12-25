use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Uploads {
    #[default]
    All,
    Programs,
    Nothing,
}

impl Uploads {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "programs" => Self::Programs,
            "nothing" => Self::Nothing,
            _ => Self::All,
        }
    }

    pub fn allows(self, name: &str) -> bool {
        match self {
            Self::All => true,
            Self::Nothing => false,
            Self::Programs => {
                crate::security::is_program(Path::new(name))
                    || Path::new(name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| {
                            crate::settings::DEFAULT_CLOUD_EXTENSIONS
                                .iter()
                                .any(|x| x.eq_ignore_ascii_case(e))
                        })
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Tuning {
    pub(super) keepalive: Duration,
    pub(super) silent: Duration,
    pub(super) check_idle: Duration,
    pub(super) result_timeout: Duration,
    pub(super) held_timeout: Duration,
    pub(super) give_up: Duration,
    pub(super) delays: Vec<Duration>,
    pub(super) keep_open: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            keepalive: Duration::from_secs(20),
            silent: Duration::from_secs(90),
            check_idle: Duration::from_secs(5),
            result_timeout: Duration::from_secs(180),
            held_timeout: Duration::from_secs(60),
            give_up: Duration::from_secs(240),
            delays: [2, 4, 8, 15, 30].map(Duration::from_secs).to_vec(),
            keep_open: KEEP_OPEN,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Given {
    pub name: String,
    pub folder: String,
    pub sha256: String,
    pub size: u64,
    pub missing: Option<String>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub given: HashMap<PathBuf, Given>,
    pub compress: bool,
    pub connections: usize,
    pub cache: Option<PathBuf>,
    pub readers: usize,
    pub upload_limit: u64,
    pub uploads: Uploads,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            given: HashMap::new(),
            compress: true,
            connections: DEFAULT_CONNECTIONS as usize,
            cache: None,
            readers: 0,
            upload_limit: 0,
            uploads: Uploads::All,
        }
    }
}

impl Options {
    pub(super) fn at_once(&self) -> usize {
        match self.readers {
            0 => std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4)),
            n => n.min(MAX_READERS),
        }
    }

    pub(super) fn share(&self, size: u64) -> u32 {
        let share = (MAX_READERS / self.at_once()).max(1) as u32;
        if self.readers == 0 && size > LARGE_FILE {
            share.max(MAX_READERS as u32 / 2)
        } else {
            share
        }
    }

    pub fn shown(&self, path: &Path) -> PathBuf {
        self.given
            .get(path)
            .map_or_else(|| path.to_path_buf(), |g| PathBuf::from(&g.name))
    }
}

pub fn excluded(path: &Path, list: &[String]) -> bool {
    let plain = |p: &str| {
        let p = p.trim().replace('\\', "/");
        let p = p.trim_end_matches('/').to_string();
        if cfg!(target_os = "linux") {
            p
        } else {
            p.to_lowercase()
        }
    };
    let whole = plain(&path.to_string_lossy());
    let name = whole.rsplit('/').next().unwrap_or_default().to_lowercase();
    list.iter().any(|entry| {
        if let Some(ext) = entry.trim().strip_prefix("*.") {
            return !ext.is_empty() && name.ends_with(&format!(".{}", ext.to_lowercase()));
        }
        let entry = plain(entry);
        !entry.is_empty()
            && whole
                .strip_prefix(&entry)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}
