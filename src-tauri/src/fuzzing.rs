use crate::remote_archive::{self, MemSource};
use url::Url;

pub fn archive(data: &[u8]) {
    if let Ok((_, entries, _)) = remote_archive::list(&MemSource(data.to_vec())) {
        for e in entries {
            assert!(!e.path.starts_with('/'), "absolute path {:?}", e.path);
            assert!(
                !e.path.split('/').any(|p| p == ".." || p == "."),
                "path leaves the folder: {:?}",
                e.path
            );
            assert!(!e.path.contains('\\'), "backslash in {:?}", e.path);
        }
    }
}

pub fn torrent(data: &[u8]) {
    let _ = crate::trackers::read_metainfo(data);
    crate::torrent::read_web_sources(data);
}

pub fn network(data: &[u8]) {
    librqbit::read_untrusted(data);
    librqbit_tracker_comms::read_untrusted(data);
    let text = String::from_utf8_lossy(data);
    if let Ok(a) = crate::tracker_server::parse_announce(&text) {
        assert_ne!(a.port, 0);
    }
    let _ = crate::trackers::magnet_info_hash(&text);
    let _ = crate::trackers::magnet_trackers(&text);
    let _ = crate::trackers::magnet_web_sources(&text);
    let _ = crate::trackers::parse_list(&text);
    let _ = crate::trackers::parse_web_seeds(&[text.into_owned()]);
}

pub fn names(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let name = crate::util::sanitize_filename(&text);
    assert!(!name.is_empty());
    assert!(
        name.len() <= 240 && name.chars().count() <= 200,
        "{} bytes",
        name.len()
    );
    assert!(
        !name.contains(['/', '\\']) && !name.chars().any(char::is_control),
        "{name:?}"
    );
    assert!(name != "." && name != "..");
    if let Some(found) = crate::util::filename_from_disposition(&text) {
        let _ = crate::util::sanitize_filename(&found);
    }
    let _ = crate::util::filename_from_url(&text);
    let _ = crate::util::split_ext(&text);
    let _ = crate::unpack::volume(&text);
    let _ = crate::remote_archive::clean_path(&text);
}

pub fn text(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        let _ = crate::ipfilter::parse_line(line);
    }
    let _ = crate::i18n::parse(&text);
    let _ = crate::clicknload::decrypt(&text, [7; 16]);
    let _ = crate::clicknload::key_from_jk(&text);
}

pub fn signatures(data: &[u8]) {
    let (signed, signature) = data.split_at(data.len() / 2);
    let _ = crate::toolsig::verify_ytdlp_sums(signed, signature);
    let text = String::from_utf8_lossy(signature);
    let _ = crate::toolsig::verify_ffmpeg_list(signed, &text, &[7; 32]);
    let _ = crate::toolsig::checksum_in(&text, Some("yt-dlp.exe"));
    let _ = crate::toolsig::checksum_in(&text, None);
}

pub fn pages(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let page = Url::parse("https://example.org/dir/page.html").unwrap();
    let _ = crate::rss::parse(&text);
    let _ = crate::search::parse_feed("fuzz", &text);
    let _ = crate::crawl::extract(&page, &text);
    let _ = crate::feeds::feeds_in_page(&page, &text);
    let _ = crate::crawl::decode_entities(&text);
    crate::measure::read_untrusted(&text);
}
