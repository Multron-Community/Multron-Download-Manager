import type { Settings } from '../types';

export const HOURS = 24;
export const CELLS = 7 * HOURS;
export type Hour = '0' | '1' | '2';
export type Plan = Pick<
  Settings,
  | 'weekPlanEnabled'
  | 'weekPlan'
  | 'scheduleHoldUntil'
  | 'schedulerEnabled'
  | 'schedulerStart'
  | 'schedulerStopEnabled'
  | 'schedulerStop'
  | 'schedulerDays'
  | 'altScheduleEnabled'
  | 'altScheduleFrom'
  | 'altScheduleTo'
  | 'altScheduleDays'
>;
export type Mode = 'off' | 'times' | 'week';
export type Change = { at: Date; to: 'start' | 'stop' | 'slow' | 'full' | 'wait' };

export function modeOf(s: Plan): Mode {
  if (s.weekPlanEnabled) return 'week';
  return s.schedulerEnabled || s.altScheduleEnabled ? 'times' : 'off';
}

export function weekday(d: Date): number {
  return (d.getDay() + 6) % 7;
}

export function cellAt(d: Date): number {
  return weekday(d) * HOURS + d.getHours();
}

export function hourOf(plan: string, cell: number): Hour {
  const c = plan[cell];
  return c === '1' || c === '2' ? c : '0';
}

export function paint(plan: string, a: number, b: number, brush: Hour): string {
  const rows = [Math.floor(a / HOURS), Math.floor(b / HOURS)].sort((x, y) => x - y);
  const cols = [a % HOURS, b % HOURS].sort((x, y) => x - y);
  let out = '';
  for (let i = 0; i < CELLS; i++) {
    const r = Math.floor(i / HOURS);
    const c = i % HOURS;
    out += r >= rows[0] && r <= rows[1] && c >= cols[0] && c <= cols[1] ? brush : hourOf(plan, i);
  }
  return out;
}

export function ready(kind: 'full' | 'night' | 'work'): string {
  let out = '';
  for (let i = 0; i < CELLS; i++) {
    const h = i % HOURS;
    const work = Math.floor(i / HOURS) < 5 && h >= 9 && h < 18;
    out += kind === 'night' ? (h < 8 ? '0' : '2') : kind === 'work' && work ? '1' : '0';
  }
  return out;
}

export function minutes(text: string): number {
  const m = /^(\d{1,2}):(\d{2})$/.exec(text);
  return m ? Number(m[1]) * 60 + Number(m[2]) : 0;
}

function on(day: Date, plus: number, at: number): Date {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + plus, Math.floor(at / 60), at % 60);
}

function slowAt(s: Plan, day: number, minute: number): boolean {
  const from = minutes(s.altScheduleFrom);
  const to = minutes(s.altScheduleTo);
  const has = (d: number) => s.altScheduleDays.includes((d + 7) % 7);
  if (from === to) return has(day);
  if (from < to) return has(day) && minute >= from && minute < to;
  return minute >= from ? has(day) : minute < to && has(day - 1);
}

export function stateAt(s: Plan, d: Date): Hour {
  if (s.scheduleHoldUntil > d.getTime()) return '0';
  if (s.weekPlanEnabled) return hourOf(s.weekPlan, cellAt(d));
  return s.altScheduleEnabled && slowAt(s, weekday(d), d.getHours() * 60 + d.getMinutes()) ? '1' : '0';
}

export function nextChange(s: Plan, now: Date): Change | null {
  if (s.scheduleHoldUntil > now.getTime()) return null;
  const names = { '0': 'full', '1': 'slow', '2': 'wait' } as const;
  if (s.weekPlanEnabled) {
    const current = stateAt(s, now);
    for (let i = 1; i <= CELLS; i++) {
      const at = new Date(now.getFullYear(), now.getMonth(), now.getDate(), now.getHours() + i);
      const then = hourOf(s.weekPlan, cellAt(at));
      if (then !== current) return { at, to: names[then] };
    }
    return null;
  }
  const found: Change[] = [];
  for (let plus = -1; plus <= 7; plus++) {
    const day = weekday(on(now, plus, 0));
    if (s.schedulerEnabled && s.schedulerDays.includes(day)) {
      const from = minutes(s.schedulerStart);
      const to = minutes(s.schedulerStop);
      found.push({ at: on(now, plus, from), to: 'start' });
      if (s.schedulerStopEnabled) found.push({ at: on(now, plus + (to > from ? 0 : 1), to), to: 'stop' });
    }
    if (s.altScheduleEnabled && s.altScheduleDays.includes(day)) {
      const from = minutes(s.altScheduleFrom);
      const to = minutes(s.altScheduleTo);
      if (from !== to) {
        found.push({ at: on(now, plus, from), to: 'slow' });
        found.push({ at: on(now, plus + (to > from ? 0 : 1), to), to: 'full' });
      }
    }
  }
  return found.filter((c) => c.at > now).sort((a, b) => a.at.getTime() - b.at.getTime())[0] ?? null;
}

export function dayBar(s: Plan, now: Date): Hour[] {
  return Array.from({ length: HOURS }, (_, h) => stateAt({ ...s, scheduleHoldUntil: 0 }, new Date(now.getFullYear(), now.getMonth(), now.getDate(), h)));
}
