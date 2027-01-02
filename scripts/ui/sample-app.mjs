import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const root = fileURLToPath(new URL('../..', import.meta.url));
export const frontend = join(root, 'frontend');

function files(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) files(path, out);
    else if (/\.(ts|svelte)$/.test(name)) out.push(path);
  }
  return out;
}

function closing(text, start, open, close) {
  let depth = 0;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (c === open) depth++;
    else if (c === close) {
      depth--;
      if (depth === 0) return i;
    } else if (open === '<' && c === '=' && text[i + 1] === '>') i++;
  }
  return -1;
}

function splitTop(text, sep) {
  const parts = [];
  let depth = 0;
  let quote = null;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === quote) quote = null;
      continue;
    }
    if (c === "'" || c === '"') quote = c;
    else if ('<{[('.includes(c)) depth++;
    else if ('>}])'.includes(c) && !(c === '>' && text[i - 1] === '=')) depth--;
    else if (depth === 0 && text.startsWith(sep, i)) {
      parts.push(text.slice(start, i));
      start = i + sep.length;
    }
  }
  parts.push(text.slice(start));
  return parts.map((p) => p.trim()).filter(Boolean);
}

const sources = files(join(frontend, 'src')).map((f) => readFileSync(f, 'utf8'));
const types = new Map();
for (const text of sources) {
  for (const m of text.matchAll(/(?:export\s+)?interface\s+(\w+)(?:<[^>]*>)?(?:\s+extends\s+([\w\s,<>]+?))?\s*\{/g)) {
    const end = closing(text, m.index + m[0].length - 1, '{', '}');
    if (end > 0) types.set(m[1], { body: text.slice(m.index + m[0].length - 1, end + 1), extends: m[2] ? m[2].split(',').map((s) => s.trim()) : [] });
  }
  for (const m of text.matchAll(/(?:export\s+)?type\s+(\w+)\s*=\s*/g)) {
    let depth = 0;
    let i = m.index + m[0].length;
    for (; i < text.length; i++) {
      const c = text[i];
      if ('<{[('.includes(c)) depth++;
      else if ('>}])'.includes(c) && !(c === '>' && text[i - 1] === '=')) depth--;
      else if ((c === ';' || c === '\n') && depth === 0 && !/^\s*\|/.test(text.slice(i + 1, i + 40))) break;
    }
    if (!types.has(m[1])) types.set(m[1], { alias: text.slice(m.index + m[0].length, i).trim() });
  }
}

function fields(body) {
  const inner = body.trim().replace(/^\{/, '').replace(/\}$/, '');
  const out = [];
  for (const part of splitTop(inner.replace(/\n/g, ';'), ';').flatMap((p) => splitTop(p, ','))) {
    const m = part.match(/^(?:readonly\s+)?['"]?([\w$]+)['"]?(\?)?\s*:\s*([\s\S]+)$/);
    if (m) out.push({ name: m[1], optional: !!m[2], type: m[3] });
  }
  return out;
}

const HUGE = 'A holiday film with a really long name that never fits (2026) [2160p] [HDR10] [Director’s cut].mkv';
const WORDS = [
  [/^(url|link|href|homepage|referrer|address|source)$|Url$|Link$/, 'https://files.example.org/some/folder/a-really-long-file-name-that-goes-on-and-on.zip'],
  [/^(host|site|domain|hoster)$|Host$/, 'files.example.org'],
  [/^(dir|path|folder|file|target)$|Dir$|Path$|Folder$/, '/home/user/Downloads/A folder with a long name/and another one'],
  [/^(addr|ip|server|bind)$|Ip$|Address$/, '203.0.113.9:51413'],
  [/^country$|Country$/, 'DE'],
  [/hash|sha256|digest|thumbprint/i, 'a'.repeat(40)],
  [/^(have|bits|bitfield)$/, '//////8='],
  [/error|reason|warning|problem/i, 'The server did not answer in time'],
  [/version/i, '1.2.3'],
  [/^client$/, 'Example Torrent 5.3.1'],
  [/^(id|code|kind|type|state|status|key)$|Id$/, 'example'],
  [/^(user|username|password|token)$/, 'example'],
  [/^(ext|extension)$/, 'zip'],
  [/^(from|to|start|stop|at|time)$/, '08:00'],
  [/^(pattern|regex|find|value)$/, '*.example'],
  [/size/i, '700 MB']
];
const NUMBERS = [
  [/(At|added|updated|time|date|when|since|until|created|finished|last)$/i, () => Date.now() - 3600_000],
  [/size|total|bytes|length|downloaded|uploaded|free|used|left|remaining/i, () => 734003200],
  [/speed|rate/i, () => 4194304],
  [/progress|ratio|share|percent|availability/i, () => 0.5],
  [/^ms$|Ms$|ping|latency/i, () => 42],
  [/port/i, () => 6881],
  [/index|depth|position|^at$/i, () => 0],
  [/.*/, () => 12]
];

function sampler(rich) {
  const text = (name) => (rich ? WORDS.find(([r]) => r.test(name))?.[1] ?? (/name|title|label|detail|text|note|comment|message/i.test(name) ? HUGE : 'Example text') : '');
  const number = (name) => (rich ? NUMBERS.find(([r]) => r.test(name))[1]() : 0);
  const object = (list, depth) => {
    const out = {};
    for (const f of list) if (rich || !f.optional) out[f.name] = make(f.type, depth + 1, f.name);
    return out;
  };
  const several = (type, depth, name) =>
    Array.from({ length: 3 }, (_, i) => {
      const one = make(type, depth + 1, name);
      if (one && typeof one === 'object' && !Array.isArray(one)) {
        for (const key of ['id', 'index', 'url', 'name', 'path', 'addr', 'host', 'site', 'sha256', 'title']) if (key in one) one[key] = typeof one[key] === 'number' ? i : typeof one[key] === 'string' ? `${one[key]}${i ? ` ${i + 1}` : ''}` : one[key];
      }
      return typeof one === 'string' ? `${one}${i ? ` ${i + 1}` : ''}` : one;
    });
  const make = (type, depth = 0, name = '') => {
    type = type.trim();
    if (depth > (rich ? 9 : 6)) return null;
    const union = splitTop(type, '|');
    if (union.length > 1) {
      const real = union.filter((u) => u !== 'null' && u !== 'undefined');
      if (real.length < union.length && (!rich || !real.length)) return null;
      return make(real[0], depth, name);
    }
    if (/^\(.*\)$/s.test(type) && closing(type, 0, '(', ')') === type.length - 1) return make(type.slice(1, -1), depth, name);
    if (type.endsWith('[]')) return rich ? several(type.slice(0, -2), depth, name.replace(/s$/, '')) : [];
    if (/^(Array|Set)</.test(type)) return rich ? several(type.slice(type.indexOf('<') + 1, -1), depth, name.replace(/s$/, '')) : [];
    if (/^(Record|Map)</.test(type)) return {};
    if (/^Promise</.test(type)) return make(type.slice(8, -1), depth, name);
    if (/^'.*'$|^".*"$/.test(type)) return type.slice(1, -1);
    if (/^-?\d/.test(type)) return Number(type);
    if (type === 'string') return text(name);
    if (type === 'number') return number(name);
    if (type === 'boolean') return rich;
    if (type === 'false') return false;
    if (type === 'true') return true;
    if (type === 'void' || type === 'null' || type === 'undefined' || type === 'unknown' || type === 'any') return null;
    if (type.startsWith('[')) return splitTop(type.slice(1, -1), ',').map((t) => make(t, depth + 1, name));
    if (type.startsWith('{')) return object(fields(type), depth);
    const named = types.get(type.replace(/<.*$/, ''));
    if (named?.alias) return make(named.alias, depth + 1, name);
    if (named) {
      const own = fields(named.body);
      const inherited = named.extends.flatMap((e) => {
        const base = types.get(e.replace(/<.*$/, ''));
        return base?.body ? fields(base.body) : [];
      });
      return object([...inherited, ...own], depth);
    }
    return null;
  };
  return make;
}

const sample = sampler(false);
export const richSample = sampler(true);

export const responses = {};
export const answerTypes = {};
for (const text of sources) {
  for (const m of text.matchAll(/invoke(<)?/g)) {
    let type = 'void';
    let after = m.index + m[0].length;
    if (m[1]) {
      const end = closing(text, m.index + 6, '<', '>');
      if (end < 0) continue;
      type = text.slice(m.index + 7, end);
      after = end + 1;
    }
    const cmd = text.slice(after).match(/^\(\s*['"]([\w:|-]+)['"]/);
    if (cmd && !(cmd[1] in responses)) {
      responses[cmd[1]] = sample(type);
      answerTypes[cmd[1]] = type;
    }
  }
}

responses.browser_list = [
  ['chrome', 'Google Chrome', 'chromium', 'ok'],
  ['edge', 'Microsoft Edge', 'chromium', 'attention'],
  ['brave', 'Brave', 'chromium', 'missing'],
  ['firefox', 'Firefox', 'firefox', null]
].map(([id, name, engine, extension]) => ({ id, name, engine, extension, path: `/usr/bin/${id}`, extensionsPage: 'chrome://extensions', flatpak: null, flatpakAutostart: false, flatpakGrant: null }));

function unescape(s) {
  return s.replace(/\\(.)?/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c === 's' ? ' ' : c ?? '\\'));
}

function parseIni(text) {
  const meta = {};
  const strings = {};
  let section = '';
  for (const raw of text.replace(/^\uFEFF/, '').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith(';') || line.startsWith('#')) continue;
    if (line.startsWith('[') && line.endsWith(']')) {
      section = line.slice(1, -1).trim().toLowerCase();
      continue;
    }
    let i = 0;
    while (i < line.length && line[i] !== '=') i += line[i] === '\\' ? 2 : 1;
    if (i >= line.length) continue;
    const key = unescape(line.slice(0, i).trim());
    const value = unescape(line.slice(i + 1).trim());
    if (!key) continue;
    if (section === 'language') meta[key.toLowerCase()] = value;
    else if (section === 'strings' && value) strings[key] = value;
  }
  return { meta, strings };
}

export const languages = readdirSync(join(root, 'lang'))
  .filter((f) => f.endsWith('.ini'))
  .map((f) => {
    const { meta, strings } = parseIni(readFileSync(join(root, 'lang', f), 'utf8'));
    const code = (meta.code || f.slice(0, -4)).toLowerCase().replace(/_/g, '-');
    return { code, name: meta.name || code, english: meta.english || meta.name || code, strings };
  })
  .sort((a, b) => (a.code === 'en' ? -1 : b.code === 'en' ? 1 : a.code.localeCompare(b.code)));

export const settings = JSON.parse(readFileSync(join(root, 'scripts', 'ui-smoke-settings.json'), 'utf8'));
settings.downloadDir = '/home/user/Downloads';
export const GB = 1024 ** 3;
export const MB = 1024 ** 2;
const base = {
  url: 'https://example.org/file', dir: '/home/user/Downloads', threads: 8, resumable: true, segments: [], completedAt: null, error: null,
  referrer: null, speedLimit: 0, queuePos: null, media: null, torrent: null, sha256Expected: null, sha256Actual: null, hashState: 'none',
  scanState: '', cloudState: '', speed: 0, eta: null, connections: 0, uploadSpeed: 0, peers: 0, seeding: false, phase: null, itemIndex: null,
  itemCount: null, toolName: null, toolDownloaded: 0, toolTotal: null
};
const torrent = (name, length) => ({ infoHash: 'a'.repeat(40), source: 'magnet:?xt=urn:btih:' + 'a'.repeat(40), torrentFile: null, onlyFiles: null, files: [{ name, length, included: true }], uploaded: 0, trackers: ['udp://tracker.example.org:1337/announce'], userPaused: false });
export const downloads = [
  { ...base, id: 'd1', kind: 'torrent', name: 'ubuntu-server.iso', category: 'programs', status: 'active', total: 3 * GB, downloaded: GB, torrent: torrent('ubuntu-server.iso', 3 * GB), speed: 4 * MB, eta: 500, peers: 20, connections: 20, advice: 'limit' },
  { ...base, id: 'd2', kind: 'http', name: 'archive.zip', category: 'archives', status: 'completed', total: 700 * MB, downloaded: 700 * MB, completedAt: Date.now(), scanState: 'marked', extractState: 'done', extractDetail: '1\n/home/user/Downloads/archive' },
  { ...base, id: 'd3', kind: 'http', name: 'disk.iso', category: 'programs', status: 'active', total: 6 * GB, downloaded: 5 * GB, speed: 300 * 1024, eta: 3600, connections: 32, threads: 32, serverIp: '203.0.113.9', serverCountry: 'DE', serverMs: 42, sha256Expected: 'b'.repeat(64), hashState: 'pending', segments: [{ start: 0, end: 6 * GB, pos: 5 * GB }] },
  { ...base, id: 'd4', kind: 'media', name: 'Video title.mp4', category: 'video', status: 'paused', total: 200 * MB, downloaded: 50 * MB, media: { quality: '1080p', playlist: false, thumbnail: null, files: [] } },
  { ...base, id: 'd5', kind: 'http', name: 'setup.exe', category: 'programs', status: 'completed', total: 40 * MB, downloaded: 40 * MB, completedAt: Date.now(), scanState: 'marked', cloudState: 'clean', signature: 'valid:Example Ltd' },
  { ...base, id: 'd6', kind: 'http', name: 'broken.bin', category: 'other', status: 'failed', total: null, downloaded: 0, error: 'HTTP 404 Not Found', linkGone: true, url: 'https://files.example.com/a/very/long/path/that/goes/on/and/on/broken.bin?token=0123456789abcdef0123456789abcdef0123456789abcdef', referrer: 'https://example.com/downloads' },
  { ...base, id: 'd7', kind: 'http', name: 'queued.pdf', category: 'documents', status: 'queued', total: 2 * MB, downloaded: 0, queuePos: 1 },
  { ...base, id: 'd8', kind: 'torrent', name: 'debian.iso', category: 'programs', status: 'completed', total: 700 * MB, downloaded: 700 * MB, completedAt: Date.now(), torrent: { ...torrent('debian.iso', 700 * MB), uploaded: 1400 * MB }, seeding: true, uploadSpeed: 200 * 1024, peers: 6, seeds: 1, knownPeers: 40, cloudState: 'unknown' },
  { ...base, id: 'd9', kind: 'torrent', name: 'fedora.iso', category: 'programs', status: 'active', total: 2 * GB, downloaded: 0, torrent: { ...torrent('fedora.iso', 2 * GB), trackers: [] }, tags: ['linux'] },
  { ...base, id: 'd10', kind: 'torrent', name: 'arch.iso', category: 'programs', status: 'paused', total: GB, downloaded: GB / 2, torrent: { ...torrent('arch.iso', GB), userPaused: true } },
  { ...base, id: 'd11', kind: 'torrent', name: 'broken.torrent.iso', category: 'other', status: 'failed', total: GB, downloaded: 0, error: 'The download folder was not found', torrent: torrent('broken.torrent.iso', GB) }
].map((d, i) => ({ ...d, createdAt: Date.now() - i * 60000, queueOrder: i }));
export const stats = { downloadSpeed: 4 * MB, uploadSpeed: 100 * 1024, active: 2, queued: 1, torrent: { running: true, downloadSpeed: 4 * MB, uploadSpeed: 100 * 1024, peers: 20, dhtEnabled: true, dhtNodes: 150, listenPort: 22155, warning: null }, altSpeed: false };
export const sectionIds = [...readFileSync(join(frontend, 'src', 'lib', 'settings-sections.ts'), 'utf8').matchAll(/\{ id: '([a-z]+)', label: '[^']+', icon:/g)].map((m) => m[1]);

export function stub(data) {
  const callbacks = {};
  const listeners = {};
  let next = 1;
  const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
  window.__smokeCalls = [];
  window.__smokeEmit = (event, payload) => {
    for (const handler of listeners[event] ?? []) callbacks[handler]?.({ event, id: 1, payload: clone(payload) });
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    transformCallback(cb) {
      const id = next++;
      callbacks[id] = cb;
      return id;
    },
    unregisterCallback(id) {
      delete callbacks[id];
    },
    convertFileSrc(p) {
      return p;
    },
    async invoke(cmd, args) {
      window.__smokeCalls.push(cmd);
      if (cmd === 'plugin:event|listen') {
        (listeners[args.event] ??= []).push(args.handler);
        if (args.event === 'stats://global') setTimeout(() => callbacks[args.handler]?.({ event: args.event, id: 1, payload: data.stats }), 50);
        return next++;
      }
      if (cmd === 'plugin:window|is_visible') return true;
      if (cmd.startsWith('plugin:')) return null;
      if (cmd === 'get_bootstrap') return clone({ settings: data.settings, downloads: data.downloads, version: '0.0.0', platform: data.platform, arch: 'x86_64', dataDir: '/home/user/.local/share/multron', toolsDir: '/home/user/.local/share/multron/tools' });
      if (cmd === 'get_downloads') return clone(data.downloads);
      if (cmd === 'get_settings') return clone(data.settings);
      if (cmd === 'save_settings' || cmd === 'set_settings') return clone((data.settings = args?.settings ?? data.settings));
      if (cmd === 'save_settings_changes') {
        const next = { ...data.settings };
        for (const [k, v] of Object.entries(args.next)) if (JSON.stringify(args.base[k]) !== JSON.stringify(v)) next[k] = v;
        return clone((data.settings = next));
      }
      if (cmd === 'i2p_status') return data.settings.torrentI2p ? { running: true, address: 'abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrst.b32.i2p', error: null } : { running: false, address: null, error: null };
      if (cmd === 'tracker_status') return { running: !!data.settings.torrentEmbeddedTracker, port: data.settings.torrentTrackerPort ?? 9000, torrents: 0, peers: 0, error: null };
      if (cmd === 'rename_download' || cmd === 'move_download' || cmd === 'torrent_rename_file' || cmd === 'torrent_file_priority' || cmd === 'torrent_sharing' || cmd === 'torrent_edit_tracker' || cmd === 'torrent_auto_manage' || cmd === 'torrent_certificate' || cmd === 'torrent_sources') {
        const d = data.downloads.find((x) => x.id === args.id);
        if (!d && cmd !== 'torrent_rename_file' && cmd !== 'torrent_file_priority' && cmd !== 'torrent_sharing' && cmd !== 'torrent_edit_tracker' && cmd !== 'torrent_auto_manage' && cmd !== 'torrent_certificate' && cmd !== 'torrent_sources') throw new Error('download not found');
        if (cmd === 'rename_download') d.name = args.name;
        else if (cmd === 'move_download') d.dir = args.dir;
        window.__smokeLast = { cmd, args };
        return null;
      }
      if (cmd === 'cloud_status') window.__smokeCloudAsked = true;
      if (cmd === 'app_lock_set') return !!window.__smokePassword;
      if (cmd === 'app_lock_check') return args.password === window.__smokePassword;
      if (cmd === 'app_lock_change') {
        if (window.__smokePassword && args.current !== window.__smokePassword) throw new Error('the password is wrong');
        window.__smokePassword = args.password;
        return null;
      }
      if (cmd === 'starting_steps') return ['updates'];
      if (cmd === 'web_picture') {
        (window.__smokePictures ??= []).push(args.url);
        if (args.url.includes('broken')) throw new Error('not a picture');
        return Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='), (c) => c.charCodeAt(0)).buffer;
      }
      if (cmd === 'change_download_link') {
        window.__smokeLast = { cmd, args };
        if (args.link.includes('gone')) throw new Error('server answered HTTP 410 Gone');
        if (args.link.includes('other') && !args.startOver) return { taken: false, size: 90 * 1048576, was: 80 * 1048576 };
        return { taken: true, size: 80 * 1048576, was: 80 * 1048576 };
      }
      if (cmd === 'wait_for_link') {
        window.__smokeLinkFor = args.id;
        return null;
      }
      if (cmd === 'set_start_time') {
        for (const d of data.downloads) if (args.ids.includes(d.id)) d.startAt = args.at ?? undefined;
        window.__smokeLast = { cmd, args };
        return null;
      }
      if (cmd === 'set_download_priority' || cmd === 'start_download_now' || cmd === 'pause_download' || cmd === 'resume_download' || cmd === 'set_speed_limit' || cmd === 'clear_traces' || cmd === 'open_url' || cmd === 'download_app_update') window.__smokeLast = { cmd, args };
      if (cmd === 'virustotal_open' || cmd === 'virustotal_check' || cmd === 'cloud_scan_download' || cmd === 'cloud_report_wrong') window.__smokeLast = { cmd, args };
      if (cmd === 'torrent_force_start' || cmd === 'set_torrent_upload_limit' || cmd === 'torrent_piece_order') {
        const d = data.downloads.find((x) => x.id === args.id);
        if (!d?.torrent) throw new Error('torrent not found');
        if (cmd === 'torrent_force_start') d.torrent.forced = args.on;
        else if (cmd === 'torrent_piece_order') Object.assign(d.torrent, { sequential: args.sequential, firstLast: args.firstLast });
        else d.torrent.uploadLimit = args.kib;
        window.__smokeLast = { cmd, args };
        return null;
      }
      if (cmd === 'get_global_stats') return clone(data.stats);
      if (cmd === 'language_list') return data.languages.map(({ strings, ...info }) => ({ ...info, strings: Object.keys(strings).length }));
      if (cmd === 'language_strings') return clone(data.languages.find((l) => l.code === args?.code)?.strings ?? {});
      if (cmd === 'bridge_status') return { running: true, port: 6801, error: null };
      if (window.__smokeAnswers && cmd in window.__smokeAnswers) {
        const given = window.__smokeAnswers[cmd];
        return given instanceof Promise ? given : clone(given);
      }
      return clone(data.responses[cmd] ?? null);
    }
  };
}
