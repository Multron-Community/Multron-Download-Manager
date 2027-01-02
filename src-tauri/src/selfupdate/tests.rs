use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn asset(name: &str) -> ReleaseAsset {
    ReleaseAsset {
        name: name.into(),
        browser_download_url: format!("https://example.com/{name}"),
        size: 1,
    }
}

const SETUP: &str = "Multron-Download-Manager-9.9.9-x64-Setup.exe";
const OLD_SETUP: &str = "Multron-Download-Manager-0.0.5-x64-Setup.exe";

fn signing_key(seed: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
}

fn sign(key: &ed25519_dalek::SigningKey, manifest: &str) -> String {
    use base64::Engine as _;
    use ed25519_dalek::Signer as _;
    base64::engine::general_purpose::STANDARD.encode(key.sign(manifest.as_bytes()).to_bytes())
}

fn manifest(version: &str, name: &str, hash: &str) -> String {
    format!(
        r#"{{"name":"multron-download-manager","version":"{version}","files":{{"{name}":"{hash}"}}}}"#
    )
}

struct FakeRelease {
    base: String,
    dir: PathBuf,
    key: [u8; 32],
}

impl FakeRelease {
    fn signed(&self, manifest: &str, signature: &str) -> Signed<'_> {
        Signed {
            manifest_url: Box::leak(format!("{}/{manifest}", self.base).into_boxed_str()),
            signature_url: Box::leak(format!("{}/{signature}", self.base).into_boxed_str()),
            key: self.key,
            current: "0.0.4",
        }
    }

    fn asset(&self, path: &str, name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            browser_download_url: format!("{}/{path}", self.base),
            size: 0,
        }
    }
}

async fn fake_release(name: &str) -> FakeRelease {
    use axum::routing::get;
    let genuine = b"genuine installer ".repeat(5000);
    let hash = hex(&Sha256::digest(&genuine));
    let evil = b"malware".repeat(9000);
    let evil_hash = hex(&Sha256::digest(&evil));
    let official = signing_key(7);
    let attacker = signing_key(9);
    let good = manifest("9.9.9", SETUP, &hash);
    let forged = manifest("9.9.9", SETUP, &evil_hash);
    let old = manifest("0.0.5", OLD_SETUP, &hash);
    let routes = [
        ("/update.json", good.clone()),
        ("/update.json.sig", sign(&official, &good)),
        ("/forged.json", forged.clone()),
        ("/forged-unsigned.sig", sign(&official, &good)),
        ("/forged-attacker.sig", sign(&attacker, &forged)),
        ("/old.json", old.clone()),
        ("/old.json.sig", sign(&official, &old)),
        ("/garbage.sig", "not a signature".to_string()),
    ];
    let mut app = axum::Router::new()
        .route("/genuine.exe", get(move || async move { genuine.clone() }))
        .route("/evil.exe", get(move || async move { evil.clone() }));
    for (path, body) in routes {
        app = app.route(path, get(move || async move { body.clone() }));
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = std::env::temp_dir().join(format!("mdm-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    FakeRelease {
        base,
        dir,
        key: official.verifying_key().to_bytes(),
    }
}

async fn attempt(
    r: &FakeRelease,
    version: &str,
    asset: ReleaseAsset,
    signed: Option<Signed<'_>>,
) -> Result<ReadyUpdate> {
    download(
        &reqwest::Client::new(),
        version,
        &asset,
        signed,
        &r.dir,
        |_, _, _| {},
    )
    .await
}

fn assert_rejected(r: &FakeRelease, result: Result<ReadyUpdate>, reason: &str) {
    let err = match result {
        Ok(_) => panic!("the update was accepted, expected: {reason}"),
        Err(e) => e,
    };
    assert!(format!("{err:#}").contains(reason), "{err:#}");
    assert!(!r.dir.join(SETUP).exists());
    assert!(!r.dir.join(format!("{SETUP}.part")).exists());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[tokio::test]
async fn installs_a_genuine_signed_package() {
    let r = fake_release("genuine").await;
    let update = attempt(
        &r,
        "9.9.9",
        r.asset("genuine.exe", SETUP),
        Some(r.signed("update.json", "update.json.sig")),
    )
    .await
    .unwrap();
    assert_eq!(update.path, r.dir.join(SETUP));
    assert!(verify_ready(&update).is_ok());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Trouble {
    Cut,
    Stall,
    CutWithoutRanges,
    Busy,
    AlwaysCutAtOnce,
    Gone,
    Endless,
}

async fn troubled_server(trouble: Trouble) -> (String, Vec<u8>, Arc<AtomicUsize>) {
    use axum::body::{Body, Bytes};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::Response;
    let body: Vec<u8> = (0..400_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let served = body.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let app = axum::Router::new().route(
        "/package",
        axum::routing::get(move |headers: HeaderMap| {
            let served = served.clone();
            let call = counted.fetch_add(1, Ordering::SeqCst);
            async move {
                let from: usize = headers
                    .get("range")
                    .and_then(|r| {
                        r.to_str()
                            .ok()?
                            .strip_prefix("bytes=")?
                            .strip_suffix('-')?
                            .parse()
                            .ok()
                    })
                    .filter(|_| trouble != Trouble::CutWithoutRanges)
                    .unwrap_or(0);
                let status = |s| Response::builder().status(s).body(Body::empty()).unwrap();
                match trouble {
                    Trouble::Gone => return status(StatusCode::NOT_FOUND),
                    Trouble::Busy if call % 2 == 0 => {
                        return status(StatusCode::SERVICE_UNAVAILABLE)
                    }
                    _ => {}
                }
                let rest = served[from..].to_vec();
                let whole = rest.len();
                let send = match trouble {
                    Trouble::AlwaysCutAtOnce => 0,
                    Trouble::CutWithoutRanges if call >= 2 => whole,
                    Trouble::Busy => whole,
                    _ => whole.min(150_000),
                };
                let parts = rest[..send].chunks(16_384).map(Bytes::copy_from_slice);
                let start = futures_util::stream::iter(
                    parts.map(Ok::<_, std::io::Error>).collect::<Vec<_>>(),
                );
                let cut = send < whole;
                let end = futures_util::stream::once(async move {
                    if trouble == Trouble::Stall && cut {
                        std::future::pending::<()>().await;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Err(std::io::Error::other("cut"))
                });
                let stream = match (trouble, cut) {
                    (Trouble::Endless, _) => {
                        futures_util::stream::repeat_with(|| Ok(Bytes::from(vec![0; 1 << 20])))
                            .boxed()
                    }
                    (_, true) => start.chain(end).boxed(),
                    (_, false) => start.boxed(),
                };
                let mut reply = Response::builder().status(if from > 0 { 206 } else { 200 });
                if trouble != Trouble::Endless {
                    reply = reply.header("content-length", whole);
                }
                if from > 0 {
                    reply = reply.header(
                        "content-range",
                        format!("bytes {from}-{}/{}", served.len() - 1, served.len()),
                    );
                }
                reply.body(Body::from_stream(stream)).unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/package", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, body, calls)
}

async fn fetch_from(trouble: Trouble) -> (Result<String>, Vec<u8>, Vec<u8>, usize) {
    let (url, body, calls) = troubled_server(trouble).await;
    let path = std::env::temp_dir().join(format!("mdm-trouble-{}", uuid::Uuid::new_v4()));
    let mut package = Package::create(&path).await.unwrap();
    let mut last = 0;
    let fetched = package
        .fetch(&reqwest::Client::new(), &url, 0, &mut |done, total, _| {
            assert!(total.is_none_or(|t| done <= t), "{done} of {total:?}");
            last = done;
        })
        .await;
    let hash = package.finish().await;
    let saved = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    if fetched.is_ok() {
        assert_eq!(last, body.len() as u64);
    }
    (fetched.and(hash), body, saved, calls.load(Ordering::SeqCst))
}

#[tokio::test]
async fn an_update_goes_on_where_the_connection_broke() {
    for (trouble, calls) in [
        (Trouble::Cut, 3),
        (Trouble::Stall, 3),
        (Trouble::CutWithoutRanges, 3),
        (Trouble::Busy, 2),
    ] {
        let (hash, body, saved, asked) = fetch_from(trouble).await;
        assert_eq!(
            hash.unwrap_or_else(|e| panic!("{trouble:?}: {e:?}")),
            hex(&Sha256::digest(&body))
        );
        assert!(saved == body, "the saved package differs");
        assert_eq!(asked, calls);
    }
}

#[tokio::test]
async fn an_update_that_cannot_arrive_gives_up() {
    let (hash, _, _, asked) = fetch_from(Trouble::AlwaysCutAtOnce).await;
    assert!(hash.is_err());
    assert_eq!(asked, TRIES_WITHOUT_PROGRESS as usize);
    let (hash, _, _, asked) = fetch_from(Trouble::Gone).await;
    assert!(format!("{:#}", hash.unwrap_err()).contains("404"));
    assert_eq!(asked, 1);
}

#[tokio::test]
async fn an_endless_update_is_stopped() {
    let (hash, _, saved, asked) = fetch_from(Trouble::Endless).await;
    assert!(format!("{:#}", hash.unwrap_err()).contains("too large"));
    assert!(saved.len() as u64 <= MAX_UPDATE_BYTES + (2 << 20));
    assert_eq!(asked, 1);
}

#[test]
fn old_packages_are_removed_and_new_ones_kept() {
    let dir = std::env::temp_dir().join(format!("mdm-old-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("x.staging")).unwrap();
    std::fs::write(dir.join("a.rpm"), b"a").unwrap();
    std::fs::write(dir.join("a.rpm.part"), b"a").unwrap();
    remove_old_packages(&dir, SystemTime::now());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
    remove_old_packages(&dir, SystemTime::now() + KEEP_PACKAGES * 2);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    remove_old_packages(&dir.join("missing"), SystemTime::now());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rejects_a_package_swapped_on_the_release() {
    let r = fake_release("swapped-asset").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("evil.exe", SETUP),
        Some(r.signed("update.json", "update.json.sig")),
    )
    .await;
    assert_rejected(&r, result, "SHA-256");
}

#[tokio::test]
async fn rejects_checksums_changed_without_the_key() {
    let r = fake_release("forged-manifest").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("evil.exe", SETUP),
        Some(r.signed("forged.json", "forged-unsigned.sig")),
    )
    .await;
    assert_rejected(&r, result, "signature is not valid");
}

#[tokio::test]
async fn rejects_a_manifest_signed_with_another_key() {
    let r = fake_release("attacker-key").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("evil.exe", SETUP),
        Some(r.signed("forged.json", "forged-attacker.sig")),
    )
    .await;
    assert_rejected(&r, result, "signature is not valid");
}

#[tokio::test]
async fn rejects_a_garbage_signature() {
    let r = fake_release("garbage-signature").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("genuine.exe", SETUP),
        Some(r.signed("update.json", "garbage.sig")),
    )
    .await;
    assert_rejected(&r, result, "malformed");
}

#[tokio::test]
async fn rejects_an_old_signed_manifest_replayed_as_a_new_version() {
    let r = fake_release("replay").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("genuine.exe", OLD_SETUP),
        Some(r.signed("old.json", "old.json.sig")),
    )
    .await;
    assert_rejected(&r, result, "for version 0.0.5, not 9.9.9");
}

#[tokio::test]
async fn refuses_to_go_back_to_an_older_signed_version() {
    let r = fake_release("downgrade").await;
    let mut signed = r.signed("old.json", "old.json.sig");
    signed.current = "0.0.6";
    let result = attempt(&r, "0.0.5", r.asset("genuine.exe", OLD_SETUP), Some(signed)).await;
    assert_rejected(&r, result, "refusing to install 0.0.5 over 0.0.6");
}

#[tokio::test]
async fn refuses_an_unsigned_release() {
    let r = fake_release("unsigned").await;
    let result = attempt(&r, "9.9.9", r.asset("evil.exe", SETUP), None).await;
    assert_rejected(&r, result, "not signed");
}

#[tokio::test]
async fn refuses_a_package_missing_from_the_signed_manifest() {
    let r = fake_release("unlisted").await;
    let result = attempt(
        &r,
        "9.9.9",
        r.asset("evil.exe", "Multron-Download-Manager-9.9.8-x64-Setup.exe"),
        Some(r.signed("update.json", "update.json.sig")),
    )
    .await;
    assert_rejected(&r, result, "not in the signed update manifest");
}

#[tokio::test]
async fn refuses_a_package_changed_after_verification() {
    let r = fake_release("changed-on-disk").await;
    let update = attempt(
        &r,
        "9.9.9",
        r.asset("genuine.exe", SETUP),
        Some(r.signed("update.json", "update.json.sig")),
    )
    .await
    .unwrap();
    std::fs::write(&update.path, b"swapped by another program").unwrap();
    let err = verify_ready(&update).unwrap_err();
    assert!(
        err.to_string().contains("changed after it was verified"),
        "{err:#}"
    );
    assert!(!update.path.exists());
    let _ = std::fs::remove_dir_all(&r.dir);
}

const PACKAGES: &[&str] = &[
    "Multron-Download-Manager-9.9.9-x64-Setup.exe",
    "Multron.Download.Manager_9.9.9_aarch64.dmg",
    "Multron.Download.Manager_9.9.9_x64.dmg",
    "Multron.Download.Manager_9.9.9_amd64.deb",
    "Multron.Download.Manager_9.9.9_arm64.deb",
    "Multron.Download.Manager_9.9.9_amd64.AppImage",
    "Multron.Download.Manager_9.9.9_aarch64.AppImage",
    "Multron-Download-Manager_9.9.9_fedora_x86_64.rpm",
    "Multron-Download-Manager_9.9.9_fedora_aarch64.rpm",
    "Multron-Download-Manager_9.9.9_opensuse_x86_64.rpm",
    "Multron-Download-Manager_9.9.9_opensuse_aarch64.rpm",
];

struct Scenario {
    tag: &'static str,
    manifest_version: &'static str,
    signer: u8,
    serve_evil_packages: bool,
    signed: bool,
    api_status: u16,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            tag: "v9.9.9",
            manifest_version: "9.9.9",
            signer: 7,
            serve_evil_packages: false,
            signed: true,
            api_status: 200,
        }
    }
}

struct FakeGitHub {
    api: String,
    dir: PathBuf,
}

async fn fake_github(name: &str, sc: Scenario) -> FakeGitHub {
    use axum::extract::{Path as UrlPath, State};
    use axum::http::StatusCode;
    use axum::routing::get;
    use std::collections::HashMap;
    use std::sync::Arc;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let genuine = b"genuine package ".repeat(4000);
    let evil = b"malicious package".repeat(4000);
    let hash = hex(&Sha256::digest(&genuine));
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut listed = serde_json::Map::new();
    for name in PACKAGES {
        listed.insert(name.to_string(), serde_json::Value::String(hash.clone()));
        let body = if sc.serve_evil_packages {
            &evil
        } else {
            &genuine
        };
        files.insert(name.to_string(), body.clone());
    }
    let manifest = serde_json::to_string_pretty(&serde_json::json!({
        "name": "multron-download-manager",
        "version": sc.manifest_version,
        "files": listed,
    }))
    .unwrap();
    let mut assets: Vec<serde_json::Value> = PACKAGES
        .iter()
        .map(|n| serde_json::json!({ "name": n, "browser_download_url": format!("{base}/files/{n}"), "size": 0 }))
        .collect();
    if sc.signed {
        files.insert(MANIFEST_NAME.into(), manifest.clone().into_bytes());
        files.insert(
            SIGNATURE_NAME.into(),
            sign(&signing_key(sc.signer), &manifest).into_bytes(),
        );
        for n in [MANIFEST_NAME, SIGNATURE_NAME] {
            assets.push(serde_json::json!({ "name": n, "browser_download_url": format!("{base}/files/{n}"), "size": 0 }));
        }
    }
    let release = serde_json::json!({
        "tag_name": sc.tag,
        "html_url": format!("{base}/release"),
        "body": "notes",
        "published_at": "2026-10-18T00:00:00Z",
        "assets": assets,
    })
    .to_string();
    let status = StatusCode::from_u16(sc.api_status).unwrap();
    let files = Arc::new(files);
    let app = axum::Router::new()
        .route(
            "/api/latest",
            get(move || async move { (status, release.clone()) }),
        )
        .route(
            "/files/{name}",
            get(
                |State(files): State<Arc<HashMap<String, Vec<u8>>>>,
                 UrlPath(name): UrlPath<String>| async move {
                    match files.get(&name) {
                        Some(b) => (StatusCode::OK, b.clone()),
                        None => (StatusCode::NOT_FOUND, Vec::new()),
                    }
                },
            ),
        )
        .with_state(files);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = std::env::temp_dir().join(format!("mdm-pipeline-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    FakeGitHub {
        api: format!("{base}/api/latest"),
        dir,
    }
}

async fn run_update(gh: &FakeGitHub, official_only: bool) -> Result<Option<ReadyUpdate>> {
    let client = reqwest::Client::new();
    let info = crate::updates::check_app_from(
        &client,
        &gh.api,
        None,
        "0.0.5",
        &crate::updates::Choice::default(),
    )
    .await;
    let policy = Policy {
        key: signing_key(7).verifying_key().to_bytes(),
        current: "0.0.5",
        official_only,
    };
    prepare(&client, info, &policy, &gh.dir, |_, _, _| {}).await
}

fn has_package_for_this_system() -> bool {
    let assets: Vec<ReleaseAsset> = PACKAGES.iter().map(|n| asset(n)).collect();
    pick_asset(&assets).is_some()
}

fn expect_refused(gh: &FakeGitHub, result: Result<Option<ReadyUpdate>>, reason: &str) {
    let err = match result {
        Ok(r) => panic!("the update was accepted ({r:?}), expected: {reason}"),
        Err(e) => format!("{e:#}"),
    };
    assert!(err.contains(reason), "{err}");
    let left: Vec<_> = std::fs::read_dir(&gh.dir)
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "files left behind: {left:?}");
    let _ = std::fs::remove_dir_all(&gh.dir);
}

#[tokio::test]
async fn pipeline_installs_a_genuine_signed_release() {
    if !has_package_for_this_system() {
        return;
    }
    let gh = fake_github("genuine", Scenario::default()).await;
    let update = run_update(&gh, false).await.unwrap().expect("an update");
    assert_eq!(update.version, "9.9.9");
    assert!(PACKAGES.iter().any(|n| update.path == gh.dir.join(n)));
    verify_ready(&update).unwrap();
    let _ = std::fs::remove_dir_all(&gh.dir);
}

#[tokio::test]
async fn pipeline_keeps_a_good_package_and_replaces_a_damaged_one() {
    if !has_package_for_this_system() {
        return;
    }
    let gh = fake_github("kept", Scenario::default()).await;
    let path = run_update(&gh, false).await.unwrap().unwrap().path;
    let good = std::fs::read(&path).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    let written = || std::fs::metadata(&path).unwrap().modified().unwrap();
    let before = written();
    run_update(&gh, false).await.unwrap().unwrap();
    assert_eq!(written(), before, "a good package was downloaded again");
    std::fs::write(&path, b"damaged").unwrap();
    let again = run_update(&gh, false).await.unwrap().unwrap();
    verify_ready(&again).unwrap();
    assert!(std::fs::read(&path).unwrap() == good);
    let _ = std::fs::remove_dir_all(&gh.dir);
}

#[tokio::test]
async fn pipeline_refuses_packages_from_anywhere_but_github() {
    if !has_package_for_this_system() {
        return;
    }
    let gh = fake_github("not-github", Scenario::default()).await;
    let result = run_update(&gh, true).await;
    expect_refused(&gh, result, "official GitHub releases");
}

#[tokio::test]
async fn pipeline_refuses_swapped_packages() {
    if !has_package_for_this_system() {
        return;
    }
    let sc = Scenario {
        serve_evil_packages: true,
        ..Default::default()
    };
    let gh = fake_github("swapped", sc).await;
    let result = run_update(&gh, false).await;
    expect_refused(&gh, result, "SHA-256");
}

#[tokio::test]
async fn pipeline_refuses_a_release_signed_with_a_stolen_github_account_but_no_key() {
    if !has_package_for_this_system() {
        return;
    }
    let sc = Scenario {
        signer: 9,
        serve_evil_packages: true,
        ..Default::default()
    };
    let gh = fake_github("wrong-key", sc).await;
    let result = run_update(&gh, false).await;
    expect_refused(&gh, result, "signature is not valid");
}

#[tokio::test]
async fn pipeline_refuses_an_unsigned_release() {
    if !has_package_for_this_system() {
        return;
    }
    let sc = Scenario {
        signed: false,
        serve_evil_packages: true,
        ..Default::default()
    };
    let gh = fake_github("unsigned", sc).await;
    let result = run_update(&gh, false).await;
    expect_refused(&gh, result, "not signed");
}

#[tokio::test]
async fn pipeline_refuses_an_old_manifest_under_a_new_tag() {
    if !has_package_for_this_system() {
        return;
    }
    let sc = Scenario {
        manifest_version: "0.0.6",
        ..Default::default()
    };
    let gh = fake_github("replayed", sc).await;
    let result = run_update(&gh, false).await;
    expect_refused(&gh, result, "for version 0.0.6, not 9.9.9");
}

#[tokio::test]
async fn pipeline_ignores_releases_that_are_not_newer() {
    for tag in ["v0.0.5", "v0.0.4", "nightly"] {
        let sc = Scenario {
            tag,
            manifest_version: "0.0.5",
            ..Default::default()
        };
        let gh = fake_github("not-newer", sc).await;
        assert!(run_update(&gh, false).await.unwrap().is_none(), "{tag}");
        let _ = std::fs::remove_dir_all(&gh.dir);
    }
}

#[tokio::test]
async fn pipeline_reports_a_failed_update_check() {
    let sc = Scenario {
        api_status: 500,
        ..Default::default()
    };
    let gh = fake_github("api-error", sc).await;
    let result = run_update(&gh, false).await;
    expect_refused(&gh, result, "update check failed");
}

#[test]
fn accepts_a_manifest_signed_by_the_release_workflow() {
    let manifest = "{\n  \"name\": \"multron-download-manager\",\n  \"version\": \"0.0.5\",\n  \"files\": {\n    \"Multron-Download-Manager-0.0.5-x64-Setup.exe\": \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\n  }\n}\n";
    let signature =
        "Tn7knJVEUgniy5P8qXN/kdhV6vzFNuPM7tgti1mHfz9/eAwm0S6zhigm4CXp/A2l1OGme1uutJAdjGD5ukdPBQ==";
    let key = signing_key(7).verifying_key().to_bytes();
    let m = verify_manifest(manifest.as_bytes(), signature, &key, "0.0.5", "0.0.4").unwrap();
    assert_eq!(m.files.len(), 1);
    let edited = manifest.replace("0.0.5\"", "0.0.6\"");
    assert!(verify_manifest(edited.as_bytes(), signature, &key, "0.0.6", "0.0.4").is_err());
}

#[test]
fn the_pinned_release_key_is_a_valid_ed25519_key() {
    if UPDATE_PUBLIC_KEY.trim().is_empty() {
        return;
    }
    let key = decode_key(UPDATE_PUBLIC_KEY).unwrap();
    assert!(ed25519_dalek::VerifyingKey::from_bytes(&key).is_ok());
}

#[test]
fn refuses_updates_when_no_key_is_pinned() {
    assert!(decode_key("")
        .unwrap_err()
        .to_string()
        .contains("not set up"));
    assert!(decode_key("c2hvcnQ=").is_err());
    use base64::Engine as _;
    let key = base64::engine::general_purpose::STANDARD.encode([1u8; 32]);
    assert_eq!(decode_key(&format!("{key}\n")).unwrap(), [1u8; 32]);
}

#[test]
fn accepts_only_official_github_addresses() {
    assert!(trusted_url(&format!(
        "https://github.com/{REPO}/releases/download/v1.0.0/{SETUP}"
    )));
    assert!(trusted_url(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    )));
    for bad in [
        "http://github.com/x/y/releases/download/v1/a.exe",
        "https://github.com.evil.example/a.exe",
        "https://evil.example/github.com/a.exe",
        "https://github.com@evil.example/a.exe",
        "file:///C:/Windows/Temp/a.exe",
        "not a url",
    ] {
        assert!(!trusted_url(bad), "{bad}");
    }
}

#[test]
fn rejects_package_names_that_leave_the_update_folder() {
    assert!(safe_name(SETUP));
    for bad in [
        "",
        "../evil.exe",
        "..\\evil.exe",
        "a/b.deb",
        "C:evil.exe",
        ".hidden.deb",
        "x..y.exe",
    ] {
        assert!(!safe_name(bad), "{bad}");
    }
}

#[test]
fn picks_the_package_for_this_system() {
    let assets = [
        asset("Multron-Download-Manager-0.0.2-x64-Setup.exe"),
        asset("Multron.Download.Manager_0.0.2_aarch64.dmg"),
        asset("Multron.Download.Manager_0.0.2_x64.dmg"),
        asset("Multron.Download.Manager_0.0.2_amd64.deb"),
        asset("Multron.Download.Manager-0.0.2-1.x86_64.rpm"),
        asset("multron-browser-extension-0.0.2.zip"),
        asset("update.json"),
        asset("update.json.sig"),
    ];
    let picked = pick_asset(&assets).map(|a| a.name.as_str());
    if cfg!(all(windows, target_arch = "x86_64")) {
        assert_eq!(picked, Some("Multron-Download-Manager-0.0.2-x64-Setup.exe"));
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert_eq!(picked, Some("Multron.Download.Manager_0.0.2_aarch64.dmg"));
    }
    assert_eq!(
        asset_url(&assets, MANIFEST_NAME).as_deref(),
        Some("https://example.com/update.json")
    );
    assert_eq!(
        asset_url(&assets, SIGNATURE_NAME).as_deref(),
        Some("https://example.com/update.json.sig")
    );
}

#[test]
fn picks_the_package_built_for_this_distribution() {
    let assets = [
        asset("Multron-Download-Manager_0.0.2_debian12_amd64.deb"),
        asset("Multron-Download-Manager_0.0.2_debian12_arm64.deb"),
        asset("Multron-Download-Manager_0.0.2_opensuse_x86_64.rpm"),
        asset("Multron-Download-Manager_0.0.2_opensuse_aarch64.rpm"),
        asset("Multron-Download-Manager_0.0.2_fedora_x86_64.rpm"),
        asset("Multron-Download-Manager_0.0.2_fedora_aarch64.rpm"),
        asset("Multron.Download.Manager_0.0.2_amd64.deb"),
        asset("Multron.Download.Manager_0.0.2_arm64.deb"),
        asset("Multron.Download.Manager_0.0.2_amd64.AppImage"),
    ];
    let x64 = arch_names_for("x86_64");
    let arm = arch_names_for("aarch64");
    let pick =
        |kind, arch, flavor| pick_asset_for(&assets, kind, arch, flavor).map(|a| a.name.as_str());
    assert_eq!(
        pick(PackageKind::Deb, x64, None),
        Some("Multron.Download.Manager_0.0.2_amd64.deb")
    );
    assert_eq!(
        pick(PackageKind::Deb, arm, None),
        Some("Multron.Download.Manager_0.0.2_arm64.deb")
    );
    assert_eq!(
        pick(PackageKind::Deb, x64, Some("debian12")),
        Some("Multron-Download-Manager_0.0.2_debian12_amd64.deb")
    );
    assert_eq!(
        pick(PackageKind::Deb, arm, Some("debian12")),
        Some("Multron-Download-Manager_0.0.2_debian12_arm64.deb")
    );
    assert_eq!(
        pick(PackageKind::Rpm, x64, Some("fedora")),
        Some("Multron-Download-Manager_0.0.2_fedora_x86_64.rpm")
    );
    assert_eq!(
        pick(PackageKind::Rpm, arm, Some("fedora")),
        Some("Multron-Download-Manager_0.0.2_fedora_aarch64.rpm")
    );
    assert_eq!(
        pick(PackageKind::Rpm, x64, Some("opensuse")),
        Some("Multron-Download-Manager_0.0.2_opensuse_x86_64.rpm")
    );
    assert_eq!(
        pick(PackageKind::Rpm, arm, Some("opensuse")),
        Some("Multron-Download-Manager_0.0.2_opensuse_aarch64.rpm")
    );
    assert_eq!(pick(PackageKind::Rpm, x64, None), None);
    assert_eq!(
        pick(PackageKind::AppImage, x64, None),
        Some("Multron.Download.Manager_0.0.2_amd64.AppImage")
    );
}

#[test]
fn stops_retrying_an_update_that_does_not_install() {
    let first = next_attempt(None, "0.0.7", 1000);
    assert!(!paused(Some(&first), "0.0.7", 1001));
    let second = next_attempt(Some(first), "0.0.7", 2000);
    assert_eq!(second.count, 2);
    assert!(paused(Some(&second), "0.0.7", 2001));
    assert!(!paused(Some(&second), "0.0.8", 2001));
    assert!(!paused(Some(&second), "0.0.7", 2000 + ATTEMPT_PAUSE_SECS));
    let other = next_attempt(Some(second), "0.0.8", 3000);
    assert_eq!(other.count, 1);
}

#[test]
fn an_update_that_never_installs_stops_after_two_restarts() {
    let dir = std::env::temp_dir().join(format!("mdm-attempts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("update-attempt.json");
    let mut installs = 0;
    let mut now = 1_000_000;
    for _start in 0..10 {
        forget_settled(&file, "0.0.6");
        if paused_at(&file, "0.0.7", now) {
            break;
        }
        record_at(&file, "0.0.7", now);
        installs += 1;
        now += 30;
    }
    assert_eq!(installs, 2);
    assert!(paused_at(&file, "0.0.7", now + 3600));
    assert!(!paused_at(&file, "0.0.7", now + ATTEMPT_PAUSE_SECS));
    assert!(!paused_at(&file, "0.0.8", now));
    forget_settled(&file, "0.0.7");
    assert!(!file.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn forgets_attempts_once_the_version_is_installed() {
    let a = Attempt {
        version: "0.0.7".into(),
        count: 2,
        at: 0,
    };
    assert!(settled(&a, "0.0.7"));
    assert!(settled(&a, "0.0.8"));
    assert!(!settled(&a, "0.0.6"));
}

#[test]
fn every_version_file_matches_the_app_version() {
    let version = env!("CARGO_PKG_VERSION");
    let read = |text: &str| -> String {
        serde_json::from_str::<serde_json::Value>(text).unwrap()["version"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(read(include_str!("../../tauri.conf.json")), version);
    assert_eq!(read(include_str!("../../../package.json")), version);
    assert_eq!(
        read(include_str!("../../../frontend/package.json")),
        version
    );
    assert_eq!(
        read(include_str!("../../../extension/manifest.json")),
        version
    );
}

#[cfg(unix)]
#[test]
fn dnf_asks_the_repositories_only_when_something_is_missing() {
    let dir = std::env::temp_dir().join(format!("mdm-dnf-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    for (code, calls) in [(0, 1), (126, 1), (127, 1), (1, 2)] {
        let log = dir.join(format!("log-{code}"));
        let script = format!(
            "pkexec() {{ echo \"$*\" >> {}; return {code}; }}\n{}",
            sh_quote(&log.to_string_lossy()),
            dnf_installer("'/a b/x.rpm'")
        );
        Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .status()
            .unwrap();
        let asked = std::fs::read_to_string(&log).unwrap();
        assert_eq!(asked.lines().count(), calls, "{code}: {asked}");
        assert!(asked.starts_with("dnf install -y --disablerepo=* /a b/x.rpm"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_installer_waits_until_the_app_has_closed() {
    let mut old = Command::new("sleep").arg("3").spawn().unwrap();
    let script = wait_for_exit(old.id());
    let reaper = std::thread::spawn(move || old.wait());
    let from = Instant::now();
    let ok = Command::new("/bin/sh").arg("-c").arg(&script).status();
    let took = from.elapsed();
    assert!(ok.unwrap().success());
    assert!(
        took >= Duration::from_secs(3) && took < Duration::from_secs(12),
        "{took:?}"
    );
    assert!(reaper.join().unwrap().unwrap().success());
}

#[cfg(unix)]
#[test]
fn a_mac_package_that_asks_about_its_license_is_still_installed() {
    use std::os::unix::fs::PermissionsExt;
    for (image_opens, copies, want) in [
        (true, true, "new"),
        (true, false, "old"),
        (false, true, "old"),
    ] {
        let dir = std::env::temp_dir().join(format!(
            "mdm-mac-{}-{image_opens}-{copies}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join("it's here/Multron Download Manager.app");
        let tools = dir.join("tools");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(bundle.join("which"), "old").unwrap();
        let attach = if image_opens {
            "read answer; [ \"$answer\" = y ] || exit 1; mkdir \"$mnt/Multron Download Manager.app\"; printf new > \"$mnt/Multron Download Manager.app/which\""
        } else {
            "exit 1"
        };
        let ditto = if copies {
            "cp -R \"$1\" \"$2\""
        } else {
            "mkdir -p \"$2\"; exit 1"
        };
        for (name, body) in [
            (
                "hdiutil",
                format!("if [ \"$1\" = attach ]; then mnt=$5; {attach}; fi"),
            ),
            ("ditto", ditto.to_string()),
            ("xattr", String::new()),
            ("codesign", String::new()),
            (
                "open",
                format!(
                    "echo \"$*\" >> {}",
                    sh_quote(&dir.join("opened").to_string_lossy())
                ),
            ),
        ] {
            let tool = tools.join(name);
            std::fs::write(&tool, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!(
            "{}:{}",
            tools.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let script = mac_script("true", &dir.join("new.dmg"), &bundle, true);
        let done = Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .env("PATH", path)
            .stdin(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
        assert_eq!(std::fs::read_to_string(bundle.join("which")).unwrap(), want);
        assert_eq!(
            std::fs::read_to_string(dir.join("opened")).unwrap().trim(),
            bundle.to_string_lossy()
        );
        assert!(!bundle.with_extension("app.old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_mac_copy_that_cannot_be_replaced_says_so() {
    let inside = "Multron Download Manager.app/Contents/MacOS/multron-download-manager";
    let normal = mac_bundle(&Path::new("/Applications").join(inside)).unwrap();
    assert_eq!(
        normal,
        Path::new("/Applications/Multron Download Manager.app")
    );
    let moved = Path::new("/private/var/folders/x/T/AppTranslocation/1234/d").join(inside);
    assert!(mac_bundle(&moved)
        .unwrap_err()
        .to_string()
        .contains("Applications folder"));
    assert!(mac_bundle(Path::new("/usr/bin/multron")).is_err());
}

#[test]
fn relaunch_waits_for_the_old_process() {
    let script = relaunch_script(
        4242,
        Path::new(r"\\?\C:\Users\o'neil\Desktop\Multron\multron-download-manager.exe"),
    );
    assert_eq!(
        script,
        r"Wait-Process -Id 4242 -Timeout 120 -ErrorAction SilentlyContinue; Start-Process -FilePath 'C:\Users\o''neil\Desktop\Multron\multron-download-manager.exe'"
    );
}

#[test]
fn portable_copies_pick_the_portable_zip() {
    let assets = [
        asset("multron-browser-extension-chromium-v0.0.6.zip"),
        asset("Multron-Download-Manager-0.0.6-x64-Setup.exe"),
        asset("Multron-Download-Manager-0.0.6-x64-portable.zip"),
        asset("multron-browser-extension-firefox-v0.0.6.zip"),
    ];
    let x64 = arch_names_for("x86_64");
    assert_eq!(
        pick_asset_for(&assets, PackageKind::WindowsPortable, x64, None).map(|a| a.name.as_str()),
        Some("Multron-Download-Manager-0.0.6-x64-portable.zip")
    );
    assert_eq!(
        pick_asset_for(&assets, PackageKind::WindowsSetup, x64, None).map(|a| a.name.as_str()),
        Some("Multron-Download-Manager-0.0.6-x64-Setup.exe")
    );
}

#[test]
fn tells_opensuse_from_fedora() {
    assert_eq!(
        rpm_flavor("NAME=\"openSUSE Leap\"\nID=\"opensuse-leap\"\nID_LIKE=\"suse opensuse\"\n"),
        "opensuse"
    );
    assert_eq!(
        rpm_flavor(
            "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"
        ),
        "opensuse"
    );
    assert_eq!(rpm_flavor("NAME=\"Fedora Linux\"\nID=fedora\n"), "fedora");
    assert_eq!(
        rpm_flavor("NAME=\"Nobara Linux\"\nID=nobara\nID_LIKE=\"rhel centos fedora\"\n"),
        "fedora"
    );
    assert_eq!(rpm_flavor(""), "fedora");
}
