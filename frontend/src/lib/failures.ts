export interface Failure {
  desc: string;
  code: number;
}

const ASKED_ONCE = /to one more connection; the link may work only once/i;

const REASONS: { when: RegExp; desc: string }[] = [
  { when: /drive is full|not enough disk space|no space left|os error (28|112)\b/i, desc: 'The drive is full. Free some space, then press Resume.' },
  { when: /peer certificate|certificate (has expired|verify failed|is not (valid|trusted|yet valid))|CERTIFICATE_VERIFY|UnknownIssuer|NotValidForName/i, desc: 'The certificate of this website is not valid, so nothing was downloaded.' },
  { when: /opens a web page instead of a file/i, desc: 'The link opens a web page instead of a file. It may have expired or need a login.' },
  { when: /(file|file size) changed on the server/i, desc: 'The file changed on the server. Start this download again from the beginning.' },
  { when: /could not (open|write|create|rename|move)\b|error writing to file|access is denied|permission denied|read-only file system|os error (3|5|13|30)\b/i, desc: 'The file could not be saved. Check that the folder exists and that you may write to it.' },
  { when: /error sending request|dns error|timed out|timeout\b|unreachable|connection (refused|reset|closed|stalled|aborted|error)|server stopped sending|server did not answer|download stalled|os error (10050|10051|10053|10054|10060|10061|10065|11001|101|104|110|111|113)\b/i, desc: 'The server could not be reached. Check your internet connection, then press Resume.' }
];

const CODES: { when: (code: number) => boolean; desc: string }[] = [
  { when: (c) => c === 401 || c === 407, desc: 'This site wants a login (HTTP {code}).' },
  { when: (c) => c === 404 || c === 410, desc: 'The file is no longer on the server (HTTP {code}).' },
  { when: (c) => c === 403, desc: 'The server refused this download (HTTP {code}). The link may have expired: open the page again and start it from there.' },
  { when: (c) => c === 429 || (c >= 500 && c < 600), desc: 'The server is busy or has a problem (HTTP {code}). Try again later.' }
];

export function failureOf(error: string): Failure | null {
  const code = Number(/\bHTTP(?: error)? (\d{3})\b/i.exec(error)?.[1] ?? 0);
  if (code) {
    const known = CODES.find((c) => (ASKED_ONCE.test(error) ? c.when(403) : c.when(code)));
    if (known) return { desc: known.desc, code };
  }
  const reason = REASONS.find((r) => r.when.test(error));
  return reason ? { desc: reason.desc, code } : null;
}
