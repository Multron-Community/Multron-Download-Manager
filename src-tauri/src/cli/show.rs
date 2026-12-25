use serde_json::Value;

pub fn size(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

pub fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub fn progress(d: &Value) -> String {
    let done = num(d, "downloaded").unwrap_or(0.0);
    match num(d, "total").filter(|t| *t > 0.0) {
        Some(total) => format!(
            "{:>3.0}% of {}",
            (done / total * 100.0).clamp(0.0, 100.0).floor(),
            size(total)
        ),
        None if done > 0.0 => size(done),
        None => "-".into(),
    }
}

pub fn speed_text(d: &Value) -> String {
    match num(d, "speed").filter(|s| *s > 0.0) {
        Some(s) if text(d, "status") == "active" => format!("{}/s", size(s)),
        _ => String::new(),
    }
}
