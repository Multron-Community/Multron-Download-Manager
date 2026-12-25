import { test } from 'node:test';
import assert from 'node:assert/strict';
import { CELLS, cellAt, dayBar, modeOf, nextChange, paint, ready, stateAt, type Plan } from '../src/lib/schedule.ts';

const base: Plan = {
  weekPlanEnabled: false,
  weekPlan: ready('full'),
  scheduleHoldUntil: 0,
  schedulerEnabled: false,
  schedulerStart: '23:00',
  schedulerStopEnabled: true,
  schedulerStop: '06:00',
  schedulerDays: [4],
  altScheduleEnabled: false,
  altScheduleFrom: '22:00',
  altScheduleTo: '02:00',
  altScheduleDays: [4]
};
const at = (day: number, h: number, m = 0) => new Date(2026, 11, day, h, m);

test('the mode follows the switches', () => {
  assert.equal(modeOf(base), 'off');
  assert.equal(modeOf({ ...base, altScheduleEnabled: true }), 'times');
  assert.equal(modeOf({ ...base, schedulerEnabled: true, weekPlanEnabled: true }), 'week');
});

test('painting covers a rectangle from any corner', () => {
  const plan = paint(ready('full'), 2 * 24 + 5, 1 * 24 + 3, '2');
  assert.equal(plan.length, CELLS);
  assert.equal([...plan].filter((c) => c === '2').length, 6);
  assert.equal(plan[24 + 3], '2');
  assert.equal(plan[24 + 6], '0');
  assert.equal(paint('', 0, 0, '1').length, CELLS);
});

test('ready-made plans', () => {
  assert.equal(ready('night')[7], '0');
  assert.equal(ready('night')[8], '2');
  assert.equal(ready('work')[9], '1');
  assert.equal(ready('work')[5 * 24 + 9], '0');
});

test('a night that starts on friday ends on saturday', () => {
  const s = { ...base, schedulerEnabled: true };
  assert.deepEqual(nextChange(s, at(25, 12)), { at: at(25, 23), to: 'start' });
  assert.deepEqual(nextChange(s, at(26, 1)), { at: at(26, 6), to: 'stop' });
  assert.deepEqual(nextChange(s, at(26, 7)), { at: at(32, 23), to: 'start' });
  assert.equal(nextChange({ ...s, schedulerDays: [] }, at(25, 12)), null);
});

test('slow hours run over midnight', () => {
  const s = { ...base, altScheduleEnabled: true };
  assert.equal(stateAt(s, at(25, 21, 59)), '0');
  assert.equal(stateAt(s, at(25, 22)), '1');
  assert.equal(stateAt(s, at(26, 1, 59)), '1');
  assert.equal(stateAt(s, at(26, 2)), '0');
  assert.equal(stateAt(s, at(26, 23)), '0');
  assert.deepEqual(dayBar(s, at(26, 12)).slice(0, 3), ['1', '1', '0']);
});

test('the weekly plan names the next change', () => {
  const plan = paint(ready('full'), cellAt(at(25, 10)), cellAt(at(25, 11)), '2');
  const s = { ...base, weekPlanEnabled: true, weekPlan: plan };
  assert.deepEqual(nextChange(s, at(25, 9, 30)), { at: at(25, 10), to: 'wait' });
  assert.deepEqual(nextChange(s, at(25, 10, 30)), { at: at(25, 12), to: 'full' });
  assert.equal(nextChange({ ...s, weekPlan: ready('full') }, at(25, 9)), null);
  assert.equal(stateAt({ ...s, scheduleHoldUntil: at(26, 0).getTime() }, at(25, 10)), '0');
  assert.equal(nextChange({ ...s, scheduleHoldUntil: at(26, 0).getTime() }, at(25, 10)), null);
});

test('minutes count, not only hours', () => {
  const s = { ...base, altScheduleEnabled: true, altScheduleFrom: '09:30', altScheduleTo: '17:45' };
  assert.equal(stateAt(s, at(25, 9, 29)), '0');
  assert.equal(stateAt(s, at(25, 9, 30)), '1');
  assert.equal(stateAt(s, at(25, 17, 44)), '1');
  assert.equal(stateAt(s, at(25, 17, 45)), '0');
  assert.equal(stateAt(s, at(26, 12)), '0');
  assert.deepEqual(nextChange(s, at(25, 8)), { at: at(25, 9, 30), to: 'slow' });
  assert.deepEqual(nextChange(s, at(25, 9, 30)), { at: at(25, 17, 45), to: 'full' });
  assert.equal(stateAt({ ...s, altScheduleTo: '09:30' }, at(25, 3)), '1');
  assert.equal(nextChange({ ...s, altScheduleTo: '09:30' }, at(25, 3)), null);
});

test('a slow night ends on the next day', () => {
  const s = { ...base, altScheduleEnabled: true };
  assert.deepEqual(nextChange(s, at(25, 23)), { at: at(26, 2), to: 'full' });
});

test('the earliest of several changes comes first', () => {
  const s = { ...base, schedulerEnabled: true, schedulerDays: [0, 1, 2, 3, 4, 5, 6], schedulerStart: '12:00', schedulerStop: '14:00', altScheduleEnabled: true, altScheduleFrom: '13:00', altScheduleTo: '15:00' };
  const seen = [];
  for (let now = at(25, 11), n = 0; n < 4; n++) {
    const next = nextChange(s, now)!;
    seen.push(`${next.to} ${next.at.getHours()}`);
    now = next.at;
  }
  assert.deepEqual(seen, ['start 12', 'slow 13', 'stop 14', 'full 15']);
});

test('a window that ends when it starts lasts a whole day', () => {
  const s = { ...base, schedulerEnabled: true, schedulerStart: '08:00', schedulerStop: '08:00' };
  assert.deepEqual(nextChange(s, at(25, 9)), { at: at(26, 8), to: 'stop' });
});

test('cells and the hold end exactly on time', () => {
  assert.equal(cellAt(at(21, 0)), 0);
  assert.equal(cellAt(at(27, 23)), CELLS - 1);
  assert.equal(ready('work')[17], '1');
  assert.equal(ready('work')[18], '0');
  assert.equal(ready('work')[5 * 24 + 12], '0');
  assert.equal(ready('full').length, CELLS);
  const s = { ...base, weekPlanEnabled: true, weekPlan: '2'.repeat(CELLS), scheduleHoldUntil: at(25, 12).getTime() };
  assert.equal(stateAt(s, at(25, 11, 59)), '0');
  assert.equal(stateAt(s, at(25, 12)), '2');
  const free = { ...s, weekPlan: paint(s.weekPlan, cellAt(at(25, 13)), cellAt(at(25, 13)), '0') };
  assert.deepEqual(nextChange(free, at(25, 12)), { at: at(25, 13), to: 'full' });
});
