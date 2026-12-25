export type NoteLine = { kind: 'title' | 'item' | 'text'; text: string };

const LINK = /!?\[([^\]]*)\]\([^)]*\)/g;

function plain(text: string) {
  return text
    .replace(/<[^>]*>/g, '')
    .replace(LINK, '$1')
    .replace(/(\*\*|__|`)/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

export function noteLines(notes: string | null | undefined, most = 60): NoteLine[] {
  const out: NoteLine[] = [];
  let code = false;
  for (const raw of (notes ?? '').split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith('```')) code = !code;
    if (code || !line || line.startsWith('```') || line.startsWith('|') || /^[-*_]{3,}$/.test(line)) continue;
    const title = line.match(/^#{1,6}\s+(.*)$/);
    const item = line.match(/^(?:[-*+]|\d+[.)])\s+(.*)$/);
    const text = plain((title ?? item)?.[1] ?? line);
    if (!text) continue;
    out.push({ kind: title ? 'title' : item ? 'item' : 'text', text });
    if (out.length >= most) break;
  }
  return out;
}

export function nextVersions(current: string) {
  const [major, minor, patch] = current.split('.').map((x) => Number.parseInt(x, 10) || 0);
  return { small: `${major}.${minor}.${patch + 1}`, big: `${major}.${minor + 1}.0` };
}
