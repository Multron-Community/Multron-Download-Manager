use super::*;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QualitySize {
    pub size: u64,
    pub exact: bool,
}

pub(super) fn format_size(f: &Value) -> Option<QualitySize> {
    let n = |k: &str| f.get(k).and_then(Value::as_u64).filter(|n| *n > 0);
    n("filesize")
        .map(|size| QualitySize { size, exact: true })
        .or_else(|| n("filesize_approx").map(|size| QualitySize { size, exact: false }))
}

pub(super) const AUDIO_RATE: f64 = 16_000.0;

pub(super) fn codec_rank(vcodec: &str) -> u8 {
    match vcodec.split('.').next().unwrap_or("") {
        "avc1" | "h264" => 3,
        "vp9" | "vp09" => 2,
        "av01" => 1,
        _ => 0,
    }
}

pub(super) const BEST_H264: &str = "best-h264";

pub(super) fn plays_everywhere(f: &Value) -> bool {
    f.get("vcodec")
        .and_then(Value::as_str)
        .is_some_and(|c| c.starts_with("avc"))
}

pub(super) fn quality_sizes(v: &Value) -> std::collections::BTreeMap<String, QualitySize> {
    let mut out = std::collections::BTreeMap::new();
    let Some(formats) = v.get("formats").and_then(Value::as_array) else {
        return out;
    };
    let text = |f: &Value, k: &str| {
        f.get(k)
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string()
    };
    let num = |f: &Value, k: &str| f.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let height = |f: &Value| f.get("height").and_then(Value::as_u64).unwrap_or(0);
    let mut videos: Vec<&Value> = formats
        .iter()
        .filter(|f| text(f, "vcodec") != "none")
        .collect();
    if videos.iter().any(|f| height(f) > 0) {
        videos.retain(|f| height(f) > 0);
    }
    let audios: Vec<&Value> = formats
        .iter()
        .filter(|f| text(f, "vcodec") == "none" && text(f, "acodec") != "none")
        .collect();
    let guess = |bytes_per_second: f64| {
        v.get("duration")
            .and_then(Value::as_f64)
            .filter(|d| *d > 0.0)
            .map(|d| QualitySize {
                size: (d * bytes_per_second) as u64,
                exact: false,
            })
    };
    let rank = |f: &Value, codec: &str| {
        (
            format_size(f).is_some(),
            text(f, "acodec").starts_with(codec),
            num(f, "abr").max(num(f, "tbr")) as u64,
        )
    };
    let best_audio = |codec: &str| audios.iter().copied().max_by_key(|f| rank(f, codec));
    let pick_video = |everywhere: bool, cap: Option<u32>| {
        let videos: Vec<&Value> = videos
            .iter()
            .copied()
            .filter(|f| !everywhere || plays_everywhere(f))
            .collect();
        let within: Vec<&Value> = videos
            .iter()
            .copied()
            .filter(|f| cap.is_none_or(|c| height(f) <= c as u64))
            .collect();
        let (pool, top) = if within.is_empty() {
            let low = videos.iter().map(|f| height(f)).min()?;
            (videos, low)
        } else {
            let high = within.iter().map(|f| height(f)).max()?;
            (within, high)
        };
        pool.into_iter()
            .filter(|f| height(f) == top)
            .max_by_key(|f| {
                (
                    format_size(f).is_some(),
                    f.get("dynamic_range")
                        .and_then(Value::as_str)
                        .is_none_or(|r| r == "SDR"),
                    codec_rank(&text(f, "vcodec")),
                    num(f, "fps") as u64,
                    num(f, "tbr") as u64,
                )
            })
    };
    let aac = best_audio("mp4a");
    let mut add = |id: &str, everywhere: bool, cap: Option<u32>| {
        let Some(video) = pick_video(everywhere, cap) else {
            return;
        };
        let Some(vs) = format_size(video) else { return };
        let total = if text(video, "acodec") == "none" && !audios.is_empty() {
            match aac.and_then(format_size).or_else(|| guess(AUDIO_RATE)) {
                Some(a) => QualitySize {
                    size: vs.size + a.size,
                    exact: vs.exact && a.exact,
                },
                None => QualitySize { exact: false, ..vs },
            }
        } else {
            vs
        };
        out.insert(id.to_string(), total);
    };
    add("best", false, None);
    for h in HEIGHT_TIERS {
        add(&h.to_string(), false, Some(*h));
    }
    add(BEST_H264, true, None);
    let mut tell = |id: &str, size: Option<QualitySize>| {
        if let Some(size) = size {
            out.insert(id.to_string(), size);
        }
    };
    let rough = |a: Option<&Value>| {
        a.and_then(format_size)
            .map(|a| QualitySize { exact: false, ..a })
            .or_else(|| guess(AUDIO_RATE))
    };
    tell(
        "audio-m4a",
        aac.and_then(format_size).or_else(|| guess(AUDIO_RATE)),
    );
    tell("audio-aac", rough(aac));
    tell("audio-opus", rough(best_audio("opus")));
    tell("audio-mp3", guess(245_000.0 / 8.0));
    tell("audio-vorbis", guess(48_000.0));
    tell("audio-wav", guess(192_000.0));
    tell("audio-flac", guess(200_000.0));
    tell("audio-alac", guess(200_000.0));
    out
}

#[derive(Default, Debug)]
pub struct MediaTotals {
    pub(super) finished: u64,
    pub(super) part_seen: u64,
    pub(super) part_total: Option<u64>,
    pub(super) exact: Option<u64>,
    pub(super) shown: u64,
    pub(super) guess: Option<u64>,
    pub(super) plan: Vec<u64>,
    pub(super) part_index: usize,
    pub(super) planned_total: Option<u64>,
}

impl MediaTotals {
    pub fn set_exact(&mut self, size: u64) {
        if size > 0 {
            self.exact = Some(size);
        }
    }

    pub fn set_plan(&mut self, parts: Vec<u64>) {
        if parts.len() > 1 && parts.iter().all(|p| *p > 0) {
            self.plan = parts;
        }
    }

    pub fn update(
        &mut self,
        downloaded: u64,
        total: Option<u64>,
        estimate: Option<u64>,
    ) -> (u64, Option<u64>) {
        let part_done = match self.part_total {
            Some(t) => t > 0 && self.part_seen >= t / 10 * 9,
            None => self.part_seen > 0,
        };
        if part_done && downloaded < self.part_seen / 4 {
            self.finished += self.part_total.unwrap_or(0).max(self.part_seen);
            self.part_seen = 0;
            self.part_total = None;
            self.part_index += 1;
        }
        self.part_seen = self.part_seen.max(downloaded);
        if let Some(t) = total {
            self.part_total = Some(t.max(self.part_seen));
        }
        self.shown = self.shown.max(self.finished + self.part_seen);
        let size = if let Some(e) = self.exact {
            Some(e.max(self.shown))
        } else if let Some(t) = self.part_total {
            let ahead: u64 = self
                .plan
                .iter()
                .skip(self.part_index + 1)
                .map(|p| p + p / 100)
                .sum();
            let fresh = self.finished + t + ahead;
            let kept = match self.planned_total {
                Some(p) if fresh <= p && p - fresh <= p / 50 && p >= self.shown => p,
                _ => fresh,
            };
            if !self.plan.is_empty() {
                self.planned_total = Some(kept);
            }
            Some(kept)
        } else {
            let fresh = estimate
                .filter(|e| *e > 0 && self.part_seen as f64 >= *e as f64 * 0.2)
                .map(|e| self.finished + e.max(self.part_seen));
            match (self.guess, fresh) {
                (Some(g), _) if (self.shown as f64) < g as f64 * 0.98 => Some(g),
                (_, Some(f)) => {
                    let g = f.max(self.shown + self.shown / 50);
                    self.guess = Some(g);
                    Some(g)
                }
                (g, None) => g.map(|g| g.max(self.shown)),
            }
        };
        (self.shown, size.filter(|t| *t >= self.shown))
    }
}

pub fn planned_sizes(line: &str) -> Option<Vec<u64>> {
    let fields: Vec<&str> = line.split('|').collect();
    let list = |i: usize| -> Vec<Option<u64>> {
        fields
            .get(i)
            .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
            .unwrap_or_default()
            .iter()
            .map(|v| v.as_f64().filter(|n| *n > 0.0).map(|n| n as u64))
            .collect()
    };
    let exact = list(0);
    let approx = list(3);
    let rates = fields
        .get(4)
        .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
        .unwrap_or_default();
    let duration = fields
        .get(5)
        .and_then(|f| f.trim().parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    let from_rate = |i: usize| {
        let kbps = rates
            .get(i)?
            .as_f64()
            .filter(|r| r.is_finite() && *r > 0.0)?;
        Some((kbps * 125.0 * duration?) as u64)
    };
    let count = fields
        .get(1)
        .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
        .map(|v| v.len())
        .unwrap_or(0);
    if count < 2 {
        return None;
    }
    (0..count)
        .map(|i| {
            exact
                .get(i)
                .copied()
                .flatten()
                .or_else(|| approx.get(i).copied().flatten())
                .or_else(|| from_rate(i))
        })
        .collect()
}

pub fn exact_size(line: &str) -> Option<u64> {
    let mut parts = line.splitn(4, '|');
    let sizes: Vec<u64> = serde_json::from_str::<Vec<Value>>(parts.next()?.trim())
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    let formats = serde_json::from_str::<Vec<Value>>(parts.next()?.trim())
        .map(|v| v.len())
        .unwrap_or(0);
    if formats > 0 {
        return (sizes.len() == formats).then(|| sizes.iter().sum());
    }
    parts.next()?.trim().parse().ok().filter(|n| *n > 0)
}
