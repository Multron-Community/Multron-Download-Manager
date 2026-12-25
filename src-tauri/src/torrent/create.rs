use super::*;

pub struct CreatedTorrent {
    pub bytes: Bytes,
    pub info_hash: String,
    pub name: String,
}

pub async fn create_torrent_file(
    path: &Path,
    trackers: Vec<String>,
    piece_kib: Option<u32>,
) -> Result<CreatedTorrent> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || build_torrent(&path, &trackers, piece_kib)).await?
}

pub(super) struct SourceFile {
    pub(super) path: PathBuf,
    pub(super) parts: Vec<String>,
    pub(super) len: u64,
}

pub(super) fn utf8_name(p: &Path, part: &std::ffi::OsStr) -> Result<String> {
    part.to_str().map(String::from).ok_or_else(|| {
        anyhow!(
            "{} has a name that is not valid UTF-8, which a torrent cannot hold",
            p.display()
        )
    })
}

pub(super) fn collect_files(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("could not read the folder {}", dir.display()))?
        .collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let kind = e.file_type()?;
        let path = e.path();
        if kind.is_dir() {
            collect_files(root, &path, out)?;
        } else if kind.is_file() {
            let parts = path
                .strip_prefix(root)?
                .components()
                .map(|c| utf8_name(&path, c.as_os_str()))
                .collect::<Result<Vec<_>>>()?;
            let len = e.metadata()?.len();
            out.push(SourceFile { path, parts, len });
        }
    }
    Ok(())
}

pub(super) fn auto_piece_length(total: u64) -> u64 {
    (total / 1500)
        .next_power_of_two()
        .clamp(256 * 1024, 16 * 1024 * 1024)
}

pub(super) fn piece_hashes(files: &[SourceFile], piece_len: u64) -> Result<Vec<u8>> {
    use sha1::Digest;
    use std::io::Read;
    let mut pieces = Vec::new();
    let mut hasher = sha1::Sha1::new();
    let mut filled = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    for f in files {
        let mut file = std::fs::File::open(&f.path)
            .with_context(|| format!("could not open {}", f.path.display()))?;
        let mut left = f.len;
        while left > 0 {
            let want = (buf.len() as u64).min(left).min(piece_len - filled) as usize;
            file.read_exact(&mut buf[..want]).with_context(|| {
                format!("{} changed while the torrent was made", f.path.display())
            })?;
            hasher.update(&buf[..want]);
            filled += want as u64;
            left -= want as u64;
            if filled == piece_len {
                pieces.extend_from_slice(&hasher.finalize_reset());
                filled = 0;
            }
        }
    }
    if filled > 0 {
        pieces.extend_from_slice(&hasher.finalize());
    }
    Ok(pieces)
}

pub(super) fn bencode_bytes(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(b.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(b);
}

pub(super) fn bencode_int(out: &mut Vec<u8>, v: u64) {
    out.push(b'i');
    out.extend_from_slice(v.to_string().as_bytes());
    out.push(b'e');
}

pub(super) fn build_torrent(
    path: &Path,
    trackers: &[String],
    piece_kib: Option<u32>,
) -> Result<CreatedTorrent> {
    use sha1::Digest;
    let meta =
        std::fs::metadata(path).with_context(|| format!("{} does not exist", path.display()))?;
    let name = utf8_name(
        path,
        path.file_name()
            .ok_or_else(|| anyhow!("{} has no name", path.display()))?,
    )?;
    let single = !meta.is_dir();
    let mut files = Vec::new();
    if single {
        files.push(SourceFile {
            path: path.to_path_buf(),
            parts: Vec::new(),
            len: meta.len(),
        });
    } else {
        collect_files(path, path, &mut files)?;
    }
    let total: u64 = files.iter().map(|f| f.len).sum();
    if total == 0 {
        bail!(
            "there is nothing to share in {}: it has no data",
            path.display()
        );
    }
    let piece_len = piece_kib
        .filter(|k| *k > 0)
        .map(|k| k as u64 * 1024)
        .unwrap_or_else(|| auto_piece_length(total));
    let pieces = piece_hashes(&files, piece_len)?;

    let mut info = vec![b'd'];
    if single {
        bencode_bytes(&mut info, b"length");
        bencode_int(&mut info, total);
    } else {
        bencode_bytes(&mut info, b"files");
        info.push(b'l');
        for f in &files {
            info.push(b'd');
            bencode_bytes(&mut info, b"length");
            bencode_int(&mut info, f.len);
            bencode_bytes(&mut info, b"path");
            info.push(b'l');
            for part in &f.parts {
                bencode_bytes(&mut info, part.as_bytes());
            }
            info.extend_from_slice(b"ee");
        }
        info.push(b'e');
    }
    bencode_bytes(&mut info, b"name");
    bencode_bytes(&mut info, name.as_bytes());
    bencode_bytes(&mut info, b"piece length");
    bencode_int(&mut info, piece_len);
    bencode_bytes(&mut info, b"pieces");
    bencode_bytes(&mut info, &pieces);
    info.push(b'e');
    let info_hash = hex::encode(sha1::Sha1::digest(&info));

    let trackers: Vec<&str> = trackers
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = vec![b'd'];
    if let Some(first) = trackers.first() {
        bencode_bytes(&mut out, b"announce");
        bencode_bytes(&mut out, first.as_bytes());
        bencode_bytes(&mut out, b"announce-list");
        out.push(b'l');
        for t in &trackers {
            out.push(b'l');
            bencode_bytes(&mut out, t.as_bytes());
            out.push(b'e');
        }
        out.push(b'e');
    }
    bencode_bytes(&mut out, b"created by");
    bencode_bytes(
        &mut out,
        format!("Multron Download Manager {}", env!("CARGO_PKG_VERSION")).as_bytes(),
    );
    bencode_bytes(&mut out, b"creation date");
    bencode_int(&mut out, (now_ms() / 1000).max(0) as u64);
    bencode_bytes(&mut out, b"encoding");
    bencode_bytes(&mut out, b"UTF-8");
    bencode_bytes(&mut out, b"info");
    out.extend_from_slice(&info);
    out.push(b'e');
    Ok(CreatedTorrent {
        bytes: Bytes::from(out),
        info_hash,
        name,
    })
}
