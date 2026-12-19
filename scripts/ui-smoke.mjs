#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const frontend = join(root, 'frontend');
const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const onlyLanguages = option('--lang')?.split(',');
const pause = Number(option('--wait') ?? 150);
const verbose = args.includes('--verbose');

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

function sample(type, depth = 0) {
  type = type.trim();
  if (depth > 6) return null;
  const union = splitTop(type, '|');
  if (union.length > 1) {
    if (union.includes('null') || union.includes('undefined')) return null;
    return sample(union[0], depth);
  }
  if (/^\(.*\)$/s.test(type) && closing(type, 0, '(', ')') === type.length - 1) return sample(type.slice(1, -1), depth);
  if (type.endsWith('[]')) return [];
  if (/^(Array|Set)</.test(type)) return [];
  if (/^(Record|Map)</.test(type)) return {};
  if (/^Promise</.test(type)) return sample(type.slice(8, -1), depth);
  if (/^'.*'$|^".*"$/.test(type)) return type.slice(1, -1);
  if (/^-?\d/.test(type)) return Number(type);
  if (type === 'string') return '';
  if (type === 'number') return 0;
  if (type === 'boolean' || type === 'false') return false;
  if (type === 'true') return true;
  if (type === 'void' || type === 'null' || type === 'undefined' || type === 'unknown' || type === 'any') return null;
  if (type.startsWith('[')) return splitTop(type.slice(1, -1), ',').map((t) => sample(t, depth + 1));
  if (type.startsWith('{')) return object(fields(type), depth);
  const named = types.get(type.replace(/<.*$/, ''));
  if (named?.alias) return sample(named.alias, depth + 1);
  if (named) {
    const own = fields(named.body);
    const inherited = named.extends.flatMap((e) => {
      const base = types.get(e.replace(/<.*$/, ''));
      return base?.body ? fields(base.body) : [];
    });
    return object([...inherited, ...own], depth);
  }
  return null;
}

function object(list, depth) {
  const out = {};
  for (const f of list) if (!f.optional) out[f.name] = sample(f.type, depth + 1);
  return out;
}

const responses = {};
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
    if (cmd && !(cmd[1] in responses)) responses[cmd[1]] = sample(type);
  }
}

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

const languages = readdirSync(join(root, 'lang'))
  .filter((f) => f.endsWith('.ini'))
  .map((f) => {
    const { meta, strings } = parseIni(readFileSync(join(root, 'lang', f), 'utf8'));
    const code = (meta.code || f.slice(0, -4)).toLowerCase().replace(/_/g, '-');
    return { code, name: meta.name || code, english: meta.english || meta.name || code, strings };
  })
  .sort((a, b) => (a.code === 'en' ? -1 : b.code === 'en' ? 1 : a.code.localeCompare(b.code)));

const settings = JSON.parse(readFileSync(join(root, 'scripts', 'ui-smoke-settings.json'), 'utf8'));
settings.downloadDir = '/home/user/Downloads';
const GB = 1024 ** 3;
const MB = 1024 ** 2;
const base = {
  url: 'https://example.org/file', dir: '/home/user/Downloads', threads: 8, resumable: true, segments: [], completedAt: null, error: null,
  referrer: null, speedLimit: 0, queuePos: null, media: null, torrent: null, sha256Expected: null, sha256Actual: null, hashState: 'none',
  scanState: '', cloudState: '', speed: 0, eta: null, connections: 0, uploadSpeed: 0, peers: 0, seeding: false, phase: null, itemIndex: null,
  itemCount: null, toolName: null, toolDownloaded: 0, toolTotal: null
};
const torrent = (name, length) => ({ infoHash: 'a'.repeat(40), source: 'magnet:?xt=urn:btih:' + 'a'.repeat(40), torrentFile: null, onlyFiles: null, files: [{ name, length, included: true }], uploaded: 0, trackers: ['udp://tracker.example.org:1337/announce'], userPaused: false });
const downloads = [
  { ...base, id: 'd1', kind: 'torrent', name: 'ubuntu-server.iso', category: 'programs', status: 'active', total: 3 * GB, downloaded: GB, torrent: torrent('ubuntu-server.iso', 3 * GB), speed: 4 * MB, eta: 500, peers: 20, connections: 20, advice: 'limit' },
  { ...base, id: 'd2', kind: 'http', name: 'archive.zip', category: 'archives', status: 'completed', total: 700 * MB, downloaded: 700 * MB, completedAt: Date.now(), scanState: 'marked', extractState: 'done', extractDetail: '1\n/home/user/Downloads/archive' },
  { ...base, id: 'd3', kind: 'http', name: 'disk.iso', category: 'programs', status: 'active', total: 6 * GB, downloaded: 5 * GB, speed: 300 * 1024, eta: 3600, connections: 32, threads: 32, sha256Expected: 'b'.repeat(64), hashState: 'pending', segments: [{ start: 0, end: 6 * GB, pos: 5 * GB }] },
  { ...base, id: 'd4', kind: 'media', name: 'Video title.mp4', category: 'video', status: 'paused', total: 200 * MB, downloaded: 50 * MB, media: { quality: '1080p', playlist: false, thumbnail: null, files: [] } },
  { ...base, id: 'd5', kind: 'http', name: 'setup.exe', category: 'programs', status: 'completed', total: 40 * MB, downloaded: 40 * MB, completedAt: Date.now(), scanState: 'marked', cloudState: 'clean', signature: 'valid:Example Ltd' },
  { ...base, id: 'd6', kind: 'http', name: 'broken.bin', category: 'other', status: 'failed', total: null, downloaded: 0, error: 'HTTP 404 Not Found' },
  { ...base, id: 'd7', kind: 'http', name: 'queued.pdf', category: 'documents', status: 'queued', total: 2 * MB, downloaded: 0, queuePos: 1 },
  { ...base, id: 'd8', kind: 'torrent', name: 'debian.iso', category: 'programs', status: 'completed', total: 700 * MB, downloaded: 700 * MB, completedAt: Date.now(), torrent: torrent('debian.iso', 700 * MB), seeding: true, cloudState: 'unknown' }
].map((d, i) => ({ ...d, createdAt: Date.now() - i * 60000, queueOrder: i }));
const stats = { downloadSpeed: 4 * MB, uploadSpeed: 100 * 1024, active: 2, queued: 1, torrent: { running: true, downloadSpeed: 4 * MB, uploadSpeed: 100 * 1024, peers: 20, dhtEnabled: true, dhtNodes: 150, listenPort: 22155, warning: null }, altSpeed: false };
const sectionIds = [...readFileSync(join(frontend, 'src', 'components', 'SettingsView.svelte'), 'utf8').matchAll(/\{ id: '([a-z]+)', label: '[^']+', icon:/g)].map((m) => m[1]);

function stub(data) {
  const callbacks = {};
  const listeners = {};
  let next = 1;
  const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
  window.__smokeCalls = [];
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
      if (cmd === 'save_settings' || cmd === 'set_settings') return clone(args?.settings ?? data.settings);
      if (cmd === 'get_global_stats') return clone(data.stats);
      if (cmd === 'language_list') return data.languages.map(({ strings, ...info }) => ({ ...info, strings: Object.keys(strings).length }));
      if (cmd === 'language_strings') return clone(data.languages.find((l) => l.code === args?.code)?.strings ?? {});
      if (cmd === 'bridge_status') return { running: true, port: 6801, error: null };
      return clone(data.responses[cmd] ?? null);
    }
  };
}

function findBrowser() {
  const candidates = [process.env.CHROME, 'google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'microsoft-edge',
    'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean);
  for (const c of candidates) {
    if (c.includes('/') ? existsSync(c) : process.env.PATH?.split(process.platform === 'win32' ? ';' : ':').some((d) => existsSync(join(d, c)))) return c;
  }
  throw new Error('no Chrome, Chromium or Edge found; set CHROME to its path');
}

async function startBrowser() {
  const profile = mkdtempSync(join(tmpdir(), 'multron-ui-smoke-'));
  const proc = spawn(findBrowser(), ['--headless=new', '--disable-gpu', ...(process.platform === 'linux' ? ['--no-sandbox', '--disable-dev-shm-usage'] : []), '--no-first-run', '--no-default-browser-check', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--window-size=1280,800', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((resolve, reject) => {
    let text = '';
    proc.stderr.on('data', (d) => {
      text += d;
      const m = text.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) resolve(m[1]);
    });
    proc.on('exit', (code) => reject(new Error(`the browser exited (${code}): ${text.slice(-500)}`)));
    setTimeout(() => reject(new Error('the browser did not start')), 30000);
  });
  const ws = new WebSocket(url);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let id = 0;
  const pending = new Map();
  const handlers = [];
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    } else for (const h of handlers) h(msg);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const n = ++id;
      pending.set(n, { resolve, reject });
      ws.send(JSON.stringify({ id: n, method, params, sessionId }));
    });
  const close = () => {
    try {
      ws.close();
    } catch {}
    proc.kill();
    setTimeout(() => rmSync(profile, { recursive: true, force: true }), 1000);
  };
  return { send, on: (h) => handlers.push(h), close };
}

async function startVite() {
  const require = createRequire(join(frontend, 'package.json'));
  const { createServer } = await import(pathToFileURL(require.resolve('vite')).href);
  const server = await createServer({ root: frontend, configFile: join(frontend, 'vite.config.ts'), logLevel: 'error', server: { port: 0, strictPort: false, hmr: false } });
  await server.listen();
  const address = server.httpServer.address();
  return { server, url: `http://localhost:${address.port}/` };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function run() {
  const cases = languages.filter((l) => !onlyLanguages || onlyLanguages.includes(l.code));
  if (!cases.length) throw new Error('no language matches --lang');
  console.log(`UI smoke test: ${cases.length} language(s), ${sectionIds.length} settings sections, ${Object.keys(responses).length} backend commands stubbed`);
  const vite = await startVite();
  const browser = await startBrowser();
  const problems = [];
  let steps = 0;
  try {
    const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
    const s = (method, params) => browser.send(method, params, sessionId);
    let current = { lang: '', step: '' };
    const seen = new Set();
    const report = (kind, text) => {
      const line = `[${current.lang}] ${current.step}: ${kind}: ${text}`;
      const key = `${kind}:${text}`;
      if (seen.has(key)) return;
      seen.add(key);
      problems.push(line);
      console.log('  FAIL ' + line);
    };
    browser.on((msg) => {
      if (msg.sessionId !== sessionId) return;
      if (msg.method === 'Runtime.exceptionThrown') {
        const d = msg.params.exceptionDetails;
        report('exception', (d.exception?.description || d.text || '').split('\n').slice(0, 3).join(' | '));
      } else if (msg.method === 'Runtime.consoleAPICalled' && (msg.params.type === 'error' || msg.params.type === 'assert')) {
        report('console.error', msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 400));
      } else if (msg.method === 'Runtime.consoleAPICalled' && msg.params.type === 'warning' && verbose) {
        console.log(`  warn [${current.lang}] ${current.step}: ${msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 300)}`);
      } else if (msg.method === 'Log.entryAdded' && msg.params.entry.level === 'error' && !/favicon/.test(msg.params.entry.url ?? '')) {
        report('log', `${msg.params.entry.text} ${msg.params.entry.url ?? ''}`.slice(0, 400));
      }
    });
    await s('Runtime.enable');
    await s('Log.enable');
    await s('Page.enable');
    const evaluate = async (expression) => {
      let timer;
      const r = await Promise.race([
        s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }),
        new Promise((_, reject) => (timer = setTimeout(() => reject(new Error('hang')), 10000)))
      ]).catch((e) => {
        if (e.message !== 'hang') throw e;
        report('hang', 'the page stopped responding for 10 s (an endless loop?)');
        throw new Error(`the page hung at [${current.lang}] ${current.step}`);
      }).finally(() => clearTimeout(timer));
      if (r.exceptionDetails) report('exception', r.exceptionDetails.exception?.description?.split('\n')[0] ?? r.exceptionDetails.text);
      return r.result?.value;
    };
    let scriptId = null;
    for (const [i, lang] of cases.entries()) {
      const theme = i % 2 ? 'dark' : 'light';
      const platform = ['windows', 'linux', 'macos'][i % 3];
      current = { lang: lang.code, step: `start (${theme}, ${platform})` };
      if (scriptId) await s('Page.removeScriptToEvaluateOnNewDocument', { identifier: scriptId });
      const data = { settings: { ...settings, language: lang.code, theme }, downloads, stats, platform, languages, responses };
      ({ identifier: scriptId } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${stub})(${JSON.stringify(data)});` }));
      await s('Page.navigate', { url: vite.url });
      let ready = false;
      for (let t = 0; t < 150 && !ready; t++) {
        await sleep(100);
        ready = await evaluate(`!!(window.__multronApp?.ready && document.querySelector('.app-shell'))`);
        const failed = await evaluate(`document.body.innerText.includes('could not start') ? document.body.innerText.slice(0, 300) : ''`);
        if (failed) {
          report('start', failed.replace(/\s+/g, ' '));
          break;
        }
      }
      if (!ready) {
        report('start', 'the app did not become ready within 15 s: ' + String(await evaluate(`location.href + ' ' + document.body.innerText.slice(0, 200)`)).replace(/\s+/g, ' '));
        continue;
      }
      const step = async (name, code, reset) => {
        current.step = name;
        steps++;
        await evaluate(`(() => { const app = window.__multronApp; ${code}; })()`);
        await sleep(pause);
        if (reset) {
          await evaluate(`(() => { const app = window.__multronApp; ${reset}; })()`);
          await sleep(30);
        }
      };
      for (const d of downloads) await step(`details of ${d.id} (${d.kind}, ${d.status})`, `app.selectedId = '${d.id}'`, `app.selectedId = null`);
      await step('slow torrent', `app.selectedId = 'd1'`);
      if (!(await evaluate(`!!document.querySelector('[data-advice]')`))) report('slow torrent', 'the reason is not shown');
      const tabs = await evaluate(`document.querySelectorAll('button.tab').length`);
      for (let n = 0; n < tabs; n++) await step(`torrent tab ${n + 1}`, `document.querySelectorAll('button.tab')[${n}]?.click()`);
      await step('slow torrent closed', `app.selectedId = null`);
      for (const f of ['active', 'completed', 'failed', 'paused', 'queued']) await step(`filter ${f}`, `app.statusFilter = '${f}'`, `app.statusFilter = 'all'`);
      await step('new download window', `app.addOpen = true`, `app.addOpen = false`);
      await step('command palette', `app.paletteOpen = true`, `app.paletteOpen = false`);
      await step('create torrent', `app.createTorrentOpen = true`, `app.createTorrentOpen = false`);
      await step('extension setup', `app.extensionSetupOpen = true`, `app.extensionSetupOpen = false`);
      await step('remove dialog', `app.removeTargets = [app.downloads[1]]`, `app.removeTargets = []`);
      await step('remove finished button', `document.querySelector('[data-remove-finished]').click()`);
      const choices = await evaluate(`JSON.stringify([window.__multronApp.removeTargets.every((d) => d.status === 'completed'), window.__multronApp.removeTargets.length > 0, document.querySelectorAll('input[name=remove-disposal]').length])`);
      if (choices !== '[true,true,3]') report('remove finished', choices);
      await step('remove finished closed', `app.removeTargets = []`);
      await step('start question', `app.startTarget = app.downloads[4]`, `app.startTarget = null`);
      for (const v of ['grabber', 'search', 'rss', 'stats', 'history']) await step(`view ${v}`, `app.view = '${v}'`, `app.view = 'downloads'`);
      await step('settings', `app.view = 'settings'`);
      for (const id of sectionIds) await step(`settings → ${id}`, `app.settingsSection = '${id}'`);
      await step('back to downloads', `app.view = 'downloads'`);
      current.step = 'still responding';
      await evaluate('1');
      if (verbose) console.log(`  ok   ${lang.code}`);
    }
  } finally {
    browser.close();
    await vite.server.close();
  }
  console.log(`${steps} steps in ${cases.length} language(s), ${problems.length} problem(s)`);
  if (problems.length) {
    console.log('UI smoke test failed');
    process.exit(1);
  }
  console.log('UI smoke test passed');
}

const dump = option('--dump');
if (dump) {
  writeFileSync(dump, JSON.stringify({ settings, responses, languages, sectionIds, stats, stub: String(stub) }));
  console.log(`wrote ${dump}`);
  process.exit(0);
}

run().catch((e) => {
  console.error(e.stack || String(e));
  process.exit(1);
});
