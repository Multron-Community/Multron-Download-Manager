const FORMATS: Record<string, Intl.DateTimeFormatOptions> = {
  full: { year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: '2-digit', second: '2-digit' },
  day: { year: 'numeric', month: 'numeric', day: 'numeric' },
  recent: { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' },
  older: { year: 'numeric', month: 'short', day: 'numeric' }
};
const formats = new Map<string, Intl.DateTimeFormat>();

function written(ms: number, lang: string, kind: string): string {
  const key = `${kind} ${lang}`;
  let format = formats.get(key);
  if (!format) {
    try {
      format = new Intl.DateTimeFormat(`${lang === 'en' ? 'en-US' : lang}-u-nu-latn`, FORMATS[kind]);
    } catch {
      format = new Intl.DateTimeFormat('en-US', FORMATS[kind]);
    }
    formats.set(key, format);
  }
  const at = new Date(ms);
  return Number.isNaN(at.getTime()) ? '—' : format.format(at);
}

export function date(ms: number | null | undefined, lang = 'en'): string {
  return ms ? written(ms, lang, 'full') : '—';
}

export function day(ms: number | null | undefined, lang = 'en'): string {
  return ms ? written(ms, lang, 'day') : '—';
}

export function count(n: number, lang = 'en'): string {
  try {
    return n.toLocaleString(`${lang}-u-nu-latn`);
  } catch {
    return n.toLocaleString('en');
  }
}

export function shortDate(ms: number | null | undefined, lang = 'en', now = Date.now()): string {
  if (!ms) return '—';
  return written(ms, lang, new Date(ms).getFullYear() === new Date(now).getFullYear() ? 'recent' : 'older');
}
