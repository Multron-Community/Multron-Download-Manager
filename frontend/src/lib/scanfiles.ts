import type { CloudFinding } from '../types';

export type FileKind = 'clean' | 'unknown' | 'threat' | 'suspicious' | 'other';

export function kindOf(f: CloudFinding): FileKind {
  if (f.verdict === 'clean' || f.verdict === 'possible_clean') return 'clean';
  if (f.verdict === 'unknown') return 'unknown';
  if (f.verdict === 'malicious') return 'threat';
  if (f.verdict === 'suspicious') return 'suspicious';
  return 'other';
}

export type ScanRow =
  | { type: 'folder'; key: string; name: string; archive: boolean; count: number; worst: FileKind; open: boolean }
  | { type: 'file'; key: string; label: string; inFolder: boolean; file: CloudFinding };

const BADNESS: Record<FileKind, number> = { threat: 0, suspicious: 1, other: 2, unknown: 3, clean: 4 };
const INSIDE = ' › ';
const ARCHIVE = /\.(zip|7z|rar|tar|tgz|tbz2?|txz|tzst|tlz|gz|bz2|xz|zst|lz|\d{3})$/i;

export function splitName(name: string): { folder: string; label: string; archive: boolean } {
  const inside = name.lastIndexOf(INSIDE);
  const from = inside < 0 ? 0 : inside + INSIDE.length;
  const cut = Math.max(name.lastIndexOf('/'), name.lastIndexOf('\\'));
  const archive = inside >= 0 && ARCHIVE.test(name.slice(0, inside));
  if (cut >= from) return { folder: name.slice(0, cut), label: name.slice(cut + 1), archive };
  if (inside >= 0) return { folder: name.slice(0, inside), label: name.slice(from), archive };
  return { folder: '', label: name, archive: false };
}

export function scanRows(files: CloudFinding[], closed: ReadonlySet<string>): ScanRow[] {
  const folders = new Map<string, { archive: boolean; files: { label: string; file: CloudFinding }[]; worst: FileKind }>();
  for (const file of files) {
    const { folder, label, archive } = splitName(file.name);
    const kind = kindOf(file);
    const at = folders.get(folder);
    if (at) {
      at.files.push({ label, file });
      if (BADNESS[kind] < BADNESS[at.worst]) at.worst = kind;
      at.archive ||= archive;
    } else folders.set(folder, { archive, files: [{ label, file }], worst: kind });
  }
  const alarming = (k: FileKind) => (k === 'threat' || k === 'suspicious' ? BADNESS[k] : 2);
  const order = [...folders].sort(([a, x], [b, y]) => alarming(x.worst) - alarming(y.worst) || a.localeCompare(b));
  const rows: ScanRow[] = [];
  for (const [name, f] of order) {
    const open = !closed.has(name);
    if (name) rows.push({ type: 'folder', key: `d:${name}`, name, archive: f.archive, count: f.files.length, worst: f.worst, open });
    if (name && !open) continue;
    f.files.sort((a, b) => alarming(kindOf(a.file)) - alarming(kindOf(b.file)) || a.label.localeCompare(b.label));
    f.files.forEach(({ label, file }, i) => rows.push({ type: 'file', key: `f:${name}:${i}:${label}`, label, inFolder: name !== '', file }));
  }
  return rows;
}
