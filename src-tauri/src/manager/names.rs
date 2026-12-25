use super::*;

pub(super) const PLACES_TO_TRY: usize = 50;
const LONGEST_HOLD: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_millis(500);

pub(super) fn owns_final(rec: &DownloadRecord, placed: bool) -> bool {
    let finished = placed
        || rec.status == Status::Completed
        || (rec.status == Status::Failed && rec.hash_state == HashState::Mismatch);
    finished && (rec.kind != Kind::Http || !rec.path().is_dir())
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

fn same_folder(a: &str, b: &str) -> bool {
    a == b || util::same_dir(a, b)
}

pub(super) fn name_in_use(entries: &[Entry], id: &str, dir: &str, name: &str) -> bool {
    entries.iter().any(|e| {
        e.rec.status != Status::Completed
            && e.rec.id != id
            && same_name(&e.rec.name, name)
            && same_folder(&e.rec.dir, dir)
    })
}

pub(super) fn free_name(entries: &Mutex<Vec<Entry>>, id: &str, dir: &str, name: &str) -> String {
    let taken: std::collections::HashSet<String> = entries
        .lock()
        .iter()
        .filter(|e| {
            e.rec.status != Status::Completed && e.rec.id != id && same_folder(&e.rec.dir, dir)
        })
        .map(|e| e.rec.name.to_lowercase())
        .collect();
    util::free_path(Path::new(dir), name, |n| taken.contains(&n.to_lowercase()))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string())
}

fn video_file(rec: &DownloadRecord) -> Option<&MediaOptions> {
    rec.media
        .as_ref()
        .filter(|m| !m.playlist && m.audio_url.is_none())
}

pub(super) fn copies(entries: &[Entry], rec: &DownloadRecord) -> Vec<u32> {
    let Some(new) = video_file(rec) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| e.rec.id != rec.id)
        .filter_map(|e| Some((&e.rec, video_file(&e.rec)?)))
        .filter(|(other, old)| {
            let same_output = match (&new.filename, &old.filename) {
                (Some(a), Some(b)) => same_name(a, b),
                (None, None) => rec.url == other.url,
                _ => false,
            };
            same_output
                && same_folder(&rec.dir, &other.dir)
                && (other.status != Status::Completed || other.path().exists())
        })
        .map(|(_, old)| old.copy)
        .collect()
}

pub(super) fn free_copy(entries: &Mutex<Vec<Entry>>, rec: &DownloadRecord) -> u32 {
    let taken = copies(&entries.lock(), rec);
    let named = video_file(rec).and_then(|m| m.filename.as_deref());
    (0..10_000)
        .find(|n| {
            !taken.contains(n)
                && !named.is_some_and(|name| media::output_exists(Path::new(&rec.dir), name, *n))
        })
        .unwrap_or(0)
}

pub(super) fn make_folder_again(dir: &Path) {
    if !dir.exists() && dir.parent().is_some_and(Path::is_dir) {
        if let Err(e) = std::fs::create_dir(dir) {
            tracing::warn!("could not make {} again: {e}", dir.display());
        }
    }
}

pub(super) fn started(rec: &DownloadRecord) -> bool {
    rec.downloaded > 0 || !rec.segments.is_empty()
}

impl Manager {
    pub(super) fn claim_name(&self, id: &str, dir: &str, wanted: &str) -> String {
        loop {
            let name = free_name(&self.entries, id, dir, wanted);
            let mut entries = self.entries.lock();
            if name_in_use(&entries, id, dir, &name) {
                continue;
            }
            if let Some(e) = entries.iter_mut().find(|e| e.rec.id == id) {
                e.rec.name = name.clone();
            }
            return name;
        }
    }

    pub(super) fn refuse_taken_name(&self, id: &str, dir: &Path, name: &str) -> Result<()> {
        if name_in_use(&self.entries.lock(), id, &dir.to_string_lossy(), name) {
            bail!("another download in the list already uses the name {name}");
        }
        Ok(())
    }

    pub(super) fn settle_place(&self, id: &str) -> Result<DownloadRecord> {
        let mut rec = self.record(id)?;
        std::fs::create_dir_all(&rec.dir)
            .with_context(|| format!("could not create the folder {}", rec.dir))?;
        if !started(&rec) && name_in_use(&self.entries.lock(), id, &rec.dir, &rec.name) {
            rec.name = self.claim_name(id, &rec.dir, &rec.name);
        }
        Ok(rec)
    }

    pub(super) async fn place_is_clear(
        &self,
        rec: &DownloadRecord,
        cancel: &CancellationToken,
    ) -> bool {
        let (key, path) = (super::clearing::key_of(rec), rec.path());
        tokio::select! {
            biased;
            _ = cancel.cancelled() => false,
            _ = self.clearing.over(&key, Some(&path)) => true,
        }
    }

    async fn rename_when_free(
        &self,
        id: &str,
        from: PathBuf,
        to: PathBuf,
    ) -> Result<std::io::Result<()>> {
        let began = std::time::Instant::now();
        loop {
            let (a, b) = (from.clone(), to.clone());
            let moved = tokio::task::spawn_blocking(move || util::rename_new(&a, &b)).await?;
            let held = matches!(&moved, Err(e) if util::held_by_another(e));
            if !held || began.elapsed() > LONGEST_HOLD || self.record(id).is_err() {
                return Ok(moved);
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    pub(super) async fn put_in_place(
        &self,
        id: &str,
        rec: &DownloadRecord,
        part: &Path,
    ) -> Result<PathBuf> {
        let size = std::fs::metadata(part).map(|m| m.len()).ok();
        let mut target = rec.path();
        let mut moved = Ok(());
        for _ in 0..PLACES_TO_TRY {
            if util::is_taken(&target) {
                target = Path::new(&rec.dir).join(self.claim_name(id, &rec.dir, &rec.name));
            }
            if let Some(size) = size {
                self.note_finishing(id, &target, size, false);
            }
            let (from, to) = (part.to_path_buf(), target.clone());
            moved = self.rename_when_free(id, from, to).await?;
            if !matches!(&moved, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists) {
                break;
            }
        }
        let moved =
            moved.with_context(|| format!("could not move the file into {}", target.display()));
        if moved.is_err() {
            self.forget_finishing(id);
            self.with_entry(id, |e| e.rec.name = rec.name.clone());
        }
        moved?;
        if self.with_entry(id, |e| e.live.placed = true).is_none() {
            let s = self.settings();
            let shred = s.shred_downloads.then_some(s.shred_passes);
            self.forget_finishing(id);
            self.erase(vec![target], shred).await;
            bail!("the download was removed while it was finishing");
        }
        Ok(target)
    }
}
