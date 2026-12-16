#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const fixture = join(root, 'scripts', 'extension-requests.json');
const args = process.argv.slice(2);
const write = args.includes('--write');
const verbose = args.includes('--verbose');
const problems = [];
const fail = (where, message) => {
  const line = `${where}: ${message}`;
  if (!problems.includes(line)) problems.push(line);
};
const log = (...m) => verbose && console.log(...m);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function findBrowser() {
  const candidates = [process.env.CHROME, 'google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'microsoft-edge',
    'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean);
  for (const c of candidates) {
    if (c.includes('/') ? existsSync(c) : process.env.PATH?.split(process.platform === 'win32' ? ';' : ':').some((d) => existsSync(join(d, c)))) return c;
  }
  throw new Error('no Chrome, Chromium or Edge found; set CHROME to its path');
}

function listen(handler) {
  return new Promise((resolve) => {
    const server = createServer(handler);
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}

const bridge = { paired: false, requests: [] };
const bridgeServer = await listen((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', () => {
    const origin = req.headers.origin ?? null;
    const path = req.url.replace(/\?.*/, '');
    let json = null;
    try {
      json = body ? JSON.parse(body) : null;
    } catch {
      fail(`bridge ${path}`, `the body is not JSON: ${body.slice(0, 80)}`);
    }
    if (req.method !== 'OPTIONS') bridge.requests.push({ method: req.method, path, origin, body: json });
    log('bridge', req.method, path, body.slice(0, 160));
    const headers = { 'content-type': 'application/json' };
    if (origin) {
      headers['access-control-allow-origin'] = origin;
      headers['access-control-allow-methods'] = 'GET, POST, OPTIONS';
      headers['access-control-allow-headers'] = 'content-type';
    }
    const answer = (status, value) => {
      res.writeHead(status, headers);
      res.end(value === undefined ? '' : JSON.stringify(value));
    };
    if (req.method === 'OPTIONS') return answer(204);
    if (origin && !/^(chrome|moz)-extension:\/\//.test(origin)) return answer(403, { error: 'forbidden' });
    switch (path) {
      case '/api/ping':
        return answer(200, {
          name: 'multron', version: '0.0.0', uninstall: false, paired: bridge.paired, askSha256: false, mediaEnabled: true,
          torrentEnabled: true, fullscreenButton: true, availableQualities: true, preloadSizes: false, siteOptions: true,
          language: 'en', theme: 'dark', browserJobs: false,
          appearance: { theme: 'dark', accent: '#2f8cf0', revision: 'dark:#2f8cf0' }, extensionBuild: null
        });
      case '/api/pair':
        bridge.paired = true;
        return answer(200, { paired: true });
      case '/api/download':
        if (!bridge.paired) return answer(401, { error: 'pairing_required' });
        return answer(200, { ok: true, id: `test-${bridge.requests.length}` });
      case '/api/batch':
        if (!bridge.paired) return answer(401, { error: 'pairing_required' });
        return answer(200, { ok: true, items: json?.items?.length ?? 0 });
      case '/api/sizes':
        return answer(200, { sizes: {}, heights: [], audioOnly: false });
      case '/api/jobs/next':
        return answer(204);
      default:
        return answer(404, { error: 'not found' });
    }
  });
});
const bridgePort = bridgeServer.address().port;

const ZIP = Buffer.alloc(4096, 1);
const BIN = Buffer.alloc(2048, 2);
const site = await listen((req, res) => {
  const path = req.url.replace(/\?.*/, '');
  if (path === '/page.html') {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'set-cookie': 'session=abc123; Path=/' });
    res.end(`<!doctype html><html><head><title>Extension test page</title><meta property="og:title" content="Extension test page"></head><body>
<h1>Files</h1>
<p><a id="zip" href="/files/sample.zip">sample.zip</a></p>
<p><a id="iso" href="/files/disk.iso" download="renamed.iso">disk image</a></p>
<p><a id="magnet" href="magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&amp;dn=test">magnet</a></p>
<p><a id="page" href="/other.html">another page</a></p>
<video id="video" src="/files/movie.mp4" controls width="320" height="180"></video>
</body></html>`);
    return;
  }
  if (path === '/other.html') {
    res.writeHead(200, { 'content-type': 'text/html' });
    res.end('<!doctype html><title>other</title>');
    return;
  }
  if (path.startsWith('/files/')) {
    const name = path.slice(7);
    const data = name === 'data.bin' ? BIN : ZIP;
    const headers = { 'content-type': name.endsWith('.mp4') ? 'video/mp4' : 'application/octet-stream', 'content-length': data.length };
    if (name === 'data.bin') headers['content-disposition'] = 'attachment; filename="data.bin"';
    res.writeHead(200, headers);
    res.end(data);
    return;
  }
  res.writeHead(404);
  res.end();
});
const sitePort = site.address().port;
const siteUrl = `http://localhost:${sitePort}`;
const pageUrl = `${siteUrl}/page.html`;

const work = mkdtempSync(join(tmpdir(), 'multron-ext-'));
const extDir = join(work, 'extension');
cpSync(join(root, 'extension'), extDir, { recursive: true });
const bgPath = join(extDir, 'background.js');
const bg = readFileSync(bgPath, 'utf8');
if (!bg.includes('port: 6801,')) throw new Error('background.js no longer has "port: 6801," in DEFAULTS; update this test');
writeFileSync(bgPath, bg.replace('port: 6801,', `port: ${bridgePort},`));

const browserPath = findBrowser();
const browserArgs = [
  '--headless=new', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging', `--user-data-dir=${join(work, 'profile')}`,
  '--no-first-run', '--no-default-browser-check', '--disable-gpu', '--disable-sync', '--disable-background-networking',
  ...(process.platform === 'linux' ? ['--no-sandbox', '--disable-dev-shm-usage'] : []),
  'about:blank'
];
const proc = spawn(browserPath, browserArgs, { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
let stderr = '';
proc.stderr.on('data', (c) => (stderr += c));
const toBrowser = proc.stdio[3];
const fromBrowser = proc.stdio[4];

let nextId = 0;
const pending = new Map();
const listeners = new Set();
let buffer = '';
fromBrowser.on('data', (chunk) => {
  buffer += chunk.toString('utf8');
  let at;
  while ((at = buffer.indexOf('\0')) >= 0) {
    const msg = JSON.parse(buffer.slice(0, at));
    buffer = buffer.slice(at + 1);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject, method } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(`${method}: ${msg.error.message}`));
      else resolve(msg.result);
    } else for (const l of listeners) l(msg);
  }
});
function cdp(method, params = {}, sessionId, timeout = 20000) {
  const id = ++nextId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error(`${method} timed out`));
    }, timeout);
    pending.set(id, {
      method,
      resolve: (v) => (clearTimeout(timer), resolve(v)),
      reject: (e) => (clearTimeout(timer), reject(e))
    });
    toBrowser.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
  });
}

const sessions = new Map();
const contexts = new Map();
listeners.add((msg) => {
  const s = msg.sessionId ? sessions.get(msg.sessionId) : null;
  const where = s ? `${s.type} ${s.url.replace(siteUrl, '').replace(/chrome-extension:\/\/\w+/, 'extension')}` : 'browser';
  if (msg.method === 'Target.attachedToTarget') {
    const { sessionId, targetInfo, waitingForDebugger } = msg.params;
    sessions.set(sessionId, { type: targetInfo.type, url: targetInfo.url, targetId: targetInfo.targetId });
    (async () => {
      await cdp('Runtime.enable', {}, sessionId).catch(() => {});
      await cdp('Log.enable', {}, sessionId).catch(() => {});
      if (targetInfo.type === 'page') await cdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sessionId).catch(() => {});
      if (waitingForDebugger) await cdp('Runtime.runIfWaitingForDebugger', {}, sessionId).catch(() => {});
    })();
  } else if (msg.method === 'Target.targetInfoChanged' || msg.method === 'Target.targetCreated') {
    for (const s2 of sessions.values()) if (s2.targetId === msg.params.targetInfo.targetId) s2.url = msg.params.targetInfo.url;
  } else if (msg.method === 'Runtime.executionContextCreated') {
    const list = contexts.get(msg.sessionId) ?? [];
    list.push(msg.params.context);
    contexts.set(msg.sessionId, list);
  } else if (msg.method === 'Runtime.exceptionThrown') {
    const d = msg.params.exceptionDetails;
    fail(where, `exception: ${d.exception?.description?.split('\n')[0] ?? d.text}`);
  } else if (msg.method === 'Runtime.consoleAPICalled' && ['error', 'assert'].includes(msg.params.type)) {
    fail(where, `console.${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 300)}`);
  } else if (msg.method === 'Log.entryAdded' && msg.params.entry.level === 'error') {
    const e = msg.params.entry;
    if (/favicon\.ico/.test(e.url ?? '')) return;
    fail(where, `log error: ${e.text}${e.url ? ` (${e.url})` : ''}`);
  }
});

async function waitFor(what, test, ms = 10000) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const v = await test();
    if (v) return v;
    await sleep(100);
  }
  throw new Error(`timed out waiting for ${what}`);
}

const sessionOf = (targetId) => [...sessions.entries()].find(([, s]) => s.targetId === targetId)?.[0];
async function evaluate(sessionId, expression, contextId) {
  const r = await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, ...(contextId ? { contextId } : {}) }, sessionId);
  if (r.exceptionDetails) throw new Error(`${expression.slice(0, 60)}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
}
const requestsTo = (path) => bridge.requests.filter((r) => r.path === path);

const steps = [];
async function step(name, fn) {
  const before = problems.length;
  try {
    await fn();
  } catch (e) {
    fail(name, e.message);
  }
  steps.push(name);
  console.log(`  ${problems.length > before ? 'FAIL' : 'ok  '} ${name}`);
}

const scenarios = {};
let extensionId = '';
let swSession = '';
let pageSession = '';
let contentContext = 0;

console.log(`Extension test: ${browserPath.split(/[\\/]/).pop()}, fake app on port ${bridgePort}`);
try {
  await waitFor('the browser', async () => (await cdp('Browser.getVersion', {}, undefined, 3000).catch(() => null)) !== null, 20000);
  await cdp('Target.setDiscoverTargets', { discover: true });
  await cdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });

  await step('the extension loads', async () => {
    extensionId = (await cdp('Extensions.loadUnpacked', { path: extDir })).id;
    swSession = await waitFor('the service worker', async () => [...sessions.entries()].find(([, s]) => s.type === 'service_worker' && s.url.startsWith(`chrome-extension://${extensionId}/`))?.[0]);
    await waitFor('the first ping', async () => requestsTo('/api/ping').length > 0);
  });

  await step('requests come from the extension origin', async () => {
    const bad = bridge.requests.filter((r) => r.origin !== `chrome-extension://${extensionId}`);
    if (bad.length) throw new Error(`${bad.length} request(s) had origin ${bad[0].origin}`);
  });

  await step('the popup asks to connect and pairs', async () => {
    const { targetId } = await cdp('Target.createTarget', { url: `chrome-extension://${extensionId}/popup.html` });
    const s = await waitFor('the popup session', async () => sessionOf(targetId));
    await waitFor('the popup status', async () => {
      const text = await evaluate(s, `document.getElementById('status-text')?.textContent ?? ''`).catch(() => '');
      return text && !/Checking/.test(text);
    });
    if (!bridge.paired) {
      await waitFor('the Connect button', async () => evaluate(s, `!document.getElementById('connect').hidden`));
      await evaluate(s, `document.getElementById('connect').click()`);
      await waitFor('the pair request', async () => requestsTo('/api/pair').length > 0);
    }
    if (!bridge.paired) throw new Error('the extension did not pair');
    await cdp('Target.closeTarget', { targetId });
  });

  await step('the content script runs on a web page', async () => {
    const { targetId } = await cdp('Target.createTarget', { url: pageUrl });
    pageSession = await waitFor('the page session', async () => sessionOf(targetId));
    await waitFor('the page to load', async () => (await evaluate(pageSession, 'document.readyState').catch(() => '')) === 'complete');
    contentContext = await waitFor('the content script', async () =>
      (contexts.get(pageSession) ?? []).find((c) => c.auxData?.type === 'isolated' && c.origin?.startsWith?.('chrome-extension://') !== false && /Multron/i.test(c.name))?.id, 15000);
    await sleep(500);
  });

  await step('clicking a file link sends it to the app', async () => {
    const before = requestsTo('/api/download').length;
    await evaluate(pageSession, `document.getElementById('zip').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['link click'] = r.body;
    const b = r.body;
    if (b.url !== `${siteUrl}/files/sample.zip`) throw new Error(`url is ${b.url}`);
    if (b.referrer !== pageUrl) throw new Error(`referrer is ${b.referrer}`);
    if (!b.cookies?.some((c) => c.name === 'session' && c.value === 'abc123')) throw new Error('the page cookie was not sent');
    if (!b.userAgent) throw new Error('no userAgent');
    await waitFor('the "Sent" message on the page', async () => /Sent to Multron/.test(await evaluate(pageSession, `[...document.querySelectorAll('.multron-toast')].map((e) => e.textContent).join('|')`)));
    if ((await evaluate(pageSession, 'location.href')) !== pageUrl) throw new Error('the page navigated away');
  });

  await step('a download attribute keeps its file name', async () => {
    const before = requestsTo('/api/download').length;
    await evaluate(pageSession, `document.getElementById('iso').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['download attribute'] = r.body;
    if (r.body.filename !== 'renamed.iso') throw new Error(`filename is ${r.body.filename}`);
  });

  await step('a magnet link goes to the app without cookies', async () => {
    const before = requestsTo('/api/download').length;
    await evaluate(pageSession, `document.getElementById('magnet').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['magnet click'] = r.body;
    if (!r.body.url.startsWith('magnet:?xt=urn:btih:')) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
    if (r.body.cookies?.length) throw new Error('cookies were sent with a magnet link');
  });

  await step('a normal link still opens', async () => {
    const before = requestsTo('/api/download').length;
    const { targetId } = await cdp('Target.createTarget', { url: pageUrl });
    const s = await waitFor('the page session', async () => sessionOf(targetId));
    await waitFor('the page', async () => (await evaluate(s, 'document.readyState').catch(() => '')) === 'complete');
    await sleep(800);
    await evaluate(s, `document.getElementById('page').click()`);
    await waitFor('the other page', async () => (await evaluate(s, 'location.pathname').catch(() => '')) === '/other.html');
    if (requestsTo('/api/download').length !== before) throw new Error('a normal page link was sent to the app');
    await cdp('Target.closeTarget', { targetId });
  });

  await step('a browser download is taken over', async () => {
    const before = requestsTo('/api/download').length;
    const { targetId } = await cdp('Target.createTarget', { url: `${siteUrl}/files/data.bin` });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before], 15000);
    scenarios['browser download'] = r.body;
    if (r.body.url !== `${siteUrl}/files/data.bin`) throw new Error(`url is ${r.body.url}`);
    if (r.body.filename !== 'data.bin') throw new Error(`filename is ${r.body.filename}`);
    if (r.body.total !== BIN.length) throw new Error(`total is ${r.body.total}`);
    await cdp('Target.closeTarget', { targetId }).catch(() => {});
  });

  await step('"Download all" sends the page links', async () => {
    const before = requestsTo('/api/batch').length;
    const result = await evaluate(swSession, `(async () => { const tabs = await chrome.tabs.query({}); const t = tabs.find((x) => x.url === ${JSON.stringify(pageUrl)}); return grabPage(t.id, 0); })()`);
    if (!result?.ok) throw new Error(`grabPage answered ${JSON.stringify(result)}`);
    const r = await waitFor('the batch request', async () => requestsTo('/api/batch')[before]);
    scenarios['download all'] = r.body;
    const urls = r.body.items.map((i) => i.url);
    for (const want of [`${siteUrl}/files/sample.zip`, `${siteUrl}/files/disk.iso`]) if (!urls.includes(want)) throw new Error(`${want} is missing from ${urls.join(', ')}`);
    if (r.body.pageUrl !== pageUrl) throw new Error(`pageUrl is ${r.body.pageUrl}`);
  });

  await step('the popup shows the page', async () => {
    const { targetId } = await cdp('Target.createTarget', { url: `chrome-extension://${extensionId}/popup.html` });
    const s = await waitFor('the popup session', async () => sessionOf(targetId));
    await waitFor('the popup to settle', async () => /Connected|connected|ready|Ready/.test(await evaluate(s, `document.getElementById('status-text')?.textContent ?? ''`).catch(() => '')) || null, 8000)
      .catch(async () => {
        throw new Error(`status says "${await evaluate(s, `document.getElementById('status-text')?.textContent ?? ''`).catch(() => '?')}"`);
      });
    await sleep(500);
    await cdp('Target.closeTarget', { targetId });
  });

  await sleep(800);
} catch (e) {
  fail('run', e.message);
} finally {
  proc.kill();
  bridgeServer.close();
  site.close();
  await sleep(300);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
  }
}

function normalize(v) {
  if (Array.isArray(v)) return v.map(normalize);
  if (v && typeof v === 'object') {
    const out = {};
    for (const [k, x] of Object.entries(v)) out[k] = k === 'userAgent' ? 'Mozilla/5.0 (test)' : normalize(x);
    return out;
  }
  if (typeof v === 'string') return v.replaceAll(`localhost:${sitePort}`, 'localhost:8000');
  return v;
}

function shape(v) {
  if (Array.isArray(v)) {
    const keys = {};
    for (const x of v) Object.assign(keys, typeof x === 'object' && x ? shape(x) : { '[]': typeof x });
    return { '[]': keys };
  }
  if (v && typeof v === 'object') return Object.fromEntries(Object.keys(v).sort().map((k) => [k, shape(v[k])]));
  return v === null ? 'null' : typeof v;
}

function differences(a, b, path = '', out = []) {
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) {
    if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`${path || '.'}: ${JSON.stringify(b)} is now ${JSON.stringify(a)}`);
    return out;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (!(k in b)) out.push(`${path}.${k}: new field`);
    else if (!(k in a)) out.push(`${path}.${k}: no longer sent`);
    else differences(a[k], b[k], `${path}.${k}`, out);
  }
  return out;
}

const captured = normalize(scenarios);
const expected = ['link click', 'download attribute', 'magnet click', 'browser download', 'download all'];
if (expected.every((k) => k in captured)) {
  if (write) {
    writeFileSync(fixture, JSON.stringify(captured, null, 2) + '\n');
    console.log(`  wrote ${fixture.replace(root, '').replace(/^[\\/]/, '')}`);
  } else if (!existsSync(fixture)) {
    fail('requests', 'scripts/extension-requests.json is missing; run with --write');
  } else {
    const saved = JSON.parse(readFileSync(fixture, 'utf8'));
    for (const k of expected) {
      const diff = differences(shape(captured[k]), shape(saved[k] ?? {}));
      if (diff.length) fail(`requests "${k}"`, `the extension now sends other fields than scripts/extension-requests.json (${diff.slice(0, 4).join('; ')}). Run node scripts/extension-smoke.mjs --write, then cargo test the_extension_requests to check the app reads them`);
    }
  }
}

if (problems.length && verbose) console.log(stderr.split('\n').slice(-20).join('\n'));
console.log(`${steps.length} steps, ${bridge.requests.length} requests to the app, ${problems.length} problem(s)`);
for (const p of problems) console.log(`  FAIL ${p}`);
if (problems.length) {
  console.log('Extension test failed');
  process.exit(1);
}
console.log('Extension test passed');
process.exit(0);
