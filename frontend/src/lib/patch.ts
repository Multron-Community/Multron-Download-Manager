export function sameValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((x, i) => sameValue(x, b[i]));
  const x = a as Record<string, unknown>;
  const y = b as Record<string, unknown>;
  const keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => k in y && sameValue(x[k], y[k]));
}

export function unique<T>(list: T[], key: (item: T) => unknown = (item) => item): T[] {
  const seen = new Set<unknown>();
  for (const item of list) seen.add(key(item));
  if (seen.size === list.length) return list;
  seen.clear();
  return list.filter((item) => {
    const k = key(item);
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

const MOST_COMPARED = 200;

function tooLong(v: unknown): boolean {
  return Array.isArray(v) && v.length > MOST_COMPARED;
}

function plain(v: unknown): boolean {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

export function merge(target: Record<string, unknown>, next: Record<string, unknown>, inside: string[] = []) {
  for (const k of Object.keys(target)) if (!(k in next)) delete target[k];
  for (const [k, v] of Object.entries(next)) {
    const old = target[k];
    if (inside.includes(k) && plain(old) && plain(v)) merge(old as Record<string, unknown>, v as Record<string, unknown>);
    else if (typeof v !== 'object' || v === null || tooLong(v) || !sameValue(old, v)) target[k] = v;
  }
}
