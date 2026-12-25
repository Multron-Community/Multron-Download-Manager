const USUAL: [(&str, &str); 32] = [
    ("application/gzip", "gz"),
    ("application/java-archive", "jar"),
    ("application/javascript", "js"),
    ("application/msword", "doc"),
    ("application/pgp-signature", "asc"),
    ("application/postscript", "ps"),
    ("application/vnd.android.package-archive", "apk"),
    ("application/vnd.ms-excel", "xls"),
    ("application/vnd.ms-powerpoint", "ppt"),
    ("application/x-bzip2", "bz2"),
    ("application/x-debian-package", "deb"),
    ("application/x-gzip", "gz"),
    ("application/x-iso9660-image", "iso"),
    ("application/x-mobipocket-ebook", "mobi"),
    ("application/x-msdos-program", "exe"),
    ("application/x-msdownload", "exe"),
    ("application/xml", "xml"),
    ("audio/mp4", "m4a"),
    ("audio/mpeg", "mp3"),
    ("audio/ogg", "ogg"),
    ("image/jpeg", "jpg"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tif"),
    ("text/html", "html"),
    ("text/javascript", "js"),
    ("text/markdown", "md"),
    ("text/plain", "txt"),
    ("text/xml", "xml"),
    ("video/mpeg", "mpg"),
    ("video/quicktime", "mov"),
    ("video/x-matroska", "mkv"),
    ("video/x-ms-wmv", "wmv"),
];

pub fn ending_for(content_type: &str) -> Option<&'static str> {
    let kind = content_type.split(';').next()?.trim().to_ascii_lowercase();
    if let Some((_, ending)) = USUAL.iter().find(|(k, _)| *k == kind) {
        return Some(ending);
    }
    match mime_guess::get_mime_extensions_str(&kind)? {
        [only] => Some(only),
        [first, ..] if !kind.starts_with("application/") => Some(first),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_without_an_ending_gets_the_usual_one_or_none() {
        for (kind, ending) in [
            ("application/octet-stream", None),
            ("binary/octet-stream", None),
            ("application/x-msdownload", Some("exe")),
            ("text/plain; charset=utf-8", Some("txt")),
            ("IMAGE/JPEG", Some("jpg")),
            ("video/x-matroska", Some("mkv")),
            ("audio/mpeg", Some("mp3")),
            ("application/pdf", Some("pdf")),
            ("application/zip", Some("zip")),
            ("image/png", Some("png")),
            ("video/mp4", Some("mp4")),
            ("text/html", Some("html")),
            ("nonsense", None),
            ("", None),
        ] {
            assert_eq!(ending_for(kind), ending, "{kind}");
        }
    }

    #[test]
    fn the_usual_endings_are_known_for_their_kind() {
        for (kind, ending) in USUAL {
            let known = mime_guess::from_ext(ending);
            assert!(
                known.iter().next().is_some(),
                "{ending} of {kind} is no ending"
            );
        }
        assert!(USUAL.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
