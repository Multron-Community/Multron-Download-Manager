use super::*;

pub(super) const STREAM_EXTS: &[&str] = &[
    "tar", "tgz", "tbz", "tbz2", "txz", "tzst", "tlz", "gz", "bz2", "xz", "zst", "lz",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Codec {
    Plain,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    Lzip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Zip,
    SevenZip,
    Rar,
    Tar(Codec),
    Stream(Codec),
}

pub(super) fn codec_of(head: &[u8]) -> Option<Codec> {
    if head.starts_with(&[0x1f, 0x8b]) {
        Some(Codec::Gzip)
    } else if head.starts_with(b"BZh") {
        Some(Codec::Bzip2)
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        Some(Codec::Xz)
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some(Codec::Zstd)
    } else if head.starts_with(b"LZIP") {
        Some(Codec::Lzip)
    } else {
        None
    }
}

pub(super) fn is_tar(block: &[u8]) -> bool {
    block.len() >= 262 && &block[257..262] == b"ustar"
}

pub(super) fn decoder<'a>(codec: Codec, input: Box<dyn Read + 'a>) -> Result<Box<dyn Read + 'a>> {
    Ok(match codec {
        Codec::Plain => input,
        Codec::Gzip => Box::new(flate2::read::MultiGzDecoder::new(input)),
        Codec::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(input)),
        Codec::Xz => Box::new(lzma_rust2::XzReader::new(input, true)),
        Codec::Lzip => Box::new(lzma_rust2::LzipReader::new(input)),
        Codec::Zstd => Box::new(
            ruzstd::decoding::StreamingDecoder::new(input)
                .map_err(|e| anyhow!("the zstd stream is damaged: {e}"))?,
        ),
    })
}

pub(super) fn read_head(mut r: impl Read, len: usize) -> Vec<u8> {
    let mut head = vec![0u8; len];
    let mut got = 0;
    while got < len {
        match r.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    head.truncate(got);
    head
}

pub(super) fn detect(path: &Path) -> Result<Format> {
    let head = read_head(File::open(path)?, 512);
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(Format::Zip);
    }
    if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return Ok(Format::SevenZip);
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return Ok(Format::Rar);
    }
    if is_tar(&head) {
        return Ok(Format::Tar(Codec::Plain));
    }
    let Some(codec) = codec_of(&head) else {
        bail!("this file is not an archive format Multron Download Manager can extract");
    };
    let inner = decoder(codec, Box::new(File::open(path)?))
        .map(|d| read_head(d, 512))
        .unwrap_or_default();
    Ok(if is_tar(&inner) {
        Format::Tar(codec)
    } else {
        Format::Stream(codec)
    })
}

pub(super) fn stream_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let lower = name.to_ascii_lowercase();
    for (ext, keep) in [
        (".tgz", ".tar"),
        (".tbz2", ".tar"),
        (".tbz", ".tar"),
        (".txz", ".tar"),
        (".tzst", ".tar"),
        (".tlz", ".tar"),
        (".gz", ""),
        (".bz2", ""),
        (".xz", ""),
        (".zst", ""),
        (".lz", ""),
    ] {
        if lower.ends_with(ext) && lower.len() > ext.len() {
            return format!("{}{keep}", &name[..name.len() - ext.len()]);
        }
    }
    format!("{name}.out")
}
