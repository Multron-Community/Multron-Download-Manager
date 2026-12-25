import type { Download } from '../types';

export interface CheckableFile {
  name: string;
  length: number;
  risky: boolean;
}

const RISKY = /\.(exe|msi|msix|appx|dll|scr|com|bat|cmd|ps1|vbs|js|jar|lnk|hta|reg|sys|cpl|iso|img|zip|7z|rar|tar|gz|bz2|xz|zst|cab|apk|appimage|deb|rpm|sh|run|py|dmg|pkg|command)$/i;

export function filesToCheck(d: Download, search = ''): CheckableFile[] {
  const wanted = search.trim().toLowerCase();
  return (d.torrent?.files ?? [])
    .filter((f) => f.included && f.name.toLowerCase().includes(wanted))
    .map((f) => ({ name: f.name, length: f.length, risky: RISKY.test(f.name) }))
    .sort((a, b) => Number(b.risky) - Number(a.risky) || a.name.localeCompare(b.name));
}

export type TorrentState = 'metadata' | 'checking' | 'downloading' | 'stalledDown' | 'seeding' | 'stalledUp' | 'queued' | 'stopped' | 'finished' | 'missing' | 'errored';

export type TorrentFilter =
  | 'all'
  | 'downloading'
  | 'seeding'
  | 'completed'
  | 'running'
  | 'stopped'
  | 'active'
  | 'inactive'
  | 'stalled'
  | 'stalledUp'
  | 'stalledDown'
  | 'checking'
  | 'errored';

export const TORRENT_FILTERS: { id: TorrentFilter; label: string; icon: string }[] = [
  { id: 'all', label: 'All torrents', icon: 'list' },
  { id: 'downloading', label: 'Downloading', icon: 'down' },
  { id: 'seeding', label: 'Seeding', icon: 'seed' },
  { id: 'completed', label: 'Completed', icon: 'check' },
  { id: 'running', label: 'Running', icon: 'play' },
  { id: 'stopped', label: 'Stopped', icon: 'pause' },
  { id: 'active', label: 'Active', icon: 'gauge' },
  { id: 'inactive', label: 'Inactive', icon: 'clock' },
  { id: 'stalled', label: 'Stalled', icon: 'hourglass' },
  { id: 'stalledUp', label: 'Stalled uploading', icon: 'up' },
  { id: 'stalledDown', label: 'Stalled downloading', icon: 'down' },
  { id: 'checking', label: 'Checking', icon: 'refresh' },
  { id: 'errored', label: 'Errored', icon: 'brokenArrow' }
];

export const STATE_LABEL: Record<TorrentState, string> = {
  metadata: 'Getting metadata',
  checking: 'Checking',
  downloading: 'Downloading',
  stalledDown: 'Stalled',
  seeding: 'Seeding',
  stalledUp: 'Stalled',
  queued: 'Queued',
  stopped: 'Paused',
  finished: 'Completed',
  missing: 'Missing files',
  errored: 'Errored'
};

export function torrentState(d: Download): TorrentState {
  if (d.status === 'failed') return 'errored';
  if (d.phase === 'checking') return 'checking';
  if (d.status === 'queued') return 'queued';
  if (d.status === 'paused') return 'stopped';
  if (d.status === 'completed') {
    if (d.phase === 'missing') return 'missing';
    if (!d.seeding) return 'finished';
    return d.uploadSpeed > 0 ? 'seeding' : 'stalledUp';
  }
  if (!d.torrent?.infoHash || d.total === null) return 'metadata';
  return d.speed > 0 ? 'downloading' : 'stalledDown';
}

export function matchesFilter(d: Download, f: TorrentFilter, known?: TorrentState): boolean {
  if (f === 'all') return true;
  const s = known ?? torrentState(d);
  switch (f) {
    case 'downloading':
      return s === 'downloading' || s === 'stalledDown' || s === 'metadata' || (s === 'queued' && d.completedAt === null) || (s === 'checking' && d.completedAt === null);
    case 'seeding':
      return s === 'seeding' || s === 'stalledUp';
    case 'completed':
      return d.status === 'completed' || (d.total !== null && d.total > 0 && d.downloaded >= d.total);
    case 'running':
      return s !== 'stopped' && s !== 'finished' && s !== 'missing' && s !== 'errored';
    case 'stopped':
      return s === 'stopped' || s === 'finished';
    case 'active':
      return d.speed > 0 || d.uploadSpeed > 0;
    case 'inactive':
      return d.speed === 0 && d.uploadSpeed === 0;
    case 'stalled':
      return s === 'stalledUp' || s === 'stalledDown';
    case 'stalledUp':
      return s === 'stalledUp';
    case 'stalledDown':
      return s === 'stalledDown';
    case 'checking':
      return s === 'checking';
    case 'errored':
      return s === 'errored' || s === 'missing';
  }
}

export interface Busy {
  count: number;
  speed: number;
  progress: number | null;
}

export function busySections(list: Download[]): Record<'downloads' | 'torrents', Busy> {
  const sums = { downloads: { count: 0, speed: 0, done: 0, total: 0 }, torrents: { count: 0, speed: 0, done: 0, total: 0 } };
  for (const d of list) {
    if (d.status !== 'active' || d.phase === 'checking') continue;
    const s = sums[d.kind === 'torrent' ? 'torrents' : 'downloads'];
    s.count += 1;
    s.speed += d.speed;
    if (d.total !== null && d.total > 0) {
      s.done += Math.min(d.downloaded, d.total);
      s.total += d.total;
    }
  }
  const finish = (s: { count: number; speed: number; done: number; total: number }): Busy => ({
    count: s.count,
    speed: s.speed,
    progress: s.total > 0 ? (s.done / s.total) * 100 : null
  });
  return { downloads: finish(sums.downloads), torrents: finish(sums.torrents) };
}

export function trackerHost(url: string): string {
  const m = /^[a-z][a-z0-9+.-]*:\/\/(?:[^@/]*@)?(\[[^\]]+\]|[^:/?#]+)/i.exec(url.trim());
  return m ? m[1].toLowerCase() : '';
}

const HOSTS = new Map<string, string>();

function knownHost(url: string): string {
  let host = HOSTS.get(url);
  if (host === undefined) {
    if (HOSTS.size >= 5000) HOSTS.clear();
    host = trackerHost(url) || '';
    HOSTS.set(url, host);
  }
  return host;
}

export function trackerHosts(d: Download): string[] {
  const hosts = new Set<string>();
  for (const t of d.torrent?.trackers ?? []) {
    const h = knownHost(t);
    if (h) hosts.add(h);
  }
  return [...hosts];
}

export function ratio(d: Download): number {
  const up = d.torrent?.uploaded ?? 0;
  const base = d.downloaded > 0 ? d.downloaded : d.total ?? 0;
  if (base <= 0) return up > 0 ? Infinity : 0;
  return up / base;
}

export function ratioText(d: Download): string {
  const r = ratio(d);
  return Number.isFinite(r) ? r.toFixed(2) : '∞';
}

export function progressOf(d: Download): number {
  if (!d.total) return d.status === 'completed' ? 1 : 0;
  return Math.max(0, Math.min(1, d.downloaded / d.total));
}

export type ColumnId =
  | 'queue'
  | 'name'
  | 'size'
  | 'progress'
  | 'status'
  | 'seeds'
  | 'peers'
  | 'down'
  | 'up'
  | 'eta'
  | 'ratio'
  | 'category'
  | 'tags'
  | 'added'
  | 'completed'
  | 'tracker'
  | 'downloaded'
  | 'uploaded'
  | 'remaining'
  | 'limit'
  | 'path'
  | 'hash'
  | 'totalSize'
  | 'popularity'
  | 'sessionDown'
  | 'sessionUp'
  | 'timeActive'
  | 'ratioLimit'
  | 'seenComplete'
  | 'lastActivity'
  | 'availability'
  | 'downloadPath'
  | 'private'
  | 'createdOn'
  | 'superSeed'
  | 'management'
  | 'reannounce'
  | 'hashV2';

export interface TorrentContext {
  seedRatio: number;
  incompleteDir: string;
  autoManage: boolean;
}

export const NO_CONTEXT: TorrentContext = { seedRatio: 0, incompleteDir: '', autoManage: false };

const MONTH_MS = 30 * 86400000;

export function totalSizeOf(d: Download): number {
  const files = d.torrent?.files ?? [];
  return files.length ? files.reduce((a, f) => a + (f.length ?? 0), 0) : (d.total ?? 0);
}

export function popularity(d: Download): number {
  const months = (d.torrent?.activeMs ?? 0) / MONTH_MS;
  if (months <= 0) return 0;
  return ratio(d) / months;
}

export function ratioLimitOf(d: Download, ctx: TorrentContext): number {
  const share = d.torrent?.share;
  if (share) return share.ratio > 0 ? share.ratio : 0;
  return ctx.seedRatio > 0 ? ctx.seedRatio : 0;
}

export function downloadPathOf(d: Download, ctx: TorrentContext): string {
  if (!ctx.incompleteDir.trim()) return '';
  const st = torrentState(d);
  return st === 'seeding' || st === 'stalledUp' || st === 'finished' ? '' : ctx.incompleteDir;
}

export function autoManaged(d: Download, ctx: TorrentContext): boolean {
  return d.torrent?.autoManage ?? ctx.autoManage;
}

export const COLUMNS: { id: ColumnId; label: string; width: number; least?: number; align?: 'end' }[] = [
  { id: 'queue', label: '#', width: 44, least: 40, align: 'end' },
  { id: 'name', label: 'Name', width: 300, least: 170 },
  { id: 'size', label: 'Size', width: 90, least: 82, align: 'end' },
  { id: 'progress', label: 'Progress', width: 130, least: 80 },
  { id: 'status', label: 'Status', width: 120, least: 116 },
  { id: 'seeds', label: 'Seeds', width: 70, least: 50, align: 'end' },
  { id: 'peers', label: 'Peers', width: 70, least: 50, align: 'end' },
  { id: 'down', label: 'Down speed', width: 96, least: 82, align: 'end' },
  { id: 'up', label: 'Up speed', width: 96, least: 82, align: 'end' },
  { id: 'eta', label: 'ETA', width: 80, least: 66, align: 'end' },
  { id: 'ratio', label: 'Ratio', width: 64, least: 50, align: 'end' },
  { id: 'category', label: 'Category', width: 100, least: 86 },
  { id: 'tags', label: 'Tags', width: 110 },
  { id: 'added', label: 'Added on', width: 140 },
  { id: 'completed', label: 'Completed on', width: 140 },
  { id: 'tracker', label: 'Tracker', width: 160 },
  { id: 'downloaded', label: 'Downloaded', width: 96, align: 'end' },
  { id: 'uploaded', label: 'Uploaded', width: 96, align: 'end' },
  { id: 'remaining', label: 'Remaining', width: 96, align: 'end' },
  { id: 'limit', label: 'Speed limit', width: 130, align: 'end' },
  { id: 'path', label: 'Save path', width: 200 },
  { id: 'hash', label: 'Info hash', width: 300 },
  { id: 'totalSize', label: 'Total size', width: 90, align: 'end' },
  { id: 'popularity', label: 'Popularity', width: 80, align: 'end' },
  { id: 'sessionDown', label: 'Session download', width: 110, align: 'end' },
  { id: 'sessionUp', label: 'Session upload', width: 110, align: 'end' },
  { id: 'timeActive', label: 'Time active', width: 120, align: 'end' },
  { id: 'ratioLimit', label: 'Ratio limit', width: 80, align: 'end' },
  { id: 'seenComplete', label: 'Last seen complete', width: 140 },
  { id: 'lastActivity', label: 'Last activity', width: 140 },
  { id: 'availability', label: 'Availability', width: 84, align: 'end' },
  { id: 'downloadPath', label: 'Incomplete folder', width: 200 },
  { id: 'private', label: 'Private', width: 64 },
  { id: 'createdOn', label: 'Created on', width: 140 },
  { id: 'superSeed', label: 'Super seeding', width: 96 },
  { id: 'management', label: 'Management', width: 96 },
  { id: 'reannounce', label: 'Reannounce in', width: 100, align: 'end' },
  { id: 'hashV2', label: 'Info hash v2', width: 300 }
];

export const DEFAULT_COLUMNS: ColumnId[] = ['name', 'size', 'progress', 'status', 'seeds', 'peers', 'down', 'up', 'eta', 'ratio', 'category'];

export function shownColumns(saved: string[] | undefined): ColumnId[] {
  const known = new Set<string>(COLUMNS.map((c) => c.id));
  const list = (saved ?? []).filter((c, i, all) => known.has(c) && all.indexOf(c) === i) as ColumnId[];
  if (!list.length) return [...DEFAULT_COLUMNS];
  if (!list.includes('name')) list.unshift('name');
  return list;
}

export function fitColumns(list: { width: number; least: number; fixed: boolean; last?: boolean }[], room: number): number[] {
  let widths = list.map((c) => (c.fixed ? c.width : Math.max(c.width, c.least)));
  for (const turn of [false, true]) {
    const over = widths.reduce((a, w) => a + w, 0) - room;
    const give = list.map((c, i) => (c.fixed || !!c.last !== turn ? 0 : widths[i] - c.least));
    const most = give.reduce((a, w) => a + w, 0);
    if (over > 0 && most) widths = widths.map((w, i) => (give[i] ? Math.floor(w - give[i] * Math.min(1, over / most)) : w));
  }
  return widths;
}

const STATE_ORDER: TorrentState[] = ['downloading', 'stalledDown', 'metadata', 'checking', 'seeding', 'stalledUp', 'queued', 'stopped', 'finished', 'missing', 'errored'];

export function sortValue(d: Download, col: ColumnId, category: (d: Download) => string, ctx: TorrentContext = NO_CONTEXT): string | number {
  switch (col) {
    case 'queue':
      return d.queuePos ?? Number.MAX_SAFE_INTEGER;
    case 'name':
      return d.name.toLowerCase();
    case 'size':
      return d.total ?? -1;
    case 'progress':
      return progressOf(d);
    case 'status':
      return STATE_ORDER.indexOf(torrentState(d));
    case 'seeds':
      return d.seeds ?? 0;
    case 'peers':
      return d.peers;
    case 'down':
      return d.speed;
    case 'up':
      return d.uploadSpeed;
    case 'eta':
      return d.eta ?? Number.MAX_SAFE_INTEGER;
    case 'ratio': {
      const r = ratio(d);
      return Number.isFinite(r) ? r : Number.MAX_SAFE_INTEGER;
    }
    case 'category':
      return category(d).toLowerCase();
    case 'tags':
      return (d.tags ?? []).join(',').toLowerCase();
    case 'added':
      return d.createdAt;
    case 'completed':
      return d.completedAt ?? 0;
    case 'tracker':
      return trackerHosts(d)[0] ?? '';
    case 'downloaded':
      return d.downloaded;
    case 'uploaded':
      return d.torrent?.uploaded ?? 0;
    case 'remaining':
      return d.total === null ? Number.MAX_SAFE_INTEGER : Math.max(0, d.total - d.downloaded);
    case 'limit':
      return limitValue(d);
    case 'path':
      return d.dir.toLowerCase();
    case 'hash':
      return d.torrent?.infoHash ?? '';
    case 'totalSize':
      return totalSizeOf(d);
    case 'popularity':
      return popularity(d);
    case 'sessionDown':
      return d.sessionDown ?? 0;
    case 'sessionUp':
      return d.sessionUp ?? 0;
    case 'timeActive':
      return d.torrent?.activeMs ?? 0;
    case 'ratioLimit':
      return ratioLimitOf(d, ctx) || Number.MAX_SAFE_INTEGER;
    case 'seenComplete':
      return d.torrent?.seenComplete ?? 0;
    case 'lastActivity':
      return d.torrent?.lastActive ?? 0;
    case 'availability':
      return d.availability ?? -1;
    case 'downloadPath':
      return downloadPathOf(d, ctx).toLowerCase();
    case 'private':
      return d.torrent?.private ? 1 : 0;
    case 'createdOn':
      return d.torrent?.createdOn ?? 0;
    case 'superSeed':
      return d.torrent?.superSeed ? 1 : 0;
    case 'management':
      return autoManaged(d, ctx) ? 1 : 0;
    case 'reannounce':
      return d.reannounceAt ?? Number.MAX_SAFE_INTEGER;
    case 'hashV2':
      return d.torrent?.infoHashV2 ?? '';
  }
}

export function limitValue(d: Download): number {
  const down = d.speedLimit > 0 ? d.speedLimit : Number.MAX_SAFE_INTEGER / 4;
  const up = d.torrent?.uploadLimit ? d.torrent.uploadLimit : Number.MAX_SAFE_INTEGER / 4;
  return Math.min(down, up);
}

export function magnetTrackers(link: string): string[] {
  if (!/^magnet:\?/i.test(link)) return [];
  return new URLSearchParams(link.slice(link.indexOf('?') + 1)).getAll('tr').map((t) => t.trim()).filter(Boolean);
}

export function hasNewTracker(found: string[], known: string[]): boolean {
  const have = new Set(known.map((k) => k.trim()));
  return found.some((f) => !have.has(f.trim()));
}

const TEXT = new Intl.Collator();

export function sortTorrents(list: Download[], col: ColumnId, desc: boolean, category: (d: Download) => string, ctx: TorrentContext = NO_CONTEXT): Download[] {
  const keyed = list.map((d) => ({ d, k: sortValue(d, col, category, ctx) }));
  keyed.sort((a, b) => {
    const c = typeof a.k === 'number' && typeof b.k === 'number' ? a.k - b.k : TEXT.compare(String(a.k), String(b.k));
    return (desc ? -c : c) || b.d.createdAt - a.d.createdAt;
  });
  return keyed.map((x) => x.d);
}

export function parseSort(text: string | undefined): { col: ColumnId; desc: boolean } {
  const [col, dir] = (text ?? '').split(':');
  const known = COLUMNS.some((c) => c.id === col);
  return known ? { col: col as ColumnId, desc: dir !== 'asc' } : { col: 'added', desc: true };
}
