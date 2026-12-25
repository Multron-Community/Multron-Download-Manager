use super::*;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mdm-unpack-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn rar_files_are_extracted_only_by_builds_with_rar() {
    let dir = scratch("can-open");
    let rar = dir.join("version.rar");
    std::fs::write(&rar, include_bytes!("../../tests/fixtures/rar/version.rar")).unwrap();
    assert_eq!(can_open(&rar), cfg!(feature = "rar"));
    let zip = dir.join("plain.zip");
    std::fs::write(&zip, b"PK\x05\x06").unwrap();
    assert!(can_open(&zip));
    assert!(can_open(&dir.join("missing.rar")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_single_folder_in_an_archive_is_not_nested_again() {
    let dir = scratch("lift");
    let same = dir.join("photos");
    std::fs::create_dir_all(same.join("photos")).unwrap();
    std::fs::write(same.join("photos").join("a.txt"), b"a").unwrap();
    assert_eq!(lift_single_folder(&same), same);
    assert!(same.join("a.txt").is_file());
    assert!(!same.join("photos").exists());

    let other = dir.join("release");
    std::fs::create_dir_all(other.join("Game v1.2")).unwrap();
    std::fs::write(other.join("Game v1.2").join("b.txt"), b"b").unwrap();
    assert_eq!(lift_single_folder(&other), dir.join("Game v1.2"));
    assert!(dir.join("Game v1.2").join("b.txt").is_file());
    assert!(!other.exists());

    let taken = dir.join("taken");
    std::fs::create_dir_all(taken.join("Game v1.2")).unwrap();
    assert_eq!(lift_single_folder(&taken), taken);
    assert!(taken.join("Game v1.2").is_dir());

    let two = dir.join("two");
    std::fs::create_dir_all(two.join("inner")).unwrap();
    std::fs::write(two.join("readme.txt"), b"r").unwrap();
    assert_eq!(lift_single_folder(&two), two);

    let file = dir.join("file");
    std::fs::create_dir_all(&file).unwrap();
    std::fs::write(file.join("only.txt"), b"o").unwrap();
    assert_eq!(lift_single_folder(&file), file);

    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".unpacking"))
        .collect();
    assert!(leftovers.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recognizes_archive_volumes() {
    assert_eq!(
        volume("Movie.part1.rar"),
        Some(Volume {
            set: "movie.rar".into(),
            first: true
        })
    );
    assert_eq!(
        volume("Movie.part02.rar"),
        Some(Volume {
            set: "movie.rar".into(),
            first: false
        })
    );
    assert_eq!(
        volume("movie.r00"),
        Some(Volume {
            set: "movie.rar".into(),
            first: false
        })
    );
    assert_eq!(volume("a.7z.001").map(|v| v.first), Some(true));
    assert_eq!(volume("a.7z.002").map(|v| v.first), Some(false));
    assert_eq!(volume("a.zip").map(|v| v.first), Some(true));
    assert_eq!(volume("a.mp4"), None);
    assert_eq!(volume("linux-6.12.tar.xz").map(|v| v.first), Some(true));
    assert_eq!(volume("data.tgz").map(|v| v.first), Some(true));
    assert_eq!(volume("dump.sql.gz").map(|v| v.first), Some(true));
    assert_eq!(volume("ubuntu.iso"), None);
    assert_eq!(volume("a.001"), None);
}

#[test]
fn picks_a_folder_named_after_the_archive() {
    let base = Path::new("downloads");
    assert_eq!(
        target_dir(&base.join("Holiday Photos.zip"), true),
        base.join("Holiday Photos")
    );
    assert_eq!(
        target_dir(&base.join("Big.Show.part1.rar"), true),
        base.join("Big.Show")
    );
    assert_eq!(target_dir(&base.join("x.7z.001"), true), base.join("x"));
    assert_eq!(
        target_dir(&base.join("linux-6.12.tar.xz"), true),
        base.join("linux-6.12")
    );
    assert_eq!(target_dir(&base.join("site.tgz"), true), base.join("site"));
    assert_eq!(target_dir(&base.join("x.zip"), false), base.to_path_buf());
}

#[test]
fn refuses_paths_that_leave_the_folder() {
    let d = Path::new("out");
    assert_eq!(safe_join(d, "a/b.txt"), Some(d.join("a").join("b.txt")));
    assert_eq!(safe_join(d, "../evil.txt"), None);
    assert_eq!(safe_join(d, "/etc/passwd"), None);
    assert_eq!(safe_join(d, "a\\..\\..\\evil"), None);
    assert_eq!(safe_join(d, "\\\\server\\share\\x"), None);
    assert_eq!(
        safe_join(d, "C:\\Windows\\x.dll"),
        Some(d.join("C_").join("Windows").join("x.dll"))
    );
}

#[test]
fn keeps_names_that_look_like_drive_letters() {
    let d = Path::new("out");
    assert_eq!(
        safe_join(d, "Show/A: Story.txt"),
        Some(d.join("Show").join("A_ Story.txt"))
    );
    assert_eq!(
        safe_join(d, "B: Side/x.mkv"),
        Some(d.join("B_ Side").join("x.mkv"))
    );
    assert_eq!(safe_join(d, "./a/./b. . "), Some(d.join("a").join("b")));
    assert_eq!(safe_join(d, "x/CON"), Some(d.join("x").join("_CON")));
    assert_eq!(safe_join(d, "aux.txt"), Some(d.join("_aux.txt")));
    assert_eq!(safe_join(d, "console.txt"), Some(d.join("console.txt")));
}

fn write_parts(path: &Path, bytes: &[u8], ext: &str) -> PathBuf {
    let half = bytes.len() / 2;
    let first = PathBuf::from(format!("{}{ext}.001", path.display()));
    std::fs::write(&first, &bytes[..half]).unwrap();
    std::fs::write(format!("{}{ext}.002", path.display()), &bytes[half..]).unwrap();
    first
}

fn tar_bytes() -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    let body = "hello from tar\n".repeat(2000);
    let mut h = tar::Header::new_gnu();
    h.set_size(body.len() as u64);
    h.set_mode(0o644);
    h.set_cksum();
    b.append_data(&mut h, "inner/hello.txt", body.as_bytes())
        .unwrap();
    b.into_inner().unwrap()
}

#[test]
fn extracts_every_supported_format() {
    let dir = scratch("formats");
    let tar = tar_bytes();
    let expect = "hello from tar\n".repeat(2000);
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let bz = {
        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let xz = {
        let mut e =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let lz = {
        let mut e =
            lzma_rust2::LzipWriter::new(Vec::new(), lzma_rust2::LzipOptions::with_preset(1));
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let zst =
        ruzstd::encoding::compress_to_vec(&tar[..], ruzstd::encoding::CompressionLevel::Fastest);
    for (name, bytes) in [
        ("plain.tar", &tar),
        ("site.tar.gz", &gz),
        ("site.tgz", &gz),
        ("data.tar.bz2", &bz),
        ("data.tar.xz", &xz),
        ("data.tar.lz", &lz),
        ("data.tar.zst", &zst),
    ] {
        let archive = dir.join(name);
        std::fs::write(&archive, bytes).unwrap();
        assert!(
            volume(name).is_some_and(|v| v.first),
            "{name} not recognized"
        );
        let dest = target_dir(&archive, true);
        let progress = Progress::default();
        let out =
            extract(&archive, &dest, &[], &progress).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(out.files, 1, "{name}");
        assert_eq!(
            std::fs::read_to_string(dest.join("inner").join("hello.txt")).unwrap(),
            expect,
            "{name}"
        );
        assert_eq!(progress.files.load(Ordering::Relaxed), 1);
        assert_eq!(
            progress.take_written(),
            vec![dest.join("inner").join("hello.txt")],
            "{name}"
        );
        assert!(progress.take_written().is_empty());
        assert_eq!(
            progress.done.load(Ordering::Relaxed),
            bytes.len() as u64,
            "{name} progress"
        );
    }

    let single = dir.join("notes.txt.xz");
    let xz_single = {
        let mut e =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        e.write_all(b"just one file").unwrap();
        e.finish().unwrap()
    };
    std::fs::write(&single, xz_single).unwrap();
    let dest = target_dir(&single, false);
    extract(&single, &dest, &[], &Progress::default()).unwrap();
    assert_eq!(
        std::fs::read(dir.join("notes.txt")).unwrap(),
        b"just one file"
    );

    let src = dir.join("seven-src");
    std::fs::create_dir_all(src.join("a")).unwrap();
    std::fs::write(src.join("a").join("big.bin"), vec![7u8; 300_000]).unwrap();
    let seven = dir.join("whole.7z");
    sevenz_rust2::compress_to_path(&src, &seven).unwrap();
    let first = write_parts(&dir.join("split"), &std::fs::read(&seven).unwrap(), ".7z");
    assert_eq!(parts_of(&first).len(), 2);
    let progress = Progress::default();
    let dest = target_dir(&first, true);
    extract(&first, &dest, &[], &progress).unwrap();
    assert_eq!(
        std::fs::read(dest.join("a").join("big.bin")).unwrap().len(),
        300_000
    );
    assert_eq!(progress.total.load(Ordering::Relaxed), 300_000);
    assert_eq!(progress.done.load(Ordering::Relaxed), 300_000);

    let zip_path = dir.join("whole.zip");
    {
        let mut w = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        w.start_file("z/one.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(&vec![b'z'; 200_000]).unwrap();
        w.finish().unwrap();
    }
    let first = write_parts(
        &dir.join("pack"),
        &std::fs::read(&zip_path).unwrap(),
        ".zip",
    );
    let dest = target_dir(&first, true);
    extract(&first, &dest, &[], &Progress::default()).unwrap();
    assert_eq!(
        std::fs::read(dest.join("z").join("one.txt")).unwrap().len(),
        200_000
    );

    #[cfg(feature = "rar")]
    {
        let rar = dir.join("version.rar");
        std::fs::write(&rar, include_bytes!("../../tests/fixtures/rar/version.rar")).unwrap();
        let progress = Progress::default();
        let dest = target_dir(&rar, true);
        extract(&rar, &dest, &[], &progress).unwrap();
        assert_eq!(
            std::fs::read_to_string(dest.join("VERSION")).unwrap(),
            "unrar-0.4.0"
        );
        assert_eq!(progress.files.load(Ordering::Relaxed), 1);

        let locked = dir.join("crypted.rar");
        std::fs::write(
            &locked,
            include_bytes!("../../tests/fixtures/rar/crypted.rar"),
        )
        .unwrap();
        let dest = target_dir(&locked, true);
        let wrong = extract(&locked, &dest, &["nope".into()], &Progress::default()).unwrap_err();
        assert!(is_wrong_password(&wrong), "{wrong:#}");
        let out = extract(
            &locked,
            &dest,
            &["nope".into(), "unrar".into()],
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(out.password.as_deref(), Some("unrar"));
        assert!(dest.join(".gitignore").is_file());
    }

    let not_archive = dir.join("movie.gz");
    std::fs::write(&not_archive, b"this is not compressed").unwrap();
    assert!(extract(&not_archive, &dir.join("x"), &[], &Progress::default()).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "writes and extracts a 6 GB ZIP64 archive"]
fn extracts_a_zip64_archive_larger_than_4_gb() {
    const SIZE: u64 = 6 * 1024 * 1024 * 1024;
    let dir = std::env::var("MULTRON_BIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| scratch("zip64"));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("big.zip");
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut chunk = vec![0u8; 4 * 1024 * 1024];
    {
        let mut w = zip::ZipWriter::new(std::io::BufWriter::new(File::create(&archive).unwrap()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        w.start_file("huge/payload.bin", opts).unwrap();
        let mut left = SIZE;
        while left > 0 {
            for b in chunk.chunks_mut(8) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                b.copy_from_slice(&state.to_le_bytes()[..b.len()]);
            }
            let n = left.min(chunk.len() as u64) as usize;
            w.write_all(&chunk[..n]).unwrap();
            left -= n as u64;
        }
        w.finish().unwrap();
    }
    let progress = Progress::default();
    let dest = target_dir(&archive, true);
    let started = std::time::Instant::now();
    let out = extract(&archive, &dest, &[], &progress).unwrap();
    let got = std::fs::metadata(dest.join("huge").join("payload.bin"))
        .unwrap()
        .len();
    println!("extracted {got} bytes in {:?}", started.elapsed());
    assert_eq!(out.files, 1);
    assert_eq!(got, SIZE);
    assert_eq!(progress.total.load(Ordering::Relaxed), SIZE);
    assert_eq!(progress.done.load(Ordering::Relaxed), SIZE);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn refuses_to_extract_without_enough_free_space() {
    let err = ensure_space(&std::env::temp_dir(), u64::MAX / 2).unwrap_err();
    assert!(err.to_string().contains("not enough free space"), "{err}");
    assert!(ensure_space(&std::env::temp_dir(), 1).is_ok());
}

#[test]
fn extracts_a_zip_with_folders_and_a_password_from_the_list() {
    let dir = scratch("zip");
    let archive = dir.join("pack.zip");
    {
        let mut w = zip::ZipWriter::new(File::create(&archive).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .with_aes_encryption(zip::AesMode::Aes256, "secret");
        w.start_file("inner/hello.txt", opts).unwrap();
        w.write_all(b"hello").unwrap();
        w.finish().unwrap();
    }
    let dest = target_dir(&archive, true);
    let progress = Progress::default();
    let wrong = extract(&archive, &dest, &["nope".into()], &progress).unwrap_err();
    assert!(is_wrong_password(&wrong));
    let out = extract(
        &archive,
        &dest,
        &["nope".into(), "secret".into()],
        &progress,
    )
    .unwrap();
    assert_eq!(
        out,
        Outcome {
            files: 1,
            password: Some("secret".into())
        }
    );
    assert_eq!(
        std::fs::read(dest.join("inner").join("hello.txt")).unwrap(),
        b"hello"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
