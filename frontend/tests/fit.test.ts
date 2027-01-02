import { test } from 'node:test';
import assert from 'node:assert/strict';
import { TIGHTEST, isCut, looseEnough } from '../src/lib/fit.ts';

test('labels that have room keep their normal size', () => {
  assert.equal(looseEnough(() => false), 0);
});

test('labels get only as tight as they have to', () => {
  for (let needed = 0; needed <= TIGHTEST; needed++) assert.equal(looseEnough((level) => level < needed), needed);
});

test('labels that never fit stop at the last step', () => {
  const asked: number[] = [];
  assert.equal(looseEnough((level) => (asked.push(level), true)), TIGHTEST);
  assert.deepEqual(asked, [0, 1, 2, 3]);
});

test('a label that is cut by less than a pixel counts as cut', () => {
  assert.equal(isCut(77.6, 77.3), true);
  assert.equal(isCut(77.3, 77.3), false);
  assert.equal(isCut(77.31, 77.3), false);
  assert.equal(isCut(50, 77.3), false);
});
