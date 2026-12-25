import { test } from 'node:test';
import assert from 'node:assert/strict';
import { autoManaged, busySections, downloadPathOf, filesToCheck, hasNewTracker, magnetTrackers, popularity, ratioLimitOf, totalSizeOf, limitValue, matchesFilter, parseSort, progressOf, ratio, ratioText, shownColumns, sortTorrents, sortValue, torrentState, trackerHost, trackerHosts, NO_CONTEXT, TORRENT_FILTERS, COLUMNS, DEFAULT_COLUMNS, type TorrentFilter } from '../src/lib/torrents.ts';
import type { Download } from '../src/types';

const GB = 1 << 30;
let made = 0;

function torrent(over: Partial<Download> & { uploaded?: number; trackers?: string[]; infoHash?: string | null } = {}): Download {
  const { uploaded = 0, trackers = ['udp://tracker.example.org:1337/announce'], infoHash = 'ab'.repeat(20), ...rest } = over;
  made += 1;
  return {
    id: `t${made}`,
    kind: 'torrent',
    name: `file ${made}.iso`,
    status: 'active',
    total: GB,
    downloaded: GB / 4,
    speed: 0,
    uploadSpeed: 0,
    peers: 0,
    eta: null,
    createdAt: 1_000_000 + made,
    completedAt: null,
    dir: '/downloads/Torrents',
    seeding: false,
    torrent: { infoHash, source: 'magnet:?xt=urn:btih:' + 'ab'.repeat(20), files: [], uploaded, trackers, userPaused: false },
    ...rest
  } as unknown as Download;
}

test('every state of a torrent is told apart', () => {
  assert.equal(torrentState(torrent({ status: 'failed' })), 'errored');
  assert.equal(torrentState(torrent({ phase: 'checking' } as Partial<Download>)), 'checking');
  assert.equal(torrentState(torrent({ status: 'queued' })), 'queued');
  assert.equal(torrentState(torrent({ status: 'paused' })), 'stopped');
  assert.equal(torrentState(torrent({ status: 'completed' })), 'finished');
  assert.equal(torrentState(torrent({ status: 'completed', phase: 'missing' })), 'missing');
  assert.equal(torrentState(torrent({ status: 'completed', seeding: true, uploadSpeed: 10 })), 'seeding');
  assert.equal(torrentState(torrent({ status: 'completed', seeding: true })), 'stalledUp');
  assert.equal(torrentState(torrent({ infoHash: null })), 'metadata');
  assert.equal(torrentState(torrent({ total: null })), 'metadata');
  assert.equal(torrentState(torrent({ speed: 5 })), 'downloading');
  assert.equal(torrentState(torrent()), 'stalledDown');
});

test('filters pick the same torrents as a torrent client would', () => {
  const list = {
    down: torrent({ speed: 100 }),
    stalledDown: torrent(),
    seed: torrent({ status: 'completed', seeding: true, uploadSpeed: 50, downloaded: GB, completedAt: 5 }),
    stalledUp: torrent({ status: 'completed', seeding: true, downloaded: GB, completedAt: 5 }),
    done: torrent({ status: 'completed', downloaded: GB, completedAt: 5 }),
    paused: torrent({ status: 'paused' }),
    failed: torrent({ status: 'failed' }),
    meta: torrent({ infoHash: null, total: null, downloaded: 0 })
  };
  const want: Record<TorrentFilter, (keyof typeof list)[]> = {
    all: ['down', 'stalledDown', 'seed', 'stalledUp', 'done', 'paused', 'failed', 'meta'],
    downloading: ['down', 'stalledDown', 'meta'],
    seeding: ['seed', 'stalledUp'],
    completed: ['seed', 'stalledUp', 'done'],
    running: ['down', 'stalledDown', 'seed', 'stalledUp', 'meta'],
    stopped: ['done', 'paused'],
    active: ['down', 'seed'],
    inactive: ['stalledDown', 'stalledUp', 'done', 'paused', 'failed', 'meta'],
    stalled: ['stalledDown', 'stalledUp'],
    stalledUp: ['stalledUp'],
    stalledDown: ['stalledDown'],
    checking: [],
    errored: ['failed']
  };
  assert.deepEqual(TORRENT_FILTERS.map((f) => f.id).sort(), Object.keys(want).sort());
  for (const [filter, names] of Object.entries(want)) {
    const got = (Object.keys(list) as (keyof typeof list)[]).filter((k) => matchesFilter(list[k], filter as TorrentFilter));
    assert.deepEqual(got, names, `filter ${filter}`);
  }
});

test('each section counts only what is downloading right now', () => {
  const d = (over: Partial<Download>) => ({ kind: 'http', status: 'active', phase: null, speed: 0, downloaded: 0, total: null, ...over }) as Download;
  const none = busySections([d({ status: 'paused' }), d({ status: 'queued' }), d({ kind: 'torrent', status: 'completed', seeding: true, uploadSpeed: 9 }), d({ kind: 'torrent', phase: 'checking' })]);
  assert.deepEqual(none, { downloads: { count: 0, speed: 0, progress: null }, torrents: { count: 0, speed: 0, progress: null } });
  const some = busySections([
    d({ speed: 10, downloaded: 50, total: 100 }),
    d({ kind: 'media', speed: 5, downloaded: 400, total: 300 }),
    d({ kind: 'torrent', speed: 7 }),
    d({ speed: 1, downloaded: 9, total: 0 })
  ]);
  assert.deepEqual(some, { downloads: { count: 3, speed: 16, progress: 87.5 }, torrents: { count: 1, speed: 7, progress: null } });
});

test('every torrent is either active or inactive, never both', () => {
  for (const speed of [0, 1]) {
    for (const uploadSpeed of [0, 1]) {
      const d = torrent({ speed, uploadSpeed });
      assert.notEqual(matchesFilter(d, 'active'), matchesFilter(d, 'inactive'));
    }
  }
});

test('tracker hosts are read from every kind of address', () => {
  assert.equal(trackerHost('udp://Tracker.Example.org:1337/announce'), 'tracker.example.org');
  assert.equal(trackerHost('https://user:pw@open.example.net/announce?passkey=1'), 'open.example.net');
  assert.equal(trackerHost('http://[2001:db8::1]:6969/announce'), '[2001:db8::1]');
  assert.equal(trackerHost(' wss://tracker.example.com '), 'tracker.example.com');
  assert.equal(trackerHost('not a tracker'), '');
  assert.equal(trackerHost(''), '');
  const d = torrent({ trackers: ['udp://a.example:1/announce', 'http://a.example/announce', 'udp://b.example:2', 'junk'] });
  assert.deepEqual(trackerHosts(d), ['a.example', 'b.example']);
  assert.deepEqual(trackerHosts(torrent({ trackers: [] })), []);
});

test('share ratio never shows nonsense', () => {
  assert.equal(ratio(torrent({ downloaded: GB, uploaded: 2 * GB })), 2);
  assert.equal(ratioText(torrent({ downloaded: GB, uploaded: GB / 2 })), '0.50');
  assert.equal(ratioText(torrent({ downloaded: 0, total: null, uploaded: 0 })), '0.00');
  assert.equal(ratioText(torrent({ downloaded: 0, total: null, uploaded: 5 })), '∞');
  assert.equal(ratio(torrent({ downloaded: 0, total: GB, uploaded: GB })), 1);
  for (const downloaded of [0, 1, GB]) {
    for (const uploaded of [0, 1, GB]) {
      assert.match(ratioText(torrent({ downloaded, uploaded })), /^(\d+\.\d\d|∞)$/);
    }
  }
});

test('progress stays between 0 and 1', () => {
  assert.equal(progressOf(torrent({ downloaded: GB / 2 })), 0.5);
  assert.equal(progressOf(torrent({ downloaded: 2 * GB })), 1);
  assert.equal(progressOf(torrent({ downloaded: -5 })), 0);
  assert.equal(progressOf(torrent({ total: null, status: 'completed' })), 1);
  assert.equal(progressOf(torrent({ total: 0 })), 0);
});

test('columns keep the name and drop unknown or repeated ones', () => {
  assert.deepEqual(shownColumns(undefined), DEFAULT_COLUMNS);
  assert.deepEqual(shownColumns([]), DEFAULT_COLUMNS);
  assert.deepEqual(shownColumns(['bogus']), DEFAULT_COLUMNS);
  assert.deepEqual(shownColumns(['size', 'size', 'ratio']), ['name', 'size', 'ratio']);
  assert.deepEqual(shownColumns(['ratio', 'name']), ['ratio', 'name']);
  assert.ok(DEFAULT_COLUMNS.every((c) => COLUMNS.some((k) => k.id === c)));
  assert.equal(new Set(COLUMNS.map((c) => c.id)).size, COLUMNS.length);
});

test('sorting works on every column in both directions and keeps every torrent', () => {
  const list = [
    torrent({ name: 'b', speed: 5, downloaded: GB / 2, uploaded: GB, tags: ['x'] } as Partial<Download>),
    torrent({ name: 'A', total: null, downloaded: 0, infoHash: null }),
    torrent({ name: 'c', status: 'completed', seeding: true, downloaded: GB, completedAt: 9, uploaded: 3 * GB }),
    torrent({ name: 'd', status: 'failed', trackers: [] })
  ];
  for (const { id } of COLUMNS) {
    for (const desc of [false, true]) {
      const sorted = sortTorrents(list, id, desc, () => 'programs');
      assert.equal(sorted.length, list.length, id);
      assert.deepEqual(new Set(sorted), new Set(list), id);
    }
  }
  assert.deepEqual(sortTorrents(list, 'name', false, () => '').map((d) => d.name), ['A', 'b', 'c', 'd']);
  assert.deepEqual(sortTorrents(list, 'name', true, () => '').map((d) => d.name), ['d', 'c', 'b', 'A']);
  assert.equal(sortTorrents(list, 'ratio', true, () => '')[0].name, 'c');
  assert.equal(sortTorrents(list, 'down', true, () => '')[0].name, 'b');
  const order = sortTorrents(list, 'size', false, () => '');
  assert.equal(order[0].name, 'A');
});

test('a saved sort is read back, and a broken one falls back to newest first', () => {
  assert.deepEqual(parseSort('ratio:asc'), { col: 'ratio', desc: false });
  assert.deepEqual(parseSort('ratio:desc'), { col: 'ratio', desc: true });
  assert.deepEqual(parseSort('ratio'), { col: 'ratio', desc: true });
  assert.deepEqual(parseSort('nope:asc'), { col: 'added', desc: true });
  assert.deepEqual(parseSort(''), { col: 'added', desc: true });
  assert.deepEqual(parseSort(undefined), { col: 'added', desc: true });
});

test('queued and checking torrents count as downloading only while unfinished', () => {
  assert.ok(matchesFilter(torrent({ status: 'queued' }), 'downloading'));
  assert.ok(!matchesFilter(torrent({ status: 'queued', completedAt: 5 }), 'downloading'));
  assert.ok(matchesFilter(torrent({ phase: 'checking' } as Partial<Download>), 'downloading'));
  assert.ok(!matchesFilter(torrent({ phase: 'checking', completedAt: 5 } as Partial<Download>), 'downloading'));
  assert.ok(!matchesFilter(torrent({ status: 'paused' }), 'downloading'));
  assert.ok(matchesFilter(torrent({ phase: 'checking' } as Partial<Download>), 'checking'));
  assert.ok(matchesFilter(torrent({ status: 'queued' }), 'running'));
});

test('a torrent that has every byte counts as completed even before its status says so', () => {
  assert.ok(matchesFilter(torrent({ downloaded: GB }), 'completed'));
  assert.ok(matchesFilter(torrent({ downloaded: GB + 1 }), 'completed'));
  assert.ok(!matchesFilter(torrent({ downloaded: GB - 1 }), 'completed'));
  assert.ok(!matchesFilter(torrent({ total: 0, downloaded: 0 }), 'completed'));
  assert.ok(!matchesFilter(torrent({ total: null, downloaded: 0 }), 'completed'));
});

test('missing values sort as empty, not as broken numbers', () => {
  const bare = torrent({ trackers: [], infoHash: null, total: null, downloaded: 0 });
  const cat = () => 'Programs';
  assert.equal(sortValue(bare, 'queue', cat), Number.MAX_SAFE_INTEGER);
  assert.equal(sortValue(torrent({ queuePos: 3 } as Partial<Download>), 'queue', cat), 3);
  assert.equal(sortValue(bare, 'seeds', cat), 0);
  assert.equal(sortValue(torrent({ seeds: 7 } as Partial<Download>), 'seeds', cat), 7);
  assert.equal(sortValue(bare, 'eta', cat), Number.MAX_SAFE_INTEGER);
  assert.equal(sortValue(torrent({ eta: 30 }), 'eta', cat), 30);
  assert.equal(sortValue(bare, 'completed', cat), 0);
  assert.equal(sortValue(torrent({ completedAt: 99 }), 'completed', cat), 99);
  assert.equal(sortValue(bare, 'tracker', cat), '');
  assert.equal(sortValue(torrent(), 'tracker', cat), 'tracker.example.org');
  assert.equal(sortValue(bare, 'uploaded', cat), 0);
  assert.equal(sortValue(torrent({ uploaded: 12 }), 'uploaded', cat), 12);
  assert.equal(sortValue(bare, 'hash', cat), '');
  assert.equal(sortValue(torrent(), 'hash', cat), 'ab'.repeat(20));
  assert.equal(sortValue(bare, 'remaining', cat), Number.MAX_SAFE_INTEGER);
  assert.equal(sortValue(torrent({ total: 100, downloaded: 30 }), 'remaining', cat), 70);
  assert.equal(sortValue(torrent({ total: 100, downloaded: 130 }), 'remaining', cat), 0);
  assert.equal(sortValue(bare, 'category', cat), 'programs');
});

test('numbers sort as numbers and ties keep the newest first', () => {
  const nine = torrent({ name: 'nine', peers: 9 });
  const ten = torrent({ name: 'ten', peers: 10 });
  assert.deepEqual(sortTorrents([ten, nine], 'peers', false, () => '').map((d) => d.name), ['nine', 'ten']);
  assert.deepEqual(sortTorrents([nine, ten], 'peers', true, () => '').map((d) => d.name), ['ten', 'nine']);
  const older = torrent({ name: 'old', peers: 1, createdAt: 10 });
  const newer = torrent({ name: 'new', peers: 1, createdAt: 20 });
  for (const desc of [false, true]) {
    assert.deepEqual(sortTorrents([older, newer], 'peers', desc, () => '').map((d) => d.name), ['new', 'old']);
  }
  const words = [torrent({ name: 'b10' }), torrent({ name: 'b9' })];
  assert.deepEqual(sortTorrents(words, 'name', false, () => '').map((d) => d.name), ['b10', 'b9']);
});

test('the speed limit column sorts by the tightest limit and puts unlimited torrents last', () => {
  const none = torrent({ speedLimit: 0 } as Partial<Download>);
  const down = torrent({ speedLimit: 500 } as Partial<Download>);
  const up = torrent({ speedLimit: 0 } as Partial<Download>);
  (up.torrent as { uploadLimit?: number }).uploadLimit = 100;
  const both = torrent({ speedLimit: 50 } as Partial<Download>);
  (both.torrent as { uploadLimit?: number }).uploadLimit = 800;
  assert.equal(limitValue(down), 500);
  assert.equal(limitValue(up), 100);
  assert.equal(limitValue(both), 50);
  assert.ok(limitValue(none) > 1e12);
  const sorted = sortTorrents([none, down, up, both], 'limit', false, () => '');
  assert.deepEqual(sorted.map((d) => d.id), [both.id, up.id, down.id, none.id]);
  assert.equal(sortValue(down, 'limit', () => ''), 500);
  assert.ok(COLUMNS.some((c) => c.id === 'limit'));
  assert.ok(!DEFAULT_COLUMNS.includes('limit'));
});

test('the qBittorrent columns read the right values', () => {
  const ctx = { seedRatio: 2, incompleteDir: '/incomplete', autoManage: false };
  const month = 30 * 86400000;
  const d = torrent({ downloaded: GB, uploaded: 3 * GB });
  assert.equal(popularity(d), 0);
  d.torrent!.activeMs = month / 2;
  assert.equal(popularity(d), 6);
  assert.equal(ratioLimitOf(d, ctx), 2);
  assert.equal(ratioLimitOf(d, { ...ctx, seedRatio: 0 }), 0);
  d.torrent!.share = { ratio: 1.5, minutes: 0, inactiveMinutes: 0 };
  assert.equal(ratioLimitOf(d, ctx), 1.5);
  d.torrent!.share = { ratio: 0, minutes: 0, inactiveMinutes: 0 };
  assert.equal(ratioLimitOf(d, ctx), 0);
  assert.equal(downloadPathOf(d, ctx), '/incomplete');
  assert.equal(downloadPathOf(torrent({ status: 'completed' }), ctx), '');
  assert.equal(downloadPathOf(torrent({ status: 'completed', seeding: true, uploadSpeed: 10 }), ctx), '');
  assert.equal(downloadPathOf(torrent({ status: 'completed', seeding: true }), ctx), '');
  assert.equal(downloadPathOf(d, { ...ctx, incompleteDir: ' ' }), '');
  assert.equal(totalSizeOf(torrent()), GB);
  const files = torrent();
  files.torrent!.files = [{ length: 5 }, { length: 7 }] as never;
  assert.equal(totalSizeOf(files), 12);
  assert.equal(autoManaged(d, ctx), false);
  assert.equal(autoManaged(d, { ...ctx, autoManage: true }), true);
  d.torrent!.autoManage = false;
  assert.equal(autoManaged(d, { ...ctx, autoManage: true }), false);
  const a = torrent({ availability: 0.5 } as Partial<Download>);
  const b = torrent({ availability: 2.25 } as Partial<Download>);
  const c = torrent();
  assert.deepEqual(sortTorrents([b, c, a], 'availability', false, () => '', ctx).map((x) => x.id), [c.id, a.id, b.id]);
  const old = torrent();
  old.torrent!.createdOn = 100;
  const fresh = torrent();
  fresh.torrent!.createdOn = 200;
  assert.deepEqual(sortTorrents([old, fresh], 'createdOn', true, () => '', ctx).map((x) => x.id), [fresh.id, old.id]);
  for (const col of COLUMNS) {
    const v = sortValue(torrent(), col.id, () => '', ctx);
    assert.ok(typeof v === 'string' || Number.isFinite(v), `${col.id} sorts by ${v}`);
  }
});

test('the trackers of a magnet link are read, other links have none', () => {
  assert.deepEqual(magnetTrackers('magnet:?xt=urn:btih:aa&tr=udp%3A%2F%2Fa.example%3A1%2Fannounce&tr=http://b.example/ann&tr=%20'), ['udp://a.example:1/announce', 'http://b.example/ann']);
  assert.deepEqual(magnetTrackers('MAGNET:?tr=http://b.example/ann'), ['http://b.example/ann']);
  assert.deepEqual(magnetTrackers('magnet:?xt=urn:btih:aa'), []);
  assert.deepEqual(magnetTrackers('https://a.example/?tr=http://b.example/ann'), []);
});

test('merging is offered only when the link brings a tracker the torrent does not have', () => {
  assert.equal(hasNewTracker([], ['http://a/ann']), false);
  assert.equal(hasNewTracker(['http://a/ann '], [' http://a/ann']), false);
  assert.equal(hasNewTracker(['http://a/ann', 'http://b/ann'], ['http://a/ann']), true);
  assert.equal(hasNewTracker(['http://b/ann'], []), true);
});

test('a torrent without a ratio limit is sorted after every limit', () => {
  const limited = torrent();
  const free = torrent();
  const low = torrent();
  (limited.torrent as { share?: unknown }).share = { ratio: 3 };
  (free.torrent as { share?: unknown }).share = { ratio: 0 };
  (low.torrent as { share?: unknown }).share = { ratio: 0.5 };
  const order = sortTorrents([free, limited, low], 'ratioLimit', false, () => '');
  assert.deepEqual(order.map((d) => d.id), [low.id, limited.id, free.id]);
});

test('without settings nothing is managed, limited or moved', () => {
  const d = torrent();
  assert.equal(autoManaged(d, NO_CONTEXT), false);
  assert.equal(ratioLimitOf(d, NO_CONTEXT), 0);
  assert.equal(downloadPathOf(d, NO_CONTEXT), '');
});

test('files for VirusTotal: chosen ones only, risky files first, search by name', () => {
  const f = (name: string, included = true) => ({ index: 0, name, length: 5, included, progress: 0 });
  const d = { torrent: { files: [f('a/read.txt'), f('a/z.exe'), f('a/B.ISO'), f('a/skip.exe', false), f('a/movie.mkv')] } } as never;
  assert.deepEqual(filesToCheck(d).map((x) => [x.name, x.risky]), [['a/B.ISO', true], ['a/z.exe', true], ['a/movie.mkv', false], ['a/read.txt', false]]);
  assert.deepEqual(filesToCheck(d, '  ReAd ').map((x) => x.name), ['a/read.txt']);
  assert.deepEqual(filesToCheck({ torrent: null } as never), []);
});
