use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::str::FromStr;

use anyhow::{bail, Context, Result};
use serde::Serialize;

const LARGEST: u64 = 512 * 1024 * 1024;
const STILL_ALLOWED: u32 = 128;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct FilterStatus {
    pub rules: usize,
    pub loaded_at: Option<i64>,
    pub error: Option<String>,
}

pub async fn build(
    client: &reqwest::Client,
    sources: &[String],
    manual: &str,
    out: &Path,
) -> Result<usize> {
    let mut lines: Vec<String> = Vec::new();
    for src in sources.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let raw = if src.starts_with("http://") || src.starts_with("https://") {
            client
                .get(src)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?
                .to_vec()
        } else {
            crate::util::read_chosen(src.trim_start_matches("file://"), LARGEST)
                .with_context(|| format!("could not read {src}"))?
        };
        let text = tokio::task::spawn_blocking(move || decode(raw)).await??;
        let before = lines.len();
        append_ranges(&text, &mut lines);
        if lines.len() == before {
            bail!("no IP ranges found in {src}");
        }
    }
    append_ranges(manual, &mut lines);
    if let Some(parent) = out.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let (out, rules) = (out.to_path_buf(), lines.len());
    tokio::task::spawn_blocking(move || {
        crate::util::write_safely(&out, lines.join("\n").as_bytes())
    })
    .await??;
    Ok(rules)
}

fn decode(raw: Vec<u8>) -> Result<String> {
    if raw.starts_with(&[0x1f, 0x8b]) {
        let mut text = Vec::new();
        unpack(flate2::read::MultiGzDecoder::new(&raw[..]), &mut text)?;
        return Ok(String::from_utf8_lossy(&text).into_owned());
    }
    if raw.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(raw))?;
        let mut text = Vec::new();
        for i in 0..zip.len() {
            let entry = zip.by_index(i)?;
            if entry.is_file() {
                unpack(entry, &mut text)?;
                text.push(b'\n');
            }
        }
        return Ok(String::from_utf8_lossy(&text).into_owned());
    }
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

fn unpack(from: impl Read, text: &mut Vec<u8>) -> Result<()> {
    from.take(LARGEST + 1).read_to_end(text)?;
    if text.len() as u64 > LARGEST {
        bail!("the list is too large");
    }
    Ok(())
}

fn append_ranges(text: &str, out: &mut Vec<String>) {
    for line in text.lines() {
        if let Some((a, b)) = parse_line(line) {
            out.push(format!("mdm:{a}-{b}"));
        }
    }
}

fn parse_ip(s: &str) -> Option<IpAddr> {
    let s = s.trim();
    if let Ok(ip) = IpAddr::from_str(s) {
        return Some(ip);
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() == 4 {
        let mut o = [0u8; 4];
        for (i, p) in parts.iter().enumerate() {
            o[i] = p.parse().ok()?;
        }
        return Some(IpAddr::V4(Ipv4Addr::from(o)));
    }
    None
}

pub fn parse_line(line: &str) -> Option<(IpAddr, IpAddr)> {
    let mut line = line.trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with("//") {
        return None;
    }
    for mark in [" ;", "	;", " #", "	#"] {
        if let Some(i) = line.find(mark) {
            line = line[..i].trim_end();
        }
    }
    if line.contains(',') {
        let mut fields = line.split(',');
        if let Some(found) = fields.next().and_then(parse_core) {
            let level = fields.next().and_then(|f| f.trim().parse::<u32>().ok());
            return level.is_none_or(|l| l < STILL_ALLOWED).then_some(found);
        }
    }
    parse_core(line)
}

fn parse_core(core: &str) -> Option<(IpAddr, IpAddr)> {
    let core = core.trim();
    if let Some(dash) = core.rfind('-') {
        let (left, right) = (&core[..dash], &core[dash + 1..]);
        let end = parse_ip(right)?;
        let start = parse_ip(left).or_else(|| {
            left.char_indices()
                .filter(|(_, c)| *c == ':')
                .find_map(|(i, _)| parse_ip(&left[i + 1..]))
        })?;
        return (start.is_ipv4() == end.is_ipv4() && start <= end).then_some((start, end));
    }
    if let Some((addr, len)) = core.split_once('/') {
        let len: u32 = len.trim().parse().ok()?;
        return match parse_ip(addr)? {
            IpAddr::V4(a) if len <= 32 => {
                let mask = if len == 0 { 0 } else { u32::MAX << (32 - len) };
                let start = a.to_bits() & mask;
                Some((
                    IpAddr::V4(Ipv4Addr::from_bits(start)),
                    IpAddr::V4(Ipv4Addr::from_bits(start | !mask)),
                ))
            }
            IpAddr::V6(a) if len <= 128 => {
                let mask = if len == 0 {
                    0
                } else {
                    u128::MAX << (128 - len)
                };
                let start = a.to_bits() & mask;
                Some((
                    IpAddr::V6(Ipv6Addr::from_bits(start)),
                    IpAddr::V6(Ipv6Addr::from_bits(start | !mask)),
                ))
            }
            _ => None,
        };
    }
    let ip = parse_ip(core)?;
    Some((ip, ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Option<(String, String)> {
        parse_line(s).map(|(a, b)| (a.to_string(), b.to_string()))
    }

    #[test]
    fn skips_comments_after_a_range() {
        assert_eq!(
            r("1.10.16.0/20 ; SBL256894"),
            Some(("1.10.16.0".into(), "1.10.31.255".into()))
        );
        assert_eq!(
            r("5.6.7.8 # bad peer"),
            Some(("5.6.7.8".into(), "5.6.7.8".into()))
        );
        assert_eq!(r("; Spamhaus DROP List"), None);
        assert_eq!(
            r("MEGAEGG (Energia Communications, Inc.):1.0.64.0-1.0.127.255"),
            Some(("1.0.64.0".into(), "1.0.127.255".into()))
        );
    }

    #[test]
    fn formats() {
        assert_eq!(
            r("001.002.004.000 - 001.002.004.255 , 000 , Bad"),
            Some(("1.2.4.0".into(), "1.2.4.255".into()))
        );
        assert_eq!(
            r("Some org: inc:10.0.0.0-10.0.0.255"),
            Some(("10.0.0.0".into(), "10.0.0.255".into()))
        );
        assert_eq!(
            r("192.168.0.0/16"),
            Some(("192.168.0.0".into(), "192.168.255.255".into()))
        );
        assert_eq!(r("8.8.8.8"), Some(("8.8.8.8".into(), "8.8.8.8".into())));
        assert_eq!(
            r("v6:2001:db8::1-2001:db8::ff"),
            Some(("2001:db8::1".into(), "2001:db8::ff".into()))
        );
        assert_eq!(r("# comment"), None);
    }

    #[test]
    fn a_range_that_is_allowed_or_backwards_blocks_nobody() {
        assert_eq!(r("1.2.4.0 - 1.2.4.255 , 200 , Allowed"), None);
        assert_eq!(r("9.9.9.9-1.1.1.1"), None);
        assert!(r("1.2.4.0 - 1.2.4.255 , 127 , Blocked").is_some());
        assert!(r("1.2.4.0 - 1.2.4.255 , Some name").is_some());
    }

    #[test]
    fn a_packed_list_may_have_letters_of_any_kind_and_several_parts() {
        use std::io::Write;
        let pack = |text: &[u8]| {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gz.write_all(text).unwrap();
            gz.finish().unwrap()
        };
        let mut both = pack(b"Caf\xe9:1.1.1.0-1.1.1.255\n");
        both.extend(pack(b"B\xfcro:2.2.2.0-2.2.2.255\n"));
        let mut found = Vec::new();
        append_ranges(&decode(both).unwrap(), &mut found);
        assert_eq!(found, ["mdm:1.1.1.0-1.1.1.255", "mdm:2.2.2.0-2.2.2.255"]);
        assert!(decode(b"\x1f\x8bbroken".to_vec()).is_err());
        assert!(decode(b"PKbroken".to_vec()).is_err());
    }

    #[test]
    fn a_list_that_unpacks_without_end_is_refused() {
        let mut text = Vec::new();
        assert!(unpack(std::io::repeat(b'1'), &mut text).is_err());
    }
}
