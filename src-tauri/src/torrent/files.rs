use super::*;

pub(super) fn file_url(p: &Path) -> Option<String> {
    url::Url::from_file_path(p).ok().map(|u| u.to_string())
}

impl TorrentEngine {
    pub fn torrents_under(&self, dir: &Path) -> Vec<String> {
        self.session.with_torrents(|it| {
            it.filter(|(_, h)| h.output_folder().starts_with(dir))
                .map(|(_, h)| h.info_hash().as_string())
                .collect()
        })
    }

    pub(super) fn files_of(&self, handle: &ManagedTorrent) -> Vec<TorrentFile> {
        let only = handle.only_files();
        handle
            .metadata
            .load_full()
            .map(|m| {
                m.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(i, d)| TorrentFile {
                        name: d.filename.to_string(),
                        length: d.len,
                        included: only.as_ref().map(|o| o.contains(&i)).unwrap_or(true),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) async fn while_paused<R: Send + 'static>(
        &self,
        hash: &str,
        work: impl FnOnce() -> Result<R> + Send + 'static,
    ) -> Result<R> {
        let (_turn, h) = self.quiet_turn(hash).await?;
        let key = h.info_hash().as_string();
        let runs = !h.is_paused();
        let wanted = runs && !self.pending_pauses.lock().contains(&key);
        let hold = self.turns.hold(&key, wanted);
        if runs {
            self.remember_peers(&h);
            self.session.pause(&h).await?;
        }
        let result = tokio::task::spawn_blocking(work).await?;
        if hold.over() {
            if let Err(e) = self.session.unpause(&h).await {
                tracing::warn!("could not start {hash} again after moving its files: {e:#}");
            } else {
                self.meet_remembered_peers(&h);
            }
        }
        result
    }

    pub fn being_checked(&self, hash: &str) -> bool {
        self.handle(hash).is_some_and(|h| is_checking(&h))
    }

    async fn quiet_turn(&self, hash: &str) -> Result<(crate::turns::Turn, Arc<ManagedTorrent>)> {
        let deadline = std::time::Instant::now() + Duration::from_secs(600);
        loop {
            let turn = self.turns.take(&hash.to_ascii_lowercase()).await;
            let h = self
                .handle(hash)
                .ok_or_else(|| anyhow!("the torrent is not running"))?;
            if !is_checking(&h) {
                return Ok((turn, h));
            }
            drop(turn);
            if std::time::Instant::now() > deadline {
                bail!("the torrent is still being checked; try again when the check is done");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    pub(super) fn multi_file(h: &ManagedTorrent) -> bool {
        h.metadata
            .load_full()
            .is_some_and(|m| m.info.info().files.is_some())
    }

    pub fn folder_after_move(
        &self,
        hash: &str,
        target: &Path,
        own: Option<bool>,
    ) -> Result<PathBuf> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let out = h.output_folder();
        Ok(
            match (own.unwrap_or_else(|| Self::multi_file(&h)), out.file_name()) {
                (true, Some(name)) => target.join(name),
                _ => target.to_path_buf(),
            },
        )
    }

    pub async fn move_storage(
        &self,
        hash: &str,
        target: &Path,
        own: Option<bool>,
    ) -> Result<PathBuf> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let new_out = self.folder_after_move(hash, target, own)?;
        let key = hash.to_string();
        let to = new_out.clone();
        self.while_paused(hash, move || crate::torrent_paths::move_root(&key, &to))
            .await?;
        self.session.set_output_folder(&h, new_out.clone()).await;
        Ok(new_out)
    }

    pub async fn rename_torrent(
        &self,
        hash: &str,
        name: &str,
        own: Option<bool>,
    ) -> Result<PathBuf> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let out = h.output_folder();
        let multi = Self::multi_file(&h);
        if multi && own == Some(false) {
            return Ok(out);
        }
        if own.unwrap_or(multi) {
            let parent = out
                .parent()
                .ok_or_else(|| anyhow!("the torrent's folder has no parent folder"))?;
            let new_out = parent.join(name);
            let key = hash.to_string();
            let to = new_out.clone();
            self.while_paused(hash, move || crate::torrent_paths::move_root(&key, &to))
                .await?;
            self.session.set_output_folder(&h, new_out.clone()).await;
            Ok(new_out)
        } else {
            self.rename_file(hash, 0, Path::new(name)).await?;
            Ok(out)
        }
    }

    pub async fn rename_file(&self, hash: &str, index: usize, relative: &Path) -> Result<()> {
        let key = hash.to_string();
        let rel = relative.to_path_buf();
        self.while_paused(hash, move || {
            crate::torrent_paths::rename_file(&key, index, &rel).map(|_| ())
        })
        .await
    }

    pub fn renamed_files(&self, hash: &str) -> std::collections::BTreeMap<usize, String> {
        crate::torrent_paths::renames_of(hash)
    }

    pub async fn finish_part_names(&self, hash: &str) -> Result<usize> {
        let key = hash.to_string();
        self.while_paused(hash, move || crate::torrent_paths::finish_part_names(&key))
            .await
    }

    pub fn set_file_ranks(&self, hash: &str, ranks: &[u8]) {
        if let Some(h) = self.handle(hash) {
            h.set_file_ranks(ranks);
        }
    }

    pub async fn set_only_files(&self, hash: &str, files: &[usize]) -> Result<()> {
        let set: HashSet<usize> = files.iter().copied().collect();
        if set.is_empty() {
            bail!("select at least one file");
        }
        let (_turn, h) = self.quiet_turn(hash).await?;
        let before = h.only_files();
        let added: Vec<usize> = set
            .iter()
            .copied()
            .filter(|i| before.as_ref().is_some_and(|b| !b.contains(i)))
            .collect();
        let widened = !added.is_empty();
        if widened {
            let hash = h.info_hash().as_string();
            let folder = h.output_folder().to_path_buf();
            let plain: Vec<(PathBuf, u64)> = h
                .metadata
                .load_full()
                .map(|m| {
                    added
                        .iter()
                        .filter_map(|&i| m.file_infos.get(i))
                        .filter(|fi| !fi.attrs.padding)
                        .map(|fi| (folder.join(&fi.relative_filename), fi.len))
                        .collect()
                })
                .unwrap_or_default();
            tokio::task::spawn_blocking(move || {
                if !crate::torrent_paths::set_file_lengths(&hash, &folder, &added) {
                    crate::torrent_paths::set_plain_lengths(&plain);
                }
            })
            .await?;
        }
        self.session.update_only_files(&h, &set).await?;
        if widened {
            let session = self.session.clone();
            tokio::spawn(async move {
                for wait in [400, 2000] {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    let same = h
                        .only_files()
                        .is_some_and(|now| now.iter().copied().collect::<HashSet<_>>() == set);
                    if !same || h.is_paused() || h.stats().finished {
                        return;
                    }
                    if let Err(e) = session.update_only_files(&h, &set).await {
                        tracing::debug!("could not refresh the file selection: {e:#}");
                        return;
                    }
                }
            });
        }
        Ok(())
    }

    pub async fn stream(&self, hash: &str, file: usize) -> Result<(Box<dyn ReadSeek>, u64)> {
        let id = TorrentIdOrHash::parse(hash)?;
        let stream = self.api.api_stream(id, file).await?;
        let len = stream.len();
        Ok((Box::new(stream), len))
    }

    pub fn files(&self, hash: &str) -> Vec<TorrentFile> {
        self.handle(hash)
            .map(|h| self.files_of(&h))
            .unwrap_or_default()
    }
}
