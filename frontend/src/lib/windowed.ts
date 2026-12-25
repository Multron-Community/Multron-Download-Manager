export type Slice = { start: number; end: number; top: number; bottom: number };

export function sliceOf(count: number, size: (i: number) => number, scrollTop: number, viewport: number, overscan = 6): Slice {
  if (count <= 0) return { start: 0, end: 0, top: 0, bottom: 0 };
  const from = Math.max(0, scrollTop);
  const to = from + Math.max(0, viewport);
  let at = 0;
  let first = -1;
  let last = count - 1;
  for (let i = 0; i < count; i++) {
    const next = at + Math.max(0, size(i));
    if (first < 0 && next > from) first = i;
    if (first >= 0 && next >= to) {
      last = i;
      break;
    }
    at = next;
  }
  if (first < 0) first = count - 1;
  const start = Math.max(0, first - overscan);
  const end = Math.min(count, last + 1 + overscan);
  let top = 0;
  let total = 0;
  for (let i = 0; i < count; i++) {
    const s = Math.max(0, size(i));
    if (i < start) top += s;
    total += s;
  }
  let shown = 0;
  for (let i = start; i < end; i++) shown += Math.max(0, size(i));
  return { start, end, top, bottom: Math.max(0, total - top - shown) };
}

export function offsetOf(index: number, size: (i: number) => number): number {
  let at = 0;
  for (let i = 0; i < index; i++) at += Math.max(0, size(i));
  return at;
}

export function scrollToShow(index: number, size: (i: number) => number, scrollTop: number, viewport: number): number {
  const top = offsetOf(index, size);
  const bottom = top + Math.max(0, size(index));
  if (top < scrollTop) return top;
  if (bottom > scrollTop + viewport) return Math.max(0, Math.min(top, bottom - viewport));
  return scrollTop;
}

export class Heights {
  private known = new Map<string, number>();
  private sum = 0;
  private fallback: number;

  constructor(fallback: number) {
    this.fallback = fallback;
  }

  set(id: string, h: number): boolean {
    if (!(h > 0)) return false;
    const old = this.known.get(id);
    if (old !== undefined && Math.abs(old - h) < 0.05) return false;
    this.sum += h - (old ?? 0);
    this.known.set(id, h);
    return true;
  }

  guess(): number {
    return this.known.size ? this.sum / this.known.size : this.fallback;
  }

  get(id: string): number {
    return this.known.get(id) ?? this.guess();
  }

  keep(ids: Iterable<string>) {
    const alive = new Set(ids);
    for (const [id, h] of this.known) {
      if (!alive.has(id)) {
        this.known.delete(id);
        this.sum -= h;
      }
    }
  }
}
