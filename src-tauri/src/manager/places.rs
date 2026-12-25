use super::*;
use crate::turns::{Hold, Turn};

static FINISHING: std::sync::LazyLock<parking_lot::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);
static FINISH_FAILED: std::sync::LazyLock<
    parking_lot::Mutex<std::collections::HashMap<String, std::time::Instant>>,
> = std::sync::LazyLock::new(Default::default);

fn clean_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.trim_end_matches(['.', ' ']).is_empty() {
        bail!("the new name is not a valid file name");
    }
    let clean = util::sanitize_filename(trimmed);
    if clean.is_empty() {
        bail!("the new name is not a valid file name");
    }
    Ok(clean)
}

fn clean_relative(name: &str) -> Result<PathBuf> {
    let parts: Vec<String> = name
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(clean_name)
        .collect::<Result<_>>()?;
    if parts.is_empty() {
        bail!("the new name is not a valid file name");
    }
    Ok(parts.iter().collect())
}

type Own = Vec<(PathBuf, bool)>;

fn plain_moves(files: Own, target: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    if let Some((last, _)) = files.first() {
        let to = target.join(last.file_name().unwrap_or_default());
        if to.exists() && &to != last {
            bail!("{} already exists", to.display());
        }
    }
    let moves: Vec<(PathBuf, PathBuf)> = files
        .into_iter()
        .filter(|(p, own)| *own && p.exists())
        .map(|(p, _)| {
            let to = target.join(p.file_name().unwrap_or_default());
            (p, to)
        })
        .collect();
    if let Some((_, to)) = moves.iter().find(|(from, to)| to.exists() && from != to) {
        bail!("{} already exists", to.display());
    }
    Ok(moves)
}

fn same_file_name(from: &Path, to: &Path) -> bool {
    cfg!(any(windows, target_os = "macos"))
        && from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase()
}

fn plain_renames(files: Own, new_final: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let pairs: Vec<(PathBuf, PathBuf)> = files
        .into_iter()
        .zip([new_final.to_path_buf(), util::part_path(new_final)])
        .filter(|((from, own), _)| *own && from.exists())
        .map(|((from, _), to)| (from, to))
        .collect();
    let taken = |from: &Path, to: &Path| to.exists() && !same_file_name(from, to);
    let final_taken = new_final.exists()
        && !pairs
            .iter()
            .any(|(from, to)| to == new_final && same_file_name(from, to));
    if final_taken || pairs.iter().any(|(from, to)| taken(from, to)) {
        bail!("{} already exists", new_final.display());
    }
    Ok(pairs)
}

fn apply_moves(moves: Vec<(PathBuf, PathBuf)>) -> Result<()> {
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in moves {
        if let Err(e) = crate::torrent_paths::move_file(&from, &to) {
            for (a, b) in done.iter().rev() {
                let _ = crate::torrent_paths::move_file(b, a);
            }
            return Err(anyhow::Error::new(e).context(format!("could not move {}", from.display())));
        }
        done.push((from, to));
    }
    Ok(())
}

async fn in_background(work: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    tokio::task::spawn_blocking(work).await?
}

impl Manager {
    pub(super) async fn own_turn(&self, id: &str) -> Result<Turn> {
        let deadline = std::time::Instant::now() + Duration::from_secs(600);
        loop {
            let turn = self.turns.take(id).await;
            let hash = self.record(id)?.torrent.and_then(|t| t.info_hash);
            let checked = hash
                .zip(self.torrent_if_running())
                .is_some_and(|(hash, engine)| engine.being_checked(&hash));
            if !checked {
                return Ok(turn);
            }
            drop(turn);
            if std::time::Instant::now() > deadline {
                bail!("the torrent is still being checked; try again when the check is done");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    pub(super) async fn stop_for_move(self: &Arc<Self>, id: &str) -> Result<Hold> {
        let hold = self
            .with_entry(id, |e| {
                let runs = matches!(e.rec.status, Status::Active | Status::Queued);
                if runs {
                    e.rec.status = Status::Paused;
                }
                if let Some(run) = &e.run {
                    run.cancel.cancel();
                }
                self.turns.hold(id, runs)
            })
            .ok_or_else(|| anyhow!("download not found"))?;
        self.emit_now();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while self.with_entry(id, |e| e.run.is_some()).unwrap_or(false) {
            if std::time::Instant::now() > deadline {
                self.go_on_after_move(id, hold);
                bail!("the download did not stop in time; pause it and try again");
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(hold)
    }

    pub(super) fn go_on_after_move(self: &Arc<Self>, id: &str, hold: Hold) {
        let again = self.with_entry(id, |e| {
            let again = hold.over();
            if again {
                e.queue_again();
            }
            again
        });
        if again == Some(true) {
            self.schedule();
            self.save_soon();
        }
    }

    fn plain_files(rec: &DownloadRecord, placed: bool) -> Result<Own> {
        let done = rec.status == Status::Completed;
        if rec.kind == Kind::Media && !done {
            bail!("a video that is still downloading cannot be moved or renamed; wait until it is finished");
        }
        let final_path = rec.path();
        let mut files = vec![(final_path.clone(), names::owns_final(rec, placed))];
        if !done {
            files.push((util::part_path(&final_path), true));
        }
        Ok(files)
    }

    pub async fn move_download(self: &Arc<Self>, id: &str, dir: &str) -> Result<()> {
        let target = PathBuf::from(dir.trim());
        if !target.is_absolute() {
            bail!("choose a full folder path");
        }
        std::fs::create_dir_all(&target)
            .with_context(|| format!("could not create {}", target.display()))?;
        let _turn = self.own_turn(id).await?;
        let rec = self.record(id)?;
        if rec.kind == Kind::Torrent {
            return self.move_torrent(id, &rec, &target).await;
        }
        Self::plain_files(&rec, false)?;
        if Path::new(&rec.dir) == target {
            return Ok(());
        }
        self.refuse_taken_name(id, &target, &rec.name)?;
        let hold = self.stop_for_move(id).await?;
        let moves = match self.stopped_files(id, |files| plain_moves(files, &target)) {
            Ok(moves) => moves,
            Err(e) => {
                self.go_on_after_move(id, hold);
                return Err(e);
            }
        };
        self.note_plain_move(id, &target.join(&rec.name));
        let result = in_background(move || apply_moves(moves)).await;
        if result.is_ok() {
            self.with_entry(id, |e| e.rec.dir = target.to_string_lossy().into_owned());
            self.mark_dirty();
            self.persist();
        }
        self.forget_finishing(id);
        self.go_on_after_move(id, hold);
        self.emit_now();
        result
    }

    fn stopped_files(
        &self,
        id: &str,
        plan: impl FnOnce(Own) -> Result<Vec<(PathBuf, PathBuf)>>,
    ) -> Result<Vec<(PathBuf, PathBuf)>> {
        let (rec, placed) = self
            .with_entry(id, |e| (e.rec.clone(), e.live.placed))
            .ok_or_else(|| anyhow!("download not found"))?;
        plan(Self::plain_files(&rec, placed)?)
    }

    pub(crate) fn auto_folder(&self, rec: &DownloadRecord) -> PathBuf {
        category_save_dir(&self.settings(), rec.category_override.as_deref())
    }

    pub(crate) fn auto_managed(&self, rec: &DownloadRecord) -> bool {
        rec.kind == Kind::Torrent
            && rec
                .torrent
                .as_ref()
                .and_then(|t| t.auto_manage)
                .unwrap_or(self.settings().torrent_auto_manage)
    }

    pub async fn follow_category(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if !self.auto_managed(&rec) {
            return Ok(());
        }
        let target = self.auto_folder(&rec);
        let own = rec.torrent.as_ref().and_then(|t| t.own_folder) == Some(true);
        let now = PathBuf::from(&rec.dir);
        let current = if own {
            now.parent().map(Path::to_path_buf).unwrap_or(now)
        } else {
            now
        };
        if util::same_dir(&current.to_string_lossy(), &target.to_string_lossy()) {
            return Ok(());
        }
        self.move_download(id, &target.to_string_lossy()).await
    }

    pub async fn set_torrent_auto_manage(
        self: &Arc<Self>,
        id: &str,
        on: Option<bool>,
    ) -> Result<()> {
        let found = self.with_entry(id, |e| match e.rec.torrent.as_mut() {
            Some(t) => {
                t.auto_manage = on;
                true
            }
            None => false,
        });
        if found != Some(true) {
            bail!("torrent not found");
        }
        self.mark_dirty();
        self.persist();
        self.emit_now();
        self.follow_category(id).await
    }

    pub async fn rename_download(self: &Arc<Self>, id: &str, name: &str) -> Result<()> {
        let _turn = self.own_turn(id).await?;
        let rec = self.record(id)?;
        let name = clean_name(name)?;
        if name == rec.name {
            return Ok(());
        }
        if rec.kind == Kind::Torrent {
            return self.rename_torrent(id, &rec, &name).await;
        }
        Self::plain_files(&rec, false)?;
        let dir = PathBuf::from(&rec.dir);
        let new_final = dir.join(&name);
        self.refuse_taken_name(id, &dir, &name)?;
        let hold = self.stop_for_move(id).await?;
        let pairs = match self.stopped_files(id, |files| plain_renames(files, &new_final)) {
            Ok(pairs) => pairs,
            Err(e) => {
                self.go_on_after_move(id, hold);
                return Err(e);
            }
        };
        self.note_plain_move(id, &new_final);
        let result = in_background(move || apply_moves(pairs)).await;
        if result.is_ok() {
            self.with_entry(id, |e| e.rec.name = name.clone());
            self.mark_dirty();
            self.persist();
        }
        self.forget_finishing(id);
        self.go_on_after_move(id, hold);
        self.emit_now();
        result
    }

    async fn torrent_handle_ready(
        self: &Arc<Self>,
        rec: &DownloadRecord,
    ) -> Result<(Arc<TorrentEngine>, String)> {
        let hash = rec
            .torrent
            .as_ref()
            .and_then(|t| t.info_hash.clone())
            .ok_or_else(|| anyhow!("the torrent has no file list yet; wait until it has one"))?;
        let engine = self.torrent_engine().await?;
        if engine.handle(&hash).is_none() {
            bail!("the torrent is not loaded; start it once and try again");
        }
        Ok((engine, hash))
    }

    async fn move_torrent(
        self: &Arc<Self>,
        id: &str,
        rec: &DownloadRecord,
        target: &Path,
    ) -> Result<()> {
        let (engine, hash) = self.torrent_handle_ready(rec).await?;
        let own = rec.torrent.as_ref().and_then(|t| t.own_folder);
        let goal = engine.folder_after_move(&hash, target, own)?;
        self.note_move(id, Path::new(&rec.dir), &goal, 0);
        let moved = engine.move_storage(&hash, target, own).await;
        if moved.is_err() {
            self.forget_finishing(id);
        }
        let new_folder = moved?;
        self.with_entry(id, |e| {
            e.rec.dir = new_folder.to_string_lossy().into_owned();
            if let Some(t) = e.rec.torrent.as_mut() {
                t.move_when_done = None;
            }
        });
        self.mark_dirty();
        self.persist();
        self.forget_finishing(id);
        self.emit_now();
        Ok(())
    }

    async fn rename_torrent(
        self: &Arc<Self>,
        id: &str,
        rec: &DownloadRecord,
        name: &str,
    ) -> Result<()> {
        let (engine, hash) = self.torrent_handle_ready(rec).await?;
        let own = rec.torrent.as_ref().and_then(|t| t.own_folder);
        let new_folder = engine.rename_torrent(&hash, name, own).await?;
        let renames = engine.renamed_files(&hash);
        self.with_entry(id, |e| {
            e.rec.name = name.to_string();
            e.rec.dir = new_folder.to_string_lossy().into_owned();
            if let Some(t) = e.rec.torrent.as_mut() {
                t.renames = renames;
            }
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub async fn rename_torrent_file(
        self: &Arc<Self>,
        id: &str,
        index: usize,
        name: &str,
    ) -> Result<()> {
        let rec = self.record(id)?;
        if rec.kind != Kind::Torrent {
            bail!("only files of a torrent can be renamed here");
        }
        let relative = clean_relative(name)?;
        let _turn = self.own_turn(id).await?;
        let (engine, hash) = self.torrent_handle_ready(&rec).await?;
        engine.rename_file(&hash, index, &relative).await?;
        let renames = engine.renamed_files(&hash);
        let shown = relative.to_string_lossy().replace('\\', "/");
        self.with_entry(id, |e| {
            if let Some(t) = e.rec.torrent.as_mut() {
                t.renames = renames;
                if let Some(f) = t.files.get_mut(index) {
                    f.name = shown.clone();
                }
            }
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub fn set_torrent_file_priority(&self, id: &str, files: &[usize], rank: u8) -> Result<()> {
        let rank = rank.clamp(1, 3);
        let (hash, ranks) = self
            .with_entry(id, |e| {
                let t = e.rec.torrent.as_mut()?;
                for i in files {
                    if *i >= t.files.len() {
                        continue;
                    }
                    if rank == 1 {
                        t.priorities.remove(i);
                    } else {
                        t.priorities.insert(*i, rank);
                    }
                }
                Some((t.info_hash.clone(), t.file_ranks()))
            })
            .flatten()
            .ok_or_else(|| anyhow!("torrent not found"))?;
        if let (Some(hash), Some(engine)) = (hash, self.torrent_ready.read().clone()) {
            engine.set_file_ranks(&hash, &ranks);
        }
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub(crate) fn ssl_dir(&self) -> std::path::PathBuf {
        self.paths.torrents.join("ssl")
    }

    pub async fn set_torrent_certificate(
        self: &Arc<Self>,
        id: &str,
        files: Option<(String, String)>,
    ) -> Result<()> {
        let hash = self
            .record(id)?
            .torrent
            .and_then(|t| t.info_hash)
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        if crate::torrent_ssl::state(&hash).is_none() {
            anyhow::bail!("this is not an SSL torrent");
        }
        let dir = self.ssl_dir();
        engine
            .change_certificate(&hash, move |hash| match files {
                Some((certificate, key)) => crate::torrent_ssl::install(
                    &dir,
                    hash,
                    std::path::Path::new(&certificate),
                    std::path::Path::new(&key),
                ),
                None => {
                    crate::torrent_ssl::remove(&dir, hash);
                    Ok(())
                }
            })
            .await?;
        self.emit_now();
        Ok(())
    }

    pub(super) fn remember_torrent_sources(&self) {
        for e in self.entries.lock().iter() {
            let Some(t) = e.rec.torrent.as_ref() else {
                continue;
            };
            let hash = t
                .info_hash
                .clone()
                .or_else(|| crate::trackers::magnet_info_hash(&t.source));
            if let Some(id) = hash.as_deref().and_then(crate::torrent::announce_id) {
                librqbit::set_sources_off(id.0, sources_off(t));
            }
        }
    }

    pub async fn set_torrent_sources(
        self: &Arc<Self>,
        id: &str,
        no_dht: bool,
        no_pex: bool,
        no_lsd: bool,
        web_seeds: Option<Vec<String>>,
    ) -> Result<()> {
        let web_seeds = web_seeds
            .map(|l| crate::trackers::parse_web_seeds(&l))
            .transpose()?;
        let (hash, off) = self
            .with_entry(id, |e| {
                let t = e.rec.torrent.as_mut()?;
                t.no_dht = no_dht;
                t.no_pex = no_pex;
                t.no_lsd = no_lsd;
                if web_seeds.is_some() {
                    t.web_seeds = web_seeds;
                }
                let hash = t
                    .info_hash
                    .clone()
                    .or_else(|| crate::trackers::magnet_info_hash(&t.source));
                Some((hash, sources_off(t)))
            })
            .flatten()
            .ok_or_else(|| anyhow!("torrent not found"))?;
        self.mark_dirty();
        self.persist();
        let engine = self.torrent_ready.read().clone();
        match (engine, hash) {
            (Some(engine), Some(hash)) => engine.change_sources(&hash, off).await?,
            (None, Some(hash)) => {
                if let Some(id) = crate::torrent::announce_id(&hash) {
                    librqbit::set_sources_off(id.0, off);
                }
            }
            _ => {}
        }
        self.emit_now();
        Ok(())
    }

    pub async fn merge_trackers(
        self: &Arc<Self>,
        id: &str,
        source: &str,
        file: Option<&str>,
    ) -> Result<usize> {
        let rec = self.record(id)?;
        let own = rec.torrent.ok_or_else(|| anyhow!("not a torrent"))?;
        let mut list = crate::trackers::magnet_trackers(source);
        let mut private = own.private;
        if let Some(file) = file {
            let meta = crate::trackers::read_metainfo(&crate::util::read_chosen(
                file,
                crate::util::LARGEST_TORRENT_FILE,
            )?);
            private |= meta.private;
            list.extend(meta.trackers);
        }
        if private {
            anyhow::bail!("private torrents use only their own trackers");
        }
        list.retain(|n| !own.removed_trackers.iter().any(|r| r.trim() == n.trim()));
        self.torrent_add_trackers(id, &list)
    }

    pub fn set_torrent_sharing(
        self: &Arc<Self>,
        id: &str,
        slots: Option<u32>,
        super_seed: bool,
        share: Option<crate::model::ShareLimit>,
    ) -> Result<()> {
        let share = share.map(|mut s| {
            if !s.ratio.is_finite() || s.ratio < 0.0 {
                s.ratio = 0.0;
            }
            s.ratio = s.ratio.min(10_000.0);
            s
        });
        self.with_entry(id, |e| {
            let t = e.rec.torrent.as_mut()?;
            if t.share != share {
                t.seed_override = false;
            }
            t.upload_slots = slots.map(|n| n.min(10_000));
            t.super_seed = super_seed;
            t.share = share;
            Some(())
        })
        .flatten()
        .ok_or_else(|| anyhow!("torrent not found"))?;
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub(crate) fn torrent_files_pending(rec: &DownloadRecord) -> bool {
        let Some(t) = rec.torrent.as_ref() else {
            return false;
        };
        t.move_when_done.is_some()
            || t.info_hash
                .as_deref()
                .is_some_and(crate::torrent_paths::has_part_names)
    }

    pub(crate) async fn finish_torrent_files(self: &Arc<Self>, id: &str) -> Result<()> {
        if FINISH_FAILED
            .lock()
            .get(id)
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60))
        {
            return Ok(());
        }
        if !FINISHING.lock().insert(id.to_string()) {
            return Ok(());
        }
        let result = self.finish_torrent_files_now(id).await;
        FINISHING.lock().remove(id);
        if result.is_err() {
            FINISH_FAILED
                .lock()
                .insert(id.to_string(), std::time::Instant::now());
        } else {
            FINISH_FAILED.lock().remove(id);
        }
        result
    }

    async fn finish_torrent_files_now(self: &Arc<Self>, id: &str) -> Result<()> {
        let _turn = self.own_turn(id).await?;
        let rec = self.record(id)?;
        let (engine, hash) = self.torrent_handle_ready(&rec).await?;
        if crate::torrent_paths::has_part_names(&hash) {
            engine.finish_part_names(&hash).await?;
        }
        let dest = rec.torrent.as_ref().and_then(|t| t.move_when_done.clone());
        if let Some(dest) = dest.filter(|d| !d.trim().is_empty()) {
            std::fs::create_dir_all(&dest).with_context(|| format!("could not create {dest}"))?;
            let rec = self.record(id)?;
            self.move_torrent(id, &rec, Path::new(&dest)).await?;
        }
        self.with_entry(id, |e| {
            if let Some(t) = e.rec.torrent.as_mut() {
                t.move_when_done = None;
            }
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub(crate) fn remember_torrent_places(&self) {
        for e in self.entries.lock().iter() {
            let Some(t) = e.rec.torrent.as_ref() else {
                continue;
            };
            let Some(hash) = t.info_hash.as_deref() else {
                continue;
            };
            let renames: std::collections::HashMap<usize, PathBuf> = t
                .renames
                .iter()
                .filter_map(|(k, v)| clean_relative(v).ok().map(|p| (*k, p)))
                .collect();
            crate::torrent_paths::remember_renames(hash, renames);
        }
    }
}

fn sources_off(t: &crate::model::TorrentOptions) -> librqbit::SourcesOff {
    librqbit::SourcesOff {
        dht: t.no_dht,
        pex: t.no_pex,
        lsd: t.no_lsd,
    }
}

pub(crate) fn category_save_dir(s: &Settings, category: Option<&str>) -> PathBuf {
    let base = PathBuf::from(if s.torrent_dir.trim().is_empty() {
        &s.download_dir
    } else {
        &s.torrent_dir
    });
    let Some(c) = category else {
        return base;
    };
    if let Some(name) = c.strip_prefix("custom:") {
        return s
            .custom_categories
            .iter()
            .find(|x| x.name == name)
            .map(|x| {
                if x.folder.trim().is_empty() {
                    base.join(safe_folder(&x.name))
                } else {
                    base.join(x.folder.trim())
                }
            })
            .unwrap_or(base);
    }
    match CATEGORIES.iter().find(|k| category_key(**k) == c) {
        Some(k) => s
            .category_folders
            .get(c)
            .filter(|f| !f.trim().is_empty())
            .map(|f| base.join(f.trim()))
            .unwrap_or_else(|| base.join(category_folder_name(*k, &s.category_folder_language))),
        None => base,
    }
}

#[cfg(test)]
mod auto_manage_tests {
    use super::*;

    #[test]
    fn the_folder_follows_the_category() {
        let mut s = Settings {
            download_dir: "/dl".into(),
            torrent_dir: "/dl/Torrents".into(),
            ..Settings::default()
        };
        s.category_folder_language = "en".into();
        assert_eq!(category_save_dir(&s, None), PathBuf::from("/dl/Torrents"));
        assert_eq!(
            category_save_dir(&s, Some("video")),
            PathBuf::from("/dl/Torrents").join(category_folder_name(Category::Video, "en"))
        );
        s.category_folders
            .insert("video".into(), "/media/films".into());
        assert_eq!(
            category_save_dir(&s, Some("video")),
            PathBuf::from("/media/films")
        );
        s.custom_categories.push(crate::settings::CustomCategory {
            name: "Linux: ISOs".into(),
            ..Default::default()
        });
        assert_eq!(
            category_save_dir(&s, Some("custom:Linux: ISOs")),
            PathBuf::from("/dl/Torrents").join("Linux_ ISOs")
        );
        assert_eq!(
            category_save_dir(&s, Some("custom:gone")),
            PathBuf::from("/dl/Torrents")
        );
        assert_eq!(
            category_save_dir(&s, Some("nonsense")),
            PathBuf::from("/dl/Torrents")
        );
        s.torrent_dir = " ".into();
        assert_eq!(category_save_dir(&s, None), PathBuf::from("/dl"));
    }

    #[test]
    fn active_and_seeding_time_are_saved_in_steps() {
        let mut p = (0, 0);
        assert_eq!(super::super::add_time(&mut p, true, false, 4_000), None);
        assert_eq!(super::super::add_time(&mut p, false, false, 9_000), None);
        assert_eq!(
            super::super::add_time(&mut p, true, true, 6_000),
            Some((10_000, 6_000))
        );
        assert_eq!(p, (0, 0));
    }

    #[test]
    fn the_switches_of_a_torrent_reach_the_engine_and_survive_a_restart() {
        let mut t = crate::model::TorrentOptions {
            no_dht: true,
            no_lsd: true,
            web_seeds: Some(vec!["https://a.example/".into()]),
            ..Default::default()
        };
        let off = sources_off(&t);
        assert!(off.dht && off.lsd && !off.pex);
        let saved = serde_json::to_string(&t).unwrap();
        let back: crate::model::TorrentOptions = serde_json::from_str(&saved).unwrap();
        assert_eq!(sources_off(&back), off);
        assert_eq!(back.web_seeds, t.web_seeds);
        t.no_dht = false;
        t.no_lsd = false;
        t.web_seeds = None;
        assert_eq!(sources_off(&t), Default::default());
        let plain = serde_json::to_string(&t).unwrap();
        assert!(
            !plain.contains("noDht") && !plain.contains("webSeeds"),
            "{plain}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_files_move_and_rename_with_their_unfinished_part() {
        let root = std::env::temp_dir().join(format!("mdm-plain-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let from = root.join("a");
        let to = root.join("b");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let file = from.join("video.mp4");
        std::fs::write(util::part_path(&file), b"half").unwrap();
        let own = |file: &Path| vec![(file.to_path_buf(), true), (util::part_path(file), true)];
        let moves = plain_moves(own(&file), &to).unwrap();
        assert_eq!(moves.len(), 1, "only files that exist are moved");
        apply_moves(moves).unwrap();
        let moved = to.join("video.mp4");
        assert_eq!(std::fs::read(util::part_path(&moved)).unwrap(), b"half");
        assert!(!util::part_path(&file).exists());

        let renamed = to.join("clip.mp4");
        let pairs = plain_renames(own(&moved), &renamed).unwrap();
        apply_moves(pairs).unwrap();
        assert_eq!(std::fs::read(util::part_path(&renamed)).unwrap(), b"half");

        std::fs::write(to.join("taken.mp4"), b"x").unwrap();
        assert!(plain_renames(own(&renamed), &to.join("taken.mp4")).is_err());
        std::fs::write(from.join("clip.mp4"), b"mine").unwrap();
        assert!(
            plain_moves(own(&renamed), &from).is_err(),
            "an unfinished file must not end where another file is"
        );
        std::fs::remove_file(from.join("clip.mp4")).unwrap();
        std::fs::write(from.join("clip.mp4.part"), b"other").unwrap();
        assert!(plain_moves(vec![(util::part_path(&renamed), true)], &from).is_err());

        let strange = vec![(renamed.clone(), false), (util::part_path(&renamed), true)];
        std::fs::create_dir_all(renamed.join("inside")).unwrap();
        let only_the_part = plain_moves(strange.clone(), &root).unwrap();
        assert_eq!(only_the_part.len(), 1, "a folder of someone else stays");
        assert_eq!(only_the_part[0].0, util::part_path(&renamed));
        let only_the_part = plain_renames(strange, &to.join("free.mp4")).unwrap();
        assert_eq!(only_the_part[0].1, util::part_path(&to.join("free.mp4")));
        assert_eq!(only_the_part.len(), 1);
        std::fs::remove_dir_all(&renamed).unwrap();

        std::fs::write(&renamed, b"done").unwrap();
        std::fs::write(root.join("in-the-way"), b"a file where a folder should be").unwrap();
        let blocked = vec![
            (renamed.clone(), root.join("c").join("clip.mp4")),
            (
                util::part_path(&renamed),
                root.join("in-the-way").join("clip.mp4.part"),
            ),
        ];
        assert!(apply_moves(blocked).is_err());
        assert_eq!(
            std::fs::read(&renamed).unwrap(),
            b"done",
            "a failed move puts the first file back"
        );
        assert_eq!(std::fs::read(util::part_path(&renamed)).unwrap(), b"half");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn names_are_cleaned_and_paths_stay_inside() {
        assert!(clean_name("  ").is_err());
        assert!(clean_name("..").is_err());
        assert_eq!(
            clean_relative("a/b\\c.mkv").unwrap(),
            ["a", "b", "c.mkv"].iter().collect::<PathBuf>()
        );
        assert!(clean_relative("/").is_err());
        assert!(clean_relative("../../etc/passwd").is_err());
        assert_eq!(
            clean_relative("x/./y.bin")
                .map(|p| p.components().count())
                .ok(),
            None
        );
    }
}
