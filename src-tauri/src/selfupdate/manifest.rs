use super::*;

pub(super) const UPDATE_PUBLIC_KEY: &str = include_str!("../../update-key.pub");
pub(super) const MANIFEST_APP: &str = "multron-download-manager";
pub const MANIFEST_NAME: &str = "update.json";
pub const SIGNATURE_NAME: &str = "update.json.sig";
pub(super) const TRUSTED_HOSTS: &[&str] = &["github.com", "api.github.com"];

pub(super) fn trusted_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str().is_some_and(|h| TRUSTED_HOSTS.contains(&h))
    })
}

pub(super) fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.contains("..")
}

pub(super) fn file_sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

pub struct Signed<'a> {
    pub manifest_url: &'a str,
    pub signature_url: &'a str,
    pub key: [u8; 32],
    pub current: &'a str,
}

#[derive(serde::Deserialize)]
pub(super) struct Manifest {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) files: std::collections::BTreeMap<String, String>,
}

pub fn pinned_key() -> Result<[u8; 32]> {
    #[cfg(debug_assertions)]
    if let Ok(key) = std::env::var("MULTRON_UPDATE_PUBKEY") {
        return decode_key(&key);
    }
    decode_key(UPDATE_PUBLIC_KEY)
}

pub(super) fn decode_key(text: &str) -> Result<[u8; 32]> {
    use base64::Engine as _;
    let text = text.trim();
    if text.is_empty() {
        bail!("update signing is not set up in this build");
    }
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| anyhow!("the pinned update key is invalid"))
}

pub(super) fn verify_manifest(
    manifest: &[u8],
    signature: &str,
    key: &[u8; 32],
    version: &str,
    current: &str,
) -> Result<Manifest> {
    use base64::Engine as _;
    use ed25519_dalek::{Signature, VerifyingKey};
    let key =
        VerifyingKey::from_bytes(key).map_err(|_| anyhow!("the pinned update key is invalid"))?;
    let signature = base64::engine::general_purpose::STANDARD
        .decode(signature.trim())
        .ok()
        .and_then(|b| Signature::from_slice(&b).ok())
        .ok_or_else(|| anyhow!("the update signature is malformed"))?;
    key.verify_strict(manifest, &signature).map_err(|_| {
        anyhow!("the update signature is not valid, so the update was not installed")
    })?;
    let m: Manifest =
        serde_json::from_slice(manifest).context("the signed update manifest is invalid")?;
    if m.name != MANIFEST_APP {
        bail!("the signed update manifest is for another app");
    }
    if m.version != version {
        bail!(
            "the signed update manifest is for version {}, not {version}",
            m.version
        );
    }
    let newer = match (
        semver::Version::parse(&m.version),
        semver::Version::parse(current),
    ) {
        (Ok(new), Ok(cur)) => new > cur,
        _ => false,
    };
    if !newer {
        bail!("refusing to install {} over {current}", m.version);
    }
    Ok(m)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
