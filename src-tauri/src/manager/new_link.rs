use super::*;

const SAMPLE: u64 = 64 * 1024;
const RAISE_AGAIN_AFTER: Duration = Duration::from_secs(600);
const WAITS_FOR_THE_BROWSER: Duration = Duration::from_secs(1800);

#[derive(Default)]
pub(super) struct Asking {
    raised: Option<Instant>,
    waiting: Option<(String, Instant)>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewLink {
    pub taken: bool,
    pub size: Option<u64>,
    pub was: Option<u64>,
}

struct Offer {
    link: String,
    referrer: Option<String>,
    cookies: Option<String>,
    user_agent: Option<String>,
}

pub(super) fn may_get_a_link(rec: &DownloadRecord) -> Result<()> {
    if rec.status == Status::Completed {
        bail!("this download is already finished");
    }
    let single = rec.media.as_ref().is_none_or(|m| m.audio_url.is_none());
    if rec.kind == Kind::Torrent || !single {
        bail!("this download cannot get another link; add it again");
    }
    Ok(())
}

fn part_to_compare(segments: &[crate::model::SegmentState]) -> Option<(u64, usize)> {
    segments
        .iter()
        .map(|s| (s.start, s.pos.saturating_sub(s.start)))
        .max_by_key(|(_, done)| *done)
        .filter(|(_, done)| *done > 0)
        .map(|(start, done)| (start, done.min(SAMPLE) as usize))
}

async fn starts_with_the_same(
    client: &reqwest::Client,
    url: &str,
    headers: HeaderMap,
    rec: &DownloadRecord,
) -> Option<bool> {
    let (start, len) = part_to_compare(&rec.segments)?;
    let part = util::part_path(&rec.path());
    let ours = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(part)?;
        f.seek(SeekFrom::Start(start))?;
        let mut bytes = vec![0; len];
        f.read_exact(&mut bytes)?;
        Ok(bytes)
    })
    .await
    .ok()?
    .ok()?;
    let range = format!("bytes={start}-{}", start + len as u64 - 1);
    let resp = client
        .get(url)
        .headers(headers)
        .header(reqwest::header::RANGE, range)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .ok()?;
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let theirs = util::bytes_up_to(resp, len + 1).await.ok()?;
    Some(theirs == ours)
}

fn plain_name(name: &str) -> String {
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, ending),
        _ => (name, ""),
    };
    let stem = match stem.rsplit_once(" (") {
        Some((before, n)) if n.trim_end_matches(')').parse::<u32>().is_ok() => before,
        _ => stem,
    };
    format!("{stem}.{ending}").to_lowercase()
}

pub(super) fn is_the_one(rec: &DownloadRecord, req: &AddRequest) -> bool {
    if req
        .kind
        .as_deref()
        .is_some_and(|k| k != "http" && k != "auto")
        || rec.kind != Kind::Http
    {
        return false;
    }
    if let (Some(a), Some(b)) = (rec.total, req.total) {
        return a == b;
    }
    let name = req
        .filename
        .clone()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| util::filename_from_url(&req.url));
    name.is_some_and(|n| plain_name(&util::sanitize_filename(&n)) == plain_name(&rec.name))
}

impl Manager {
    pub(super) fn ask_for_a_link(&self, id: &str) {
        let wanted = self.settings.read().ask_new_link
            && self.with_entry(id, |e| e.rec.link_gone && may_get_a_link(&e.rec).is_ok())
                == Some(true);
        if !wanted {
            return;
        }
        let raise = {
            let mut asking = self.asking.lock();
            let raise = asking
                .raised
                .is_none_or(|at| at.elapsed() > RAISE_AGAIN_AFTER);
            if raise {
                asking.raised = Some(Instant::now());
            }
            raise
        };
        let id = id.to_string();
        self.put_pending(Pending::NewLink { id, wanted: false }, raise);
    }

    pub fn open_link_window(&self, id: &str) -> Result<()> {
        may_get_a_link(&self.record(id)?)?;
        let id = id.to_string();
        self.put_pending(Pending::NewLink { id, wanted: true }, true);
        Ok(())
    }

    pub fn wait_for_link(&self, id: Option<String>) {
        self.asking.lock().waiting = id.map(|id| (id, Instant::now()));
    }

    pub async fn take_browser_link(self: &Arc<Self>, req: &AddRequest) -> Option<String> {
        let id = {
            let asking = self.asking.lock();
            let (id, since) = asking.waiting.as_ref()?;
            (since.elapsed() < WAITS_FOR_THE_BROWSER).then(|| id.clone())?
        };
        let rec = self.record(&id).ok()?;
        if !matches!(rec.status, Status::Failed | Status::Paused) || !is_the_one(&rec, req) {
            return None;
        }
        let offer = Offer {
            link: req.url.trim().to_string(),
            referrer: req.referrer.clone(),
            cookies: cookie_header(&req.cookies, &req.url),
            user_agent: req.user_agent.clone(),
        };
        match self.take_link(&id, offer, false).await {
            Ok(link) if link.taken => {
                self.wait_for_link(None);
                Some(id)
            }
            Ok(_) => None,
            Err(e) => {
                tracing::info!("the link from the browser does not fit: {e:#}");
                None
            }
        }
    }

    pub async fn change_link(
        self: &Arc<Self>,
        id: &str,
        link: &str,
        start_over: bool,
    ) -> Result<NewLink> {
        let offer = Offer {
            link: link.trim().to_string(),
            referrer: None,
            cookies: None,
            user_agent: None,
        };
        self.take_link(id, offer, start_over).await
    }

    async fn take_link(
        self: &Arc<Self>,
        id: &str,
        offer: Offer,
        start_over: bool,
    ) -> Result<NewLink> {
        if !util::web_link(&offer.link) {
            bail!("enter a full link that starts with http:// or https://");
        }
        let _turn = self.own_turn(id).await?;
        let rec = self.record(id)?;
        may_get_a_link(&rec)?;
        if let Some(why) =
            crate::security::refused_by_lists(&self.settings(), &offer.link, Some(&rec.name))
        {
            bail!(why);
        }
        let hold = self.stop_for_move(id).await?;
        let result = self.put_link(id, offer, start_over).await;
        let taken = result.as_ref().is_ok_and(|l| l.taken);
        self.go_on_after_move(id, hold);
        if taken {
            self.resume(id).await?;
            self.persisted().await;
        }
        self.emit_now();
        result
    }

    async fn put_link(
        self: &Arc<Self>,
        id: &str,
        offer: Offer,
        start_over: bool,
    ) -> Result<NewLink> {
        let rec = self.record(id)?;
        let mut next = rec.clone();
        next.move_to(offer.link);
        next.referrer = offer.referrer.or(next.referrer);
        next.user_agent = offer.user_agent.or(next.user_agent);
        if let Some(cookies) = offer.cookies {
            next.cookie_header = Some(cookies);
            next.secrets_for = next.url.clone();
            next.login_user.clear();
            next.login_secret.clear();
        }
        let mut link = NewLink {
            taken: true,
            size: None,
            was: rec.total,
        };
        let mut from_the_start = false;
        if rec.kind == Kind::Media {
            self.discard_media_pieces(id).await;
            from_the_start = true;
        } else if rec.archive.is_none() {
            let client = self.http.read().clone();
            let mut headers = self.request_headers(&next);
            let resolved = resolver::resolve(&client, &next.url).await?;
            engine::let_go(&resolved.url);
            let mut file =
                engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
            if resolved.service.is_none()
                && is_html(file.content_type.as_deref())
                && !matches!(util::extension(&rec.name).as_str(), "html" | "htm")
            {
                let (target, found) =
                    follow_download_page(&client, &resolved.url, &mut headers)
                        .await
                        .ok_or_else(|| {
                            anyhow!("the link opens a web page instead of a file (it may have expired or need a login)")
                        })?;
                next.referrer = Some(std::mem::replace(&mut next.url, target));
                file = found;
            }
            link.size = resolved.size.or(file.total);
            let unnamed = rec.total.is_none()
                && !names::started(&rec)
                && Some(&rec.name)
                    == Some(&util::sanitize_filename(
                        &util::filename_from_url(&rec.url).unwrap_or_else(|| "download".into()),
                    ));
            if let Some(name) = resolved
                .filename
                .or(file.filename.clone())
                .filter(|_| unnamed)
            {
                next.name = util::sanitize_filename(&name);
                next.category = util::category_for(&next.name);
            }
            let goes_on = rec.resumable && rec.total.is_some() && rec.downloaded > 0;
            if goes_on {
                let marked = rec.validator.is_some() && rec.validator == file.validator;
                let same = link.size == rec.total
                    && file.resumable
                    && (marked
                        || starts_with_the_same(&client, &file.final_url, headers, &rec).await
                            == Some(true));
                if !same && !start_over {
                    link.taken = false;
                    return Ok(link);
                }
                from_the_start = !same;
            }
            next.validator = file.validator;
        }
        self.with_entry(id, |e| {
            let r = &mut e.rec;
            r.url = next.url;
            r.secrets_for = next.secrets_for;
            r.referrer = next.referrer;
            r.user_agent = next.user_agent;
            r.cookie_header = next.cookie_header;
            r.login_user = next.login_user;
            r.login_secret = next.login_secret;
            r.name = next.name;
            r.category = next.category;
            r.validator = next.validator;
            r.mirror_tries = 0;
            r.link_check.clear();
            r.link_gone = false;
            r.error = None;
            if from_the_start {
                r.segments.clear();
                r.downloaded = 0;
            }
        })
        .ok_or_else(|| anyhow!("download not found"))?;
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(name: &str, total: Option<u64>) -> DownloadRecord {
        DownloadRecord {
            name: name.into(),
            total,
            status: Status::Failed,
            ..blank_record("https://files.example.com/old")
        }
    }

    fn sent(url: &str, total: Option<u64>) -> AddRequest {
        AddRequest {
            url: url.into(),
            total,
            ..Default::default()
        }
    }

    #[test]
    fn the_browser_download_has_to_be_the_same_file() {
        let rec = failed("Big Film.mkv", Some(700));
        assert!(is_the_one(
            &rec,
            &sent("https://a.example/x?id=2", Some(700))
        ));
        assert!(!is_the_one(
            &rec,
            &sent("https://a.example/Big%20Film.mkv", Some(701))
        ));
        assert!(is_the_one(
            &rec,
            &sent("https://a.example/big%20film.mkv", None)
        ));
        assert!(!is_the_one(
            &rec,
            &sent("https://a.example/other.mkv", None)
        ));
        let again = failed("Big Film (2).mkv", None);
        assert!(is_the_one(
            &again,
            &sent("https://a.example/Big%20Film.mkv?key=1", Some(5))
        ));
        let film = AddRequest {
            kind: Some("media".into()),
            ..sent("https://a.example/Big%20Film.mkv", Some(700))
        };
        assert!(!is_the_one(&rec, &film));
    }

    #[test]
    fn finished_downloads_and_torrents_keep_their_link() {
        let mut rec = failed("a.zip", None);
        assert!(may_get_a_link(&rec).is_ok());
        rec.status = Status::Completed;
        assert!(may_get_a_link(&rec).is_err());
        rec.status = Status::Failed;
        rec.kind = Kind::Torrent;
        assert!(may_get_a_link(&rec).is_err());
        rec.kind = Kind::Media;
        rec.media = Some(MediaOptions::default());
        assert!(may_get_a_link(&rec).is_ok());
        rec.media.as_mut().unwrap().audio_url = Some("https://a.example/sound".into());
        assert!(may_get_a_link(&rec).is_err());
    }

    #[test]
    fn the_longest_piece_is_compared() {
        let seg = |start, pos, end| crate::model::SegmentState { start, end, pos };
        assert_eq!(part_to_compare(&[]), None);
        assert_eq!(part_to_compare(&[seg(0, 0, 100), seg(100, 100, 200)]), None);
        assert_eq!(
            part_to_compare(&[seg(0, 10, 1000), seg(1000, 1400, 2000)]),
            Some((1000, 400))
        );
        assert_eq!(
            part_to_compare(&[seg(0, 900_000, 1_000_000)]),
            Some((0, SAMPLE as usize))
        );
    }
}
