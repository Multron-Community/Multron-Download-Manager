import type { Download } from '../types';

export type SortKey = 'added' | 'name' | 'size' | 'progress' | 'status' | 'finished' | 'site';
export type GroupKey = 'none' | 'status' | 'date' | 'site' | 'category';

export interface Order {
  sort: SortKey;
  reverse: boolean;
  group: GroupKey;
}

export interface Group {
  id: string;
  label: string;
  kind: GroupKey;
  rank: number;
  count: number;
  size: number;
}

export interface Row {
  id: string;
  group: Group | null;
  item: Download | null;
}

export const DEFAULT_ORDER: Order = { sort: 'added', reverse: false, group: 'none' };

export const SORTS: { id: SortKey; label: string }[] = [
  { id: 'added', label: 'Date added' },
  { id: 'name', label: 'Name' },
  { id: 'size', label: 'Size' },
  { id: 'progress', label: 'Progress' },
  { id: 'status', label: 'Status' },
  { id: 'finished', label: 'Completed on' },
  { id: 'site', label: 'Website' }
];

export const GROUPS: { id: GroupKey; label: string }[] = [
  { id: 'none', label: 'No groups' },
  { id: 'status', label: 'Status' },
  { id: 'date', label: 'Date added' },
  { id: 'site', label: 'Website' },
  { id: 'category', label: 'Category' }
];

const STATUS_RANK: Record<string, number> = { active: 0, queued: 1, paused: 2, failed: 3, completed: 4 };
const DATE_LABELS = ['Today', 'Yesterday', 'Last 7 days', 'Last 30 days', 'Older'];
const DAY = 86_400_000;

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

export function siteOf(d: Pick<Download, 'url' | 'referrer'>): string {
  for (const address of [d.referrer, d.url]) {
    const host = address?.match(/^https?:\/\/(?:[^/?#@]*@)?(\[[^\]]+\]|[^/:?#]+)/i)?.[1];
    if (host) return host.toLowerCase().replace(/^www\./, '');
  }
  return '';
}

function progress(d: Download): number {
  if (d.status === 'completed') return 1;
  return d.total ? Math.min(1, d.downloaded / d.total) : 0;
}

const BY: Record<Exclude<SortKey, 'added'>, (a: Download, b: Download) => number> = {
  name: (a, b) => names.compare(a.name, b.name),
  size: (a, b) => (b.total ?? 0) - (a.total ?? 0),
  progress: (a, b) => progress(b) - progress(a),
  status: (a, b) => (STATUS_RANK[a.status] ?? 9) - (STATUS_RANK[b.status] ?? 9) || (a.queuePos ?? 0) - (b.queuePos ?? 0),
  finished: (a, b) => (b.completedAt ?? 0) - (a.completedAt ?? 0),
  site: (a, b) => names.compare(siteOf(a), siteOf(b))
};

export function sortDownloads(list: Download[], sort: SortKey, reverse: boolean): Download[] {
  const by = sort === 'added' ? null : BY[sort];
  const sorted = by ? [...list].sort(by) : [...list];
  return reverse ? sorted.reverse() : sorted;
}

export function dateRank(at: number, now: number): number {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (at >= midnight) return 0;
  const days = Math.ceil((midnight - at) / DAY);
  return days <= 1 ? 1 : days < 7 ? 2 : days < 30 ? 3 : 4;
}

function placeOf(d: Download, by: GroupKey, now: number, categoryOf: (d: Download) => string): [string, string, number] {
  switch (by) {
    case 'status':
      return [d.status, d.status, STATUS_RANK[d.status] ?? 9];
    case 'date': {
      const rank = dateRank(d.createdAt, now);
      return [String(rank), DATE_LABELS[rank], rank];
    }
    case 'site': {
      const site = siteOf(d);
      return [site, site, site ? 0 : 1];
    }
    default: {
      const category = categoryOf(d);
      return [category, category, 0];
    }
  }
}

export function groupDownloads(
  sorted: Download[],
  by: GroupKey,
  now: number,
  categoryOf: (d: Download) => string
): { group: Group; items: Download[] }[] {
  const found = new Map<string, { group: Group; items: Download[] }>();
  for (const d of sorted) {
    const [id, label, rank] = placeOf(d, by, now, categoryOf);
    let place = found.get(id);
    if (!place) {
      place = { group: { id: `group:${by}:${id}`, label, kind: by, rank, count: 0, size: 0 }, items: [] };
      found.set(id, place);
    }
    place.items.push(d);
    place.group.count++;
    place.group.size += d.total ?? d.downloaded;
  }
  return [...found.values()].sort((a, b) => a.group.rank - b.group.rank || names.compare(a.group.label, b.group.label));
}

export function rowsOf(groups: { group: Group; items: Download[] }[], closed: readonly string[]): Row[] {
  const rows: Row[] = [];
  for (const { group, items } of groups) {
    rows.push({ id: group.id, group, item: null });
    if (closed.includes(group.id)) continue;
    for (const item of items) rows.push({ id: item.id, group: null, item });
  }
  return rows;
}

export function readOrder(saved: string | null): Order {
  try {
    const o = JSON.parse(saved ?? '{}') as Partial<Order>;
    return {
      sort: SORTS.some((s) => s.id === o.sort) ? (o.sort as SortKey) : DEFAULT_ORDER.sort,
      reverse: o.reverse === true,
      group: GROUPS.some((g) => g.id === o.group) ? (o.group as GroupKey) : DEFAULT_ORDER.group
    };
  } catch {
    return { ...DEFAULT_ORDER };
  }
}

export function toTop(items: Download[]): Download[] {
  return items.filter((d) => d.status === 'queued').sort((a, b) => (b.queuePos ?? 0) - (a.queuePos ?? 0));
}
