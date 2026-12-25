use super::*;

pub(super) fn newly_sent(last: u64, now: u64) -> u64 {
    if now < last {
        now
    } else {
        now - last
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum OverallProgress {
    #[default]
    Idle,
    Unknown,
    Fraction(f64),
}

impl OverallProgress {
    pub fn percent(self) -> Option<u64> {
        match self {
            OverallProgress::Fraction(f) => Some((f * 100.0).floor().clamp(0.0, 100.0) as u64),
            _ => None,
        }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStats {
    pub download_speed: u64,
    pub upload_speed: u64,
    pub active: usize,
    pub queued: usize,
    #[serde(skip)]
    pub progress: OverallProgress,
    pub torrent: Option<crate::torrent::SessionStatus>,
    pub alt_speed: bool,
    pub away: bool,
    pub plan: schedule::Hour,
    pub plan_until: Option<i64>,
}

#[derive(Default)]
pub(super) struct SentViews {
    pub(super) order: Vec<String>,
    pub(super) hashes: Vec<u64>,
    pub(super) buf: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Changes {
    All,
    Some(Vec<usize>),
    None,
}

impl SentViews {
    pub(super) fn hash<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> u64 {
        self.buf.clear();
        let _ = serde_json::to_writer(&mut self.buf, v);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hasher::write(&mut h, &self.buf);
        std::hash::Hasher::finish(&h)
    }

    #[cfg(test)]
    pub(super) fn update(&mut self, views: &[DownloadView]) -> Changes {
        let now: Vec<(&str, u64)> = views
            .iter()
            .map(|v| {
                let h = self.hash(&crate::model::ViewRef {
                    record: &v.record,
                    live: &v.live,
                    queue_pos: v.queue_pos,
                });
                (v.record.id.as_str(), h)
            })
            .collect();
        self.update_hashes(&now)
    }

    pub(super) fn update_hashes(&mut self, now: &[(&str, u64)]) -> Changes {
        let same_order =
            self.order.len() == now.len() && self.order.iter().zip(now).all(|(a, (id, _))| a == id);
        if !same_order {
            self.order = now.iter().map(|(id, _)| id.to_string()).collect();
            self.hashes = now.iter().map(|(_, h)| *h).collect();
            return Changes::All;
        }
        let mut idx = Vec::new();
        for (i, (_, h)) in now.iter().enumerate() {
            if self.hashes[i] != *h {
                self.hashes[i] = *h;
                idx.push(i);
            }
        }
        if idx.is_empty() {
            Changes::None
        } else {
            Changes::Some(idx)
        }
    }
}

const SLOW_SAVE: Duration = Duration::from_secs(1);

pub(super) fn write_records(db: &Path, records: &[DownloadRecord]) {
    let began = Instant::now();
    let res = serde_json::to_vec(records)
        .map_err(anyhow::Error::from)
        .and_then(|b| crate::util::write_safely(db, &b).map_err(Into::into));
    if let Err(e) = res {
        tracing::error!("could not save downloads: {e:#}");
    }
    if began.elapsed() > SLOW_SAVE {
        tracing::warn!(
            "saving {} downloads took {} ms",
            records.len(),
            began.elapsed().as_millis()
        );
    }
}

pub(super) fn write_newer(written: &Mutex<u64>, db: &Path, seq: u64, records: &[DownloadRecord]) {
    let mut last = written.lock();
    if *last > seq {
        return;
    }
    write_records(db, records);
    *last = seq;
    crate::memory::give_back_after(records.len());
}

pub(super) fn write_together(
    written: &Mutex<u64>,
    db: &Path,
    tickets: &AtomicU64,
    snapshot: impl FnOnce() -> (u64, Vec<DownloadRecord>),
) {
    let ticket = tickets.fetch_add(1, Ordering::SeqCst) + 1;
    let mut last = written.lock();
    if *last > ticket {
        return;
    }
    let (seq, records) = snapshot();
    write_records(db, &records);
    *last = seq;
    crate::memory::give_back_after(records.len());
}

#[derive(Debug, PartialEq)]
pub(super) enum Turn {
    Now,
    After(Duration),
    Planned,
}

#[derive(Default)]
pub(super) struct Pace {
    pub(super) next: Option<Instant>,
    pub(super) planned: bool,
}

impl Pace {
    pub(super) fn ask(&mut self, now: Instant) -> Turn {
        match self.next.and_then(|next| next.checked_duration_since(now)) {
            Some(wait) if !wait.is_zero() => {
                if std::mem::replace(&mut self.planned, true) {
                    Turn::Planned
                } else {
                    Turn::After(wait)
                }
            }
            _ => Turn::Now,
        }
    }

    pub(super) fn sent(&mut self, now: Instant, items: usize) {
        self.next = Some(now + Self::gap(items));
    }

    pub(super) fn free(&mut self) {
        self.next = None;
        self.planned = false;
    }

    pub(super) fn gap(items: usize) -> Duration {
        Duration::from_millis((30 + items as u64 / 8).min(1500))
    }
}

pub(super) const SAVE_SOON: Duration = Duration::from_millis(200);

#[cfg(test)]
pub(super) fn view_hash(v: &DownloadView) -> u64 {
    SentViews::default().hash(&crate::model::ViewRef {
        record: &v.record,
        live: &v.live,
        queue_pos: v.queue_pos,
    })
}

impl Manager {
    pub fn views(&self) -> Vec<DownloadView> {
        let entries = self.entries.lock();
        crate::memory::give_back_after(entries.len());
        let places = Self::queue_places(&entries);
        let pos = |id: &str| places.get(id).copied();
        entries
            .iter()
            .map(|e| DownloadView {
                record: e.rec.clone(),
                live: e.live.clone(),
                queue_pos: pos(&e.rec.id),
            })
            .collect()
    }

    pub fn global_stats(&self) -> GlobalStats {
        self.last_global.lock().clone()
    }

    pub(super) fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.save_needed.store(true, Ordering::Relaxed);
    }

    pub(super) fn emit_now(&self) {
        let wait = self.pace.lock().ask(Instant::now());
        match wait {
            Turn::Now => {}
            Turn::Planned => return,
            Turn::After(wait) => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(wait).await;
                    if let Some(mgr) = app.try_state::<Arc<Manager>>() {
                        mgr.pace.lock().free();
                        mgr.emit_now();
                    }
                });
                return;
            }
        }
        let mut sent = self.sent.lock();
        let (changes, picked) = {
            let entries = self.entries.lock();
            let places = Self::queue_places(&entries);
            let view = |e: &Entry| DownloadView {
                record: e.rec.clone(),
                live: e.live.clone(),
                queue_pos: places.get(e.rec.id.as_str()).copied(),
            };
            let now: Vec<(&str, u64)> = entries
                .iter()
                .map(|e| {
                    let h = sent.hash(&crate::model::ViewRef {
                        record: &e.rec,
                        live: &e.live,
                        queue_pos: places.get(e.rec.id.as_str()).copied(),
                    });
                    (e.rec.id.as_str(), h)
                })
                .collect();
            let changes = sent.update_hashes(&now);
            let picked: Vec<DownloadView> = match &changes {
                Changes::All => entries.iter().map(view).collect(),
                Changes::Some(idx) => idx.iter().map(|&i| view(&entries[i])).collect(),
                Changes::None => Vec::new(),
            };
            (changes, picked)
        };
        self.pace.lock().sent(Instant::now(), picked.len());
        match changes {
            Changes::All => {
                let _ = self.app.emit(EVT_DOWNLOADS, &picked);
            }
            Changes::Some(_) => {
                let _ = self.app.emit(EVT_DOWNLOADS_PATCH, &picked);
            }
            Changes::None => {}
        }
    }

    pub(super) fn emit_stats(&self, stats: &GlobalStats) {
        let Ok(json) = serde_json::to_string(stats) else {
            return;
        };
        let mut last = self.stats_sent.lock();
        if last.as_deref() != Some(json.as_str()) {
            let _ = self.app.emit(EVT_STATS, stats);
            *last = Some(json);
        }
    }

    pub fn toast(&self, kind: &str, message: impl Into<String>) {
        let _ = self.app.emit(
            EVT_TOAST,
            serde_json::json!({ "kind": kind, "message": message.into() }),
        );
    }

    pub(crate) fn word(&self, key: &str) -> String {
        crate::i18n::t(&self.settings().language, key)
    }

    pub(super) fn in_background(&self) -> bool {
        !crate::window_work::main_focused()
    }

    pub(super) fn notify(&self, download: Option<&str>, title_key: &str, body: &str) {
        let s = self.settings();
        let body = if s.privacy_hide_names && matches!(title_key, "started" | "done" | "failed") {
            ""
        } else {
            body
        };
        let finished = matches!(title_key, "done" | "failed");
        if (title_key == "started" || finished)
            && !s.download_notices
            && !(finished && self.in_background())
        {
            return;
        }
        if title_key == "scan_cloud" && !s.scan_notices {
            return;
        }
        if matches!(title_key, "done" | "failed" | "threat" | "hash_bad")
            && !crate::window_work::main_focused()
        {
            let kind = if title_key == "done" {
                tauri::UserAttentionType::Informational
            } else {
                tauri::UserAttentionType::Critical
            };
            crate::window_work::call_attention(&self.app, kind);
        }
        if !s.notifications && title_key != "threat" {
            return;
        }
        let card_in_window = matches!(title_key, "started" | "done" | "failed" | "scan_cloud");
        if card_in_window && s.in_app_notices && !self.in_background() {
            return;
        }
        let ok = body.contains(&self.word("no_threat"));
        crate::notice::push(
            &self.app,
            title_key,
            crate::i18n::t(&s.language, title_key),
            body,
            download,
            ok,
        );
    }

    pub(super) fn snapshot(&self) -> (u64, Vec<DownloadRecord>) {
        let mut entries = self.entries.lock();
        let seq = self.save_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let forget = self.settings.read().forget_cookies;
        (
            seq,
            entries
                .iter_mut()
                .map(|e| {
                    if forget && e.rec.status == Status::Completed {
                        e.rec.cookie_header = None;
                    }
                    let mut rec = e.rec.clone();
                    if rec.status == Status::Paused && self.turns.goes_on(&rec.id) {
                        rec.status = Status::Queued;
                    }
                    rec
                })
                .collect(),
        )
    }

    pub fn persist(&self) {
        write_together(&self.persisting, &self.paths.db, &self.save_seq, || {
            self.snapshot()
        });
        self.history.flush();
    }

    pub async fn persisted(self: &Arc<Self>) {
        let this = self.clone();
        let _ = tokio::task::spawn_blocking(move || this.persist()).await;
    }

    pub(super) fn save_soon(self: &Arc<Self>) {
        self.mark_dirty();
        if self.save_planned.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(SAVE_SOON).await;
            this.save_planned.store(false, Ordering::SeqCst);
            this.persist_in_background();
        });
    }

    pub(super) fn persist_in_background(&self) {
        let (seq, records) = self.snapshot();
        let db = self.paths.db.clone();
        let lock = self.persisting.clone();
        tauri::async_runtime::spawn_blocking(move || {
            write_newer(&lock, &db, seq, &records);
        });
    }
}
