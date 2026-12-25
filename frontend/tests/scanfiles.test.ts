import { test } from 'node:test';
import assert from 'node:assert/strict';
import { kindOf, scanRows, splitName } from '../src/lib/scanfiles.ts';

const file = (name: string, verdict = 'clean') => ({ download: 'd', path: name, name, verdict, detail: '', route: 'hash', size: 1 });

test('names are split into a folder and a file', () => {
  assert.deepEqual(splitName('a.exe'), { folder: '', label: 'a.exe', archive: false });
  assert.deepEqual(splitName('Pack/sub/a.exe'), { folder: 'Pack/sub', label: 'a.exe', archive: false });
  assert.deepEqual(splitName('Pack\\a.exe'), { folder: 'Pack', label: 'a.exe', archive: false });
  assert.deepEqual(splitName('Pack/x.zip › a.exe'), { folder: 'Pack/x.zip', label: 'a.exe', archive: true });
  assert.deepEqual(splitName('x.zip › bin/a.exe'), { folder: 'x.zip › bin', label: 'a.exe', archive: true });
  assert.deepEqual(splitName('Movie Pack › extras/a.exe'), { folder: 'Movie Pack › extras', label: 'a.exe', archive: false });
  assert.deepEqual(splitName('x.zip › y.7z › a.exe'), { folder: 'x.zip › y.7z', label: 'a.exe', archive: true });
});

test('verdicts have a kind', () => {
  const kinds = ['clean', 'possible_clean', 'unknown', 'malicious', 'suspicious', 'error', 'skipped', 'locked'].map((v) => kindOf(file('a', v)));
  assert.deepEqual(kinds, ['clean', 'clean', 'unknown', 'threat', 'suspicious', 'other', 'other', 'other']);
});

test('files are listed under their folder and threats come first', () => {
  const rows = scanRows([file('b.txt'), file('A/two.exe'), file('A/one.exe'), file('Z/x.zip › bad.exe', 'malicious'), file('Z/x.zip › also.txt')], new Set());
  assert.deepEqual(
    rows.map((r) => (r.type === 'folder' ? `[${r.name}] ${r.count} ${r.worst} ${r.archive}` : r.label)),
    ['[Z/x.zip] 2 threat true', 'bad.exe', 'also.txt', 'b.txt', '[A] 2 clean false', 'one.exe', 'two.exe']
  );
});

test('a closed folder keeps its heading and hides its files', () => {
  const rows = scanRows([file('A/one.exe'), file('A/two.exe'), file('c.txt')], new Set(['A']));
  assert.deepEqual(rows.map((r) => r.key.slice(0, 2) + (r.type === 'folder' ? r.open : r.label)), ['f:c.txt', 'd:false']);
});

test('every row has its own key, even for equal names', () => {
  const rows = scanRows([file('A/one.exe'), file('A/one.exe'), file('one.exe'), file('A › one.exe')], new Set());
  assert.equal(new Set(rows.map((r) => r.key)).size, rows.length);
});
