use std::io::{IsTerminal, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const STATE_FILE: &str = "cli.json";
const APP_ID: &str = "com.multron.downloadmanager";
const APP_EXE: &str = "multron-download-manager";
const START_TIMEOUT: Duration = Duration::from_secs(40);

pub const COMMANDS: [&str; 13] = [
    "add", "list", "info", "status", "pause", "resume", "remove", "wait", "limit", "open", "quit",
    "version", "help",
];

#[derive(Debug, PartialEq)]
pub enum CliError {
    Usage(String),
    NotRunning,
    Failed(String),
}

impl CliError {
    pub fn code(&self) -> i32 {
        match self {
            CliError::Failed(_) => 1,
            CliError::Usage(_) => 2,
            CliError::NotRunning => 3,
        }
    }
}

type R<T> = Result<T, CliError>;

fn usage(text: impl Into<String>) -> CliError {
    CliError::Usage(text.into())
}

fn failed(text: impl Into<String>) -> CliError {
    CliError::Failed(text.into())
}

pub fn app_version() -> String {
    serde_json::from_str::<Value>(include_str!("../tauri.conf.json"))
        .ok()
        .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

pub fn is_invocation(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .find(|a| a.as_str() != "--no-start")
        .is_some_and(|a| {
            COMMANDS.contains(&a.as_str())
                || matches!(a.as_str(), "--help" | "-h" | "--version" | "-V")
        })
}

pub fn program_name() -> String {
    let stem = std::env::current_exe()
        .ok()
        .and_then(|e| e.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    if stem.eq_ignore_ascii_case("multron") {
        "multron".into()
    } else {
        APP_EXE.into()
    }
}

pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
        {
            if dir.join("portable.txt").is_file() {
                return Some(dir.join("data"));
            }
        }
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(APP_ID));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join(APP_ID)
        });
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
        })?;
    Some(base.join(APP_ID))
}

pub fn state_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join(STATE_FILE))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    pub port: u16,
    pub token: String,
}

pub fn parse_state(text: &str) -> Option<Connection> {
    let v: Value = serde_json::from_str(text).ok()?;
    let port = u16::try_from(v.get("port")?.as_u64()?)
        .ok()
        .filter(|p| *p > 0)?;
    let token = v.get("token")?.as_str()?.to_string();
    (token.len() >= 32).then_some(Connection { port, token })
}

fn read_state() -> Option<Connection> {
    parse_state(&std::fs::read_to_string(state_path()?).ok()?)
}

pub fn decode_chunked(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = body.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&body[..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if body.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

pub fn parse_response(raw: &[u8]) -> Option<(u16, Value)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let status: u16 = head.split_whitespace().nth(1)?.parse().ok()?;
    let chunked = head.lines().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    let body = &raw[split + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    let value = if body.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice(&body).ok()?
    };
    Some((status, value))
}

fn call(conn: &Connection, method: &str, path: &str, body: Option<&Value>) -> R<Value> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], conn.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| CliError::NotRunning)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let payload = body.map(Value::to_string).unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        conn.port,
        conn.token,
        payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|_| CliError::NotRunning)?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| failed(format!("Multron Download Manager did not answer: {e}")))?;
    let (status, value) = parse_response(&raw).ok_or_else(|| {
        failed("Multron Download Manager sent an answer the command line does not understand")
    })?;
    if status == 401 {
        return Err(CliError::NotRunning);
    }
    if status >= 400 {
        let text = value
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("request failed with HTTP {status}"));
        return Err(failed(text));
    }
    Ok(value)
}

fn reachable() -> Option<Connection> {
    let conn = read_state()?;
    call(&conn, "GET", "/cli/ping", None).ok().map(|_| conn)
}

fn app_program() -> Option<PathBuf> {
    if let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
        if image.is_file() {
            return Some(image);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let stem = exe.file_stem()?.to_string_lossy().to_ascii_lowercase();
    if stem == "multron" {
        let name = if cfg!(windows) {
            format!("{APP_EXE}.exe")
        } else {
            APP_EXE.to_string()
        };
        let sibling = exe.parent()?.join(name);
        return sibling.is_file().then_some(sibling);
    }
    Some(exe)
}

fn launch() -> R<()> {
    let program = app_program().ok_or_else(|| {
        failed("Multron Download Manager is not running and its program was not found next to this command")
    })?;
    let mut cmd = std::process::Command::new(&program);
    cmd.arg("--minimized")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn()
        .map_err(|e| failed(format!("could not start {}: {e}", program.display())))?;
    Ok(())
}

fn connect(start: bool) -> R<Connection> {
    if let Some(conn) = reachable() {
        return Ok(conn);
    }
    if !start {
        return Err(CliError::NotRunning);
    }
    eprintln!("Starting Multron Download Manager…");
    launch()?;
    let began = Instant::now();
    while began.elapsed() < START_TIMEOUT {
        std::thread::sleep(Duration::from_millis(300));
        if let Some(conn) = reachable() {
            return Ok(conn);
        }
    }
    Err(failed(
        "Multron Download Manager was started but did not answer within 40 seconds",
    ))
}

#[derive(Default, Debug, PartialEq)]
pub struct Parsed {
    pub positional: Vec<String>,
    pub flags: Vec<String>,
    pub values: Vec<(String, String)>,
}

impl Parsed {
    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

pub fn parse(args: &[String], flags: &[&str], valued: &[&str]) -> R<Parsed> {
    let mut out = Parsed::default();
    let mut it = args.iter();
    let mut only_positional = false;
    while let Some(arg) = it.next() {
        if only_positional || !arg.starts_with("--") || arg == "-" {
            out.positional.push(arg.clone());
            continue;
        }
        if arg == "--" {
            only_positional = true;
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        let key = name.trim_start_matches('-');
        if flags.contains(&key) && inline.is_none() {
            out.flags.push(key.to_string());
        } else if valued.contains(&key) {
            let value = match inline {
                Some(v) => v,
                None => it
                    .next()
                    .cloned()
                    .ok_or_else(|| usage(format!("--{key} needs a value")))?,
            };
            out.values.push((key.to_string(), value));
        } else {
            return Err(usage(format!("unknown option {name}")));
        }
    }
    Ok(out)
}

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

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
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

fn speed_text(d: &Value) -> String {
    match num(d, "speed").filter(|s| *s > 0.0) {
        Some(s) if text(d, "status") == "active" => format!("{}/s", size(s)),
        _ => String::new(),
    }
}

pub fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

pub fn resolve(downloads: &[Value], wanted: &str) -> R<String> {
    let wanted = wanted.trim().to_ascii_lowercase();
    if wanted.is_empty() {
        return Err(usage("an empty download id was given"));
    }
    let matches: Vec<&str> = downloads
        .iter()
        .map(|d| text(d, "id"))
        .filter(|id| id.to_ascii_lowercase().starts_with(&wanted))
        .collect();
    match matches.as_slice() {
        [one] => Ok((*one).to_string()),
        [] => Err(failed(format!("no download has the id {wanted}"))),
        _ => Err(failed(format!(
            "{} downloads start with {wanted}; give more of the id",
            matches.len()
        ))),
    }
}

fn downloads(state: &Value) -> Vec<Value> {
    state
        .get("downloads")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn print_json(v: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
    );
}

pub fn list_table(items: &[Value]) -> String {
    let mut out = format!(
        "{:<8}  {:<9}  {:<17}  {:<11}  {}\n",
        "ID", "STATUS", "PROGRESS", "SPEED", "NAME"
    );
    for d in items {
        out.push_str(&format!(
            "{:<8}  {:<9}  {:<17}  {:<11}  {}\n",
            short_id(text(d, "id")),
            text(d, "status"),
            progress(d),
            speed_text(d),
            text(d, "name")
        ));
    }
    out
}

const STATUSES: [&str; 5] = ["active", "queued", "paused", "completed", "failed"];

fn cmd_list(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &["json"], &["status"])?;
    if let Some(extra) = p.positional.first() {
        return Err(usage(format!("list does not take {extra}")));
    }
    let wanted = p.value("status").map(str::to_ascii_lowercase);
    if let Some(w) = &wanted {
        if !STATUSES.contains(&w.as_str()) {
            return Err(usage(format!(
                "--status must be one of {}",
                STATUSES.join(", ")
            )));
        }
    }
    let state = call(conn, "GET", "/cli/state", None)?;
    let items: Vec<Value> = downloads(&state)
        .into_iter()
        .filter(|d| wanted.as_deref().is_none_or(|w| text(d, "status") == w))
        .collect();
    if p.flag("json") {
        print_json(&Value::Array(items));
    } else if items.is_empty() {
        println!("No downloads.");
    } else {
        print!("{}", list_table(&items));
    }
    Ok(())
}

fn cmd_info(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &["json"], &[])?;
    let [wanted] = p.positional.as_slice() else {
        return Err(usage("info needs one download id"));
    };
    let state = call(conn, "GET", "/cli/state", None)?;
    let all = downloads(&state);
    let id = resolve(&all, wanted)?;
    let d = all
        .into_iter()
        .find(|d| text(d, "id") == id)
        .ok_or_else(|| failed("the download disappeared"))?;
    if p.flag("json") {
        print_json(&d);
        return Ok(());
    }
    let mut rows: Vec<(&str, String)> = vec![
        ("ID", id.clone()),
        ("Name", text(&d, "name").to_string()),
        ("Status", text(&d, "status").to_string()),
        ("Type", text(&d, "kind").to_string()),
        ("Link", text(&d, "url").to_string()),
        ("Folder", text(&d, "dir").to_string()),
        ("Progress", progress(&d)),
    ];
    let speed = speed_text(&d);
    if !speed.is_empty() {
        rows.push(("Speed", speed));
    }
    if let Some(eta) = num(&d, "eta").filter(|e| *e > 0.0 && text(&d, "status") == "active") {
        rows.push(("Time left", duration(eta as u64)));
    }
    if let Some(c) = num(&d, "connections").filter(|c| *c > 0.0) {
        rows.push(("Connections", format!("{c:.0}")));
    }
    let error = text(&d, "error");
    if !error.is_empty() {
        rows.push(("Error", error.to_string()));
    }
    for (k, v) in rows.into_iter().filter(|(_, v)| !v.is_empty()) {
        println!("{:<12} {v}", format!("{k}:"));
    }
    Ok(())
}

fn cmd_status(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &["json"], &[])?;
    let state = call(conn, "GET", "/cli/state", None)?;
    if p.flag("json") {
        let mut summary = state.clone();
        if let Some(o) = summary.as_object_mut() {
            o.remove("downloads");
        }
        print_json(&summary);
        return Ok(());
    }
    let limit = num(&state, "limitKb").unwrap_or(0.0);
    println!(
        "Multron Download Manager {} is running.",
        text(&state, "version")
    );
    println!(
        "Active: {}   Queued: {}   Downloads in the list: {}",
        num(&state, "active").unwrap_or(0.0),
        num(&state, "queued").unwrap_or(0.0),
        num(&state, "count").unwrap_or(0.0)
    );
    println!(
        "Speed: {}/s   Speed limit: {}",
        size(num(&state, "speed").unwrap_or(0.0)),
        if limit > 0.0 {
            format!("{}/s", size(limit * 1024.0))
        } else {
            "none".into()
        }
    );
    Ok(())
}

fn absolute(path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().map(|c| c.join(&p)).unwrap_or(p)
    }
}

pub fn link_kind(arg: &str) -> Option<&'static str> {
    let lower = arg.trim().to_ascii_lowercase();
    if lower.starts_with("magnet:?") {
        Some("magnet")
    } else if (lower.starts_with("http://") && lower.len() > 7)
        || (lower.starts_with("https://") && lower.len() > 8)
    {
        Some("link")
    } else if lower.ends_with(".torrent") {
        Some("torrent")
    } else {
        None
    }
}

fn cmd_add(args: &[String], start: bool) -> R<()> {
    let p = parse(
        args,
        &["paused", "wait", "json", "again"],
        &[
            "folder",
            "name",
            "connections",
            "quality",
            "format",
            "sha256",
        ],
    )?;
    if p.positional.is_empty() {
        return Err(usage(
            "add needs at least one link, magnet link or .torrent file",
        ));
    }
    if p.value("name").is_some() && p.positional.len() > 1 {
        return Err(usage("--name can only be used with one link"));
    }
    let mut items = Vec::new();
    for arg in &p.positional {
        match link_kind(arg) {
            Some("torrent") => {
                let path = absolute(arg);
                if !path.is_file() {
                    return Err(failed(format!("{arg} was not found")));
                }
                items.push(json!({ "torrentFile": path.to_string_lossy() }));
            }
            Some(_) => items.push(json!({ "url": arg.trim() })),
            None => {
                return Err(usage(format!(
                    "{arg} is not an http(s) link, a magnet link or a .torrent file"
                )))
            }
        }
    }
    let connections = match p.value("connections") {
        Some(c) => Some(
            c.parse::<u32>()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or_else(|| usage("--connections must be a number from 1 to 100"))?,
        ),
        None => None,
    };
    let folder = match p.value("folder") {
        Some(f) => {
            let path = absolute(f);
            if path.exists() && !path.is_dir() {
                return Err(failed(format!("{f} is a file, not a folder")));
            }
            Some(path.to_string_lossy().into_owned())
        }
        None => None,
    };
    let quality = p
        .value("quality")
        .map(|q| q.trim().trim_end_matches(['p', 'P']).to_ascii_lowercase());
    let sha = match p.value("sha256") {
        Some(h) => {
            let h = h.trim().to_ascii_lowercase();
            if h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(usage("--sha256 must be 64 hexadecimal characters"));
            }
            Some(h)
        }
        None => None,
    };
    let body = json!({
        "items": items,
        "folder": folder,
        "name": p.value("name"),
        "connections": connections,
        "quality": quality,
        "format": p.value("format").map(str::to_ascii_lowercase),
        "sha256": sha,
        "paused": p.flag("paused"),
        "again": p.flag("again"),
    });
    let conn = connect(start)?;
    let result = call(&conn, "POST", "/cli/add", Some(&body))?;
    if p.flag("json") && !p.flag("wait") {
        print_json(&result);
    }
    let mut ids = Vec::new();
    for a in result
        .get("added")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = text(a, "id");
        let what = text(a, "what");
        if id.is_empty() {
            if !p.flag("json") {
                println!("Opened in Multron Download Manager: {what}");
            }
        } else {
            if !p.flag("json") {
                println!("Added {}  {what}", short_id(id));
            }
            ids.push(id.to_string());
        }
    }
    let mut problems = 0;
    for f in result
        .get("failed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        problems += 1;
        eprintln!("Not added: {} — {}", text(f, "what"), text(f, "error"));
    }
    if p.flag("wait") && !ids.is_empty() {
        wait_for(&conn, &ids, p.flag("json"))?;
    }
    if problems > 0 {
        return Err(failed(format!(
            "{problems} of {} could not be added",
            p.positional.len()
        )));
    }
    Ok(())
}

fn ids_from(conn: &Connection, wanted: &[String]) -> R<Vec<String>> {
    let state = call(conn, "GET", "/cli/state", None)?;
    let all = downloads(&state);
    wanted.iter().map(|w| resolve(&all, w)).collect()
}

fn report_action(result: &Value, verb: &str) -> R<()> {
    let done = num(result, "done").unwrap_or(0.0);
    let errors: Vec<String> = result
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str().map(str::to_string))
        .collect();
    println!("{verb}: {done}");
    if errors.is_empty() {
        Ok(())
    } else {
        Err(failed(errors.join("; ")))
    }
}

fn cmd_pause_resume(conn: &Connection, args: &[String], action: &str) -> R<()> {
    let p = parse(args, &["all"], &[])?;
    let verb = if action == "pause" {
        "Paused"
    } else {
        "Resumed"
    };
    if p.flag("all") {
        if !p.positional.is_empty() {
            return Err(usage("give either --all or download ids, not both"));
        }
        call(conn, "POST", "/cli/all", Some(&json!({ "action": action })))?;
        println!("{verb} all downloads.");
        return Ok(());
    }
    if p.positional.is_empty() {
        return Err(usage(format!("{action} needs download ids or --all")));
    }
    let ids = ids_from(conn, &p.positional)?;
    let result = call(
        conn,
        "POST",
        "/cli/action",
        Some(&json!({ "ids": ids, "action": action })),
    )?;
    report_action(&result, verb)
}

fn cmd_remove(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &["delete-files"], &[])?;
    if p.positional.is_empty() {
        return Err(usage("remove needs download ids"));
    }
    let ids = ids_from(conn, &p.positional)?;
    let action = if p.flag("delete-files") {
        "delete"
    } else {
        "remove"
    };
    let result = call(
        conn,
        "POST",
        "/cli/action",
        Some(&json!({ "ids": ids, "action": action })),
    )?;
    report_action(
        &result,
        if action == "delete" {
            "Removed with their files"
        } else {
            "Removed from the list"
        },
    )
}

pub fn parse_limit(value: &str) -> Option<u64> {
    let v = value.trim().to_ascii_lowercase();
    if matches!(v.as_str(), "off" | "none" | "0") {
        return Some(0);
    }
    let v = v.trim_end_matches("/s").trim_end_matches('b');
    let (number, factor) = if let Some(n) = v.strip_suffix('g') {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = v.strip_suffix('m') {
        (n, 1024.0)
    } else if let Some(n) = v.strip_suffix('k') {
        (n, 1.0)
    } else {
        (v, 1.0)
    };
    let n: f64 = number.trim().parse().ok()?;
    (n.is_finite() && n > 0.0).then(|| ((n * factor).round() as u64).max(1))
}

fn cmd_limit(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &[], &[])?;
    let [value] = p.positional.as_slice() else {
        return Err(usage("limit needs a speed such as 500K, 2M or off"));
    };
    let kb = parse_limit(value).ok_or_else(|| {
        usage(format!(
            "{value} is not a speed; use for example 500K, 2M or off"
        ))
    })?;
    let result = call(conn, "POST", "/cli/limit", Some(&json!({ "kb": kb })))?;
    let saved = num(&result, "limitKb").unwrap_or(kb as f64);
    if saved > 0.0 {
        println!("Speed limit: {}/s", size(saved * 1024.0));
    } else {
        println!("Speed limit: none");
    }
    Ok(())
}

fn wait_for(conn: &Connection, ids: &[String], json_out: bool) -> R<()> {
    let live = std::io::stderr().is_terminal() && !json_out;
    let mut last_len = 0;
    loop {
        let state = call(conn, "GET", "/cli/state", None)?;
        let all = downloads(&state);
        let mut finished = 0;
        let mut failures = Vec::new();
        let mut parts = Vec::new();
        for id in ids {
            match all.iter().find(|d| text(d, "id") == id) {
                None => failures.push(format!("{} was removed", short_id(id))),
                Some(d) => match text(d, "status") {
                    "completed" => finished += 1,
                    "failed" => {
                        failures.push(format!("{} failed: {}", text(d, "name"), text(d, "error")))
                    }
                    _ => parts.push(format!(
                        "{} {} {}",
                        short_id(id),
                        progress(d).trim(),
                        speed_text(d)
                    )),
                },
            }
        }
        if finished + failures.len() == ids.len() {
            if live && last_len > 0 {
                eprint!("\r{}\r", " ".repeat(last_len));
            }
            if json_out {
                let picked: Vec<Value> = all
                    .into_iter()
                    .filter(|d| ids.iter().any(|i| i == text(d, "id")))
                    .collect();
                print_json(&Value::Array(picked));
            } else {
                println!("Finished: {finished} of {}", ids.len());
            }
            return if failures.is_empty() {
                Ok(())
            } else {
                Err(failed(failures.join("; ")))
            };
        }
        if live {
            let line: String = parts.join(" | ").chars().take(150).collect();
            let pad = last_len.saturating_sub(line.chars().count());
            eprint!("\r{line}{}", " ".repeat(pad));
            let _ = std::io::stderr().flush();
            last_len = line.chars().count();
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn cmd_wait(conn: &Connection, args: &[String]) -> R<()> {
    let p = parse(args, &["json"], &[])?;
    if p.positional.is_empty() {
        return Err(usage("wait needs download ids"));
    }
    let ids = ids_from(conn, &p.positional)?;
    wait_for(conn, &ids, p.flag("json"))
}

pub fn help_text(name: &str) -> String {
    format!(
        "Multron Download Manager {version} — command line

Usage: {name} <command> [options]

The commands control the running app; it is started in the tray when it is not
running. Downloads added here appear in the app and use the same engine.

Commands:
  add <link|magnet|file.torrent>...   add downloads
      --folder DIR        save into this folder
      --name NAME         file name (one link only)
      --connections N     connections for this download (1-100)
      --quality Q         video quality: best, 2160, 1080, 720, 480, audio, audio-mp3 …
      --format F          video format: mp4, mkv, webm, mov …
      --sha256 HASH       check the finished file against this SHA-256
      --paused            add without starting
      --again             add even if the link is already in the list
      --wait              wait until the downloads finish
      --json              print the result as JSON
  list [--status S] [--json]          list downloads (S: active, queued, paused, completed, failed)
  info <id> [--json]                  show one download
  status [--json]                     show the app's state, speed and limit
  pause <id>... | --all               pause downloads
  resume <id>... | --all              resume downloads
  remove <id>... [--delete-files]     remove from the list (and delete the files)
  wait <id>... [--json]               wait until downloads finish
  limit <speed|off>                   global speed limit, for example 500K, 2M or off
  open                                show the app's window
  quit                                close the app
  version                             show the version
  help                                show this help

An id can be shortened to its first characters, as shown by list.
--no-start before or after the command does not start the app when it is closed.
{shortcut}
Exit codes: 0 done, 1 failed, 2 wrong usage, 3 the app is not running.
",
        version = app_version(),
        shortcut = if name == "multron" {
            "multron <link> without a command is the same as multron add <link>.\n"
        } else {
            ""
        }
    )
}

pub fn run(args: &[String]) -> i32 {
    let name = program_name();
    let mut rest: Vec<String> = args.to_vec();
    let start = !rest.iter().any(|a| a == "--no-start");
    rest.retain(|a| a != "--no-start");
    let Some(command) = rest.first().cloned() else {
        print!("{}", help_text(&name));
        return 2;
    };
    let tail = &rest[1..];
    if tail.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", help_text(&name));
        return 0;
    }
    let result = match command.as_str() {
        "help" | "--help" | "-h" => {
            print!("{}", help_text(&name));
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("{}", app_version());
            Ok(())
        }
        "add" => cmd_add(tail, start),
        "quit" => match reachable() {
            Some(conn) => call(&conn, "POST", "/cli/quit", None).map(|_| {
                println!("Multron Download Manager is closing.");
            }),
            None => {
                println!("Multron Download Manager is not running.");
                Ok(())
            }
        },
        other if COMMANDS.contains(&other) => connect(start).and_then(|conn| match other {
            "list" => cmd_list(&conn, tail),
            "info" => cmd_info(&conn, tail),
            "status" => cmd_status(&conn, tail),
            "pause" => cmd_pause_resume(&conn, tail, "pause"),
            "resume" => cmd_pause_resume(&conn, tail, "resume"),
            "remove" => cmd_remove(&conn, tail),
            "wait" => cmd_wait(&conn, tail),
            "limit" => cmd_limit(&conn, tail),
            _ => call(&conn, "POST", "/cli/open", None).map(|_| ()),
        }),
        other => Err(usage(format!("unknown command {other}"))),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            match &e {
                CliError::Usage(text) => {
                    eprintln!("{name}: {text}");
                    eprintln!("Run `{name} help` to see the commands.");
                }
                CliError::NotRunning => eprintln!(
                    "{name}: Multron Download Manager is not running (start it, or leave out --no-start)"
                ),
                CliError::Failed(text) => eprintln!("{name}: {text}"),
            }
            e.code()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn recognises_commands_but_not_links_or_gui_flags() {
        assert!(is_invocation(&s(&["app", "list"])));
        assert!(is_invocation(&s(&["app", "add", "https://x.test/a"])));
        assert!(is_invocation(&s(&["app", "--help"])));
        assert!(is_invocation(&s(&["app", "--version"])));
        assert!(is_invocation(&s(&["app", "--no-start", "status"])));
        assert!(is_invocation(&s(&["app", "status", "--no-start"])));
        assert!(!is_invocation(&s(&["app", "--no-start"])));
        assert!(!is_invocation(&s(&["app"])));
        assert!(!is_invocation(&s(&["app", "--minimized"])));
        assert!(!is_invocation(&s(&["app", "--setup-extensions"])));
        assert!(!is_invocation(&s(&["app", "https://x.test/list"])));
        assert!(!is_invocation(&s(&["app", "magnet:?xt=urn:btih:abc"])));
        assert!(!is_invocation(&s(&["app", "C:\\files\\list.torrent"])));
    }

    #[test]
    fn parses_flags_values_and_positionals() {
        let p = parse(
            &s(&[
                "a",
                "--folder",
                "D",
                "--paused",
                "b",
                "--name=x y",
                "--",
                "--c",
            ]),
            &["paused"],
            &["folder", "name"],
        )
        .unwrap();
        assert_eq!(p.positional, s(&["a", "b", "--c"]));
        assert!(p.flag("paused"));
        assert_eq!(p.value("folder"), Some("D"));
        assert_eq!(p.value("name"), Some("x y"));
        assert_eq!(
            parse(&s(&["--folder"]), &[], &["folder"]),
            Err(CliError::Usage("--folder needs a value".into()))
        );
        assert!(matches!(
            parse(&s(&["--bogus"]), &[], &[]),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            parse(&s(&["--paused=yes"]), &["paused"], &[]),
            Err(CliError::Usage(_))
        ));
    }

    #[test]
    fn reads_only_complete_state_files() {
        let token = "a".repeat(64);
        assert_eq!(
            parse_state(&format!(r#"{{"port":6123,"token":"{token}","pid":1}}"#)),
            Some(Connection {
                port: 6123,
                token: token.clone()
            })
        );
        assert_eq!(
            parse_state(&format!(r#"{{"port":0,"token":"{token}"}}"#)),
            None
        );
        assert_eq!(parse_state(r#"{"port":6123,"token":"short"}"#), None);
        assert_eq!(
            parse_state(&format!(r#"{{"port":70000,"token":"{token}"}}"#)),
            None
        );
        assert_eq!(parse_state("not json"), None);
    }

    #[test]
    fn parses_plain_and_chunked_answers() {
        let plain = b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\n\r\n{\"ok\":true}";
        assert_eq!(parse_response(plain), Some((200, json!({ "ok": true }))));
        let chunked = b"HTTP/1.1 403 Forbidden\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"err\r\n9\r\nor\":\"no\"}\r\n0\r\n\r\n";
        assert_eq!(
            parse_response(chunked),
            Some((403, json!({ "error": "no" })))
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 204 No Content\r\n\r\n"),
            Some((204, Value::Null))
        );
        assert_eq!(parse_response(b"garbage"), None);
        assert_eq!(decode_chunked(b"5\r\nab"), None);
    }

    #[test]
    fn resolves_unique_id_prefixes() {
        let all = vec![
            json!({ "id": "3f2a9c1e-0000-4000-8000-000000000001" }),
            json!({ "id": "3f2b0000-0000-4000-8000-000000000002" }),
            json!({ "id": "a0000000-0000-4000-8000-000000000003" }),
        ];
        assert_eq!(
            resolve(&all, "3F2A").unwrap(),
            "3f2a9c1e-0000-4000-8000-000000000001"
        );
        assert_eq!(
            resolve(&all, "a").unwrap(),
            "a0000000-0000-4000-8000-000000000003"
        );
        assert!(matches!(resolve(&all, "3f2"), Err(CliError::Failed(_))));
        assert!(matches!(resolve(&all, "ff"), Err(CliError::Failed(_))));
        assert!(matches!(resolve(&all, " "), Err(CliError::Usage(_))));
    }

    #[test]
    fn formats_sizes_durations_and_progress() {
        assert_eq!(size(512.0), "512 B");
        assert_eq!(size(1536.0), "1.5 KB");
        assert_eq!(size(1288490188.8), "1.2 GB");
        assert_eq!(duration(42), "42s");
        assert_eq!(duration(125), "2m 05s");
        assert_eq!(duration(3725), "1h 02m");
        assert_eq!(
            progress(&json!({ "downloaded": 50, "total": 200 })),
            " 25% of 200 B"
        );
        assert_eq!(progress(&json!({ "downloaded": 2048 })), "2.0 KB");
        assert_eq!(progress(&json!({ "downloaded": 0 })), "-");
        assert_eq!(
            progress(&json!({ "downloaded": 999, "total": 1000 })),
            " 99% of 1000 B"
        );
    }

    #[test]
    fn parses_speed_limits() {
        assert_eq!(parse_limit("off"), Some(0));
        assert_eq!(parse_limit("0"), Some(0));
        assert_eq!(parse_limit("500"), Some(500));
        assert_eq!(parse_limit("500K"), Some(500));
        assert_eq!(parse_limit("2M"), Some(2048));
        assert_eq!(parse_limit("1.5MB/s"), Some(1536));
        assert_eq!(parse_limit("1g"), Some(1024 * 1024));
        assert_eq!(parse_limit("fast"), None);
        assert_eq!(parse_limit("-3"), None);
    }

    #[test]
    fn sorts_arguments_into_links_magnets_and_torrent_files() {
        assert_eq!(link_kind("https://example.org/f.zip"), Some("link"));
        assert_eq!(link_kind("HTTP://example.org"), Some("link"));
        assert_eq!(link_kind("magnet:?xt=urn:btih:abc"), Some("magnet"));
        assert_eq!(link_kind("Ubuntu.TORRENT"), Some("torrent"));
        assert_eq!(link_kind("https://"), None);
        assert_eq!(link_kind("ftp://example.org/f"), None);
        assert_eq!(link_kind("notes.txt"), None);
    }

    #[test]
    fn lists_downloads_in_columns() {
        let table = list_table(&[json!({
            "id": "3f2a9c1e-0000-4000-8000-000000000001",
            "status": "active",
            "downloaded": 512,
            "total": 1024,
            "speed": 2048,
            "name": "file.zip"
        })]);
        let lines: Vec<&str> = table.lines().collect();
        assert!(lines[0].starts_with("ID        STATUS"));
        assert!(lines[1].starts_with("3f2a9c1e  active"));
        assert!(lines[1].contains(" 50% of 1.0 KB"));
        assert!(lines[1].contains("2.0 KB/s"));
        assert!(lines[1].ends_with("file.zip"));
    }

    #[test]
    fn finds_the_data_folder_like_the_app() {
        let dir = data_dir().expect("a data folder");
        assert!(dir.ends_with(APP_ID) || dir.ends_with("data"));
        assert_eq!(state_path().unwrap(), dir.join(STATE_FILE));
    }

    #[test]
    fn knows_the_app_version() {
        let v = app_version();
        assert_eq!(v.split('.').count(), 3, "{v}");
        assert!(help_text("multron").contains(&v));
    }

    #[test]
    fn help_lists_every_command() {
        let help = help_text("multron");
        for c in COMMANDS {
            assert!(help.contains(&format!("  {c}")), "{c} missing from help");
        }
        assert!(help.contains("multron <link> without a command"));
        assert!(!help_text("multron-download-manager").contains("without a command"));
    }
}
