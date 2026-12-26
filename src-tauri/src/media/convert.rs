use super::*;

pub const SAFE_VIDEO: &str = "safe-video";

pub fn has_video_stream(ffmpeg_dir: &Path, file: &Path) -> Option<bool> {
    let mut cmd = std::process::Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    if !text.contains("Stream #") {
        return None;
    }
    Some(streams_have_video(&text))
}

pub(super) fn probe_text(ffmpeg_dir: &Path, file: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    text.contains("Stream #").then_some(text)
}

pub(super) fn codec_of(ffmpeg_output: &str, kind: &str) -> Option<String> {
    let marker = format!("{kind}: ");
    ffmpeg_output
        .lines()
        .filter(|l| l.contains("Stream #") && !l.contains("attached pic"))
        .find_map(|l| {
            let rest = &l[l.find(&marker)? + marker.len()..];
            let codec: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            (!codec.is_empty()).then(|| codec.to_ascii_lowercase())
        })
}

pub(super) fn picture_height(ffmpeg_output: &str) -> Option<u32> {
    ffmpeg_output
        .lines()
        .filter(|l| l.contains("Stream #") && l.contains("Video: ") && !l.contains("attached pic"))
        .flat_map(|l| l.split([' ', ',']))
        .find_map(|word| {
            let (width, height) = word.split_once('x')?;
            width.parse::<u32>().ok().filter(|w| *w > 0)?;
            height.parse().ok()
        })
}

pub async fn to_h264(
    ffmpeg_dir: &Path,
    file: &Path,
    quality: &str,
    cancel: &CancellationToken,
) -> Result<Option<PathBuf>> {
    let (dir, f) = (ffmpeg_dir.to_path_buf(), file.to_path_buf());
    let Some(text) = tokio::task::spawn_blocking(move || probe_text(&dir, &f)).await? else {
        return Ok(None);
    };
    match codec_of(&text, "Video") {
        Some(c) if c != "h264" => {}
        _ => return Ok(None),
    }
    if too_tall_for_h264(picked_height(quality)) && too_tall_for_h264(picture_height(&text)) {
        return Ok(None);
    }
    let aac = codec_of(&text, "Audio").is_some_and(|c| c == "aac");
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".into());
    let part = file.with_file_name(format!(".{stem}.h264.mdmpart.mp4"));
    let mut cmd = Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"])
        .arg(file)
        .args([
            "-map", "0:v:0", "-map", "0:a:0?", "-c:v", "libx264", "-preset", "veryfast", "-crf",
            "20", "-pix_fmt", "yuv420p",
        ])
        .args(if aac {
            vec!["-c:a", "copy"]
        } else {
            vec!["-c:a", "aac", "-b:a", "192k"]
        })
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let (mut child, mut family) = start(&mut cmd).context("could not start FFmpeg")?;
    let complaints = child.stderr.take().map(|e| last_lines(e, 20));
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            family.stop(&mut child).await;
            let _ = tokio::fs::remove_file(&part).await;
            bail!("cancelled");
        }
        s = child.wait() => s?,
    };
    family.ended();
    if !status.success() {
        let msg = match complaints {
            Some(c) => c.text().await,
            None => String::new(),
        };
        let _ = tokio::fs::remove_file(&part).await;
        bail!(
            "FFmpeg could not convert the video: {}",
            msg.lines().last().unwrap_or("unknown error")
        );
    }
    let target = file.with_extension("mp4");
    if target == file {
        tokio::fs::rename(&part, &target).await?;
        return Ok(Some(target));
    }
    let from = part.clone();
    let target =
        tokio::task::spawn_blocking(move || crate::util::move_to_free(&from, &target)).await?;
    if target.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    let target = target.context("could not save the converted video")?;
    tokio::fs::remove_file(file).await?;
    Ok(Some(target))
}

pub(super) fn streams_have_video(ffmpeg_output: &str) -> bool {
    ffmpeg_output
        .lines()
        .any(|l| l.contains("Stream #") && l.contains("Video:") && !l.contains("attached pic"))
}

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| {
            matches!(
                e.as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "m4v"
            )
        })
}

#[allow(clippy::too_many_arguments)]
pub async fn merge(
    ffmpeg_dir: &Path,
    video: &str,
    audio: &str,
    referrer: Option<&str>,
    user_agent: Option<&str>,
    dest: &Path,
    cancel: CancellationToken,
    mut on_event: impl FnMut(MediaEvent),
) -> Result<bool> {
    let part = dest.with_extension("part.mp4");
    let mut cmd = Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
    for url in [video, audio] {
        if let Some(agent) = user_agent.filter(|a| !a.trim().is_empty()) {
            cmd.arg("-user_agent").arg(agent);
        }
        if let Some(referer) = referrer.filter(|r| r.starts_with("https://")) {
            cmd.arg("-referer").arg(referer);
        }
        cmd.arg("-i").arg(url);
    }
    cmd.args([
        "-map",
        "0:v:0",
        "-map",
        "1:a:0?",
        "-c",
        "copy",
        "-movflags",
        "+faststart",
        "-progress",
        "pipe:1",
        "-nostats",
        "-f",
        "mp4",
    ])
    .arg(&part)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    on_event(MediaEvent::Phase("downloading".into()));
    let (mut child, mut family) = start(&mut cmd).context("could not start FFmpeg")?;
    let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?;
    let complaints = last_lines(stderr, 20);
    let mut lines = Lines::new(stdout);
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                family.stop(&mut child).await;
                let _ = tokio::fs::remove_file(&part).await;
                return Ok(false);
            }
            l = lines.next() => l,
        };
        let Some(line) = line else { break };
        if let Some(size) = line
            .strip_prefix("total_size=")
            .and_then(|s| s.trim().parse::<u64>().ok())
        {
            on_event(MediaEvent::Progress {
                downloaded: size,
                total: None,
                estimate: None,
                speed: None,
                eta: None,
                index: None,
                count: None,
            });
        }
    }
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            family.stop(&mut child).await;
            let _ = tokio::fs::remove_file(&part).await;
            return Ok(false);
        }
        s = child.wait() => s?,
    };
    family.ended();
    let stderr = complaints.text().await;
    if !status.success() {
        let _ = tokio::fs::remove_file(&part).await;
        let why = stderr.lines().last().unwrap_or("").trim().to_string();
        if why.is_empty() {
            bail!("FFmpeg could not download and join the picture and sound");
        }
        bail!("FFmpeg could not download and join the picture and sound: {why}");
    }
    tokio::fs::rename(&part, dest)
        .await
        .context("could not save the joined video")?;
    on_event(MediaEvent::File(dest.to_path_buf()));
    Ok(true)
}
