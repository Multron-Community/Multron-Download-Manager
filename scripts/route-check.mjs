import { readFileSync, readdirSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(fileURLToPath(new URL('..', import.meta.url)), 'src-tauri', 'src');
const DIRECT = /\b(TcpStream::connect(?:_timeout)?|UdpSocket::bind(?:_udp)?|lookup_host|to_socket_addrs|Client::builder|Client::new|ClientBuilder::new|reqwest::get|reqwest::blocking)\b/g;

const ALLOWED = {
  'cli.rs': { 'TcpStream::connect_timeout': [2, 'talks to the running app on this computer'] },
  'cloudscan/session.rs': { 'TcpStream::connect': [1, 'a test server on this computer only'] },
  'manager/network.rs': {
    'UdpSocket::bind': [1, 'asks the system for its own address, sends nothing'],
    'Client::builder': [4, 'three go through choose_route, the one for web sources of torrents takes the torrent proxy']
  },
  'media/components.rs': { 'Client::builder': [1, 'download_client, built with the proxy of the settings'] },
  'net.rs': {
    'TcpStream::connect': [1, 'the one place that dials, directly or through the proxy'],
    lookup_host: [2, 'only used without a proxy'],
    'UdpSocket::bind': [1, 'the DNS test']
  },
  'remote.rs': { 'UdpSocket::bind': [1, 'asks the system for its own address, sends nothing'] },
  'tor.rs': {
    'TcpStream::connect': [1, 'looks for Tor on this computer'],
    'Client::builder': [1, 'the Tor test, goes through Tor']
  },
  'trackers.rs': {
    lookup_host: [3, 'tracker checks, skipped through a proxy or Tor'],
    'UdpSocket::bind': [2, 'tracker checks, skipped through a proxy or Tor']
  },
  'util.rs': { lookup_host: [1, 'private network check, skipped with a proxy'] }
};

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : e.name.endsWith('.rs') ? [join(dir, e.name)] : []));
}

function withoutTests(text) {
  let out = '';
  let rest = text;
  for (;;) {
    const at = rest.search(/^[ \t]*#\[cfg\((?:all\()?test\b[^\n]*\n(?:[ \t]*#\[[^\n]*\n)*[ \t]*(?:pub(?:\([^)]*\))? )?mod \w+ \{/m);
    if (at < 0) return out + rest;
    out += rest.slice(0, at);
    let depth = 0;
    let i = rest.indexOf('{', at);
    const end = /^\}/gm;
    if (/^[ \t]+/.test(rest.slice(at))) {
      for (; i < rest.length; i++) {
        if (rest[i] === '{') depth++;
        else if (rest[i] === '}' && --depth === 0) break;
      }
      rest = rest.slice(i + 1);
    } else {
      end.lastIndex = i;
      const m = end.exec(rest);
      rest = m ? rest.slice(m.index + 1) : '';
    }
  }
}

const problems = [];
let seen = 0;
for (const path of files(root)) {
  const name = relative(root, path).split(sep).join('/');
  if (/(^|\/)(tests?|\w+_tests?)\.rs$/.test(name)) continue;
  const found = {};
  for (const m of withoutTests(readFileSync(path, 'utf8')).matchAll(DIRECT)) {
    found[m[1]] = (found[m[1]] ?? 0) + 1;
    seen++;
  }
  const allowed = ALLOWED[name] ?? {};
  for (const what of new Set([...Object.keys(found), ...Object.keys(allowed)])) {
    const now = found[what] ?? 0;
    const want = allowed[what]?.[0] ?? 0;
    if (now > want) problems.push(`${name}: ${now} × ${what}, expected ${want}. A new connection has to use web_client(), api_client() or net::dial, so it follows the proxy and Tor settings.`);
    else if (now < want) problems.push(`${name}: ${what} is used ${now} time(s), the list in route-check.mjs still allows ${want}. Lower the number.`);
  }
}

if (problems.length) {
  for (const p of problems) console.error(`- ${p}`);
  process.exit(1);
}
console.log(`Route check: ${seen} places open connections themselves, all of them known`);
