use super::*;

pub fn in_schedule(s: &Settings, weekday: u8, minute: u32) -> bool {
    let (Some(from), Some(to)) = (
        parse_hhmm(&s.alt_schedule_from),
        parse_hhmm(&s.alt_schedule_to),
    ) else {
        return false;
    };
    let day_ok = |d: u8| s.alt_schedule_days.contains(&d);
    if from == to {
        return day_ok(weekday);
    }
    if from < to {
        day_ok(weekday) && minute >= from && minute < to
    } else if minute >= from {
        day_ok(weekday)
    } else {
        minute < to && day_ok((weekday + 6) % 7)
    }
}

pub(super) struct InQueue {
    pub(super) seeds: bool,
    pub(super) order: i64,
    pub(super) slow: bool,
}

pub(super) fn may_run<'a>(
    queue: impl Iterator<Item = &'a InQueue>,
    (downloads, seeds, all): (u32, u32, u32),
) -> Vec<bool> {
    let (mut downloading, mut seeding) = (0u32, 0u32);
    queue
        .map(|q| {
            if q.slow {
                return true;
            }
            let (count, most) = if q.seeds {
                (seeding, seeds)
            } else {
                (downloading, downloads)
            };
            let fits = (most == 0 || count < most) && (all == 0 || downloading + seeding < all);
            if fits && q.seeds {
                seeding += 1;
            } else if fits {
                downloading += 1;
            }
            fits
        })
        .collect()
}

pub(super) fn queue_slot(
    t: &crate::model::TorrentOptions,
    status: Status,
    finished: bool,
    seed_after: bool,
) -> Option<bool> {
    if t.info_hash.is_none() || t.user_paused || t.seed_done || t.forced {
        return None;
    }
    if status == Status::Failed || (finished && !seed_after) {
        return None;
    }
    Some(finished)
}

pub(super) fn category_share<'a>(
    s: &'a crate::settings::Settings,
    category: Option<&str>,
) -> Option<&'a crate::model::ShareLimit> {
    let name = category?.strip_prefix("custom:")?;
    s.custom_categories
        .iter()
        .find(|c| c.name == name)?
        .share
        .as_ref()
}

pub(crate) fn share_limit_reached(
    all: bool,
    limit: &crate::model::ShareLimit,
    uploaded: u64,
    total: u64,
    done_at: i64,
    last_active: Option<i64>,
    now: i64,
) -> bool {
    let ratio_hit = limit.ratio > 0.0 && total > 0 && uploaded as f64 >= total as f64 * limit.ratio;
    let time_hit = limit.minutes > 0 && now - done_at >= limit.minutes as i64 * 60_000;
    let idle_since = last_active.unwrap_or(done_at).max(done_at);
    let idle_hit =
        limit.inactive_minutes > 0 && now - idle_since >= limit.inactive_minutes as i64 * 60_000;
    if !all {
        return ratio_hit || time_hit || idle_hit;
    }
    let set = [
        (limit.ratio > 0.0, ratio_hit),
        (limit.minutes > 0, time_hit),
        (limit.inactive_minutes > 0, idle_hit),
    ];
    set.iter().any(|(on, _)| *on) && set.iter().all(|(on, hit)| !on || *hit)
}

impl Manager {
    pub fn alt_active(&self) -> bool {
        let s = self.settings.read();
        let now = Local::now();
        if s.alt_speed_enabled {
            return true;
        }
        if s.week_plan_enabled {
            return schedule::hour_at(&s, &now) == schedule::Hour::Slow;
        }
        if !s.alt_schedule_enabled || schedule::on_hold(&s, &now) {
            return false;
        }
        in_schedule(
            &s,
            now.weekday().num_days_from_monday() as u8,
            now.hour() * 60 + now.minute(),
        )
    }

    pub(in crate::manager) fn reset_applied_limits(&self) {
        self.auto.lock().applied = None;
    }

    pub fn lifting_limits(&self) -> bool {
        let limited = {
            let s = self.settings.read();
            s.speed_limit > 0 || s.torrent_download_limit > 0
        };
        (limited || self.alt_active()) && self.user_away()
    }

    pub(in crate::manager) fn effective_limits(&self) -> (u64, u64, u64) {
        let s = self.settings();
        let mut limits = if self.alt_active() {
            (
                s.alt_download_limit,
                s.alt_upload_limit,
                s.alt_download_limit,
            )
        } else {
            (
                s.torrent_download_limit,
                s.torrent_upload_limit,
                s.speed_limit,
            )
        };
        if self.user_away() {
            limits.0 = 0;
            limits.2 = 0;
        }
        limits
    }

    pub(in crate::manager) fn apply_effective_limits(&self) {
        let limits = self.effective_limits();
        let changed = {
            let mut st = self.auto.lock();
            let changed = st.applied != Some(limits);
            st.applied = Some(limits);
            changed
        };
        if !changed {
            return;
        }
        self.global_limit.set_rate(limits.2 * 1024);
        if let Some(engine) = self.torrent_if_running() {
            engine.apply_limits(limits.0, limits.1);
        }
        let _ = self.app.emit(EVT_STATS, &self.compute_global());
    }

    pub(super) fn torrent_queue(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let s = self.settings();
        let stopped = schedule::hour_at(&s, &Local::now()) == schedule::Hour::Stop;
        let mut to_pause = Vec::new();
        let mut to_resume = Vec::new();
        {
            let mut entries = self.entries.lock();
            let mut slow_since = self.torrent_idle.lock();
            let mut waiting: Vec<(usize, InQueue)> = Vec::new();
            for (i, e) in entries.iter().enumerate() {
                let Some(t) = e.rec.torrent.as_ref() else {
                    continue;
                };
                if e.rec.kind != Kind::Torrent {
                    continue;
                }
                let Some(seeds) = queue_slot(
                    t,
                    e.rec.status,
                    e.rec.completed_at.is_some(),
                    s.seed_after_complete,
                ) else {
                    slow_since.remove(&e.rec.id);
                    continue;
                };
                let idle = s.torrent_ignore_slow
                    && !t.queued
                    && e.live.phase.is_none()
                    && e.live.speed < u64::from(s.torrent_slow_down) * 1024
                    && e.live.upload_speed < u64::from(s.torrent_slow_up) * 1024;
                let slow = if idle {
                    slow_since
                        .entry(e.rec.id.clone())
                        .or_insert_with(std::time::Instant::now)
                        .elapsed()
                        .as_secs()
                        >= u64::from(s.torrent_slow_secs)
                } else {
                    slow_since.remove(&e.rec.id);
                    false
                };
                waiting.push((
                    i,
                    InQueue {
                        seeds,
                        order: e.rec.queue_order,
                        slow,
                    },
                ));
            }
            drop(slow_since);
            let limits = (
                s.torrent_max_active_downloads,
                s.torrent_max_active_seeds,
                s.torrent_max_active,
            );
            waiting.sort_by_key(|(_, q)| (q.seeds, q.order));
            let allowed = if stopped {
                vec![false; waiting.len()]
            } else {
                may_run(waiting.iter().map(|(_, q)| q), limits)
            };
            for ((idx, _), allowed) in waiting.iter().zip(allowed) {
                let e = &mut entries[*idx];
                let finished = e.rec.completed_at.is_some();
                let Some(t) = e.rec.torrent.as_mut() else {
                    continue;
                };
                let hash = t.info_hash.clone().unwrap_or_default();
                if allowed && t.queued {
                    t.queued = false;
                    if !finished {
                        e.rec.status = Status::Active;
                    }
                    to_resume.push(hash);
                } else if !allowed && !t.queued {
                    t.queued = true;
                    if !finished {
                        e.rec.status = Status::Queued;
                    }
                    to_pause.push(hash);
                }
            }
        }
        if to_pause.is_empty() && to_resume.is_empty() {
            return;
        }
        self.mark_dirty();
        let engine = engine.clone();
        tauri::async_runtime::spawn(async move {
            for h in to_pause {
                let _ = engine.pause(&h).await;
            }
            for h in to_resume {
                let _ = engine.resume(&h).await;
            }
        });
    }

    pub(super) fn seeding_limits(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let s = self.settings();
        let global = crate::model::ShareLimit {
            ratio: s.seed_ratio,
            minutes: s.seed_time_limit,
            inactive_minutes: s.seed_inactive_limit,
        };
        let now = now_ms();
        let mut hits: Vec<(String, String, String)> = Vec::new();
        {
            let mut entries = self.entries.lock();
            for e in entries.iter_mut() {
                let (Some(done_at), Some(total)) = (e.rec.completed_at, e.rec.total) else {
                    continue;
                };
                let name = e.rec.name.clone();
                let id = e.rec.id.clone();
                let of_category = category_share(&s, e.rec.category_override.as_deref());
                let Some(t) = e.rec.torrent.as_mut() else {
                    continue;
                };
                if t.seed_done || t.user_paused || t.seed_override || t.info_hash.is_none() {
                    continue;
                }
                let limit = t.share.as_ref().or(of_category).unwrap_or(&global);
                if share_limit_reached(
                    s.seed_limits_all,
                    limit,
                    t.uploaded,
                    total,
                    done_at,
                    t.last_active,
                    now,
                ) {
                    t.seed_done = true;
                    hits.push((id, t.info_hash.clone().unwrap_or_default(), name));
                }
            }
        }
        if hits.is_empty() {
            return;
        }
        self.mark_dirty();
        let this = self.clone();
        let engine = engine.clone();
        let action = s.seed_limit_action.clone();
        tauri::async_runtime::spawn(async move {
            for (id, hash, name) in hits {
                match action.as_str() {
                    "remove" => {
                        let _ = this.remove(&id, false).await;
                    }
                    "delete" => {
                        let _ = this.remove(&id, true).await;
                    }
                    _ => {
                        let _ = engine.pause(&hash).await;
                    }
                }
                tracing::info!("seeding limit reached for {name}");
            }
        });
    }
}

#[cfg(test)]
mod share_tests;
