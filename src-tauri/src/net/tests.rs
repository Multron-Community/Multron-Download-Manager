use super::*;

async fn fake_proxy(kind: &'static str, login: bool) -> (String, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let asked = match kind {
            "socks5" => {
                let mut head = [0u8; 2];
                tcp.read_exact(&mut head).await.unwrap();
                let mut ways = vec![0u8; head[1].into()];
                tcp.read_exact(&mut ways).await.unwrap();
                if login {
                    assert!(ways.contains(&2));
                    tcp.write_all(&[5, 2]).await.unwrap();
                    let mut b = [0u8; 2];
                    tcp.read_exact(&mut b).await.unwrap();
                    let mut user = vec![0u8; b[1].into()];
                    tcp.read_exact(&mut user).await.unwrap();
                    let size = tcp.read_u8().await.unwrap();
                    let mut password = vec![0u8; size.into()];
                    tcp.read_exact(&mut password).await.unwrap();
                    assert_eq!((&user[..], &password[..]), (&b"me@home"[..], &b"p:w"[..]));
                    tcp.write_all(&[1, 0]).await.unwrap();
                } else {
                    tcp.write_all(&[5, 0]).await.unwrap();
                }
                let mut ask = [0u8; 5];
                tcp.read_exact(&mut ask).await.unwrap();
                assert_eq!(ask[..4], [5, 1, 0, 3], "the name must reach the proxy");
                let mut host = vec![0u8; ask[4].into()];
                tcp.read_exact(&mut host).await.unwrap();
                let port = tcp.read_u16().await.unwrap();
                tcp.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
                format!("{}:{port}", String::from_utf8(host).unwrap())
            }
            "socks4" => {
                let mut head = [0u8; 8];
                tcp.read_exact(&mut head).await.unwrap();
                assert_eq!(head[4..], [0, 0, 0, 1]);
                while tcp.read_u8().await.unwrap() != 0 {}
                let mut host = Vec::new();
                loop {
                    match tcp.read_u8().await.unwrap() {
                        0 => break,
                        b => host.push(b),
                    }
                }
                tcp.write_all(&[0, 0x5a, 0, 0, 0, 0, 0, 0]).await.unwrap();
                let port = u16::from_be_bytes([head[2], head[3]]);
                format!("{}:{port}", String::from_utf8(host).unwrap())
            }
            _ => {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(tcp.read_u8().await.unwrap());
                }
                let head = String::from_utf8(head).unwrap();
                assert_eq!(
                    head.contains("Proxy-Authorization: Basic bWVAaG9tZTpwOnc="),
                    login
                );
                let answer = "HTTP/1.1 200 Connection established\r\nVia: test\r\n\r\n";
                tcp.write_all(answer.as_bytes()).await.unwrap();
                head.split_whitespace().nth(1).unwrap().to_string()
            }
        };
        let mut hello = [0u8; 5];
        tcp.read_exact(&mut hello).await.unwrap();
        tcp.write_all(&hello).await.unwrap();
        asked
    });
    let user = if login { "me%40home:p%3Aw@" } else { "" };
    (format!("{kind}://{user}127.0.0.1:{port}"), task)
}

#[tokio::test]
async fn names_reach_every_kind_of_proxy_unresolved() {
    for (kind, login) in [
        ("socks5", false),
        ("socks5", true),
        ("socks4", false),
        ("http", false),
        ("http", true),
    ] {
        let (proxy, asked) = fake_proxy(kind, login).await;
        let mut wire = dial_through(&proxy, "cloud.invalid", 443).await.unwrap();
        wire.write_all(b"hello").await.unwrap();
        let mut back = [0u8; 5];
        wire.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"hello");
        assert_eq!(asked.await.unwrap(), "cloud.invalid:443", "{kind}");
    }
}

#[tokio::test]
async fn a_proxy_that_refuses_or_babbles_is_an_error() {
    let answers: [(&str, Vec<u8>); 6] = [
        ("socks5", vec![5, 0xff]),
        ("socks5", vec![5, 0, 5, 1, 0, 1]),
        ("socks5", vec![5, 0, 5, 0, 0, 9]),
        ("socks4", vec![0, 0x5b, 0, 0, 0, 0, 0, 0]),
        ("http", b"HTTP/1.1 407 Login\r\n\r\n".to_vec()),
        ("http", vec![b'x'; PROXY_ANSWER + 10]),
    ];
    for (kind, answer) in answers {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let _ = tcp.write_all(&answer).await;
            let mut rest = Vec::new();
            let _ = tcp.read_to_end(&mut rest).await;
        });
        let proxy = format!("{kind}://127.0.0.1:{port}");
        let tried = tokio::time::timeout(
            Duration::from_secs(5),
            dial_through(&proxy, "cloud.invalid", 443),
        )
        .await
        .expect("must not hang");
        assert!(tried.is_err(), "{kind}");
        task.abort();
    }
    assert!(dial_through("ftp://127.0.0.1:1", "a.invalid", 1)
        .await
        .is_err());
}

#[test]
fn lists_adapters_without_loopback() {
    for a in adapters() {
        let ip: std::net::IpAddr = a.ip.parse().unwrap();
        assert!(!ip.is_loopback());
        assert!(!a.name.is_empty());
    }
}

#[test]
fn builds_a_standard_query() {
    let q = encode_query(0x1234, "github.com", 1).unwrap();
    assert_eq!(&q[..4], &[0x12, 0x34, 0x01, 0x00]);
    assert_eq!(&q[12..], b"\x06github\x03com\x00\x00\x01\x00\x01");
    assert!(encode_query(1, "a..b", 1).is_err());
}

#[test]
fn reads_addresses_and_follows_name_pointers() {
    let mut m = vec![0x12, 0x34, 0x81, 0x80, 0, 1, 0, 3, 0, 0, 0, 0];
    m.extend_from_slice(b"\x03www\x07example\x03com\x00\x00\x01\x00\x01");
    m.extend_from_slice(&[0xC0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xC0, 16]);
    m.extend_from_slice(&[0xC0, 16, 0, 1, 0, 1, 0, 0, 1, 0, 0, 4, 93, 184, 216, 34]);
    m.extend_from_slice(&[0xC0, 16, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4, 1, 2, 3, 4]);
    assert_eq!(
        decode_answer(&m, 0x1234),
        Some(Answer::Found(
            vec![IpAddr::from([93, 184, 216, 34]), IpAddr::from([1, 2, 3, 4])],
            MIN_TTL
        ))
    );
    assert_eq!(decode_answer(&m, 0x9999), None);
    let mut missing = m[..12].to_vec();
    missing[3] = 0x83;
    assert_eq!(decode_answer(&missing, 0x1234), Some(Answer::Missing));
    assert_eq!(decode_answer(&m[..40], 0x1234), None);
}

#[test]
fn parses_server_lists() {
    assert_eq!(
        parse_servers("1.1.1.1, 1.0.0.1;1.1.1.1 [2606:4700:4700::1111] nope"),
        vec![
            "1.1.1.1".parse::<IpAddr>().unwrap(),
            "1.0.0.1".parse().unwrap(),
            "2606:4700:4700::1111".parse().unwrap()
        ]
    );
    assert_eq!(preset_servers("google").unwrap().len(), 2);
    assert!(preset_servers("nope").is_none());
}

#[tokio::test]
#[ignore = "needs network access"]
async fn net_resolves_through_public_dns() {
    let servers = preset_servers("cloudflare").unwrap();
    let addrs = lookup("github.com", &servers).await.unwrap();
    println!("{addrs:?}");
    assert!(!addrs.is_empty());
    let results = test_dns(vec![DnsTestTarget {
        id: "cloudflare".into(),
        servers: "1.1.1.1 1.0.0.1".into(),
    }])
    .await;
    println!("{:?} ms", results[0].ms);
    assert!(results[0].ms.is_some());
}
