use super::*;

pub(super) const SMALL_FILE: u64 = 10 * 1024 * 1024;
pub(super) const SMALL_FILE_SLOTS: usize = 4;

pub(super) fn is_small_file(rec: &DownloadRecord) -> bool {
    rec.kind == Kind::Http
        && rec.archive.is_none()
        && rec
            .total
            .is_some_and(|t| t <= SMALL_FILE && rec.downloaded < t)
}

pub(super) fn pick_queued(
    running: &[bool],
    queued: Vec<(String, bool)>,
    max: usize,
    extra: usize,
) -> Vec<String> {
    let mut all = running.len();
    let mut normal = running.iter().filter(|small| !**small).count();
    let mut picked = Vec::new();
    for (id, small) in queued {
        if all >= max + extra {
            break;
        }
        if !small {
            if normal >= max {
                continue;
            }
            normal += 1;
        }
        all += 1;
        picked.push(id);
    }
    picked
}

pub(super) fn first_place(entries: &[Entry], own: i64) -> i64 {
    entries
        .iter()
        .filter(|e| match e.rec.kind {
            Kind::Torrent => e.rec.status != Status::Completed,
            _ => is_waiting(e),
        })
        .map(|e| e.rec.queue_order - 1)
        .fold(own, i64::min)
}

pub(super) struct Waiting {
    pub(super) id: String,
    pub(super) order: i64,
    pub(super) priority: i8,
}

pub(super) fn priority_at(order: &[Waiting], place: usize, own: i8) -> i8 {
    let above = place.checked_sub(1).and_then(|i| order.get(i));
    let below = order.get(place);
    let own = below.map_or(own, |w| own.max(w.priority));
    above.map_or(own, |w| own.min(w.priority))
}

pub(super) fn is_waiting(e: &Entry) -> bool {
    e.rec.kind != Kind::Torrent && e.rec.status == Status::Queued && e.run.is_none()
}

impl Manager {
    pub(super) fn queue_places(entries: &[Entry]) -> std::collections::HashMap<&str, u32> {
        let mut waiting: Vec<&Entry> = entries.iter().filter(|e| is_waiting(e)).collect();
        waiting.sort_by_key(|e| e.rec.queue_key());
        waiting
            .iter()
            .enumerate()
            .map(|(i, w)| (w.rec.id.as_str(), i as u32 + 1))
            .collect()
    }

    pub fn move_in_queue(self: &Arc<Self>, id: &str, to: &str) -> Result<()> {
        {
            let mut entries = self.entries.lock();
            let mut order: Vec<Waiting> = entries
                .iter()
                .filter(|e| is_waiting(e))
                .map(|e| Waiting {
                    id: e.rec.id.clone(),
                    order: e.rec.queue_order,
                    priority: e.rec.priority,
                })
                .collect();
            order.sort_by_key(|w| (std::cmp::Reverse(w.priority), w.order));
            let from = order
                .iter()
                .position(|w| w.id == id)
                .ok_or_else(|| anyhow!("only queued downloads can be reordered"))?;
            let mut item = order.remove(from);
            let dest = match to {
                "up" => from.saturating_sub(1),
                "down" => (from + 1).min(order.len()),
                "top" => 0,
                "bottom" => order.len(),
                other => return Err(anyhow!("unknown queue move: {other}")),
            };
            item.priority = priority_at(&order, dest, item.priority);
            order.insert(dest, item);
            let base = order.iter().map(|w| w.order).min().unwrap_or_else(now_ms);
            for (i, w) in order.iter().enumerate() {
                if let Some(e) = entries.iter_mut().find(|e| e.rec.id == w.id) {
                    e.rec.queue_order = base + i as i64;
                    e.rec.priority = w.priority;
                }
            }
        }
        self.save_soon();
        Ok(())
    }

    pub fn set_priority(self: &Arc<Self>, ids: &[String], priority: i8) {
        for e in self.entries.lock().iter_mut() {
            if e.rec.kind != Kind::Torrent && ids.contains(&e.rec.id) {
                e.rec.priority = priority.clamp(-1, 1);
            }
        }
        self.schedule();
        self.save_soon();
        self.emit_now();
    }

    pub async fn start_now(self: &Arc<Self>, id: &str) -> Result<()> {
        self.resume(id).await?;
        if !self.with_entry(id, |e| e.ends_first()).unwrap_or(false) {
            self.start_waiting(id);
            return Ok(());
        }
        let this = self.clone();
        let id = id.to_string();
        tauri::async_runtime::spawn(async move {
            while this.with_entry(&id, |e| e.ends_first()).unwrap_or(false) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            this.start_waiting(&id);
        });
        Ok(())
    }

    fn start_waiting(self: &Arc<Self>, id: &str) {
        let waits = self.with_entry(id, |e| is_waiting(e)).unwrap_or(false);
        if waits && !self.leaving.load(Ordering::SeqCst) {
            self.auto.lock().plan_exempt.insert(id.to_string());
            self.start(id);
            self.emit_now();
        }
    }

    pub fn schedule(self: &Arc<Self>) {
        if self.leaving.load(Ordering::SeqCst) || self.plan_hour() == schedule::Hour::Stop {
            return;
        }
        let (max, extra) = {
            let s = self.settings.read();
            if s.sequential {
                (1, 0)
            } else if s.quick_small_files {
                (s.max_concurrent as usize, SMALL_FILE_SLOTS)
            } else {
                (s.max_concurrent as usize, 0)
            }
        };
        let to_start: Vec<String> = {
            let entries = self.entries.lock();
            let small = |e: &Entry| extra > 0 && is_small_file(&e.rec);
            let running: Vec<bool> = entries
                .iter()
                .filter(|e| e.run.is_some() && e.rec.kind != Kind::Torrent)
                .map(small)
                .collect();
            let mut queued: Vec<&Entry> = entries.iter().filter(|e| e.can_start()).collect();
            queued.sort_by_key(|e| e.rec.queue_key());
            let queued: Vec<(String, bool)> = queued
                .into_iter()
                .map(|e| (e.rec.id.clone(), small(e)))
                .collect();
            pick_queued(&running, queued, max, extra)
        };
        for id in to_start {
            self.start(&id);
        }
    }
}
