import { test } from 'node:test';
import assert from 'node:assert/strict';
import { merge, sameValue, unique } from '../src/lib/patch.ts';

function watched(o: Record<string, unknown>) {
  const writes: string[] = [];
  const proxy = new Proxy(o, {
    set(t, k, v) {
      writes.push(String(k));
      t[String(k)] = v;
      return true;
    }
  });
  return { proxy, writes };
}

test('equal values are recognised at every depth', () => {
  assert.ok(sameValue({ a: [1, { b: null }] }, { a: [1, { b: null }] }));
  assert.ok(!sameValue({ a: [1, { b: null }] }, { a: [1, { b: undefined }] }));
  assert.ok(!sameValue([1, 2], [1, 2, 3]));
  assert.ok(!sameValue([], {}));
  assert.ok(!sameValue({ a: undefined }, { b: undefined }));
  assert.ok(!sameValue(null, {}));
  assert.ok(sameValue(NaN, NaN));
});

test('unchanged lists and objects keep their identity', () => {
  const tags = ['linux'];
  const torrent = { trackers: ['udp://a'], uploaded: 1 };
  const d: Record<string, unknown> = { speed: 1, tags, torrent };
  const trackers = torrent.trackers;
  merge(d, { speed: 2, tags: ['linux'], torrent: { trackers: ['udp://a'], uploaded: 5 } }, ['torrent']);
  assert.equal(d.speed, 2);
  assert.equal(d.tags, tags);
  assert.equal(d.torrent, torrent);
  assert.equal(torrent.trackers, trackers);
  assert.equal(torrent.uploaded, 5);
});

test('changed, new and removed fields arrive', () => {
  const d: Record<string, unknown> = { tags: ['a'], note: 'old', torrent: { trackers: ['x'], forced: true } };
  merge(d, { tags: ['a', 'b'], error: null, torrent: { trackers: ['y'] } }, ['torrent']);
  assert.deepEqual(d, { tags: ['a', 'b'], error: null, torrent: { trackers: ['y'] } });
});

test('a torrent that appears or goes away is replaced', () => {
  const d: Record<string, unknown> = { torrent: null };
  merge(d, { torrent: { uploaded: 1 } }, ['torrent']);
  assert.deepEqual(d.torrent, { uploaded: 1 });
  merge(d, { torrent: null }, ['torrent']);
  assert.equal(d.torrent, null);
});

test('long lists are taken over without comparing them', () => {
  const files = Array.from({ length: 201 }, (_, i) => i);
  const { proxy, writes } = watched({ files, few: [1] });
  merge(proxy, { files: [...files], few: [1] });
  assert.deepEqual(writes, ['files']);
});

test('a merge always ends with exactly the new value', () => {
  let state = 77;
  const below = (n: number) => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return Math.floor((state / 2147483648) * n);
  };
  const value = (depth: number): unknown => {
    const kind = below(depth > 2 ? 6 : 8);
    if (kind === 0) return null;
    if (kind === 1) return below(3);
    if (kind === 2) return ['', 'a', 'b'][below(3)];
    if (kind === 3) return below(2) === 1;
    if (kind === 4) return NaN;
    if (kind === 5) return [];
    if (kind === 6) return Array.from({ length: below(5) === 0 ? 205 : below(4) }, () => value(depth + 1));
    return record(depth + 1);
  };
  const record = (depth: number): Record<string, unknown> => {
    const out: Record<string, unknown> = {};
    for (const k of ['a', 'b', 'torrent', 'files', 'c']) if (below(4) > 0) out[k] = value(depth);
    return out;
  };
  for (let n = 0; n < 4000; n++) {
    const target = record(0);
    const next = record(0);
    const wanted = structuredClone(next);
    merge(target, next, ['torrent']);
    assert.deepEqual(target, wanted, `case ${n}`);
    assert.deepEqual(next, wanted, `case ${n} changed its input`);
  }
});

test('duplicates are dropped and the first one stays', () => {
  const list = [1, 2, 3];
  assert.equal(unique(list), list);
  assert.deepEqual(unique(['a', 'b', 'a', 'c', 'b']), ['a', 'b', 'c']);
  assert.deepEqual(unique([{ id: 1, n: 'x' }, { id: 1, n: 'y' }], (i) => i.id), [{ id: 1, n: 'x' }]);
  assert.deepEqual(unique([]), []);
});
