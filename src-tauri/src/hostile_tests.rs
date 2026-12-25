use crate::fuzzing;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const ODD: [&[u8]; 18] = [
    b"",
    b"\0",
    b"\xff\xff\xff\xff",
    b"-1",
    b"0",
    b"9223372036854775807",
    b"-9223372036854775808",
    b"99999999999999999999999",
    b"i-0e",
    b"d",
    b"l",
    b"e",
    b"..",
    b"../../",
    b"%",
    b"%00",
    b"\r\n\r\n",
    b"\xe2\x80\xae",
];

fn bend(seed: &[u8], dice: &mut Dice) -> Vec<u8> {
    let mut data = seed.to_vec();
    for _ in 0..1 + dice.below(6) {
        let at = dice.below(data.len() + 1);
        let len = dice.below(24).min(data.len() - at);
        match dice.below(8) {
            0 if !data.is_empty() => {
                let i = dice.below(data.len());
                data[i] ^= 1 << dice.below(8);
            }
            1 if !data.is_empty() => {
                let i = dice.below(data.len());
                data[i] = dice.next() as u8;
            }
            2 => data.truncate(at),
            3 => {
                data.drain(at..at + len);
            }
            4 => {
                let part = data[at..at + len].to_vec();
                for _ in 0..1 + dice.below(40) {
                    data.splice(at..at, part.iter().copied());
                }
            }
            5 => {
                let odd = ODD[dice.below(ODD.len())];
                data.splice(at..at + len, odd.iter().copied());
            }
            6 => {
                let digits: Vec<usize> = (0..data.len())
                    .filter(|i| data[*i].is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let i = digits[dice.below(digits.len())];
                    data[i] = b'0' + dice.below(10) as u8;
                }
            }
            _ => {
                let from = dice.below(data.len() + 1);
                let part = data[from..data.len().min(from + 64)].to_vec();
                data.splice(at..at, part);
            }
        }
        data.truncate(256 * 1024);
    }
    data
}

fn cases() -> usize {
    std::env::var("MULTRON_HOSTILE_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1500)
}

fn start() -> u64 {
    std::env::var("MULTRON_HOSTILE_SEED")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0x5eed_1400)
}

fn attack(name: &str, seeds: &[Vec<u8>], target: fn(&[u8])) {
    let mut deep = vec![b'l'; 200_000];
    target(&deep);
    deep.fill(b'd');
    target(&deep);
    target(&"d1:a".repeat(50_000).into_bytes());
    for seed in seeds {
        target(seed);
        for cut in 0..seed.len().min(400) {
            target(&seed[..cut]);
        }
    }
    for case in 0..cases() {
        let number = start()
            .wrapping_add(case as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            | 1;
        let mut dice = Dice(number);
        let input = bend(&seeds[dice.below(seeds.len())], &mut dice);
        let began = std::time::Instant::now();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| target(&input)));
        let took = began.elapsed();
        if failed.is_err() || took.as_secs() >= 5 {
            let kept = std::env::temp_dir().join(format!("multron-hostile-{name}-{case}.bin"));
            std::fs::write(&kept, &input).ok();
            panic!(
                "{name}: case {case} of seed {} {} ({} bytes, saved to {})",
                start(),
                if failed.is_err() {
                    "panicked"
                } else {
                    "took too long"
                },
                input.len(),
                kept.display()
            );
        }
    }
}

fn torrent() -> Vec<u8> {
    let mut t = b"d8:announce28:udp://tracker.example:1337/a13:announce-listll21:http://a.example/annnel20:udp://b.example:80/xee4:infod5:filesld6:lengthi70000e4:pathl3:dir5:a.bineed6:lengthi0e4:pathl5:b.txteee4:name6:sample12:piece lengthi65536e6:pieces40:".to_vec();
    t.extend_from_slice(&[7; 40]);
    t.extend_from_slice(b"e8:url-list21:http://w.example/dir/e");
    t
}

#[test]
fn network_answers_never_crash_the_app() {
    let mut udp = vec![0, 0, 0, 1, 1, 2, 3, 4, 0, 0, 7, 8, 0, 0, 0, 3, 0, 0, 0, 9];
    udp.extend_from_slice(&[192, 0, 2, 1, 0x1a, 0xe1, 192, 0, 2, 2, 0x1a, 0xe2]);
    let mut stun = vec![1, 1, 0, 12, 0x21, 0x12, 0xa4, 0x42];
    stun.extend_from_slice(&[9; 12]);
    stun.extend_from_slice(&[0, 0x20, 0, 8, 0, 1, 0x33, 0x44, 0xe1, 0x12, 0xa6, 0x49]);
    let mut handshake = vec![19];
    handshake.extend_from_slice(b"BitTorrent protocol");
    handshake.extend_from_slice(&[0x5a; 48]);
    let extended =
        b"d1:md11:ut_metadatai1e6:ut_pexi2ee13:metadata_sizei31235e1:pi6881e1:v7:Multrone";
    let mut message = ((extended.len() + 2) as u32).to_be_bytes().to_vec();
    message.extend_from_slice(&[20, 0]);
    message.extend_from_slice(extended);
    let mut i2p =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n39\r\nd8:intervali1800e5:peers32:"
            .to_vec();
    i2p.extend_from_slice(&[b'k'; 32]);
    i2p.extend_from_slice(b"e\r\n0\r\n\r\n");
    let hash = "%aa".repeat(20);
    let certificate = rcgen::generate_simple_self_signed(vec!["file".to_string()])
        .unwrap()
        .cert;
    let certificate = pem("CERTIFICATE", certificate.der()).into_bytes();
    let offer = librqbit::sample_webrtc_offer();
    assert!(offer.contains("a=fingerprint"), "{offer}");
    let seeds = vec![
        torrent(),
        udp,
        stun,
        handshake,
        message,
        i2p,
        certificate,
        offer.into_bytes(),
        b"d8:completei5e10:incompletei3e8:intervali1800e12:min intervali60e5:peers12:\xc0\0\x02\x01\x1a\xe1\xc0\0\x02\x02\x1a\xe2e".to_vec(),
        b"d8:intervali1800e5:peersld2:ip9:192.0.2.17:peer id20:aaaaaaaaaaaaaaaaaaaa4:porti6881eeee".to_vec(),
        b"d14:failure reason9:not founde".to_vec(),
        br#"{"action":"announce","interval":120,"info_hash":"aaaaaaaaaaaaaaaaaaaa","offer_id":"x","offer":{"type":"offer","sdp":"v=0"},"peer_id":"b"}"#.to_vec(),
        b"NAMING REPLY RESULT=OK NAME=a.i2p VALUE=abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrst.b32.i2p".to_vec(),
        format!("info_hash={hash}&peer_id={hash}&port=6881&left=0&event=started&numwant=50&compact=1").into_bytes(),
        b"magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=a%20b&tr=udp%3A%2F%2Fa.example%3A80&ws=http://w.example/".to_vec(),
    ];
    attack("network", &seeds, fuzzing::network);
}

#[test]
fn torrent_files_never_crash_the_app() {
    attack(
        "torrent",
        &[
            torrent(),
            b"d4:infod6:lengthi5e4:name5:a.bin12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee".to_vec(),
        ],
        |data| {
            fuzzing::torrent(data);
            fuzzing::network(data);
        },
    );
}

#[test]
fn names_texts_and_pages_never_crash_the_app() {
    let texts = vec![
        "attachment; filename*=UTF-8''%e2%82%ac%20rates.pdf; filename=\"a.pdf\"".as_bytes().to_vec(),
        "https://a.example/dir/%C5%9Fark%C4%B1.part01.rar?x=1#y".as_bytes().to_vec(),
        "CON.txt \u{202e}gpj.exe  ...".as_bytes().to_vec(),
        "192.0.2.0 - 192.0.2.255 , 100 , name\nname:192.0.2.0-192.0.2.9\n2001:db8::/32\n[lang]\na=b\\=c".as_bytes().to_vec(),
        b"<rss><channel><title>t</title><item><title>S01E02</title><enclosure url=\"http://a.example/x.torrent\" length=\"5\"/></item></channel></rss>".to_vec(),
        b"<html><base href=/x/><a href=\"../a.zip\">z</a><img src=//b.example/c.png><link rel=alternate type=application/rss+xml href=feed></html> &#x1F600; &amp;".to_vec(),
    ];
    attack("text", &texts, |data| {
        fuzzing::names(data);
        fuzzing::text(data);
        fuzzing::pages(data);
        fuzzing::signatures(data);
    });
}

#[test]
fn archives_never_crash_the_app() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for name in ["a.txt", "dir/b.txt"] {
        zip.start_file(name, options).unwrap();
        zip.write_all(b"hello hello hello hello").unwrap();
    }
    let zip = zip.finish().unwrap().into_inner();
    let mut seeds = vec![zip];
    let rar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rar");
    for file in std::fs::read_dir(rar).unwrap().flatten() {
        if file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 64 * 1024)
        {
            seeds.push(std::fs::read(file.path()).unwrap());
        }
    }
    attack("archive", &seeds, fuzzing::archive);
}

pub(crate) fn pem(kind: &str, der: &[u8]) -> String {
    use base64::Engine;
    let text = base64::engine::general_purpose::STANDARD.encode(der);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(64)
        .map(|l| std::str::from_utf8(l).unwrap())
        .collect();
    format!(
        "-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n",
        lines.join("\n")
    )
}
