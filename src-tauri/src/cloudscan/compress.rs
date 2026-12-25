use super::*;

pub(super) const CHUNK: usize = 256 * 1024;
pub(super) const COMPRESS_MIN: usize = 4096;
pub(super) const INCOMPRESSIBLE: &[&str] = &[
    "zip", "7z", "rar", "gz", "tgz", "bz2", "xz", "zst", "lz4", "cab", "msi", "jar", "apk", "docx",
    "xlsx", "pptx", "odt", "epub", "pdf", "jpg", "jpeg", "png", "gif", "webp", "mp3", "mp4", "mkv",
    "avi", "mov", "webm", "ogg", "flac", "m4a",
];
pub(super) const SMALLEST_CHUNK: usize = 16 * 1024;

pub(super) fn worth_compressing(path: &Path, len: usize) -> bool {
    len >= COMPRESS_MIN
        && !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| INCOMPRESSIBLE.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub(super) fn compress(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() / 2);
    let params = brotli::enc::BrotliEncoderParams {
        quality: 5,
        lgwin: 22,
        ..Default::default()
    };
    brotli::BrotliCompress(&mut &data[..], &mut out, &params).ok()?;
    (out.len() < data.len() - data.len() / 10).then_some(out)
}

pub(super) type Prepared = std::result::Result<(u64, String, Vec<u8>, bool), u64>;

pub(super) fn prepare(path: &Path, limit: u64, pack: bool) -> Result<Prepared> {
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let size = data.len() as u64;
    if size > limit {
        return Ok(Err(size));
    }
    let sha256 = hex::encode_upper(Sha256::digest(&data));
    if pack && worth_compressing(path, data.len()) {
        if let Some(packed) = compress(&data) {
            return Ok(Ok((size, sha256, packed, true)));
        }
    }
    Ok(Ok((size, sha256, data, false)))
}

pub(super) fn chunk_size(limit: u64) -> usize {
    if limit == 0 {
        CHUNK
    } else {
        usize::try_from(limit / 4)
            .unwrap_or(CHUNK)
            .clamp(SMALLEST_CHUNK, CHUNK)
    }
}
