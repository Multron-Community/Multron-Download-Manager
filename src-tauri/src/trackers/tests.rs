#[test]
fn the_v2_info_hash_is_read_from_hybrid_torrents_and_magnets() {
    use sha2::Digest;
    let info = b"d12:meta versioni2e4:name1:a12:piece lengthi16384ee";
    let mut torrent = b"d8:announce3:x:y4:info".to_vec();
    torrent.extend_from_slice(info);
    torrent.extend_from_slice(b"e");
    let want: String = sha2::Sha256::digest(info)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(super::info_bytes(&torrent), Some(&info[..]));
    assert_eq!(
        super::read_metainfo(&torrent).info_hash_v2,
        Some(want.clone())
    );
    let v1 = b"d4:infod4:name1:a12:piece lengthi16384e6:pieces0:ee";
    assert_eq!(super::info_hash_v2(v1), None);
    assert_eq!(super::info_hash_v2(b"junk"), None);
    let magnet = format!(
        "magnet:?xt=urn:btih:{}&xt=urn:btmh:1220{}&dn=a",
        "ab".repeat(20),
        want.to_uppercase()
    );
    assert_eq!(super::magnet_v2_hash(&magnet), Some(want));
    assert_eq!(super::magnet_v2_hash("magnet:?xt=urn:btmh:1220abc"), None);
}

#[test]
fn finds_the_main_file_of_a_torrent() {
    let one = b"d4:infod6:lengthi5e4:name7:a.movie12:piece lengthi16384e6:pieces0:ee";
    assert_eq!(super::main_file_name(one).as_deref(), Some("a.movie"));
    let many = b"d4:infod5:filesld6:lengthi10e4:pathl4:info8:read.txteed6:lengthi900e4:pathl5:video8:film.mkveee4:name4:pack12:piece lengthi16384e6:pieces0:ee";
    assert_eq!(super::main_file_name(many).as_deref(), Some("film.mkv"));
    assert_eq!(super::main_file_name(b"not bencode"), None);
}
use super::*;

fn bstr(s: &str) -> String {
    format!("{}:{s}", s.len())
}

#[test]
fn web_sources_of_a_torrent_with_folders() {
    let t = format!(
        "d8:url-listl{}{}{}e4:infod5:filesld6:lengthi10e4:pathl{}{}eed4:attr1:p6:lengthi6e4:pathl4:.pad1:6eed6:lengthi5e4:pathl{}eee4:name{}12:piece lengthi16384eee",
        bstr("https://archive.org/download/"),
        bstr("http://ia601803.us.archive.org/12/items"),
        bstr("ftp://example.com/"),
        bstr("disk 1"),
        bstr("setup.exe"),
        bstr("readme.txt"),
        bstr("windows-95-starter-pack")
    );
    let seeds = web_seeds(t.as_bytes());
    assert_eq!(seeds.len(), 2);
    let l = web_seed_layout(t.as_bytes(), &seeds[0]).unwrap();
    assert_eq!((l.piece_length, l.files.len()), (16384, 3));
    assert_eq!(l.files[0].path, ["disk 1", "setup.exe"]);
    assert_eq!((l.files[0].length, l.files[0].pad), (10, false));
    assert_eq!(
        l.files[0].url.as_deref(),
        Some("https://archive.org/download/windows-95-starter-pack/disk%201/setup.exe")
    );
    assert_eq!(
        (l.files[1].length, l.files[1].pad, &l.files[1].url),
        (6, true, &None)
    );
    assert_eq!(
        l.files[2].url.as_deref(),
        Some("https://archive.org/download/windows-95-starter-pack/readme.txt")
    );
    let l = web_seed_layout(t.as_bytes(), &seeds[1]).unwrap();
    assert_eq!(
        l.files[2].url.as_deref(),
        Some("http://ia601803.us.archive.org/12/items/windows-95-starter-pack/readme.txt"),
        "a folder address without a slash at its end"
    );
    let l = web_seed_layout(t.as_bytes(), "ftp://example.com/").unwrap();
    assert!(l.files.iter().all(|f| f.url.is_none()));
}

#[test]
fn own_web_sources_are_checked() {
    assert_eq!(
        parse_web_seeds(&[" https://b.example/x \n\nhttps://b.example/x".into()]).unwrap(),
        ["https://b.example/x"]
    );
    for bad in [
        "ftp://b.example/x",
        "file:///etc/passwd",
        "hello",
        "http://",
    ] {
        assert!(parse_web_seeds(&[bad.into()]).is_err(), "{bad}");
    }
    assert!(parse_web_seeds(
        &(0..201)
            .map(|i| format!("http://h{i}/"))
            .collect::<Vec<_>>()
    )
    .is_err());
}

#[test]
fn web_sources_of_a_single_file_torrent() {
    let url = |torrent: &str, seed: &str| {
        let l = web_seed_layout(torrent.as_bytes(), seed)?;
        assert_eq!((l.files.len(), l.files[0].length), (1, 7));
        l.files[0].url.clone()
    };
    let t = format!(
        "d4:infod6:lengthi7e4:name{}12:piece lengthi16384eee",
        bstr("a b.iso")
    );
    assert_eq!(
        url(&t, "https://example.com/files/other.iso").as_deref(),
        Some("https://example.com/files/other.iso")
    );
    assert_eq!(
        url(&t, "https://example.com/files/").as_deref(),
        Some("https://example.com/files/a%20b.iso")
    );
    assert!(web_seeds(t.as_bytes()).is_empty());
    for broken in [
        "",
        "de",
        "d4:infod4:name1:aee",
        "d4:infod6:lengthi7e4:name1:aee",
    ] {
        assert_eq!(
            web_seed_layout(broken.as_bytes(), "http://a.example/"),
            None,
            "{broken}"
        );
    }
}

#[test]
fn links_can_name_web_sources() {
    let link = "magnet:?xt=urn:btih:aa&ws=https%3A%2F%2Fa.example%2Fx&ws=ftp://b.example/&as=http://c.example/y&ws=https://a.example/x";
    assert_eq!(
        magnet_web_sources(link),
        ["https://a.example/x", "http://c.example/y"]
    );
    assert!(magnet_web_sources("magnet:?xt=urn:btih:aa").is_empty());
    assert!(magnet_web_sources("hello").is_empty());
}

#[tokio::test]
async fn the_fastest_tracker_comes_first_and_silent_ones_are_left_out() {
    async fn tracker(wait: u64) -> String {
        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let url = format!("udp://{}/announce", sock.local_addr().unwrap());
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            while let Ok((n, from)) = sock.recv_from(&mut buf).await {
                assert_eq!(n, 16);
                tokio::time::sleep(Duration::from_millis(wait)).await;
                let mut answer = vec![0u8; 4];
                answer.extend_from_slice(&buf[12..16]);
                answer.extend_from_slice(&[7; 8]);
                let _ = sock.send_to(&answer, from).await;
            }
        });
        url
    }
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let slow = tracker(300).await;
    let fast = tracker(0).await;
    let list = vec![
        slow.clone(),
        format!("udp://{}", silent.local_addr().unwrap()),
        "wss://not.supported/announce".to_string(),
        fast.clone(),
    ];
    let found = rank(&reqwest::Client::new(), list, &[], 4).await;
    assert_eq!((found.checked, found.answered), (4, 2));
    let order: Vec<&str> = found.fastest.iter().map(|t| t.url.as_str()).collect();
    assert_eq!(order, [fast.as_str(), slow.as_str()]);
}

#[test]
fn the_number_of_parallel_checks_stays_sensible() {
    assert_eq!(parallel_checks(0), AUTOMATIC_PARALLEL);
    assert_eq!(parallel_checks(32), 32);
    assert_eq!(parallel_checks(100_000), MAX_PARALLEL as usize);
}

#[tokio::test]
#[ignore = "needs network access"]
async fn live_fastest_public_trackers() {
    let client = reqwest::Client::new();
    let started = Instant::now();
    let found = find_fastest(&client, 0).await.unwrap();
    println!(
        "{:.1} s, {}/{} answered",
        started.elapsed().as_secs_f64(),
        found.answered,
        found.checked
    );
    for t in &found.fastest {
        println!("{:>5} ms  {}", t.ms, t.url);
    }
    assert!(!found.fastest.is_empty());
}

#[test]
fn bencode_roundtrip() {
    let data = b"d8:announce14:http://t/annou4:infod12:piece lengthi16384e7:privatei1eee";
    let root = Bencode::parse(data).unwrap();
    assert_eq!(
        root.get("announce").unwrap().as_str().unwrap(),
        "http://t/annou"
    );
    let m = read_metainfo(data);
    assert_eq!(m.piece_length, Some(16384));
    assert!(m.private);
    assert_eq!(m.trackers, vec!["http://t/annou".to_string()]);
}

#[test]
fn magnets() {
    let m = "magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&tr=udp%3A%2F%2Ft1%3A80&tr=http%3A%2F%2Ft2%2Fannounce";
    assert_eq!(
        magnet_trackers(m),
        vec!["udp://t1:80", "http://t2/announce"]
    );
    assert_eq!(
        magnet_info_hash(m).as_deref(),
        Some("abcdef0123456789abcdef0123456789abcdef01")
    );
}
