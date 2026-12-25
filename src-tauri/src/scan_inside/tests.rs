use super::*;
use std::sync::atomic::Ordering;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mdm-look-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn zip_of(files: &[(&str, &[u8])], password: Option<&str>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        let mut options = zip::write::SimpleFileOptions::default();
        if let Some(p) = password {
            options = options.with_aes_encryption(zip::AesMode::Aes256, p);
        }
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (name, data) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tar.append_data(&mut h, name, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

struct Test {
    password: &'static str,
    wanted: fn(&str) -> bool,
    upload_limit: u64,
    uploads: crate::cloudscan::Uploads,
    free: u64,
    stopped: bool,
}

impl Default for Test {
    fn default() -> Self {
        Self {
            password: "",
            wanted: |_| true,
            upload_limit: 1024 * 1024,
            uploads: crate::cloudscan::Uploads::All,
            free: 1024 * 1024 * 1024,
            stopped: false,
        }
    }
}

fn look(dir: &Path, names: &[&str], test: &Test) -> Result<Vec<Inner>> {
    let archives: Vec<Archive> = names
        .iter()
        .map(|n| Archive {
            path: dir.join(n),
            shown: n.to_string(),
        })
        .collect();
    let stop = AtomicBool::new(false);
    stop.store(test.stopped, Ordering::Relaxed);
    open(
        &archives,
        &Rules {
            work: &dir.join("work"),
            upload_limit: test.upload_limit,
            uploads: test.uploads,
            password: test.password,
            wanted: &test.wanted,
            stop: &stop,
            free: test.free,
        },
        |_, _, _| {},
    )
}

fn names(list: &[Inner]) -> Vec<&str> {
    let mut names: Vec<&str> = list.iter().map(|i| i.shown.as_str()).collect();
    names.sort_unstable();
    names
}

#[test]
fn every_file_of_every_format_is_found_with_its_folder() {
    let d = dir("formats");
    let files: [(&str, &[u8]); 2] = [("bin/setup.exe", b"MZ one"), ("read me.txt", b"two")];
    std::fs::write(d.join("a.zip"), zip_of(&files, None)).unwrap();
    std::fs::write(d.join("b.tar.gz"), tar_gz(&files)).unwrap();
    let src = d.join("src");
    std::fs::create_dir_all(src.join("bin")).unwrap();
    for (n, data) in files {
        std::fs::write(src.join(n), data).unwrap();
    }
    sevenz_rust2::compress_to_path(&src, d.join("c.7z")).unwrap();
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(b"MZ one").unwrap();
        e.finish().unwrap()
    };
    std::fs::write(d.join("tool.exe.gz"), gz).unwrap();
    let out = look(
        &d,
        &["a.zip", "b.tar.gz", "c.7z", "tool.exe.gz"],
        &Test::default(),
    )
    .unwrap();
    for root in ["a.zip", "b.tar.gz", "c.7z"] {
        for (name, data) in files {
            let shown = format!("{root}{BETWEEN}{name}");
            let one = out
                .iter()
                .find(|i| i.shown.ends_with(name) && i.shown.starts_with(root))
                .unwrap_or_else(|| panic!("{shown} is missing in {:?}", names(&out)));
            assert_eq!(std::fs::read(&one.path).unwrap(), data);
            assert_eq!(one.given.sha256, hex::encode_upper(Sha256::digest(data)));
            assert_eq!(one.given.size, data.len() as u64);
            assert_eq!(one.given.name, base_name(name));
            assert!(one.given.problem.is_none() && one.given.missing.is_none());
        }
    }
    assert!(names(&out).contains(&"tool.exe.gz › tool.exe"));
    assert_eq!(out.len(), 7);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn files_that_are_not_uploaded_are_not_written_to_the_disk() {
    let d = dir("not-kept");
    let files: [(&str, &[u8]); 2] = [("setup.exe", b"MZ one"), ("letter.docx", b"two")];
    std::fs::write(d.join("a.zip"), zip_of(&files, None)).unwrap();
    for (uploads, kept) in [
        (
            crate::cloudscan::Uploads::All,
            vec!["setup.exe", "letter.docx"],
        ),
        (crate::cloudscan::Uploads::Programs, vec!["setup.exe"]),
        (crate::cloudscan::Uploads::Nothing, vec![]),
    ] {
        let test = Test {
            uploads,
            ..Test::default()
        };
        std::fs::remove_dir_all(d.join("work")).ok();
        std::fs::create_dir_all(d.join("work")).unwrap();
        let out = look(&d, &["a.zip"], &test).unwrap();
        assert_eq!(out.len(), 2);
        for i in &out {
            assert_eq!(i.path.exists(), kept.contains(&i.given.name.as_str()));
            assert!(i.given.missing.is_none() && i.given.sha256.len() == 64);
        }
    }
    std::fs::remove_dir_all(&d).ok();
}

#[cfg(feature = "rar")]
#[test]
fn rar_archives_are_read_too() {
    let d = dir("rar");
    std::fs::write(
        d.join("v.rar"),
        include_bytes!("../../tests/fixtures/rar/version.rar"),
    )
    .unwrap();
    let out = look(&d, &["v.rar"], &Test::default()).unwrap();
    assert_eq!(out.len(), 1, "{:?}", names(&out));
    let one = &out[0];
    assert!(one.given.problem.is_none());
    let data = std::fs::read(&one.path).unwrap();
    assert_eq!(one.given.sha256, hex::encode_upper(Sha256::digest(&data)));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn archives_inside_archives_are_opened_but_not_without_end() {
    let d = dir("nested");
    let mut data = zip_of(&[("deep.exe", b"MZ deep")], None);
    for name in ["four.zip", "three.zip", "two.zip"] {
        data = zip_of(&[(name, &data)], None);
    }
    std::fs::write(d.join("one.zip"), data).unwrap();
    let out = look(&d, &["one.zip"], &Test::default()).unwrap();
    assert_eq!(
        names(&out),
        [
            "one.zip › two.zip",
            "one.zip › two.zip › three.zip",
            "one.zip › two.zip › three.zip › four.zip",
        ]
    );
    assert!(out.iter().all(|i| i.path.is_file()));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn packed_files_inside_an_archive_keep_their_own_name() {
    let d = dir("packed");
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(b"MZ tool").unwrap();
        e.finish().unwrap()
    };
    let tar = tar_gz(&[("in.exe", b"MZ in")]);
    std::fs::write(
        d.join("a.zip"),
        zip_of(&[("x/tool.exe.gz", &gz), ("y.tar.gz", &tar)], None),
    )
    .unwrap();
    let out = look(&d, &["a.zip"], &Test::default()).unwrap();
    assert_eq!(
        names(&out),
        [
            "a.zip › x/tool.exe.gz",
            "a.zip › x/tool.exe.gz › tool.exe",
            "a.zip › y.tar.gz",
            "a.zip › y.tar.gz › in.exe",
        ]
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn only_wanted_files_are_listed_but_nested_archives_are_still_opened() {
    let d = dir("wanted");
    let inner = zip_of(&[("in.exe", b"MZ in"), ("in.txt", b"t")], None);
    std::fs::write(
        d.join("a.zip"),
        zip_of(
            &[
                ("a.txt", b"text"),
                ("a.exe", b"MZ a"),
                ("inner.zip", &inner),
            ],
            None,
        ),
    )
    .unwrap();
    let test = Test {
        wanted: |n| n.ends_with(".exe"),
        ..Default::default()
    };
    let out = look(&d, &["a.zip"], &test).unwrap();
    assert_eq!(names(&out), ["a.zip › a.exe", "a.zip › inner.zip › in.exe"]);
    assert_eq!(std::fs::read_dir(d.join("work")).unwrap().count(), 2);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn large_files_keep_only_their_fingerprint() {
    let d = dir("large");
    let big = vec![5u8; 300_000];
    std::fs::write(
        d.join("a.zip"),
        zip_of(&[("big.iso", &big), ("small.exe", b"MZ")], None),
    )
    .unwrap();
    let test = Test {
        upload_limit: 100_000,
        ..Default::default()
    };
    let out = look(&d, &["a.zip"], &test).unwrap();
    let one = out.iter().find(|i| i.shown.ends_with("big.iso")).unwrap();
    assert_eq!(one.given.sha256, hex::encode_upper(Sha256::digest(&big)));
    assert_eq!(one.given.size, 300_000);
    assert!(!one.path.exists());
    assert_eq!(one.given.missing, None);
    let test = Test {
        free: 1,
        ..Default::default()
    };
    let out = look(&d, &["a.zip"], &test).unwrap();
    assert!(out
        .iter()
        .all(|i| i.given.missing.as_deref() == Some(NOT_KEPT) && !i.path.exists()));
    assert_eq!(out.len(), 2);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn passwords_are_used_and_locked_archives_are_named() {
    let d = dir("locked");
    let locked = zip_of(&[("in.exe", b"MZ in")], Some("secret"));
    std::fs::write(d.join("locked.zip"), &locked).unwrap();
    std::fs::write(d.join("outer.zip"), zip_of(&[("x.zip", &locked)], None)).unwrap();
    assert!(look(&d, &["locked.zip"], &Test::default())
        .unwrap()
        .is_empty());
    let test = |password| Test {
        password,
        ..Default::default()
    };
    let out = look(&d, &["locked.zip"], &test("secret")).unwrap();
    assert_eq!(names(&out), ["locked.zip › in.exe"]);
    let e = look(&d, &["locked.zip"], &test("wrong")).err().unwrap();
    assert!(unpack::is_wrong_password(&e), "{e:#}");
    let out = look(&d, &["outer.zip"], &Test::default()).unwrap();
    assert_eq!(names(&out), ["outer.zip › x.zip"]);
    assert_eq!(out[0].given.missing.as_deref(), Some(NESTED_LOCK));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_damaged_archive_is_reported_and_the_others_are_still_read() {
    let d = dir("damaged");
    let good = zip_of(&[("a.exe", b"MZ a")], None);
    std::fs::write(d.join("bad.zip"), &good[..good.len() / 2]).unwrap();
    let mut cut = tar_gz(&[("b.exe", &[9u8; 50_000]), ("c.exe", b"MZ c")]);
    cut.truncate(cut.len() - 12);
    std::fs::write(d.join("cut.tar.gz"), cut).unwrap();
    std::fs::write(d.join("good.zip"), &good).unwrap();
    let out = look(
        &d,
        &["bad.zip", "cut.tar.gz", "good.zip", "missing.zip"],
        &Test::default(),
    )
    .unwrap();
    let bad = out.iter().find(|i| i.shown == "bad.zip").unwrap();
    assert!(bad
        .given
        .problem
        .as_deref()
        .unwrap()
        .starts_with("the archive is damaged or not complete"));
    assert!(names(&out).contains(&"good.zip › a.exe"));
    assert!(!names(&out).iter().any(|n| n.starts_with("missing")));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn names_in_an_archive_cannot_leave_the_folder() {
    let d = dir("escape");
    std::fs::write(
        d.join("a.zip"),
        zip_of(
            &[("../../evil.exe", b"MZ"), ("C:\\Windows\\a:b.dll", b"MZ")],
            None,
        ),
    )
    .unwrap();
    let out = look(&d, &["a.zip"], &Test::default()).unwrap();
    assert_eq!(out.len(), 2);
    let work = d.join("work");
    assert!(out.iter().all(|i| i.path.parent() == Some(&*work)));
    assert!(out.iter().all(|i| i.path.is_file()));
    assert!(!d.parent().unwrap().join("evil.exe").exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_stopped_scan_reads_nothing_more() {
    let d = dir("stopped");
    std::fs::write(d.join("a.zip"), zip_of(&[("a.exe", b"MZ")], None)).unwrap();
    let test = Test {
        stopped: true,
        ..Default::default()
    };
    assert!(look(&d, &["a.zip"], &test).unwrap().is_empty());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn an_archive_bomb_is_stopped() {
    let d = dir("bomb");
    let zeros = vec![0u8; 1024 * 1024];
    std::fs::write(d.join("a.zip"), zip_of(&[("zeros.bin", &zeros)], None)).unwrap();
    let stop = AtomicBool::new(false);
    let mut limits = Limits {
        left: 500_000,
        stop: &stop,
        fatal: None,
    };
    struct Sink;
    impl Visitor for Sink {
        fn wants(&mut self, _: &str) -> bool {
            true
        }
        fn file(&mut self, _: &str, data: &mut dyn Read) -> Result<()> {
            std::io::copy(data, &mut std::io::sink())?;
            Ok(())
        }
        fn full(&self) -> bool {
            false
        }
    }
    let e = unpack::walk(&d.join("a.zip"), "", &d, &mut limits, &mut Sink).unwrap_err();
    assert!(e.to_string().contains("archive bomb"), "{e:#}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn parts_of_a_set_are_opened_once() {
    assert!(opens("a.zip") && opens("a.part1.rar") && opens("a.7z.001"));
    assert!(!opens("a.part2.rar") && !opens("a.7z.002") && !opens("a.exe"));
    assert!(stands_alone("a.zip") && stands_alone("a.tar.xz"));
    assert!(!stands_alone("a.part1.rar") && !stands_alone("a.7z.001"));
}
