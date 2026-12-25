use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use super::*;
use crate::settings::parse_hhmm;

const HOURS: usize = 24;
pub const PLAN_CELLS: usize = 7 * HOURS;
const SHORT_DELAY_MINUTES: i64 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hour {
    #[default]
    Full,
    Slow,
    Stop,
}

pub fn clean_plan(plan: &str) -> String {
    let mut cells: String = plan
        .chars()
        .take(PLAN_CELLS)
        .map(|c| if matches!(c, '1' | '2') { c } else { '0' })
        .collect();
    while cells.len() < PLAN_CELLS {
        cells.push('0');
    }
    cells
}

pub fn hour_at(s: &Settings, now: &DateTime<Local>) -> Hour {
    if !s.week_plan_enabled || on_hold(s, now) {
        return Hour::Full;
    }
    let at = now.weekday().num_days_from_monday() as usize * HOURS + now.hour() as usize;
    match s.week_plan.as_bytes().get(at) {
        Some(b'1') => Hour::Slow,
        Some(b'2') => Hour::Stop,
        _ => Hour::Full,
    }
}

pub fn on_hold(s: &Settings, now: &DateTime<Local>) -> bool {
    s.schedule_hold_until > now.timestamp_millis()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Window {
    start: NaiveDateTime,
    stop: Option<NaiveDateTime>,
}

fn window_of(s: &Settings, day: NaiveDate) -> Option<Window> {
    let weekday = day.weekday().num_days_from_monday() as u8;
    if !s.scheduler_days.contains(&weekday) {
        return None;
    }
    let at = |day: NaiveDate, minute: u32| day.and_hms_opt(minute / 60, minute % 60, 0);
    let from = parse_hhmm(&s.scheduler_start)?;
    let start = at(day, from)?;
    let stop = if s.scheduler_stop_enabled {
        let to = parse_hhmm(&s.scheduler_stop)?;
        let end = if to > from {
            day
        } else {
            day.checked_add_days(Days::new(1))?
        };
        at(end, to)
    } else {
        None
    };
    Some(Window { start, stop })
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Fired {
    started: Option<NaiveDateTime>,
    stopped: Option<NaiveDateTime>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Start,
    Stop,
}

pub fn next_event(s: &Settings, now: NaiveDateTime, fired: &mut Fired) -> Option<Event> {
    let today = now.date();
    let recent = [today, today.checked_sub_days(Days::new(1))?];
    for w in recent.into_iter().filter_map(|d| window_of(s, d)) {
        if now < w.start {
            continue;
        }
        let over = w.stop.is_some_and(|stop| now >= stop);
        if over {
            if fired.started == Some(w.start) && fired.stopped != Some(w.start) {
                fired.stopped = Some(w.start);
                return Some(Event::Stop);
            }
            continue;
        }
        if fired.started == Some(w.start) {
            return None;
        }
        let late = (now - w.start).num_minutes();
        let may_be_late = s.scheduler_catch_up && (w.stop.is_some() || w.start.date() == today);
        fired.started = Some(w.start);
        if late < SHORT_DELAY_MINUTES || may_be_late {
            return Some(Event::Start);
        }
        return None;
    }
    None
}

fn local_ms(at: NaiveDateTime) -> Option<i64> {
    Local
        .from_local_datetime(&at)
        .earliest()
        .map(|t| t.timestamp_millis())
}

pub fn plan_changes_at(s: &Settings, now: &DateTime<Local>) -> Option<i64> {
    if on_hold(s, now) {
        return Some(s.schedule_hold_until);
    }
    if !s.week_plan_enabled {
        return None;
    }
    let current = hour_at(s, now);
    let mut at = now.naive_local().date().and_hms_opt(now.hour(), 0, 0)?;
    for _ in 0..PLAN_CELLS {
        at += chrono::Duration::hours(1);
        let cell = at.weekday().num_days_from_monday() as usize * HOURS + at.hour() as usize;
        let then = match s.week_plan.as_bytes().get(cell) {
            Some(b'1') => Hour::Slow,
            Some(b'2') => Hour::Stop,
            _ => Hour::Full,
        };
        if then != current {
            return local_ms(at);
        }
    }
    None
}

impl Manager {
    fn fired_file(&self) -> PathBuf {
        self.paths.data.join("scheduler.json")
    }

    pub fn plan_hour(&self) -> Hour {
        hour_at(&self.settings.read(), &Local::now())
    }

    pub(super) fn scheduler_tick(self: &Arc<Self>) {
        self.start_timed_downloads();
        let s = self.settings();
        let now = Local::now();
        if s.week_plan_enabled {
            self.follow_plan(hour_at(&s, &now));
            return;
        }
        self.follow_plan(Hour::Full);
        if !s.scheduler_enabled || on_hold(&s, &now) {
            return;
        }
        let event = {
            let mut st = self.auto.lock();
            let fired = st.fired.get_or_insert_with(|| {
                std::fs::read(self.fired_file())
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default()
            });
            let before = fired.clone();
            let event = next_event(&s, now.naive_local(), fired);
            if *fired != before {
                if let Ok(text) = serde_json::to_vec(fired) {
                    let _ = std::fs::write(self.fired_file(), text);
                }
            }
            event
        };
        let Some(event) = event else {
            return;
        };
        let only_later = s.scheduler_scope != "all";
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| !only_later || e.rec.later)
            .filter(|e| match event {
                Event::Start => e.rec.status == Status::Paused && e.rec.start_at.is_none(),
                Event::Stop => matches!(e.rec.status, Status::Active | Status::Queued),
            })
            .map(|e| e.rec.id.clone())
            .collect();
        tracing::info!("scheduler: {event:?} for {} downloads", ids.len());
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            for id in ids {
                let _ = match event {
                    Event::Start => this.resume(&id).await,
                    Event::Stop => this.pause(&id).await,
                };
            }
        });
    }

    fn follow_plan(self: &Arc<Self>, hour: Hour) {
        let before = std::mem::replace(&mut self.auto.lock().plan_hour, hour);
        if hour == Hour::Stop {
            self.hold_downloads();
        } else if before == Hour::Stop {
            self.auto.lock().plan_exempt.clear();
            self.schedule();
        }
        if before != hour {
            tracing::info!("weekly plan: {hour:?}");
            let _ = self.app.emit(EVT_STATS, &self.compute_global());
        }
    }

    fn hold_downloads(self: &Arc<Self>) {
        let exempt = self.auto.lock().plan_exempt.clone();
        let mut held = 0;
        for e in self.entries.lock().iter_mut() {
            if e.rec.kind == Kind::Torrent
                || e.rec.status != Status::Active
                || exempt.contains(&e.rec.id)
            {
                continue;
            }
            if let Some(run) = &e.run {
                e.rec.status = Status::Queued;
                run.cancel.cancel();
                held += 1;
            }
        }
        if held > 0 {
            self.mark_dirty();
            self.emit_now();
        }
    }

    fn start_timed_downloads(self: &Arc<Self>) {
        let now = now_ms();
        let due: Vec<String> = {
            let mut entries = self.entries.lock();
            entries
                .iter_mut()
                .filter(|e| e.rec.start_at.is_some_and(|at| at <= now))
                .map(|e| {
                    e.rec.start_at = None;
                    (e.rec.id.clone(), e.rec.status == Status::Paused)
                })
                .filter(|(_, waits)| *waits)
                .map(|(id, _)| id)
                .collect()
        };
        if due.is_empty() {
            return;
        }
        self.mark_dirty();
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            for id in due {
                let _ = this.resume(&id).await;
            }
        });
    }

    pub async fn set_start_time(self: &Arc<Self>, ids: &[String], at: Option<i64>) -> Result<()> {
        if at.is_some_and(|at| at <= now_ms()) {
            bail!("choose a time in the future");
        }
        for id in ids {
            let waiting = self
                .with_entry(id, |e| e.rec.status != Status::Completed)
                .unwrap_or(false);
            if !waiting {
                continue;
            }
            if at.is_some() {
                self.pause(id).await?;
            }
            self.with_entry(id, |e| e.rec.start_at = at);
        }
        self.mark_dirty();
        self.save_soon();
        self.emit_now();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn nightly() -> Settings {
        Settings {
            scheduler_enabled: true,
            scheduler_start: "23:00".into(),
            scheduler_stop_enabled: true,
            scheduler_stop: "06:00".into(),
            scheduler_days: vec![4],
            ..Default::default()
        }
    }

    #[test]
    fn a_night_that_starts_on_friday_stops_on_saturday() {
        let s = nightly();
        let mut fired = Fired::default();
        assert_eq!(next_event(&s, at(25, 22, 59), &mut fired), None);
        assert_eq!(
            next_event(&s, at(25, 23, 0), &mut fired),
            Some(Event::Start)
        );
        assert_eq!(next_event(&s, at(25, 23, 1), &mut fired), None);
        assert_eq!(next_event(&s, at(26, 5, 59), &mut fired), None);
        assert_eq!(next_event(&s, at(26, 6, 0), &mut fired), Some(Event::Stop));
        assert_eq!(next_event(&s, at(26, 6, 5), &mut fired), None);
        assert_eq!(next_event(&s, at(26, 23, 0), &mut fired), None);
    }

    #[test]
    fn a_missed_start_is_made_up_for_once() {
        let mut s = nightly();
        let mut fired = Fired::default();
        assert_eq!(next_event(&s, at(26, 2, 0), &mut fired), Some(Event::Start));
        assert_eq!(next_event(&s, at(26, 2, 10), &mut fired), None);
        assert_eq!(next_event(&s, at(26, 9, 0), &mut fired), Some(Event::Stop));

        s.scheduler_catch_up = false;
        let mut fired = Fired::default();
        assert_eq!(next_event(&s, at(26, 2, 0), &mut fired), None);
        assert_eq!(next_event(&s, at(26, 9, 0), &mut fired), Some(Event::Stop));

        s.scheduler_catch_up = true;
        s.scheduler_stop_enabled = false;
        let mut fired = Fired::default();
        assert_eq!(next_event(&s, at(26, 2, 0), &mut fired), None);
        assert_eq!(
            next_event(&s, at(25, 23, 30), &mut Fired::default()),
            Some(Event::Start)
        );
    }

    #[test]
    fn nothing_stops_what_the_schedule_did_not_start() {
        let s = nightly();
        let mut fired = Fired::default();
        assert_eq!(next_event(&s, at(26, 12, 0), &mut fired), None);
        assert_eq!(fired, Fired::default());
    }

    #[test]
    fn the_weekly_plan_picks_the_painted_hour() {
        let mut plan = vec![b'0'; PLAN_CELLS];
        plan[4 * HOURS + 9] = b'1';
        plan[4 * HOURS + 10] = b'2';
        let mut s = Settings {
            week_plan_enabled: true,
            week_plan: String::from_utf8(plan).unwrap(),
            ..Default::default()
        };
        let local = |t: NaiveDateTime| Local.from_local_datetime(&t).earliest().unwrap();
        assert_eq!(hour_at(&s, &local(at(25, 8, 59))), Hour::Full);
        assert_eq!(hour_at(&s, &local(at(25, 9, 0))), Hour::Slow);
        assert_eq!(hour_at(&s, &local(at(25, 10, 59))), Hour::Stop);
        assert_eq!(hour_at(&s, &local(at(25, 11, 0))), Hour::Full);
        assert_eq!(
            plan_changes_at(&s, &local(at(25, 9, 20))),
            Some(local(at(25, 10, 0)).timestamp_millis())
        );
        assert_eq!(
            plan_changes_at(&s, &local(at(25, 11, 0))),
            Some(local(at(25, 11, 0) + chrono::Duration::hours(7 * 24 - 2)).timestamp_millis())
        );
        s.schedule_hold_until = local(at(26, 0, 0)).timestamp_millis();
        assert_eq!(hour_at(&s, &local(at(25, 10, 0))), Hour::Full);
        s.schedule_hold_until = 0;
        s.week_plan_enabled = false;
        assert_eq!(hour_at(&s, &local(at(25, 10, 0))), Hour::Full);
    }

    #[test]
    fn damaged_plans_are_repaired() {
        assert_eq!(clean_plan("").len(), PLAN_CELLS);
        let odd = clean_plan(&"9ş1".repeat(100));
        assert_eq!(odd.len(), PLAN_CELLS);
        assert!(odd.starts_with("001"));
        let mut s = Settings {
            week_plan: "2".into(),
            week_plan_enabled: true,
            ..Default::default()
        };
        s = s.normalized();
        assert_eq!(s.week_plan.len(), PLAN_CELLS);
    }
}
