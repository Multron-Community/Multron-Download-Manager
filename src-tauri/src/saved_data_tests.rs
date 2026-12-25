use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

use crate::model::DownloadRecord;
use crate::settings::Settings;
use crate::torrent::{EngineConfig, TorrentEngine, TorrentSource};

const OUTPUT: &str = "{{OUTPUT}}";
const TORRENT: &str = "torrent";

static ONE_ENGINE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

type Reader = fn(&[u8]) -> Result<Value, String>;

fn through<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<Value, String> {
    let value: T = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    serde_json::to_value(&value).map_err(|e| e.to_string())
}

fn backup(bytes: &[u8]) -> Result<Value, String> {
    let mut out = through::<crate::extras::Backup>(bytes)?;
    if let Some(settings) = out.get_mut("settings").filter(|s| !s.is_null()) {
        *settings = through::<Settings>(settings.to_string().as_bytes())
            .map_err(|e| format!("its settings: {e}"))?;
    }
    Ok(out)
}

fn ffmpeg_stamp(bytes: &[u8]) -> Result<Value, String> {
    let (source, installed_at) = crate::media::parse_ffmpeg_stamp(bytes)
        .ok_or("the source or the installedAt value is missing")?;
    Ok(json!({ "source": source, "installedAt": installed_at }))
}

const FILES: &[(&str, Reader)] = &[
    ("settings.json", through::<Settings>),
    ("downloads.json", through::<Vec<DownloadRecord>>),
    (
        "download-history.json",
        through::<Vec<crate::extras::HistoryItem>>,
    ),
    (
        "scan-history.json",
        through::<Vec<crate::protection::HistoryEntry>>,
    ),
    (
        "quarantine/index.json",
        through::<Vec<crate::protection::QuarantineItem>>,
    ),
    ("rss.json", through::<crate::manager::automation::RssStore>),
    (
        "cloud-fingerprints.json",
        through::<crate::cloudscan::Cache>,
    ),
    ("update-attempt.json", through::<crate::selfupdate::Attempt>),
    ("window.json", through::<crate::window_geometry::Saved>),
    ("tools/ffmpeg/ffmpeg-version.json", ffmpeg_stamp),
    ("backup.json", backup),
];

fn snapshots() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("saved-data")
}

fn versions() -> Vec<(Vec<u64>, String, PathBuf)> {
    let mut out: Vec<_> = std::fs::read_dir(snapshots())
        .expect("tests/fixtures/saved-data exists")
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let parts = name
                .strip_prefix('v')?
                .split('.')
                .map(|p| p.parse().ok())
                .collect::<Option<Vec<u64>>>()?;
            e.path().is_dir().then(|| (parts, name, e.path()))
        })
        .collect();
    out.sort();
    out
}

fn saved_files(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != TORRENT {
                    walk(root, &path, out);
                }
            } else {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn short(v: &Value) -> String {
    let text = v.to_string();
    if text.chars().count() > 80 {
        format!("{}…", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

fn compare(before: &Value, after: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match (before, after) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                let here = format!("{path}/{key}");
                match b.get(key) {
                    Some(next) => compare(value, next, &here, out),
                    None if value.is_null() => {}
                    None => out.push((here.clone(), format!("{here} is no longer read"))),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                compare(x, y, &format!("{path}/{i}"), out);
            }
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        _ if before == after => {}
        _ => out.push((
            path.to_string(),
            format!(
                "{path} was {} and is read as {}",
                short(before),
                short(after)
            ),
        )),
    }
}

fn general(path: &str) -> String {
    path.split('/')
        .map(|s| {
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                "*"
            } else {
                s
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn retired() -> Value {
    std::fs::read(snapshots().join("retired.json"))
        .ok()
        .map(|b| serde_json::from_slice(&b).expect("retired.json is valid JSON"))
        .unwrap_or_else(|| json!({}))
}

fn is_retired(retired: &Value, file: &str, path: &str) -> bool {
    let path = general(path);
    retired
        .get(file)
        .and_then(Value::as_object)
        .is_some_and(|m| {
            m.keys()
                .any(|k| path == *k || path.starts_with(&format!("{k}/")))
        })
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap())
        .unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdm-saved-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn broken_copies(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".broken-"))
        .collect()
}

#[test]
fn saved_data_of_older_versions_is_still_read() {
    let all = versions();
    assert!(
        !all.is_empty(),
        "tests/fixtures/saved-data has no version folders"
    );
    let retired = retired();
    let mut problems = Vec::new();
    for (_, version, dir) in &all {
        for file in saved_files(dir) {
            let Some((_, reader)) = FILES.iter().find(|(name, _)| *name == file) else {
                problems.push(format!(
                    "{version}/{file}: no reader for this file; add one to FILES in saved_data_tests.rs"
                ));
                continue;
            };
            let bytes = std::fs::read(dir.join(&file)).unwrap();
            let before = read_json(&dir.join(&file));
            match reader(&bytes) {
                Err(e) => problems.push(format!("{version}/{file} cannot be read: {e}")),
                Ok(after) => {
                    let mut lost = Vec::new();
                    compare(&before, &after, "", &mut lost);
                    problems.extend(
                        lost.into_iter()
                            .filter(|(path, _)| !is_retired(&retired, &file, path))
                            .map(|(_, text)| format!("{version}/{file}: {text}")),
                    );
                }
            }
        }
    }
    let (_, newest, dir) = all.last().unwrap();
    let present = saved_files(dir);
    for (name, _) in FILES {
        if !present.iter().any(|p| p == name) {
            problems.push(format!("{newest} has no {name}"));
        }
    }
    assert!(
        problems.is_empty(),
        "the saved data of an older version is not read the same way any more:\n  {}\nA user who updates from that version would lose these values. If a value was removed on purpose, add its path to tests/fixtures/saved-data/retired.json as {{\"settings.json\": {{\"/name\": \"why\"}}}} (array positions are written as *).",
        problems.join("\n  ")
    );
}

#[test]
fn the_app_opens_the_saved_data_of_older_versions() {
    for (_, version, dir) in versions() {
        let tmp = scratch(&version);
        copy_dir(&dir, &tmp);
        let raw = read_json(&dir.join("settings.json"));
        let settings = Settings::load(&tmp.join("settings.json"));
        assert_eq!(
            settings.settings_version,
            crate::settings::SETTINGS_VERSION,
            "{version}: the settings were not brought up to date"
        );
        assert_eq!(
            json!(settings.language),
            raw["language"],
            "{version}: the settings were replaced by the defaults"
        );
        assert_eq!(
            settings.site_rules.len(),
            raw["siteRules"].as_array().map_or(0, Vec::len),
            "{version}: site rules were lost"
        );
        let downloads =
            crate::util::read_json_or_keep::<Vec<DownloadRecord>>(&tmp.join("downloads.json"))
                .unwrap_or_else(|| panic!("{version}: the download list could not be read"));
        assert_eq!(
            downloads.len(),
            read_json(&dir.join("downloads.json"))
                .as_array()
                .unwrap()
                .len(),
            "{version}: downloads were lost"
        );
        let history = crate::extras::History::open(&tmp).list();
        assert_eq!(
            history.len(),
            read_json(&dir.join("download-history.json"))
                .as_array()
                .unwrap()
                .len(),
            "{version}: the download history was lost"
        );
        let protection = crate::protection::Protection::open(&tmp);
        assert_eq!(
            protection.history().len(),
            read_json(&dir.join("scan-history.json"))
                .as_array()
                .unwrap()
                .len(),
            "{version}: the scan history was lost"
        );
        assert_eq!(
            protection.quarantine().len(),
            read_json(&dir.join("quarantine").join("index.json"))
                .as_array()
                .unwrap()
                .len(),
            "{version}: the quarantine list was lost"
        );
        assert_eq!(
            broken_copies(&tmp),
            Vec::<String>::new(),
            "{version}: a saved file could not be read and was set aside"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn engine_config(base: &Path) -> EngineConfig {
    EngineConfig {
        default_dir: base.join("data"),
        state_dir: base.join("state"),
        port: 0,
        dht: false,
        upnp: false,
        utp: false,
        lsd: false,
        ipv4_only: true,
        peer_limit: 20,
        download_kbps: 0,
        upload_kbps: 0,
        trackers: Vec::new(),
        proxy: String::new(),
        proxy_only: true,
        bind_interface: String::new(),
        blocklist: None,
        allowlist: None,
        disable_trackers: true,
        hide_client: false,
        scrape: false,
        public_trackers: false,
        tracker_parallel: 0,
        i2p: None,
        i2p_mixed: false,
        webtorrent: false,
        stun: String::new(),
        tcp: true,
        dht_nodes: Vec::new(),
        max_checking: 3,
        check_tracker_cert: true,
        guard_trackers: false,
        filter_trackers: false,
        announce_ip: String::new(),
        tracker_url: String::new(),
    }
}

async fn wait_complete(engine: &TorrentEngine, hash: &str, what: &str) {
    let until = std::time::Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(s) = engine.snapshot(hash) {
            if let Some(e) = s.error {
                panic!("{what}: the torrent stopped with an error: {e}");
            }
            if s.total > 0 && s.progress == s.total && s.state != "initializing" {
                return;
            }
        }
        assert!(
            std::time::Instant::now() < until,
            "{what}: the torrent was not ready in time: {:?}",
            engine
                .snapshot(hash)
                .map(|s| (s.state, s.progress, s.total))
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn replace_strings(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) => {
            if let Some(rest) = s.strip_prefix(from) {
                *s = format!("{to}{}", rest.replace('\\', "/"));
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| replace_strings(x, from, to)),
        Value::Object(m) => m.values_mut().for_each(|x| replace_strings(x, from, to)),
        _ => {}
    }
}

fn listed_files(engine: &TorrentEngine, hash: &str) -> Value {
    json!(engine
        .files(hash)
        .into_iter()
        .map(|f| json!({ "name": f.name.replace('\\', "/"), "length": f.length, "included": f.included }))
        .collect::<Vec<_>>())
}

async fn wait_paused(engine: &TorrentEngine, hash: &str, what: &str) {
    let until = std::time::Instant::now() + Duration::from_secs(90);
    while engine.snapshot(hash).map(|s| s.state) != Some("paused".into()) {
        assert!(
            std::time::Instant::now() < until,
            "{what}: the torrent did not stay paused: {:?}",
            engine.snapshot(hash).map(|s| (s.state, s.error))
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn torrents_of_older_versions_are_restored() {
    let _alone = ONE_ENGINE.lock().await;
    for (_, version, dir) in versions() {
        let saved = dir.join(TORRENT);
        if !saved.is_dir() {
            continue;
        }
        let expect = read_json(&saved.join("expect.json"));
        let tmp = scratch(&format!("torrent-{version}"));
        copy_dir(&saved.join("state"), &tmp.join("state"));
        for torrent in expect["torrents"].as_array().unwrap() {
            write_torrent_files(
                &tmp.join("data").join(torrent["folder"].as_str().unwrap()),
                torrent["seed"].as_u64().unwrap() as u32,
            );
        }
        let session = tmp.join("state").join("session.json");
        let mut state = read_json(&session);
        replace_strings(
            &mut state,
            OUTPUT,
            &tmp.join("data").to_string_lossy().replace('\\', "/"),
        );
        std::fs::write(&session, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
        let engine = TorrentEngine::start(engine_config(&tmp), reqwest::Client::new())
            .await
            .unwrap_or_else(|e| panic!("{version}: the torrent engine did not start: {e:#}"));
        for torrent in expect["torrents"].as_array().unwrap() {
            let hash = torrent["hash"].as_str().unwrap();
            let what = format!("{version} {hash}");
            let until = std::time::Instant::now() + Duration::from_secs(30);
            while engine.snapshot(hash).is_none() {
                assert!(
                    std::time::Instant::now() < until,
                    "{what}: the saved torrent was not restored"
                );
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if torrent["paused"] == json!(true) {
                wait_paused(&engine, hash, &what).await;
            } else {
                wait_complete(&engine, hash, &what).await;
            }
            assert_eq!(
                listed_files(&engine, hash),
                torrent["files"],
                "{what}: the files of the restored torrent differ"
            );
        }
        engine.stop().await;
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn newest_torrents() -> (PathBuf, Value) {
    let (_, _, dir) = versions()
        .into_iter()
        .rfind(|(_, _, dir)| dir.join(TORRENT).is_dir())
        .expect("a snapshot with torrents");
    let saved = dir.join(TORRENT);
    let expect = read_json(&saved.join("expect.json"));
    (saved.join("state"), expect)
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_torrent_state_never_loses_a_torrent() {
    let _alone = ONE_ENGINE.lock().await;
    let (saved, expect) = newest_torrents();
    let torrents = expect["torrents"].as_array().unwrap();
    let with = |ending: &'static str, bytes: &'static [u8]| {
        move |state: &Path| {
            for file in std::fs::read_dir(state).unwrap().flatten() {
                if file.file_name().to_string_lossy().ends_with(ending) {
                    std::fs::write(file.path(), bytes).unwrap();
                }
            }
        }
    };
    type Damage = Box<dyn Fn(&Path)>;
    let damages: Vec<(&str, Damage)> = vec![
        ("empty session", Box::new(with("session.json", b""))),
        ("zeroed session", Box::new(with("session.json", &[0; 512]))),
        (
            "cut session",
            Box::new(|state: &Path| {
                let file = state.join("session.json");
                let bytes = std::fs::read(&file).unwrap();
                std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
            }),
        ),
        ("empty progress", Box::new(with(".bitv", b""))),
        ("wrong progress", Box::new(with(".bitv", &[0xff; 4096]))),
        (
            "damaged unfinished pieces",
            Box::new(|state: &Path| {
                for torrent in std::fs::read_dir(state).unwrap().flatten() {
                    if torrent.path().extension().is_some_and(|e| e == "torrent") {
                        let parts = torrent.path().with_extension("parts");
                        std::fs::write(parts, [0xff; 777]).unwrap();
                    }
                }
            }),
        ),
    ];
    for (what, damage) in damages {
        let tmp = scratch(&format!("damaged-{}", what.replace(' ', "-")));
        let state = tmp.join("state");
        copy_dir(&saved, &state);
        for torrent in torrents {
            write_torrent_files(
                &tmp.join("data").join(torrent["folder"].as_str().unwrap()),
                torrent["seed"].as_u64().unwrap() as u32,
            );
        }
        let session = state.join("session.json");
        let mut db = read_json(&session);
        let data = tmp.join("data").to_string_lossy().replace('\\', "/");
        replace_strings(&mut db, OUTPUT, &data);
        std::fs::write(&session, serde_json::to_vec(&db).unwrap()).unwrap();
        for round in 0..2 {
            if round == 1 {
                damage(&state);
            }
            let engine = TorrentEngine::start(engine_config(&tmp), reqwest::Client::new())
                .await
                .unwrap_or_else(|e| panic!("{what}: the engine did not start: {e:#}"));
            for torrent in torrents {
                let hash = torrent["hash"].as_str().unwrap();
                let until = std::time::Instant::now() + Duration::from_secs(30);
                while engine.snapshot(hash).is_none() {
                    assert!(
                        std::time::Instant::now() < until,
                        "{what}, round {round}: {hash} was lost"
                    );
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                if torrent["paused"] == json!(true) {
                    wait_paused(&engine, hash, what).await;
                } else {
                    wait_complete(&engine, hash, what).await;
                }
            }
            engine.stop().await;
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[test]
fn damaged_settings_and_lists_keep_what_can_be_read() {
    let (_, version, dir) = versions().pop().unwrap();
    let tmp = scratch("damaged-files");
    copy_dir(&dir, &tmp);
    let settings = tmp.join("settings.json");
    let mut raw = read_json(&settings);
    let language = raw["language"].clone();
    raw["maxConcurrent"] = json!("many");
    raw["torrentPeerLimit"] = json!(-5);
    std::fs::write(&settings, serde_json::to_vec(&raw).unwrap()).unwrap();
    let read = Settings::load(&settings);
    assert_eq!(json!(read.language), language, "{version}");
    assert_eq!(read.max_concurrent, Settings::default().max_concurrent);

    let list = tmp.join("downloads.json");
    let mut all = read_json(&list);
    let count = all.as_array().unwrap().len();
    assert!(count > 1);
    all[0]["status"] = json!("teleporting");
    std::fs::write(&list, serde_json::to_vec(&all).unwrap()).unwrap();
    let read = crate::util::read_list_or_keep::<DownloadRecord>(&list).unwrap();
    assert_eq!(read.len(), count - 1);
    assert_eq!(broken_copies(&tmp).len(), 2);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn write_torrent_files(content: &Path, seed: u32) {
    let files: [(&str, Vec<u8>); 3] = [
        (
            "01 readme.txt",
            format!("Multron Download Manager saved torrent {seed}\n")
                .repeat(40)
                .into_bytes(),
        ),
        (
            "Disc 1/02 ünïcode şğı.bin",
            (0..70_000u32)
                .map(|i| (i * (31 + seed) % 251) as u8)
                .collect(),
        ),
        (
            "Disc 1/03 日本語.dat",
            (0..20_000u32)
                .map(|i| (i * (7 + seed) % 13) as u8)
                .collect(),
        ),
    ];
    for (name, bytes) in &files {
        let path = content.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

async fn make_torrent(data: &Path, folder: &str, seed: u32) -> (PathBuf, String) {
    let content = data.join(folder);
    write_torrent_files(&content, seed);
    let created = crate::torrent::create_torrent_file(&content, Vec::new(), Some(16))
        .await
        .unwrap();
    let torrent = data
        .parent()
        .unwrap()
        .join(format!("{}.torrent", created.info_hash));
    std::fs::write(&torrent, &created.bytes).unwrap();
    (torrent, created.info_hash)
}

async fn write_torrent(target: &Path) {
    let work = scratch("write-torrent");
    let data = work.join("data");
    let (seeding_folder, paused_folder) = ("Multron test torrent", "Multron paused torrent");
    let (seeding, seeding_hash) = make_torrent(&data, seeding_folder, 0).await;
    let (paused, paused_hash) = make_torrent(&data, paused_folder, 1).await;
    let engine = TorrentEngine::start(engine_config(&work), reqwest::Client::new())
        .await
        .unwrap();
    engine
        .add(
            &TorrentSource::File(seeding),
            None,
            &data,
            None,
            false,
            Vec::new(),
        )
        .await
        .unwrap();
    engine
        .add(
            &TorrentSource::File(paused),
            None,
            &data,
            Some(vec![0, 2]),
            true,
            Vec::new(),
        )
        .await
        .unwrap();
    wait_complete(&engine, &seeding_hash, "writing the snapshot").await;
    wait_paused(&engine, &paused_hash, "writing the snapshot").await;
    let expect = json!({ "torrents": [
        { "hash": seeding_hash, "folder": seeding_folder, "seed": 0, "paused": false, "files": listed_files(&engine, &seeding_hash) },
        { "hash": paused_hash, "folder": paused_folder, "seed": 1, "paused": true, "files": listed_files(&engine, &paused_hash) },
    ]});
    tokio::time::sleep(Duration::from_secs(2)).await;
    engine.stop().await;
    let out = target.join(TORRENT);
    let _ = std::fs::remove_dir_all(&out);
    copy_dir(&work.join("state"), &out.join("state"));
    let session = out.join("state").join("session.json");
    let mut state = read_json(&session);
    replace_strings(&mut state, &data.to_string_lossy(), OUTPUT);
    assert!(
        !state
            .to_string()
            .contains(&*work.to_string_lossy().replace('\\', "\\\\")),
        "session.json still holds the work folder: {state}"
    );
    std::fs::write(&session, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
    std::fs::write(
        out.join("expect.json"),
        serde_json::to_vec_pretty(&expect).unwrap(),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(&work);
}

fn empty_places(v: &Value, path: &str, out: &mut Vec<String>) {
    match v {
        Value::Null => out.push(path.to_string()),
        Value::Array(a) if a.is_empty() => out.push(path.to_string()),
        Value::Object(m) if m.is_empty() => out.push(path.to_string()),
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                empty_places(x, &format!("{path}/{i}"), out);
            }
        }
        Value::Object(m) => {
            for (k, x) in m {
                empty_places(x, &format!("{path}/{k}"), out);
            }
        }
        _ => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "writes the saved data snapshot of this version"]
async fn write_saved_data_snapshot() {
    let version = std::env::var("MULTRON_SNAPSHOT_VERSION")
        .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
    let name = format!("v{}", version.trim_start_matches('v'));
    let target = snapshots().join(&name);
    let tagged = std::process::Command::new("git")
        .args(["tag", "--list", &name])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .is_ok_and(|o| !o.stdout.trim_ascii().is_empty());
    assert!(
        !(tagged && target.is_dir()),
        "{name} is released, so its snapshot stays as it was; set MULTRON_SNAPSHOT_VERSION to the version being prepared"
    );
    let all = versions();
    let (_, from_name, from) = all
        .iter()
        .find(|(_, n, _)| *n == name)
        .or_else(|| all.last())
        .expect("an earlier snapshot to start from")
        .clone();
    let mut empty = Vec::new();
    for (file, reader) in FILES {
        let bytes =
            std::fs::read(from.join(file)).unwrap_or_else(|e| panic!("{from_name}/{file}: {e}"));
        let value = reader(&bytes).unwrap_or_else(|e| panic!("{from_name}/{file}: {e}"));
        empty_places(&value, &format!("{file}:"), &mut empty);
        let path = target.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut text = serde_json::to_vec_pretty(&value).unwrap();
        text.push(b'\n');
        std::fs::write(path, text).unwrap();
    }
    write_torrent(&target).await;
    println!("wrote {} from {from_name}", target.display());
    if !empty.is_empty() {
        println!(
            "these values are empty, so a change to what they hold would not be noticed; give them sample values in {name}:\n  {}",
            empty.join("\n  ")
        );
    }
}
