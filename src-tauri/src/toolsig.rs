use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use num_bigint::BigUint;
use sha2::Digest;

const YTDLP_KEY: &str = include_str!("../keys/yt-dlp.asc");
const YTDLP_FINGERPRINT: &str = "ac0cbbe6848d6a873464af4e57cf65933b5a7581";
const FFMPEG_LIST_CONTEXT: &[u8] = b"multron-ffmpeg-builds\n";
const FFMPEG_LIST_KEY: &str = include_str!("../ffmpeg-list-key.pub");

pub fn ffmpeg_list_key() -> Result<[u8; 32]> {
    base64::engine::general_purpose::STANDARD
        .decode(FFMPEG_LIST_KEY.trim())
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| anyhow!("the pinned FFmpeg list key is invalid"))
}

struct RsaKey {
    n: BigUint,
    e: BigUint,
    size: usize,
    fingerprint: [u8; 20],
}

fn dearmor(text: &str) -> Result<Vec<u8>> {
    let mut inside = false;
    let mut body = String::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("-----BEGIN PGP") {
            inside = true;
            continue;
        }
        if line.starts_with("-----END PGP") {
            break;
        }
        if !inside || line.is_empty() || line.contains(": ") || line.starts_with('=') {
            continue;
        }
        body.push_str(line);
    }
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .context("the OpenPGP key is not valid base64")
}

fn packet(data: &[u8]) -> Result<(u8, &[u8], &[u8])> {
    let first = *data.first().ok_or_else(|| anyhow!("empty OpenPGP data"))?;
    if first & 0x80 == 0 {
        bail!("not an OpenPGP packet");
    }
    let (tag, header, len) = if first & 0x40 != 0 {
        let tag = first & 0x3f;
        let l0 = *data.get(1).ok_or_else(|| anyhow!("short OpenPGP packet"))? as usize;
        if l0 < 192 {
            (tag, 2, l0)
        } else if l0 < 224 {
            let l1 = *data.get(2).ok_or_else(|| anyhow!("short OpenPGP packet"))? as usize;
            (tag, 3, ((l0 - 192) << 8) + l1 + 192)
        } else if l0 == 255 {
            let b = data
                .get(2..6)
                .ok_or_else(|| anyhow!("short OpenPGP packet"))?;
            (
                tag,
                6,
                u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize,
            )
        } else {
            bail!("partial OpenPGP packets are not supported");
        }
    } else {
        let tag = (first >> 2) & 0x0f;
        match first & 3 {
            0 => (
                tag,
                2,
                *data.get(1).ok_or_else(|| anyhow!("short OpenPGP packet"))? as usize,
            ),
            1 => {
                let b = data
                    .get(1..3)
                    .ok_or_else(|| anyhow!("short OpenPGP packet"))?;
                (tag, 3, u16::from_be_bytes([b[0], b[1]]) as usize)
            }
            2 => {
                let b = data
                    .get(1..5)
                    .ok_or_else(|| anyhow!("short OpenPGP packet"))?;
                (
                    tag,
                    5,
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize,
                )
            }
            _ => bail!("OpenPGP packets of unknown length are not supported"),
        }
    };
    let body = data
        .get(header..header + len)
        .ok_or_else(|| anyhow!("truncated OpenPGP packet"))?;
    Ok((tag, body, &data[header + len..]))
}

fn mpi(data: &[u8]) -> Result<(BigUint, &[u8])> {
    let b = data
        .get(0..2)
        .ok_or_else(|| anyhow!("short OpenPGP number"))?;
    let bytes = (u16::from_be_bytes([b[0], b[1]]) as usize).div_ceil(8);
    let value = data
        .get(2..2 + bytes)
        .ok_or_else(|| anyhow!("truncated OpenPGP number"))?;
    Ok((BigUint::from_bytes_be(value), &data[2 + bytes..]))
}

fn rsa_key(armored: &str) -> Result<RsaKey> {
    let data = dearmor(armored)?;
    let (tag, body, _) = packet(&data)?;
    if tag != 6 || body.first() != Some(&4) || body.get(5) != Some(&1) {
        bail!("the pinned key is not a version 4 RSA key");
    }
    let (n, rest) = mpi(&body[6..])?;
    let (e, _) = mpi(rest)?;
    let mut hasher = sha1::Sha1::new();
    hasher.update([0x99, (body.len() >> 8) as u8, body.len() as u8]);
    hasher.update(body);
    let size = n.to_bytes_be().len();
    Ok(RsaKey {
        n,
        e,
        size,
        fingerprint: hasher.finalize().into(),
    })
}

fn digest_info(hash: u8) -> Option<&'static [u8]> {
    match hash {
        8 => Some(&[
            0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x01, 0x05, 0x00, 0x04, 0x20,
        ]),
        9 => Some(&[
            0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x02, 0x05, 0x00, 0x04, 0x30,
        ]),
        10 => Some(&[
            0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x03, 0x05, 0x00, 0x04, 0x40,
        ]),
        _ => None,
    }
}

fn issuer_matches(subpackets: &[u8], key: &RsaKey) -> bool {
    let mut rest = subpackets;
    while let Some(&l0) = rest.first() {
        let (len, skip) = if l0 < 192 {
            (l0 as usize, 1)
        } else if l0 < 255 {
            match rest.get(1) {
                Some(&l1) => ((((l0 as usize) - 192) << 8) + l1 as usize + 192, 2),
                None => return false,
            }
        } else {
            match rest.get(1..5) {
                Some(b) => (u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize, 5),
                None => return false,
            }
        };
        let Some(sub) = rest.get(skip..skip + len) else {
            return false;
        };
        match sub.first().map(|t| t & 0x7f) {
            Some(33) if sub.get(2..) == Some(&key.fingerprint[..]) => return true,
            Some(16) if sub.get(1..) == Some(&key.fingerprint[12..]) => return true,
            _ => {}
        }
        rest = &rest[skip + len..];
    }
    false
}

fn verify_detached(key: &RsaKey, data: &[u8], signature: &[u8]) -> Result<()> {
    let (tag, body, _) = packet(signature)?;
    if tag != 2 {
        bail!("the signature file holds no OpenPGP signature");
    }
    let header = body
        .get(0..6)
        .ok_or_else(|| anyhow!("short OpenPGP signature"))?;
    if header[0] != 4 || header[1] != 0 || header[2] != 1 {
        bail!("only version 4 RSA signatures of binary files are supported");
    }
    let hash = header[3];
    let hashed_len = u16::from_be_bytes([header[4], header[5]]) as usize;
    let hashed = body
        .get(6..6 + hashed_len)
        .ok_or_else(|| anyhow!("truncated OpenPGP signature"))?;
    let after = &body[6 + hashed_len..];
    let ul = after
        .get(0..2)
        .ok_or_else(|| anyhow!("truncated OpenPGP signature"))?;
    let unhashed_len = u16::from_be_bytes([ul[0], ul[1]]) as usize;
    let unhashed = after
        .get(2..2 + unhashed_len)
        .ok_or_else(|| anyhow!("truncated OpenPGP signature"))?;
    let rest = &after[2 + unhashed_len..];
    let left16 = rest
        .get(0..2)
        .ok_or_else(|| anyhow!("truncated OpenPGP signature"))?;
    let (s, _) = mpi(&rest[2..])?;
    if !issuer_matches(hashed, key) && !issuer_matches(unhashed, key) {
        bail!("the signature was made with another key");
    }
    let prefix = digest_info(hash).ok_or_else(|| anyhow!("unsupported signature hash"))?;
    let signed_part = &body[..6 + hashed_len];
    let trailer_len = (signed_part.len() as u32).to_be_bytes();
    let digest: Vec<u8> = match hash {
        8 => sha2::Sha256::new()
            .chain_update(data)
            .chain_update(signed_part)
            .chain_update([4, 0xff])
            .chain_update(trailer_len)
            .finalize()
            .to_vec(),
        9 => sha2::Sha384::new()
            .chain_update(data)
            .chain_update(signed_part)
            .chain_update([4, 0xff])
            .chain_update(trailer_len)
            .finalize()
            .to_vec(),
        _ => sha2::Sha512::new()
            .chain_update(data)
            .chain_update(signed_part)
            .chain_update([4, 0xff])
            .chain_update(trailer_len)
            .finalize()
            .to_vec(),
    };
    if digest[..2] != left16[..] {
        bail!("the signature does not match the file");
    }
    if s >= key.n {
        bail!("the signature is malformed");
    }
    let m = s.modpow(&key.e, &key.n).to_bytes_be();
    let mut expected = vec![0u8; key.size];
    let t_len = prefix.len() + digest.len();
    if key.size < t_len + 11 {
        bail!("the signing key is too small");
    }
    expected[1] = 1;
    for b in &mut expected[2..key.size - t_len - 1] {
        *b = 0xff;
    }
    expected[key.size - t_len..key.size - digest.len()].copy_from_slice(prefix);
    expected[key.size - digest.len()..].copy_from_slice(&digest);
    let mut padded = vec![0u8; key.size.saturating_sub(m.len())];
    padded.extend_from_slice(&m);
    if padded != expected {
        bail!("the signature does not match the file");
    }
    Ok(())
}

pub fn verify_ytdlp_sums(sums: &[u8], signature: &[u8]) -> Result<()> {
    let key = rsa_key(YTDLP_KEY)?;
    if hex::encode(key.fingerprint) != YTDLP_FINGERPRINT {
        bail!("the pinned yt-dlp key is damaged");
    }
    verify_detached(&key, sums, signature)
}

pub fn verify_ffmpeg_list(list: &[u8], signature: &str, key: &[u8; 32]) -> Result<()> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let key = VerifyingKey::from_bytes(key).map_err(|_| anyhow!("the pinned key is invalid"))?;
    let signature = base64::engine::general_purpose::STANDARD
        .decode(signature.trim())
        .ok()
        .and_then(|b| Signature::from_slice(&b).ok())
        .ok_or_else(|| anyhow!("the FFmpeg list signature is malformed"))?;
    let mut message = FFMPEG_LIST_CONTEXT.to_vec();
    message.extend_from_slice(list);
    key.verify_strict(&message, &signature)
        .map_err(|_| anyhow!("the FFmpeg list is not signed by Multron Download Manager"))
}

pub fn checksum_in(text: &str, name: Option<&str>) -> Option<String> {
    let is_hash = |w: &str| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit());
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(hash) = words.iter().find(|w| is_hash(w)) else {
            continue;
        };
        let named = match name {
            None => true,
            Some(n) => words
                .iter()
                .any(|w| w.trim_start_matches('*').rsplit(['/', '\\']).next() == Some(n)),
        };
        if named {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &[u8] = include_bytes!("../tests/fixtures/toolsig/SHA2-256SUMS");
    const SIG: &[u8] = include_bytes!("../tests/fixtures/toolsig/SHA2-256SUMS.sig");

    #[test]
    fn the_pinned_ytdlp_key_has_the_published_fingerprint() {
        assert_eq!(
            hex::encode(rsa_key(YTDLP_KEY).unwrap().fingerprint),
            YTDLP_FINGERPRINT
        );
    }

    #[test]
    fn accepts_a_real_ytdlp_signature() {
        verify_ytdlp_sums(SUMS, SIG).unwrap();
    }

    #[test]
    fn refuses_a_changed_checksum_list() {
        let mut changed = SUMS.to_vec();
        changed[10] ^= 1;
        assert!(verify_ytdlp_sums(&changed, SIG).is_err());
    }

    #[test]
    fn refuses_a_damaged_signature() {
        let mut damaged = SIG.to_vec();
        let last = damaged.len() - 5;
        damaged[last] ^= 0x40;
        assert!(verify_ytdlp_sums(SUMS, &damaged).is_err());
        assert!(verify_ytdlp_sums(SUMS, b"").is_err());
        assert!(verify_ytdlp_sums(SUMS, &SIG[..40]).is_err());
    }

    #[test]
    fn accepts_a_list_signed_with_the_ffmpeg_list_key() {
        let list = include_bytes!("../tests/fixtures/toolsig/ffmpeg-builds.json");
        let sig = include_str!("../tests/fixtures/toolsig/ffmpeg-builds.json.sig");
        let key = ffmpeg_list_key().unwrap();
        verify_ffmpeg_list(list, sig, &key).unwrap();
        let mut changed = list.to_vec();
        changed[20] ^= 1;
        assert!(verify_ffmpeg_list(&changed, sig, &key).is_err());
    }

    #[test]
    fn checks_the_ffmpeg_list_signature() {
        use ed25519_dalek::{Signer, SigningKey};
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let key = signing.verifying_key().to_bytes();
        let list = br#"{"serial":1}"#;
        let mut message = FFMPEG_LIST_CONTEXT.to_vec();
        message.extend_from_slice(list);
        let sig =
            base64::engine::general_purpose::STANDARD.encode(signing.sign(&message).to_bytes());
        verify_ffmpeg_list(list, &sig, &key).unwrap();
        assert!(verify_ffmpeg_list(br#"{"serial":2}"#, &sig, &key).is_err());
        let plain = base64::engine::general_purpose::STANDARD.encode(signing.sign(list).to_bytes());
        assert!(verify_ffmpeg_list(list, &plain, &key).is_err());
    }

    #[test]
    fn reads_deno_checksum_files() {
        let windows = "\nAlgorithm : SHA256\nHash      : EFDEB5D780FABA02B4AF2DDDAAAE6B360C188F97F0E43774DF56E0240B7AEADE\nPath      : C:\\a\\deno\\deno\\target\\release\\deno-x86_64-pc-windows-msvc.zip\n";
        assert_eq!(
            checksum_in(windows, None).as_deref(),
            Some("efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade")
        );
        let unix = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  deno-aarch64-apple-darwin.zip\n";
        assert_eq!(
            checksum_in(unix, Some("deno-aarch64-apple-darwin.zip")).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(checksum_in("no hash here", None), None);
    }
}
