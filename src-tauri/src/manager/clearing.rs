use super::*;

struct Task {
    turn: u64,
    key: String,
    path: PathBuf,
    files: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Farewell {
    pub(super) shred: Option<u32>,
    pub(super) recycle: bool,
}

#[derive(Default)]
pub(super) struct Clearing {
    tasks: Mutex<Vec<Task>>,
    next: AtomicU64,
    done: tokio::sync::Notify,
}

pub(super) struct Cleared {
    all: Arc<Clearing>,
    turn: u64,
}

impl Drop for Cleared {
    fn drop(&mut self) {
        self.all.tasks.lock().retain(|t| t.turn != self.turn);
        self.all.done.notify_waiters();
    }
}

pub(super) fn key_of(rec: &DownloadRecord) -> String {
    rec.torrent
        .as_ref()
        .and_then(|t| t.info_hash.clone())
        .unwrap_or_else(|| rec.url.clone())
}

impl Clearing {
    pub(super) fn begin(self: &Arc<Self>, rec: &DownloadRecord) -> Cleared {
        let turn = self.next.fetch_add(1, Ordering::Relaxed);
        self.tasks.lock().push(Task {
            turn,
            key: key_of(rec),
            path: rec.path(),
            files: super::torrents::torrent_places(rec)
                .into_iter()
                .map(|(path, _)| path)
                .collect(),
        });
        Cleared {
            all: self.clone(),
            turn,
        }
    }

    pub(super) fn places(&self) -> Vec<PathBuf> {
        self.tasks
            .lock()
            .iter()
            .flat_map(|t| t.files.iter().chain(std::iter::once(&t.path)))
            .cloned()
            .collect()
    }

    fn holds(&self, key: &str, path: Option<&Path>) -> bool {
        self.tasks
            .lock()
            .iter()
            .any(|t| t.key == key || path.is_some_and(|p| p == t.path))
    }

    pub(super) async fn over(&self, key: &str, path: Option<&Path>) {
        loop {
            let done = self.done.notified();
            tokio::pin!(done);
            done.as_mut().enable();
            if !self.holds(key, path) {
                return;
            }
            done.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{TorrentFile, TorrentOptions};

    fn at(url: &str, name: &str) -> DownloadRecord {
        let mut rec = super::super::adding::blank_record(url);
        rec.dir = "/dl".into();
        rec.name = name.into();
        rec
    }

    async fn waits(all: &Clearing, key: &str, path: Option<&Path>) -> bool {
        tokio::time::timeout(Duration::from_millis(40), all.over(key, path))
            .await
            .is_err()
    }

    #[tokio::test]
    async fn a_new_download_waits_for_the_files_of_a_removed_one() {
        let all = Arc::new(Clearing::default());
        let old = at("https://a.example/r.bin", "r.bin");
        let (first, second) = (all.begin(&old), all.begin(&old));
        let same_name = at("https://b.example/x", "r.bin").path();
        let other = at("https://b.example/x", "other.bin").path();
        assert!(waits(&all, "https://a.example/r.bin", None).await);
        assert!(waits(&all, "https://b.example/x", Some(&same_name)).await);
        assert!(!waits(&all, "https://b.example/x", Some(&other)).await);
        assert_eq!(all.places().len(), 2);
        drop(first);
        assert!(waits(&all, "https://a.example/r.bin", None).await);
        let waiting = {
            let all = all.clone();
            tokio::spawn(async move { all.over("https://a.example/r.bin", None).await })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiting.is_finished());
        drop(second);
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("woken up")
            .unwrap();
        assert!(all.places().is_empty());
    }

    #[test]
    fn every_file_of_a_removed_torrent_stays_reserved() {
        let all = Arc::new(Clearing::default());
        let mut rec = at("magnet:?x", "Show");
        rec.torrent = Some(TorrentOptions {
            info_hash: Some("ab".into()),
            files: vec![TorrentFile {
                name: "e1.mkv".into(),
                length: 7,
                included: true,
            }],
            ..Default::default()
        });
        assert_eq!(key_of(&rec), "ab");
        let cleared = all.begin(&rec);
        assert_eq!(
            all.places(),
            [
                Path::new("/dl").join("e1.mkv"),
                Path::new("/dl").join("Show")
            ]
        );
        drop(cleared);
        assert!(all.places().is_empty());
    }
}
