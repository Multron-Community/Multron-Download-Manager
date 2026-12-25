import assert from 'node:assert/strict';
import { test } from 'node:test';
import { hiddenSides, sideways } from '../src/lib/edges.ts';
import { COLUMNS, DEFAULT_COLUMNS, fitColumns } from '../src/lib/torrents.ts';

test('a mark shows only on the side where something is hidden', () => {
  assert.deepEqual(hiddenSides(0, 500, 500), { start: false, end: false });
  assert.deepEqual(hiddenSides(0, 500, 502), { start: false, end: false });
  assert.deepEqual(hiddenSides(0, 500, 900), { start: false, end: true });
  assert.deepEqual(hiddenSides(200, 500, 900), { start: true, end: true });
  assert.deepEqual(hiddenSides(400, 500, 900), { start: true, end: false });
  assert.deepEqual(hiddenSides(-400, 500, 900), { start: true, end: false });
  assert.deepEqual(hiddenSides(-3, 500, 900), { start: true, end: true });
});

test('the wheel moves a wide part sideways only when it cannot move it down', () => {
  const wheel = (more = {}) => ({ deltaX: 0, deltaY: 120, shiftKey: false, ctrlKey: false, ...more });
  assert.equal(sideways(wheel(), false, true), 120);
  assert.equal(sideways(wheel({ deltaY: -120 }), false, true), -120);
  assert.equal(sideways(wheel(), true, true), 0);
  assert.equal(sideways(wheel(), false, false), 0);
  assert.equal(sideways(wheel({ shiftKey: true }), false, true), 0);
  assert.equal(sideways(wheel({ ctrlKey: true }), false, true), 0);
  assert.equal(sideways(wheel({ deltaX: 40 }), false, true), 0);
});

const sum = (list: number[]) => list.reduce((a, w) => a + w, 0);
const column = (width: number, least = width, fixed = false) => ({ width, least, fixed });

test('columns give way until everything fits', () => {
  const list = [column(300, 170), column(86, 74), column(130, 90), column(70, 50)];
  assert.deepEqual(fitColumns(list, 586), [300, 86, 130, 70]);
  assert.deepEqual(fitColumns(list, 900), [300, 86, 130, 70]);
  for (let room = 384; room < 586; room++) {
    const sizes = fitColumns(list, room);
    assert.ok(sum(sizes) <= room, `${sum(sizes)} in ${room}`);
    assert.ok(sum(sizes) > room - list.length, `${sum(sizes)} leaves room in ${room}`);
    sizes.forEach((w, i) => assert.ok(w >= list[i].least && w <= list[i].width));
  }
  for (const room of [383, 200, 0]) assert.deepEqual(fitColumns(list, room), [170, 74, 90, 50]);
});

test('the name gives way only when nothing else can', () => {
  const list = [{ ...column(300, 170), last: true }, column(130, 90), column(70, 50)];
  assert.deepEqual(fitColumns(list, 440), [300, 90, 50]);
  assert.deepEqual(fitColumns(list, 470), [300, 110, 60]);
  assert.deepEqual(fitColumns(list, 400), [260, 90, 50]);
  assert.deepEqual(fitColumns(list, 100), [170, 90, 50]);
  assert.deepEqual(fitColumns(list, 500), [300, 130, 70]);
});

test('a width the user chose stays as it is', () => {
  const list = [column(400, 170, true), column(130, 90), column(30, 50)];
  assert.deepEqual(fitColumns(list, 580), [400, 130, 50]);
  assert.deepEqual(fitColumns(list, 100), [400, 90, 50]);
  assert.equal(fitColumns(list, 560)[0], 400);
  assert.deepEqual(fitColumns([column(400, 170, true)], 100), [400]);
  assert.deepEqual(fitColumns([], 100), []);
});

test('the columns shown at first fit beside the sidebar of a new window', () => {
  const least = DEFAULT_COLUMNS.map((id) => COLUMNS.find((c) => c.id === id)!).map((c) => c.least ?? c.width);
  assert.ok(sum(least) <= 916, `${sum(least)} px`);
  for (const c of COLUMNS) assert.ok((c.least ?? c.width) <= c.width, c.id);
});
