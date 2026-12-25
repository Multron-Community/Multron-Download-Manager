use super::*;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileVerdict {
    pub verdict: String,
    pub detail: String,
    pub route: &'static str,
    pub size: u64,
    pub uploaded: u64,
    pub sha256: String,
}

impl FileVerdict {
    pub fn is_threat(&self) -> bool {
        matches!(self.verdict.as_str(), "malicious" | "suspicious")
    }

    pub fn new(verdict: &str, detail: impl Into<String>) -> Self {
        Self {
            verdict: verdict.into(),
            detail: detail.into(),
            ..Default::default()
        }
    }

    pub(super) fn by(mut self, route: &'static str, size: u64, uploaded: u64) -> Self {
        self.route = route;
        self.size = size;
        self.uploaded = uploaded;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub state: &'static str,
    pub detail: String,
}

pub fn normalize_verdict(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "clean" => "clean",
        "possible_clean" | "xorfilter_clean" => "possible_clean",
        "malicious" | "xorfilter_malicious" => "malicious",
        "suspicious" => "suspicious",
        "error" | "rejected" => "error",
        _ => "unknown",
    }
    .to_string()
}

pub(super) fn verdict_of(reply: &Value) -> FileVerdict {
    if reply["type"] != "result" {
        return FileVerdict::new("error", reply["message"].as_str().unwrap_or("server error"));
    }
    let av = &reply["antivirus"];
    let verdict = normalize_verdict(av["verdict"].as_str().unwrap_or(""));
    let threat = reply["threat"]["indicator"]["name"]
        .as_str()
        .or(reply["rule"]["name"].as_str())
        .unwrap_or("");
    let detections: Vec<String> = av["detections"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|d| {
                    let name = d["name"].as_str()?;
                    let layer = d["layer"].as_str().unwrap_or("");
                    Some(if layer.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} ({layer})")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let detail = if !threat.is_empty() {
        threat.to_string()
    } else if !detections.is_empty() {
        detections.join(", ")
    } else {
        av["detail"].as_str().unwrap_or("").to_string()
    };
    FileVerdict::new(&verdict, detail)
}

pub fn summarize(verdicts: &[(PathBuf, FileVerdict)], limit_mb: u32) -> Summary {
    let named = |wanted: &[&str]| -> Vec<String> {
        verdicts
            .iter()
            .filter(|(_, v)| wanted.contains(&v.verdict.as_str()))
            .map(|(p, v)| {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if v.detail.is_empty() {
                    name
                } else {
                    format!("{name}: {}", v.detail)
                }
            })
            .collect::<Vec<String>>()
    };
    let named = |wanted: &[&str]| -> Vec<String> {
        let mut list = named(wanted);
        if list.len() > 5 {
            let more = list.len() - 5;
            list.truncate(5);
            list.push(format!("and {more} more"));
        }
        list
    };
    let threats = named(&["malicious"]);
    if !threats.is_empty() {
        return Summary {
            state: "threat",
            detail: format!("Multron Cloud: {}", threats.join(", ")),
        };
    }
    let suspicious = named(&["suspicious"]);
    if !suspicious.is_empty() {
        return Summary {
            state: "suspicious",
            detail: format!("Multron Cloud: {}", suspicious.join(", ")),
        };
    }
    let clean = verdicts
        .iter()
        .filter(|(_, v)| matches!(v.verdict.as_str(), "clean" | "possible_clean"))
        .count();
    if clean == verdicts.len() && clean > 0 {
        return Summary {
            state: "clean",
            detail: "Multron Cloud".into(),
        };
    }
    let locked = named(&["locked"]);
    if !locked.is_empty() {
        return Summary {
            state: "locked",
            detail: format!("Multron Cloud: {}", locked.join(", ")),
        };
    }
    let count = |wanted: &str| verdicts.iter().filter(|(_, v)| v.verdict == wanted).count();
    let unknown = count("unknown");
    let checked = clean + unknown;
    let kept_back = verdicts
        .iter()
        .filter(|(_, v)| v.verdict == "skipped" && v.detail == NOT_UPLOADED)
        .count();
    let skipped = count("skipped") - kept_back;
    let errors = named(&["error"]);
    let missed = verdicts.len() - checked;
    if checked > 0 && missed == 0 {
        return Summary {
            state: "unknown",
            detail: format!(
                "Multron Cloud: no threat found; {unknown} of {} files are not verified as clean yet",
                verdicts.len()
            ),
        };
    }
    if checked > 0 {
        let mut why = errors;
        if skipped > 0 {
            why.push(format!(
                "{skipped} larger than the {limit_mb} MB upload limit"
            ));
        }
        if kept_back > 0 {
            why.push(format!("{kept_back} unknown and not uploaded"));
        }
        return Summary {
            state: "partial",
            detail: format!(
                "Multron Cloud: no threat found in {checked} of {} files; {missed} could not be checked ({})",
                verdicts.len(),
                why.join(", ")
            ),
        };
    }
    if !errors.is_empty() {
        return Summary {
            state: "error",
            detail: format!("Multron Cloud: {}", errors.join(", ")),
        };
    }
    if kept_back > 0 {
        return Summary {
            state: "skipped",
            detail: format!(
                "Multron Cloud: {kept_back} of {} files are unknown to the cloud and were not uploaded because of your settings",
                verdicts.len()
            ),
        };
    }
    if skipped == 0 {
        return Summary {
            state: "skipped",
            detail: "Multron Cloud: no file was checked".into(),
        };
    }
    if verdicts.len() == 1 {
        return Summary {
            state: "skipped",
            detail: format!(
                "Multron Cloud: the file is larger than the {limit_mb} MB upload limit and the cloud does not know its fingerprint"
            ),
        };
    }
    Summary {
        state: "skipped",
        detail: format!(
            "Multron Cloud: {skipped} of {} files are larger than the {limit_mb} MB upload limit",
            verdicts.len()
        ),
    }
}

pub fn folder_inside(archive: &Path) -> String {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{}\\{name}", normalize_folder(archive))
}

pub(super) fn normalize_folder(path: &Path) -> String {
    let Some(dir) = path.parent() else {
        return String::new();
    };
    let dir = dir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_string();
    let mut places: Vec<(&str, String)> = Vec::new();
    for (name, var) in [
        ("%TEMP%", "TEMP"),
        ("%LOCALAPPDATA%", "LOCALAPPDATA"),
        ("%APPDATA%", "APPDATA"),
        ("%USERPROFILE%", "USERPROFILE"),
        ("%USERPROFILE%", "HOME"),
    ] {
        if let Some(value) = std::env::var_os(var) {
            let value = value
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_string();
            if !value.is_empty() {
                places.push((name, value));
            }
        }
    }
    places.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    let folded = |s: &str| {
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s.to_string()
        }
    };
    let lower = folded(&dir);
    for (name, value) in &places {
        let v = folded(value);
        if lower == v {
            return name.to_string();
        }
        if lower.starts_with(&format!("{v}\\")) || lower.starts_with(&format!("{v}/")) {
            if let Some(rest) = dir.get(value.len()..) {
                return format!("{name}{rest}").chars().take(260).collect();
            }
        }
    }
    dir.rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .chars()
        .take(260)
        .collect()
}
