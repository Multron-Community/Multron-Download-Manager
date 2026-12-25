use super::*;

pub(super) fn torrent_rule_dir(
    rules: &[crate::settings::FileRule],
    url: &str,
    name: &str,
) -> Option<String> {
    if name.trim().is_empty() && !rules.iter().any(|r| r.field == "host") {
        return None;
    }
    rules
        .iter()
        .filter(|r| r.for_torrents() && r.action != "rename" && !r.target.trim().is_empty())
        .filter(|r| Path::new(r.target.trim()).is_absolute())
        .find(|r| crate::extras::rule_matches(r, url, name))
        .map(|r| r.target.trim().to_string())
}

pub(super) fn default_torrent_dir(download_dir: &str) -> String {
    if download_dir.trim().is_empty() {
        return String::new();
    }
    Path::new(download_dir.trim())
        .join("Torrents")
        .to_string_lossy()
        .into_owned()
}

pub(super) fn shared_trackers(
    url: &str,
    file: Option<&[u8]>,
    info_hash: Option<&str>,
) -> Option<(String, Vec<String>)> {
    let (hash, list, private) = match file {
        Some(bytes) => {
            let meta = crate::trackers::read_metainfo(bytes);
            let hash = info_hash
                .map(String::from)
                .or_else(|| crate::trackers::info_hash(bytes));
            (hash, meta.trackers, meta.private)
        }
        None => (
            crate::trackers::magnet_info_hash(url),
            crate::trackers::magnet_trackers(url),
            false,
        ),
    };
    hash.filter(|_| !private && !list.is_empty())
        .map(|hash| (hash, list))
}

pub(super) const CATEGORIES: [Category; 7] = [
    Category::Video,
    Category::Music,
    Category::Documents,
    Category::Archives,
    Category::Programs,
    Category::Images,
    Category::Other,
];

pub(super) fn category_key(c: Category) -> &'static str {
    match c {
        Category::Video => "video",
        Category::Music => "music",
        Category::Documents => "documents",
        Category::Archives => "archives",
        Category::Programs => "programs",
        Category::Images => "images",
        Category::Other => "other",
    }
}

pub(super) fn safe_folder(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() {
        "Other".into()
    } else {
        cleaned
    }
}

pub fn category_folder_name(c: Category, lang: &str) -> String {
    let lang = if lang.is_empty() { "en" } else { lang };
    safe_folder(&crate::i18n::text(lang, category_dir(c)))
}

pub(super) fn category_dir(c: Category) -> &'static str {
    match c {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Archives => "Archives",
        Category::Programs => "Programs",
        Category::Images => "Images",
        Category::Other => "Other",
    }
}

#[cfg(test)]
pub fn blank_record_for_tests(url: &str) -> DownloadRecord {
    blank_record(url)
}

pub(super) fn first_torrent_name(url: &str, file: Option<&str>) -> Option<String> {
    let name = match file {
        Some(file) => Path::new(file)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.starts_with("incoming-")),
        None => url::Url::parse(url)
            .ok()
            .filter(|u| u.scheme() == "magnet")?
            .query_pairs()
            .find(|(k, _)| k == "dn")
            .map(|(_, v)| v.into_owned()),
    }?;
    let shown = util::visible_name(name)?;
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.chars().take(200).collect())
}

pub(super) fn blank_record(url: &str) -> DownloadRecord {
    DownloadRecord {
        id: String::new(),
        kind: Kind::Http,
        url: url.to_string(),
        name: String::new(),
        dir: String::new(),
        category: Category::Other,
        status: Status::Queued,
        total: None,
        downloaded: 0,
        threads: crate::settings::DEFAULT_THREADS,
        resumable: false,
        segments: Vec::new(),
        created_at: now_ms(),
        completed_at: None,
        error: None,
        referrer: None,
        user_agent: None,
        cookie_header: None,
        speed_limit: 0,
        scan_state: String::new(),
        scan_detail: None,
        cloud_scanned_at: None,
        quarantined: false,
        type_mismatch: false,
        later: false,
        tags: Vec::new(),
        note: String::new(),
        mirrors: Vec::new(),
        mirror_tries: 0,
        signature: String::new(),
        auto_extract: None,
        extract_with: None,
        login_user: String::new(),
        login_secret: String::new(),
        secrets_for: String::new(),
        extract_state: String::new(),
        extract_breaks: 0,
        extract_detail: None,
        cloud_state: String::new(),
        cloud_before: None,
        link_check: String::new(),
        cloud_detail: None,
        queue_order: now_ms(),
        priority: 0,
        start_at: None,
        media: None,
        torrent: None,
        sha256_expected: None,
        sha256_actual: None,
        hash_state: HashState::None,
        validator: None,
        archive: None,
        category_override: None,
        link_gone: false,
    }
}

const NOTE_LETTERS: usize = 4000;

pub(super) fn asked_hash(req: &AddRequest, url: &str) -> Option<String> {
    req.info_hash
        .clone()
        .or_else(|| crate::trackers::magnet_info_hash(url))
        .or_else(|| {
            let bytes = crate::util::read_chosen(
                req.torrent_file.as_deref()?,
                crate::util::LARGEST_TORRENT_FILE,
            )
            .ok()?;
            crate::trackers::info_hash(&bytes)
        })
        .map(|h| h.to_ascii_lowercase())
}

fn once_each(words: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    words
        .filter(|w| !w.is_empty() && seen.insert(w.clone()))
        .take(20)
        .collect()
}

struct Wishes {
    later: bool,
    mirrors: Vec<String>,
    tags: Vec<String>,
    note: String,
    auto_extract: Option<bool>,
    login: Option<(String, String)>,
}

impl Wishes {
    fn put(self, rec: &mut DownloadRecord) {
        rec.later = self.later;
        rec.mirrors = self.mirrors;
        rec.tags = self.tags;
        if !self.note.is_empty() {
            rec.note = self.note;
        }
        rec.auto_extract = self.auto_extract;
        if let Some((user, pass)) = self.login {
            rec.login_user = user;
            rec.login_secret = crate::secret::protect(&pass).unwrap_or(pass);
        }
    }
}

impl Manager {
    pub fn push_pending(&self, p: Pending) {
        self.put_pending(p, true);
    }

    pub(super) fn put_pending(&self, p: Pending, raise: bool) {
        {
            let mut pending = self.pending.lock();
            if let Pending::Pair { origin } = &p {
                if pending
                    .iter()
                    .any(|x| matches!(x, Pending::Pair { origin: o } if o == origin))
                {
                    return;
                }
            }
            pending.push(p);
        }
        if raise {
            crate::show_main_window(&self.app);
        }
        let _ = self.app.emit(EVT_PENDING, ());
    }

    pub fn remember_extract_passwords(&self, passwords: &[String]) {
        let _ = self.update_settings(|s| {
            for p in passwords {
                if !s.extract_passwords.contains(p) {
                    s.extract_passwords.push(p.clone());
                }
            }
        });
    }

    pub fn take_pending(&self) -> Vec<Pending> {
        std::mem::take(&mut *self.pending.lock())
    }

    pub async fn add(self: &Arc<Self>, mut req: AddRequest) -> Result<String> {
        let later = req.later;
        if later {
            req.start_paused = true;
        }
        let login = req
            .login_user
            .take()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .zip(req.login_password.take());
        if let (Some((user, pass)), true) = (&login, req.remember_login) {
            self.remember_login(&req.url, user, pass);
        }
        let mirrors = req.mirrors.iter().map(|m| m.trim().to_string());
        let mirrors =
            once_each(mirrors.filter(|m| crate::util::web_link(m) && m != req.url.trim()));
        let tags = once_each(req.tags.iter().map(|t| t.trim().to_string()));
        let note: String = req.note.trim().chars().take(NOTE_LETTERS).collect();
        let auto_extract = req.auto_extract;
        if let Some(p) = req
            .extract_password
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            self.remember_extract_passwords(&[p.to_string()]);
        }
        self.apply_site_rule(&mut req).await;
        let wishes = Wishes {
            later,
            mirrors,
            tags,
            note,
            auto_extract,
            login,
        };
        self.add_inner(req, wishes).await
    }

    fn follow_rule(
        &self,
        id: &str,
        rule: &crate::settings::FileRule,
        file: &Path,
        rec: &DownloadRecord,
    ) -> Result<PathBuf> {
        for _ in 0..names::PLACES_TO_TRY {
            let target =
                crate::extras::rule_target(rule, file, &rec.url, category_key(rec.category))?;
            if target == file {
                return Ok(target);
            }
            self.note_rule(id, file, &target);
            match util::move_file(file, &target) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                moved => moved.context("could not move the file")?,
            }
            return Ok(target);
        }
        bail!("no free name was found")
    }

    pub(super) fn apply_file_rules(&self, id: &str) -> Option<PathBuf> {
        let s = self.settings();
        let rec = self.with_entry(id, |e| e.rec.clone())?;
        if rec.kind == Kind::Torrent || s.file_rules.is_empty() {
            return None;
        }
        let file = rec.path();
        if !file.is_file() {
            return None;
        }
        let rule = s
            .file_rules
            .iter()
            .filter(|r| r.for_downloads())
            .find(|r| crate::extras::rule_matches(r, &rec.url, &rec.name))?;
        match self.follow_rule(id, rule, &file, &rec) {
            Ok(target) => {
                let dir = target
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rec.dir.clone());
                let name = target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rec.name.clone());
                let known = self.with_entry(id, |e| {
                    e.rec.dir = dir;
                    e.rec.name = name;
                });
                known.is_none().then_some(target)
            }
            Err(e) => {
                if self.record(id).is_ok() {
                    self.toast(
                        "error",
                        format!("{}: rule could not be applied: {e:#}", rec.name),
                    );
                }
                None
            }
        }
    }

    pub fn set_download_category(
        self: &Arc<Self>,
        ids: &[String],
        category: Option<String>,
    ) -> Result<()> {
        let category = category
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        if let Some(c) = &category {
            let builtin = [
                "video",
                "music",
                "documents",
                "archives",
                "programs",
                "images",
                "other",
            ]
            .contains(&c.as_str());
            let custom = c.strip_prefix("custom:").is_some_and(|name| {
                self.settings()
                    .custom_categories
                    .iter()
                    .any(|x| x.name == name)
            });
            if !builtin && !custom {
                bail!("this category does not exist");
            }
        }
        let mut changed = 0;
        for id in ids {
            if self
                .with_entry(id, |e| e.rec.category_override = category.clone())
                .is_some()
            {
                changed += 1;
            }
        }
        if changed == 0 {
            bail!("download not found");
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub fn set_download_meta(
        self: &Arc<Self>,
        id: &str,
        tags: Vec<String>,
        note: String,
    ) -> Result<()> {
        self.record(id)?;
        let tags = once_each(tags.into_iter().map(|t| t.trim().to_string()));
        self.with_entry(id, |e| {
            e.rec.tags = tags;
            e.rec.note = note.chars().take(NOTE_LETTERS).collect();
        });
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub fn set_download_mirrors(self: &Arc<Self>, id: &str, mirrors: Vec<String>) -> Result<()> {
        let rec = self.record(id)?;
        let mirrors = mirrors.into_iter().map(|m| m.trim().to_string());
        let mirrors = once_each(mirrors.filter(|m| crate::util::web_link(m) && *m != rec.url));
        self.with_entry(id, |e| {
            e.rec.mirrors = mirrors;
            e.rec.mirror_tries = 0;
        });
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    async fn add_inner(self: &Arc<Self>, mut req: AddRequest, wishes: Wishes) -> Result<String> {
        if self.settings.read().torrent_start_paused
            && (req.kind.as_deref() == Some("torrent")
                || req.torrent_file.is_some()
                || req.url.trim().to_ascii_lowercase().starts_with("magnet:"))
        {
            req.start_paused = true;
        }
        let settings = self.settings();
        let mut url = util::reddit_video_url(req.url.trim());
        if settings.privacy_strip_tracking {
            url = util::strip_tracking(&url);
        }
        let url = url;
        if url.is_empty() && req.torrent_file.is_none() {
            bail!("enter a link to download");
        }
        let mut kind = match req.kind.as_deref() {
            Some("http") => Kind::Http,
            Some("media") => Kind::Media,
            Some("torrent") => Kind::Torrent,
            _ if req.torrent_file.is_some() => Kind::Torrent,
            _ => detect_kind(&url),
        };
        if req.archive.is_some() {
            kind = Kind::Http;
        }
        if kind == Kind::Torrent
            && req.torrent_file.is_none()
            && !req.cookies.is_empty()
            && (url.starts_with("http://") || url.starts_with("https://"))
        {
            let bytes = playback::fetch_torrent_bytes(
                &self.api_client(),
                &url,
                &req.cookies,
                req.referrer.as_deref(),
                req.user_agent.as_deref(),
            )
            .await?;
            std::fs::create_dir_all(&self.paths.torrents)?;
            let file = self.paths.torrents.join(format!(
                "incoming-{}.torrent",
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::write(&file, &bytes)?;
            req.torrent_file = Some(file.to_string_lossy().into_owned());
        }
        if kind != Kind::Torrent && !util::web_link(&url) {
            bail!("only http://, https:// and magnet links can be downloaded");
        }
        if settings.click_n_load
            && kind != Kind::Torrent
            && req.torrent_file.is_none()
            && crate::clicknload::is_crypter(&url)
        {
            let client = self.http.read().clone();
            match crate::clicknload::open_crypter(&client, &url).await {
                Ok(crate::clicknload::Opened::Links(links)) => {
                    self.push_pending(Pending::Batch {
                        batch: Box::new(crate::clicknload::batch_for(&url, links)),
                    });
                    return Ok(String::new());
                }
                Ok(crate::clicknload::Opened::Captcha(kind)) => {
                    self.captcha_needed(&url, kind, None);
                    bail!("this link-protection page asks you to solve a CAPTCHA ({kind}). Solve it in your browser and press its Click'n'Load button, and the links come here");
                }
                Ok(crate::clicknload::Opened::Nothing) => {
                    use tauri_plugin_opener::OpenerExt;
                    let _ = self.app.opener().open_url(&url, None::<&str>);
                    bail!("no download links were found on this link-protection page. It was opened in your browser: press its Click'n'Load button there, and the links come here");
                }
                Err(e) => tracing::warn!("could not read the link-protection page {url}: {e:#}"),
            }
        }
        if let Some(why) = crate::security::refused_by_lists(
            &settings,
            &url,
            req.filename
                .clone()
                .filter(|f| !f.trim().is_empty())
                .or_else(|| util::filename_from_url(&url))
                .as_deref(),
        ) {
            bail!(why);
        }
        if kind != Kind::Torrent {
            let name = req
                .filename
                .clone()
                .filter(|f| !f.trim().is_empty() && kind == Kind::Http)
                .or_else(|| util::filename_from_url(&url).filter(|_| kind == Kind::Http));
            if let Some(why) =
                crate::security::refused_unencrypted(&settings, &url, name.as_deref())
            {
                bail!(why);
            }
        }
        if kind == Kind::Torrent && settings.tor_stops_torrents() {
            bail!("torrents are blocked while downloads go through Tor, because BitTorrent would reveal your real IP address. Settings → Privacy");
        }
        if kind == Kind::Media && !settings.media_enabled {
            bail!("media downloads are disabled in Settings → Components");
        }
        if kind == Kind::Torrent && !settings.torrent_enabled {
            bail!("the torrent engine is disabled in Settings → Components");
        }
        let sha = normalize_sha(req.sha256.as_deref())?;
        let threads = req
            .threads
            .unwrap_or(settings.threads)
            .clamp(1, MAX_THREADS);
        let mut base_dir = req
            .dir
            .clone()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| settings.download_dir.clone());
        if base_dir.trim().is_empty() || !Path::new(base_dir.trim()).is_absolute() {
            base_dir = system_download_dir(&self.app);
        }
        let may_move = kind == Kind::Torrent && !req.exact_dir;
        if may_move
            && !settings.torrent_dir.is_empty()
            && util::same_dir(&base_dir, &settings.download_dir)
        {
            base_dir = settings.torrent_dir.clone();
        }
        if may_move
            && (settings.torrent_dir.is_empty() || util::same_dir(&base_dir, &settings.torrent_dir))
        {
            let name = req
                .torrent_file
                .as_ref()
                .and_then(|f| crate::util::read_chosen(f, crate::util::LARGEST_TORRENT_FILE).ok())
                .and_then(|b| crate::trackers::main_file_name(&b))
                .or_else(|| req.page_title.clone())
                .unwrap_or_default();
            if let Some(dir) = torrent_rule_dir(&settings.file_rules, &url, &name) {
                base_dir = dir;
            }
        }
        let id = uuid::Uuid::new_v4().to_string();

        let mut rec = DownloadRecord {
            id: id.clone(),
            kind,
            url: url.clone(),
            threads,
            referrer: req.referrer.clone(),
            user_agent: req.user_agent.clone(),
            speed_limit: req.speed_limit.unwrap_or(0),
            sha256_expected: sha.clone(),
            hash_state: if sha.is_some() {
                HashState::Pending
            } else {
                HashState::None
            },
            status: if req.start_paused {
                Status::Paused
            } else {
                Status::Queued
            },
            ..blank_record(&url)
        };

        if let Some(pick) = req.archive.clone() {
            rec.cookie_header = cookie_header(&req.cookies, &url);
            self.place_archive_pick(
                &mut rec,
                pick,
                req.archive_folders,
                req.filename.clone(),
                &base_dir,
                &settings,
            )?;
        } else if kind == Kind::Http {
            rec.cookie_header = cookie_header(&req.cookies, &url);
            let mut headers = self.request_headers(&rec);
            let client = self.http.read().clone();
            let mut page_instead_of_file = false;
            let probed = async {
                let resolved = resolver::resolve(&client, &url).await?;
                let probe =
                    engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
                if resolved.service.is_none() && is_html(probe.content_type.as_deref()) {
                    if let Some((target, file)) =
                        follow_download_page(&client, &resolved.url, &mut headers).await
                    {
                        tracing::info!("download page {url} leads to {target}");
                        if rec.referrer.is_none() {
                            rec.referrer = Some(url.clone());
                        }
                        rec.move_to(target.clone());
                        let filename = file
                            .filename
                            .clone()
                            .or_else(|| util::filename_from_url(&target));
                        return anyhow::Ok((
                            resolver::Resolved {
                                filename,
                                ..resolver::Resolved::direct(target, None)
                            },
                            file,
                        ));
                    }
                    page_instead_of_file = resolver::wanted_file_name(&url).is_some();
                }
                anyhow::Ok((resolved, probe))
            }
            .await;
            if page_instead_of_file {
                bail!("this link opens a web page instead of the file; open it in the browser and start the download there");
            }
            if headers.get(USER_AGENT).and_then(|v| v.to_str().ok()) == Some(engine::APP_USER_AGENT)
            {
                rec.user_agent = Some(engine::APP_USER_AGENT.to_string());
            }
            let mut name = req.filename.clone().filter(|n| !n.trim().is_empty());
            let mut content_type: Option<String> = None;
            match probed {
                Ok((resolved, probe)) => {
                    content_type = probe.content_type.clone();
                    let is_page = resolved.service.is_none()
                        && probe
                            .content_type
                            .as_deref()
                            .map(|c| c.starts_with("text/html"))
                            .unwrap_or(false)
                        && req.kind.as_deref() != Some("http");
                    if is_page && settings.media_enabled {
                        kind = Kind::Media;
                        rec.kind = Kind::Media;
                    } else {
                        name = name.or(resolved.filename).or(probe.filename);
                        rec.total = resolved.size.or(probe.total);
                        rec.resumable = probe.resumable;
                    }
                }
                Err(e) => {
                    tracing::warn!("probe failed for {url}: {e:#}");
                    name = name.or_else(|| util::filename_from_url(&url));
                }
            }
            if kind == Kind::Http {
                let mut name = util::sanitize_filename(&name.unwrap_or_else(|| "download".into()));
                if util::extension(&name).is_empty() {
                    if let Some(ext) = content_type.as_deref().and_then(crate::endings::ending_for)
                    {
                        name.push('.');
                        name.push_str(ext);
                    }
                }
                rec.category = util::category_for(&name);
                let dir = self.target_dir(
                    &base_dir,
                    rec.category,
                    settings.organize_by_category,
                    &name,
                );
                std::fs::create_dir_all(&dir).ok();
                rec.name = name;
                rec.dir = dir.to_string_lossy().into_owned();
            }
        }

        if kind == Kind::Media {
            let quality = req
                .quality
                .clone()
                .unwrap_or_else(|| settings.media_quality.clone());
            rec.category = if quality.starts_with("audio") {
                Category::Music
            } else {
                Category::Video
            };
            let dir = self.target_dir(&base_dir, rec.category, settings.organize_by_category, "");
            std::fs::create_dir_all(&dir).ok();
            rec.dir = dir.to_string_lossy().into_owned();
            rec.name =
                util::media_title(req.page_title.as_deref(), &url).unwrap_or_else(|| url.clone());
            if req.audio_url.is_some() {
                rec.name = merged_name(&rec.name, req.filename.as_deref());
            }
            rec.sha256_expected = None;
            rec.hash_state = HashState::None;
            let cookies_file = if req.cookies.is_empty() {
                None
            } else {
                let path = self.paths.cookies.join(format!("{id}.txt"));
                media::write_cookie_file(&path, &req.cookies)?;
                Some(path.to_string_lossy().into_owned())
            };
            rec.media = Some(MediaOptions {
                quality,
                playlist: req.playlist,
                cookies_file,
                thumbnail: req.thumbnail.clone(),
                files: Vec::new(),
                filename: req.filename.clone().filter(|f| !f.trim().is_empty()),
                partials: Vec::new(),
                audio_url: req.audio_url.clone().filter(|a| a.starts_with("https://")),
                container: req
                    .container
                    .clone()
                    .filter(|c| crate::settings::CONTAINERS.contains(&c.as_str())),
                stream: req.stream,
                copy: 0,
            });
        }

        if kind == Kind::Torrent {
            rec.category = Category::Other;
            rec.dir = base_dir.clone();
            rec.name = req
                .page_title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .or_else(|| first_torrent_name(&url, req.torrent_file.as_deref()))
                .unwrap_or_else(|| "Fetching metadata…".into());
            rec.total = req.total;
            rec.torrent = Some(TorrentOptions {
                info_hash: req.info_hash.clone(),
                source: url.clone(),
                torrent_file: req.torrent_file.clone(),
                only_files: req.only_files.clone(),
                trackers: req.trackers.clone(),
                user_paused: req.start_paused,
                ..Default::default()
            });
            rec.status = if req.start_paused {
                Status::Paused
            } else {
                Status::Active
            };
            rec.threads = 0;
        }

        wishes.put(&mut rec);
        let hash = (kind == Kind::Torrent)
            .then(|| asked_hash(&req, &url))
            .flatten();
        let wanted = rec.name.clone();
        loop {
            if kind == Kind::Http {
                rec.name = free_name(&self.entries, &rec.id, &rec.dir, &wanted);
            }
            let copy = free_copy(&self.entries, &rec);
            let mut entries = self.entries.lock();
            if kind == Kind::Http && name_in_use(&entries, &rec.id, &rec.dir, &rec.name)
                || copies(&entries, &rec).contains(&copy)
            {
                continue;
            }
            let twice = |e: &Entry| e.rec.status != Status::Failed && e.is_torrent(&hash);
            if entries.iter().any(twice) {
                bail!("this torrent is already in the list");
            }
            if let Some(media) = rec.media.as_mut() {
                media.copy = copy;
            }
            if settings.queue_new_first {
                rec.queue_order = first_place(&entries, rec.queue_order);
            }
            entries.insert(
                0,
                Entry {
                    rec,
                    live: Live {
                        hash,
                        ..Live::default()
                    },
                    run: None,
                },
            );
            break;
        }
        self.save_soon();
        if kind == Kind::Torrent {
            self.start_adding(id.clone());
        } else {
            self.schedule();
        }
        self.emit_now();
        if let Ok(rec) = self.record(&id) {
            let name = if rec.name.is_empty() {
                rec.url.clone()
            } else {
                rec.name.clone()
            };
            self.notify(Some(&id), "started", &name);
            self.run_on_add(&rec);
        }
        Ok(id)
    }

    pub(super) fn target_dir(
        &self,
        base: &str,
        cat: Category,
        organize: bool,
        name: &str,
    ) -> PathBuf {
        let base = PathBuf::from(base);
        if !organize {
            return base;
        }
        let s = self.settings();
        let ext = util::extension(name);
        if !ext.is_empty() {
            if let Some(c) = s
                .custom_categories
                .iter()
                .find(|c| c.extensions.contains(&ext))
            {
                return if c.folder.is_empty() {
                    base.join(safe_folder(&c.name))
                } else {
                    base.join(&c.folder)
                };
            }
        }
        if let Some(folder) = s.category_folders.get(category_key(cat)) {
            return base.join(folder.trim());
        }
        base.join(category_folder_name(cat, &s.category_folder_language))
    }
}
