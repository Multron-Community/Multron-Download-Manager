use super::*;

pub(super) fn output_template(job: &MediaJob) -> String {
    let named = job
        .filename
        .as_deref()
        .map(output_name)
        .filter(|n| !n.is_empty());
    let again = match job.copy {
        0 => String::new(),
        n => format!(" ({n})"),
    };
    match (&named, job.playlist) {
        (_, true) => {
            "%(playlist_title|Playlist).120B/%(playlist_index)03d - %(title).150B [%(id)s].%(ext)s"
                .to_string()
        }
        (Some(name), false) => format!("{name}{again}.%(ext)s"),
        (None, false) => format!("%(title).180B [%(id)s]{again}.%(ext)s"),
    }
}

pub(super) fn video_sort(height: Option<u32>, container: &str) -> String {
    let res = height.map_or_else(|| "res".to_string(), |h| format!("res:{h}"));
    match container.to_ascii_lowercase().as_str() {
        "mp4" | "mp4-h264" | "mov" | "avi" | "flv" => format!("{res},vcodec:h264,fps,acodec:aac"),
        "webm" => format!("{res},fps,ext:webm:webm"),
        _ => format!("{res},fps,ext:mp4:m4a"),
    }
}

pub(super) const AUDIO_FORMATS: &[&str] = &["m4a", "opus", "aac", "flac", "wav", "alac", "vorbis"];
pub(super) const HEIGHT_TIERS: &[u32] =
    &[6480, 4320, 2880, 2160, 1440, 1080, 720, 480, 360, 240, 144];

pub const EVERYWHERE: &str = "mp4-h264";
const EVERYWHERE_TOP: u32 = 1080;

pub(super) fn picked_height(quality: &str) -> Option<u32> {
    quality.trim_end_matches('p').parse().ok()
}

pub(super) fn too_tall_for_h264(height: Option<u32>) -> bool {
    height.is_some_and(|h| h > EVERYWHERE_TOP)
}

pub fn container_for(quality: &str, container: &str) -> String {
    if container == EVERYWHERE && too_tall_for_h264(picked_height(quality)) {
        "mp4".into()
    } else {
        container.into()
    }
}

pub(super) fn merge_format(container: &str) -> String {
    match container.to_ascii_lowercase().as_str() {
        "mp4-h264" | "mp4" => "mp4".into(),
        "webm" => "webm/mp4/mkv".into(),
        "mov" | "avi" | "flv" => format!("{}/mkv", container.to_ascii_lowercase()),
        other => other.into(),
    }
}

pub(super) fn video_selector(cap: Option<u32>, container: &str) -> String {
    let (video, only) = match container.to_ascii_lowercase().as_str() {
        "webm" => ("[ext=webm]", "[ext=webm]"),
        "mp4-h264" => ("[vcodec^=avc]", "[acodec^=mp4a]"),
        _ => ("", ""),
    };
    let limit = cap
        .map(|h| format!("[height<=?{h}]{video}"))
        .unwrap_or_else(|| video.to_string());
    let mut choices: Vec<String> = HEIGHT_TIERS
        .iter()
        .filter(|t| cap.is_none_or(|c| **t <= c))
        .flat_map(|t| {
            [
                format!("bv*[height>={t}]{limit}[filesize>0]+ba{only}[filesize>0]"),
                format!("bv*[height>={t}]{limit}+ba{only}"),
            ]
        })
        .collect();
    choices.push(format!("bv*{limit}+ba{only}"));
    choices.push(format!("b{limit}"));
    choices.push("bv*+ba/b".into());
    choices.join("/")
}

pub(super) fn format_args(quality: &str, has_ffmpeg: bool, container: &str) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match quality {
        SAFE_VIDEO => vec![
            "-f".into(),
            "bv*[height>0][vcodec!=none]+ba/b[height>0][vcodec!=none]/b[vcodec!=none]".into(),
            "-S".into(),
            video_sort(None, container),
            "--merge-output-format".into(),
            merge_format(container),
        ],
        "audio-mp3" if has_ffmpeg => s(&[
            "-f",
            "ba/b",
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "0",
        ]),
        q if has_ffmpeg
            && q.strip_prefix("audio-")
                .is_some_and(|f| AUDIO_FORMATS.contains(&f)) =>
        {
            let target = &q["audio-".len()..];
            let source = if target == "m4a" || target == "aac" {
                "ba[ext=m4a]/ba/b"
            } else if target == "opus" || target == "vorbis" {
                "ba[acodec=opus]/ba/b"
            } else {
                "ba/b"
            };
            let mut args = s(&[
                "-f",
                source,
                "-x",
                "--audio-format",
                target,
                "--audio-quality",
                "0",
            ]);
            if target == "alac" {
                args.extend(s(&["--postprocessor-args", "ExtractAudio:-c:a alac"]));
            }
            args
        }
        q if q == "audio" || q.starts_with("audio-") => {
            if has_ffmpeg {
                s(&["-f", "ba[ext=m4a]/ba/b", "-x", "--audio-format", "m4a"])
            } else {
                s(&["-f", "ba[ext=m4a]/ba/b"])
            }
        }
        q => {
            let height = picked_height(q);
            if !has_ffmpeg {
                return match height {
                    Some(h) => vec!["-f".into(), format!("b[height<={h}]/b")],
                    None => s(&["-f", "b"]),
                };
            }
            vec![
                "-f".into(),
                video_selector(height, container),
                "-S".into(),
                video_sort(height, container),
                "--merge-output-format".into(),
                merge_format(container),
            ]
        }
    }
}

pub(super) fn output_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed: String = clean
        .trim()
        .trim_end_matches('.')
        .chars()
        .take(150)
        .collect();
    trimmed.trim().replace('%', "%%")
}

const VIDEO_AND_SOUND: [&str; 14] = [
    "mp4", "mkv", "webm", "mov", "avi", "flv", "m4v", "m4a", "mp3", "opus", "aac", "flac", "wav",
    "ogg",
];

pub fn output_exists(dir: &Path, filename: &str, copy: u32) -> bool {
    let name = output_name(filename).replace("%%", "%");
    let stem = match copy {
        0 => name,
        n => format!("{name} ({n})"),
    };
    !stem.is_empty()
        && VIDEO_AND_SOUND
            .iter()
            .any(|ext| dir.join(format!("{stem}.{ext}")).exists())
}
