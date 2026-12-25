use super::*;

pub(in crate::manager::automation) fn files_of(rec: &DownloadRecord, limit: usize) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let add = |p: PathBuf, out: &mut Vec<PathBuf>| collect_files(&p, out, limit);
    let top = rec.path();
    match rec.kind {
        Kind::Media => {
            let listed: Vec<PathBuf> = rec
                .media
                .as_ref()
                .map(|m| m.files.iter().map(PathBuf::from).collect())
                .unwrap_or_default();
            for f in &listed {
                if f.exists() {
                    add(f.clone(), &mut out);
                } else if let Some(found) = find_by_media_id(f) {
                    add(found, &mut out);
                }
            }
            if out.is_empty() {
                if let Some(found) = find_by_media_id(&top) {
                    add(found, &mut out);
                } else {
                    add(top, &mut out);
                }
            }
        }
        Kind::Torrent => {
            if top.is_dir() {
                add(top.clone(), &mut out);
            } else {
                for f in rec
                    .torrent
                    .as_ref()
                    .map(|t| t.files.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|f| f.included)
                {
                    add(torrent_file_on_disk(rec, &f.name), &mut out);
                }
                if out.is_empty() {
                    add(top, &mut out);
                }
            }
        }
        Kind::Http => add(top, &mut out),
    }
    out.sort();
    out.dedup();
    out
}

pub(in crate::manager) fn media_id(name: &str) -> Option<&str> {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let open = stem.rfind('[')?;
    let id = stem[open + 1..].strip_suffix(']')?;
    (id.len() >= 6
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(id)
}

pub(in crate::manager) fn find_by_media_id(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let id = media_id(&name)?;
    let tag = format!("[{id}]");
    let dir = path.parent()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let n = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            n.contains(&tag)
                && !n.ends_with(".part")
                && !n.ends_with(".ytdl")
                && !n.contains(".part-Frag")
        })
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

pub(in crate::manager::automation) fn collect_files(
    path: &Path,
    out: &mut Vec<PathBuf>,
    limit: usize,
) {
    if out.len() >= limit {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_file() {
        out.push(path.to_path_buf());
    } else if meta.is_dir() {
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries {
            collect_files(&e, out, limit);
        }
    }
}

pub(in crate::manager::automation) const MAX_SCAN_FILES: usize = 50_000;
pub(in crate::manager::automation) const MAX_AUTO_ARCHIVE: u64 = 4 * 1024 * 1024 * 1024;

pub(in crate::manager::automation) fn schedule_due(
    schedule: &str,
    last: Option<i64>,
    now: i64,
) -> bool {
    let days = match schedule {
        "daily" => 1,
        "weekly" => 7,
        "monthly" => 30,
        _ => return false,
    };
    last.is_none_or(|at| at > now || now - at >= days * 24 * 3600 * 1000)
}

pub(in crate::manager::automation) fn all_name(download: &str, base: &Path, path: &Path) -> String {
    let inner = shown_name(base, path);
    if inner == download || inner.is_empty() {
        download.to_string()
    } else {
        let rest = Path::new(&inner)
            .strip_prefix(download)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(inner);
        format!("{download} › {rest}")
    }
}

pub(in crate::manager::automation) fn shown_name(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub(in crate::manager) fn matches_extension(path: &Path, wanted: &[String]) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    wanted
        .iter()
        .any(|ext| ext == crate::settings::ALL_FILES || name.ends_with(&format!(".{ext}")))
}
