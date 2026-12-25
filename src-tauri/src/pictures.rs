use std::time::Duration;

use anyhow::{bail, Result};
use tokio::sync::Semaphore;

const MAX_BYTES: usize = 6 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(20);

static AT_ONCE: Semaphore = Semaphore::const_new(6);

pub fn is_picture(data: &[u8]) -> bool {
    let starts = |magic: &[u8]| data.starts_with(magic);
    let brand = data.get(4..12).unwrap_or_default();
    starts(b"\x89PNG\r\n\x1a\n")
        || starts(b"\xff\xd8\xff")
        || starts(b"GIF87a")
        || starts(b"GIF89a")
        || starts(b"BM")
        || starts(b"\x00\x00\x01\x00")
        || (starts(b"RIFF") && data.get(8..12) == Some(b"WEBP"))
        || matches!(brand, b"ftypavif" | b"ftypavis")
}

pub async fn load(client: &reqwest::Client, url: &str, block_private: bool) -> Result<Vec<u8>> {
    let link = url::Url::parse(url.trim())?;
    if !matches!(link.scheme(), "http" | "https") {
        bail!("only pictures from the web are loaded");
    }
    if block_private && crate::util::leads_to_private_network(link.as_str()).await {
        bail!("links to your local network are blocked in Settings → Security");
    }
    let _turn = AT_ONCE.acquire().await?;
    tokio::time::timeout(PATIENCE, async {
        let reply = client.get(link).send().await?.error_for_status()?;
        let data = crate::util::bytes_up_to(reply, MAX_BYTES).await?;
        if !is_picture(&data) {
            bail!("the site did not send a picture");
        }
        Ok(data)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_pictures_pass() {
        assert!(is_picture(b"\x89PNG\r\n\x1a\nrest"));
        assert!(is_picture(b"\xff\xd8\xff\xe0rest"));
        assert!(is_picture(b"RIFF\x10\x00\x00\x00WEBPVP8 "));
        assert!(is_picture(b"\x00\x00\x00\x20ftypavif"));
        for other in [
            &b""[..],
            b"<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>",
            b"<!doctype html>",
            b"RIFF\x10\x00\x00\x00WAVEfmt ",
            b"MZ\x90\x00",
            b"%PDF-1.7",
        ] {
            assert!(!is_picture(other), "{other:?}");
        }
    }

    #[tokio::test]
    async fn pictures_from_the_local_network_are_refused() {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for url in [
            "http://127.0.0.1:1/a.png",
            "http://192.168.1.1/logo.png",
            "http://[::1]/a.png",
            "http://router.lan/a.png",
        ] {
            let e = load(&client, url, true).await.unwrap_err();
            assert!(e.to_string().contains("local network"), "{url}: {e:#}");
        }
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert!(load(&client, url, false).await.is_err(), "{url}");
        }
    }
}
