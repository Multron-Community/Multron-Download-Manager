import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Heights, offsetOf, scrollToShow, sliceOf } from '../src/lib/windowed.ts';

const fixed = (h: number) => () => h;

test('an empty list draws nothing', () => {
  assert.deepEqual(sliceOf(0, fixed(20), 0, 500), { start: 0, end: 0, top: 0, bottom: 0 });
  assert.deepEqual(sliceOf(-3, fixed(20), 0, 500), { start: 0, end: 0, top: 0, bottom: 0 });
});

test('only the rows on screen and a few around them are drawn', () => {
  const s = sliceOf(10_000, fixed(20), 0, 200, 5);
  assert.equal(s.start, 0);
  assert.equal(s.end, 15);
  assert.equal(s.top, 0);
  assert.equal(s.bottom, (10_000 - 15) * 20);
});

test('the space of rows that are not drawn is kept, so the scrollbar does not move', () => {
  for (const top of [0, 7, 19, 20, 21, 1000, 55_555, 199_800]) {
    const s = sliceOf(10_000, fixed(20), top, 200, 3);
    const drawn = (s.end - s.start) * 20;
    assert.equal(s.top + drawn + s.bottom, 200_000, `at ${top}`);
    assert.equal(s.top, s.start * 20);
    assert.ok(s.top <= Math.max(0, top), `nothing above the screen is missing at ${top}`);
    assert.ok(s.top + drawn >= Math.min(200_000, top + 200), `nothing below the top of the screen is missing at ${top}`);
  }
});

test('the middle of a long list starts at the right row', () => {
  const s = sliceOf(1000, fixed(10), 505, 100, 0);
  assert.equal(s.start, 50);
  assert.equal(s.end, 61);
  assert.equal(s.top, 500);
  assert.equal(s.bottom, (1000 - 61) * 10);
});

test('scrolling past the end shows the last rows and nothing beyond', () => {
  const s = sliceOf(100, fixed(10), 5000, 100, 2);
  assert.equal(s.end, 100);
  assert.equal(s.start, 97);
  assert.equal(s.bottom, 0);
  assert.equal(s.top, 970);
});

test('rows of different heights are placed by their own height', () => {
  const h = [10, 50, 10, 50, 10, 50, 10, 50];
  const size = (i: number) => h[i];
  const s = sliceOf(h.length, size, 65, 20, 0);
  assert.equal(s.start, 2);
  assert.equal(s.end, 4);
  assert.equal(s.top, 60);
  assert.equal(s.bottom, 120);
  assert.equal(offsetOf(4, size), 120);
  assert.equal(offsetOf(0, size), 0);
});

test('negative heights and a negative scroll position are treated as zero', () => {
  const s = sliceOf(5, (i) => (i === 1 ? -40 : 10), -30, 15, 0);
  assert.equal(s.start, 0);
  assert.equal(s.top, 0);
  assert.equal(s.end, 3);
  assert.equal(s.bottom, 20);
  assert.equal(offsetOf(3, (i) => (i === 1 ? -40 : 10)), 20);
});

test('a row out of view is scrolled just enough to show it', () => {
  const size = fixed(20);
  assert.equal(scrollToShow(0, size, 100, 200), 0);
  assert.equal(scrollToShow(5, size, 100, 200), 100);
  assert.equal(scrollToShow(14, size, 100, 200), 100);
  assert.equal(scrollToShow(15, size, 100, 200), 120);
  assert.equal(scrollToShow(40, size, 0, 200), 620);
  assert.equal(scrollToShow(3, size, 200, 200), 60);
  assert.equal(scrollToShow(0, fixed(500), 0, 200), 0);
});

test('heights that were not measured yet use the average of the measured ones', () => {
  const h = new Heights(30);
  assert.equal(h.get('x'), 30);
  assert.equal(h.set('a', 10), true);
  assert.equal(h.set('b', 50), true);
  assert.equal(h.get('x'), 30);
  assert.equal(h.get('a'), 10);
  assert.equal(h.set('a', 10.02), false, 'a tiny change is not a change');
  assert.equal(h.set('a', 20), true);
  assert.equal(h.get('x'), 35);
  assert.equal(h.set('c', 0), false, 'a hidden row is not measured');
  assert.equal(h.set('c', Number.NaN), false);
  assert.equal(h.get('c'), 35);
  h.keep(['b']);
  assert.equal(h.get('a'), 50);
  assert.equal(h.guess(), 50);
  h.keep([]);
  assert.equal(h.guess(), 30);
});

test('a row that ends exactly at the top of the screen is not counted as visible', () => {
  const s = sliceOf(1000, fixed(10), 500, 100, 0);
  assert.equal(s.start, 50);
  assert.equal(s.end, 60);
  assert.equal(s.top, 500);
});

test('scrolled a little past the end, the last row is still drawn', () => {
  const s = sliceOf(100, fixed(10), 1005, 100, 0);
  assert.equal(s.start, 99);
  assert.equal(s.end, 100);
  assert.equal(s.top, 990);
  assert.equal(s.bottom, 0);
});

test('a height change counts even when it is a part of a pixel', () => {
  const h = new Heights(30);
  h.set('a', 10);
  assert.equal(h.set('a', 10.25), true);
  assert.equal(h.get('a'), 10.25);
  assert.equal(h.set('a', 10.26), false);
});
