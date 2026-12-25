import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DEFAULT_ORDER, GROUPS, SORTS, dateRank, groupDownloads, readOrder, rowsOf, siteOf, sortDownloads, toTop } from '../src/lib/downloads.ts';
import type { Download } from '../src/types';

let made = 0;
function item(over: Partial<Download> = {}): Download {
  made += 1;
  return { id: `d${made}`, kind: 'http', name: `file ${made}.bin`, url: 'https://example.com/a', referrer: null, status: 'queued', total: 100, downloaded: 0, createdAt: made, completedAt: null, queuePos: null, ...over } as Download;
}
const names = (list: Download[]) => list.map((d) => d.name).join(' ');

test('every order can be reversed and leaves the original list alone', () => {
  const list = [
    item({ name: 'b10', total: 5, downloaded: 5, status: 'completed', completedAt: 50, url: 'https://www.zeta.org/x' }),
    item({ name: 'b9', total: 100, downloaded: 10, status: 'active', url: 'https://alpha.org/x' }),
    item({ name: 'A1', total: null, downloaded: 7, status: 'failed', url: 'https://mid.org/x' }),
    item({ name: 'c', total: 50, downloaded: 40, status: 'completed', completedAt: 90, url: 'magnet:?xt=1' })
  ];
  const before = names(list);
  const expected = { added: before, name: 'A1 b9 b10 c', size: 'b9 c b10 A1', progress: 'b10 c b9 A1', status: 'b9 A1 b10 c', finished: 'c b10 b9 A1', site: 'c b9 A1 b10' };
  for (const s of SORTS) {
    assert.equal(names(sortDownloads(list, s.id, false)), expected[s.id], s.id);
    assert.equal(names(sortDownloads(list, s.id, true)), expected[s.id].split(' ').reverse().join(' '), s.id);
  }
  assert.equal(names(list), before);
});

test('waiting downloads keep their queue order when sorted by status', () => {
  const list = [item({ name: 'c', queuePos: 3 }), item({ name: 'a', queuePos: 1 }), item({ name: 'b', queuePos: 2 })];
  assert.equal(names(sortDownloads(list, 'status', false)), 'a b c');
  assert.equal(names(toTop([...list, item({ name: 'x', status: 'paused' })])), 'c b a');
});

test('the website comes from the page, or from the link', () => {
  assert.equal(siteOf(item({ url: 'https://cdn.example.net/f', referrer: 'https://www.Site.com/page' })), 'site.com');
  assert.equal(siteOf(item({ url: 'https://user:pass@files.example.net:8443/f' })), 'files.example.net');
  assert.equal(siteOf(item({ url: 'http://[2001:db8::1]:80/f' })), '[2001:db8::1]');
  assert.equal(siteOf(item({ url: 'magnet:?xt=urn:btih:1', referrer: '' })), '');
});

test('days are counted from midnight', () => {
  const now = new Date(2026, 5, 15, 12).getTime();
  const at = (day: number, hour: number) => new Date(2026, 5, day, hour).getTime();
  assert.deepEqual([at(15, 0), at(15, 12), at(14, 23), at(14, 0), at(13, 23), at(9, 0), at(8, 23), at(1, 0)].map((x) => dateRank(x, now)), [0, 0, 1, 1, 2, 2, 3, 3]);
  assert.equal(dateRank(0, now), 4);
});

test('groups keep every download once, in order, and can be closed', () => {
  const now = Date.now();
  const list = [
    item({ status: 'completed', url: 'https://b.org/1', createdAt: now }),
    item({ status: 'active', url: 'https://a.org/1', createdAt: now - 40 * 86_400_000, total: null, downloaded: 7 }),
    item({ status: 'completed', url: 'magnet:?x', createdAt: now })
  ];
  for (const g of GROUPS.filter((x) => x.id !== 'none')) {
    const groups = groupDownloads(list, g.id, now, (d) => (d.status === 'active' ? 'video' : 'other'));
    assert.deepEqual(groups.flatMap((x) => x.items).map((d) => d.id).sort(), list.map((d) => d.id).sort());
    assert.equal(groups.reduce((n, x) => n + x.group.count, 0), 3);
    assert.equal(groups.reduce((n, x) => n + x.group.size, 0), 207);
    assert.equal(rowsOf(groups, []).length, 3 + groups.length);
    const closed = rowsOf(groups, [groups[0].group.id]);
    assert.equal(closed.length, 3 + groups.length - groups[0].items.length);
    assert.equal(new Set(rowsOf(groups, []).map((r) => r.id)).size, 3 + groups.length);
  }
  assert.deepEqual(groupDownloads(list, 'status', now, String).map((g) => g.group.label), ['active', 'completed']);
  assert.deepEqual(groupDownloads(list, 'site', now, String).map((g) => g.group.label), ['a.org', 'b.org', '']);
  assert.deepEqual(groupDownloads(list, 'date', now, String).map((g) => g.group.label), ['Today', 'Older']);
});

test('a damaged saved order falls back to the default', () => {
  assert.deepEqual(readOrder(null), DEFAULT_ORDER);
  for (const bad of ['', '{', 'null', '[]', '{"sort":"zzz","group":5,"reverse":"yes"}']) assert.deepEqual(readOrder(bad), DEFAULT_ORDER, bad);
  assert.deepEqual(readOrder('{"sort":"size","group":"site","reverse":true}'), { sort: 'size', group: 'site', reverse: true });
});
