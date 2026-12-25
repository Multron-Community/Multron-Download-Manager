use super::*;

impl Manager {
    pub(super) fn privacy_on_exit(&self) {
        let s = self.settings();
        if s.privacy_clear_history_on_exit {
            self.history.clear();
        }
        if s.privacy_clear_finished_on_exit {
            self.entries
                .lock()
                .retain(|e| e.rec.status != Status::Completed);
        }
        if s.privacy_clear_cookies_on_exit {
            self.forget_cookies_now();
        }
        if s.privacy_clear_scans_on_exit {
            self.protection.clear_history();
        }
    }

    pub fn forget_cookies_now(&self) -> usize {
        let Ok(dir) = std::fs::read_dir(&self.paths.cookies) else {
            return 0;
        };
        dir.flatten()
            .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
            .count()
    }

    pub fn forget_old(&self) {
        let s = self.settings();
        let limit = |days: u32| util::now_ms() - i64::from(days) * 24 * 3600 * 1000;
        if s.history_keep_days > 0 {
            let gone = self.history.forget_before(limit(s.history_keep_days));
            if gone > 0 {
                tracing::info!("{gone} old downloads left the history");
            }
        }
        self.protection.prune(s.cloud_history_days);
    }

    fn forget_saved_copies(&self) {
        self.persist();
        util::forget_copies(&self.paths.db);
    }

    pub fn clear_traces(&self, what: &[String]) -> usize {
        let mut gone = 0;
        for kind in what {
            gone += match kind.as_str() {
                "history" => {
                    let n = self.history.list().len();
                    self.history.clear();
                    n
                }
                "finished" => {
                    let count = || self.entries.lock().len();
                    let before = count();
                    self.clear_finished();
                    self.forget_saved_copies();
                    before.saturating_sub(count())
                }
                "cookies" => {
                    self.forget_saved_copies();
                    self.forget_cookies_now()
                }
                "scans" => {
                    let n = self.protection.history().len();
                    self.protection.clear_history();
                    n
                }
                _ => 0,
            };
        }
        gone
    }

    pub async fn shutdown(&self) {
        self.leaving.store(true, Ordering::SeqCst);
        let began = std::time::Instant::now();
        let slow = |what: &str| {
            if began.elapsed() > Duration::from_secs(3) {
                tracing::warn!("closing: {what} after {} ms", began.elapsed().as_millis());
            }
        };
        let runs: Vec<CancellationToken> = self
            .entries
            .lock()
            .iter()
            .filter_map(|e| e.run.as_ref().map(|r| r.cancel.clone()))
            .collect();
        for c in &runs {
            c.cancel();
        }
        if !runs.is_empty() {
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        slow("downloads stopped");
        self.tick();
        self.privacy_on_exit();
        self.persist();
        slow("list saved");
        crate::media::end_helpers();
        slow("helpers ended");
        let s = self.settings();
        if s.privacy_clear_finished_on_exit || s.privacy_clear_cookies_on_exit {
            util::forget_copies(&self.paths.db);
        }
        if let Some(engine) = self.torrent_if_running() {
            engine.stop().await;
        }
        slow("torrents stopped");
    }
}
