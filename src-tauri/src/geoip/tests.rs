use super::*;
use std::io::Cursor;

fn text(s: &str) -> Vec<u8> {
    let mut v = vec![0x40 | s.len() as u8];
    v.extend_from_slice(s.as_bytes());
    v
}

fn number(n: u32) -> Vec<u8> {
    let mut v = vec![0xc4];
    v.extend_from_slice(&n.to_be_bytes());
    v
}

fn sample(record_bits: u32) -> Vec<u8> {
    let nodes = 2u32;
    let leaf = |offset: u32| nodes + 16 + offset;
    let mut data = vec![0xe1];
    data.extend(text("country"));
    data.push(0xe1);
    data.extend(text("iso_code"));
    data.extend(text("TR"));
    let second = data.len() as u32;
    data.push(0xe1);
    data.extend([0x20, 1]);
    data.push(0xe1);
    data.extend(text("iso_code"));
    data.extend(text("de"));
    let mut out = Vec::new();
    for (l, r) in [(1, leaf(second)), (nodes, leaf(0))] {
        match record_bits {
            24 => {
                out.extend_from_slice(&l.to_be_bytes()[1..]);
                out.extend_from_slice(&r.to_be_bytes()[1..]);
            }
            28 => {
                out.extend_from_slice(&l.to_be_bytes()[1..]);
                out.push((((l >> 24) & 15) << 4 | ((r >> 24) & 15)) as u8);
                out.extend_from_slice(&r.to_be_bytes()[1..]);
            }
            _ => {
                out.extend_from_slice(&l.to_be_bytes());
                out.extend_from_slice(&r.to_be_bytes());
            }
        }
    }
    out.extend([0u8; 16]);
    out.extend(data);
    out.extend_from_slice(MARKER);
    out.push(0xe3);
    for (name, n) in [
        ("node_count", nodes),
        ("record_size", record_bits),
        ("ip_version", 4),
    ] {
        out.extend(text(name));
        out.extend(number(n));
    }
    out
}

fn found(list: &mut Countries<Cursor<Vec<u8>>>, ip: &str) -> Option<String> {
    list.country(ip.parse().unwrap())
}

#[test]
fn countries_are_read_from_every_record_size() {
    for bits in [24, 28, 32] {
        let mut list = Countries::open(Cursor::new(sample(bits))).unwrap();
        assert_eq!(found(&mut list, "200.1.1.1").as_deref(), Some("DE"));
        assert_eq!(found(&mut list, "100.1.1.1").as_deref(), Some("TR"));
        assert_eq!(found(&mut list, "::ffff:100.1.1.1").as_deref(), Some("TR"));
        assert_eq!(found(&mut list, "10.0.0.1"), None);
        assert_eq!(found(&mut list, "2001:db8::1"), None);
    }
}

#[test]
fn damaged_country_lists_never_crash() {
    let good = sample(28);
    assert!(Countries::open(Cursor::new(Vec::new())).is_err());
    assert!(Countries::open(Cursor::new(b"<html>not found</html>".to_vec())).is_err());
    for cut in 0..good.len() {
        if let Ok(mut list) = Countries::open(Cursor::new(good[..cut].to_vec())) {
            found(&mut list, "100.1.1.1");
        }
    }
    for at in 0..good.len() {
        for with in [0, 0x20, 0x3f, 0x7f, 0xff] {
            let mut bad = good.clone();
            bad[at] = with;
            if let Ok(mut list) = Countries::open(Cursor::new(bad)) {
                found(&mut list, "100.1.1.1");
                found(&mut list, "200.1.1.1");
            }
        }
    }
}

#[test]
fn a_new_country_list_is_checked_before_it_replaces_the_old_one() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("mdm-countries-{}", std::process::id()));
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&sample(24)).unwrap();
    store(&dir, &gz.finish().unwrap()).unwrap();
    let kept = std::fs::read(file_in(&dir)).unwrap();
    assert_eq!(kept, sample(24));
    assert!(fresh(&file_in(&dir)));
    assert!(store(&dir, b"<html>busy</html>").is_err());
    assert_eq!(std::fs::read(file_in(&dir)).unwrap(), kept);
    assert_eq!(
        list_urls(2027, 1).map(|u| u[u.len() - 15..].to_string()),
        ["2027-01.mmdb.gz", "2026-12.mmdb.gz"]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn local_addresses_have_no_country() {
    for ip in ["127.0.0.1", "192.168.1.4", "100.70.0.1", "::1", "fd00::1"] {
        assert!(!public(ip.parse().unwrap()), "{ip}");
    }
    assert!(public("1.1.1.1".parse().unwrap()));
}

#[tokio::test]
async fn the_connection_time_is_measured() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ms = connect_time(server.local_addr().unwrap()).await.unwrap();
    assert!((1..2000).contains(&ms));
}

#[test]
fn reads_a_real_country_list() {
    let Some(path) = std::env::var_os("MULTRON_COUNTRY_LIST") else {
        return;
    };
    let mut list = Countries::open(File::open(path).unwrap()).unwrap();
    let started = Instant::now();
    for (ip, want) in [
        ("193.140.0.1", "TR"),
        ("8.8.8.8", "US"),
        ("141.1.1.1", "DE"),
        ("2001:638::1", "DE"),
    ] {
        println!("{ip} {:?}", list.country(ip.parse().unwrap()));
        assert_eq!(list.country(ip.parse().unwrap()).as_deref(), Some(want));
    }
    println!("{:?}", started.elapsed());
}
