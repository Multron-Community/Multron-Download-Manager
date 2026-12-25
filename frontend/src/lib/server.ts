const names = new Map<string, Intl.DisplayNames | null>();

export function countryName(code: string | null | undefined, lang: string): string {
  if (!code) return '';
  if (!names.has(lang)) {
    let made: Intl.DisplayNames | null = null;
    try {
      made = new Intl.DisplayNames([lang, 'en'], { type: 'region' });
    } catch {
      made = null;
    }
    names.set(lang, made);
  }
  try {
    return names.get(lang)?.of(code) ?? code;
  } catch {
    return code;
  }
}

export function pingTone(ms: number): 'ok' | 'warn' | 'bad' {
  return ms < 100 ? 'ok' : ms < 300 ? 'warn' : 'bad';
}

export function serverLine(s: { serverIp?: string | null; serverCountry?: string | null; serverMs?: number | null }, lang: string): string {
  return [countryName(s.serverCountry, lang), s.serverIp ?? '', s.serverMs ? `${s.serverMs} ms` : ''].filter(Boolean).join(' · ');
}
