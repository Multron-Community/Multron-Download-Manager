use std::collections::HashSet;
use std::path::{Path, PathBuf};

const LONGEST_NAME: usize = 255;
const SHORTENED_NAME: usize = 240;

fn units(c: char) -> usize {
    if cfg!(windows) {
        c.len_utf16()
    } else {
        c.len_utf8()
    }
}

fn length(name: &str) -> usize {
    name.chars().map(units).sum()
}

pub(crate) fn name_fits(path: &Path) -> bool {
    path.file_name()
        .is_none_or(|n| length(&n.to_string_lossy()) <= LONGEST_NAME)
}

pub(crate) fn fitting(name: &str) -> String {
    if length(name) <= LONGEST_NAME {
        return name.to_string();
    }
    let (stem, ext) = crate::util::split_ext(name);
    let (stem, ext) = if length(&ext) <= 40 {
        (stem, ext)
    } else {
        (name.to_string(), String::new())
    };
    let mark = name.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let tail = format!("~{mark:08x}{ext}");
    let room = SHORTENED_NAME - length(&tail);
    let mut used = 0;
    let keep: String = stem
        .chars()
        .take_while(|c| {
            used += units(*c);
            used <= room
        })
        .collect();
    format!("{}{tail}", keep.trim_end())
}

pub fn windows_component(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let trimmed = replaced.trim_end_matches(['.', ' ']);
    let mut out = if trimmed.is_empty() {
        "_".to_string()
    } else {
        trimmed.to_string()
    };
    let stem = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if crate::util::RESERVED_WINDOWS_NAMES.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    fitting(&out)
}

pub fn disk_relative(name: &str) -> PathBuf {
    if cfg!(windows) {
        name.split(['\\', '/'])
            .filter(|c| !c.is_empty())
            .map(windows_component)
            .collect()
    } else {
        let path = Path::new(name);
        if path.iter().all(|c| name_fits(Path::new(c))) {
            return path.to_path_buf();
        }
        path.iter().map(|c| fitting(&c.to_string_lossy())).collect()
    }
}

pub(crate) fn with_suffix(path: &Path, n: usize) -> PathBuf {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let renamed = match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    };
    path.with_file_name(renamed)
}

pub(super) fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

pub fn plan_paths(components: &[Vec<String>]) -> Vec<PathBuf> {
    let mapped: Vec<(PathBuf, bool)> = components
        .iter()
        .map(|parts| {
            let safe: Vec<String> = parts.iter().map(|p| windows_component(p)).collect();
            let changed = safe != *parts;
            (safe.iter().collect(), changed)
        })
        .collect();
    let mut out = vec![PathBuf::new(); mapped.len()];
    let mut seen = HashSet::new();
    for pass_changed in [false, true] {
        for (i, (path, changed)) in mapped.iter().enumerate() {
            if *changed != pass_changed {
                continue;
            }
            let mut candidate = path.clone();
            let mut n = 2;
            while !seen.insert(key(&candidate)) {
                candidate = with_suffix(path, n);
                n += 1;
            }
            out[i] = candidate;
        }
    }
    out
}
