#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromeDriver, firefoxDriver, sleep, waitFor } from './browser-drivers.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const fixture = join(root, 'scripts', 'extension-requests.json');
const args = process.argv.slice(2);
const write = args.includes('--write');
const firefox = args.includes('--firefox');
const verbose = args.includes('--verbose');
const problems = [];
const fail = (where, message) => {
  const line = `${where}: ${message}`;
  if (!problems.includes(line)) problems.push(line);
};
const log = (...m) => verbose && console.log(...m);

function listen(handler) {
  return new Promise((resolve) => {
    const server = createServer(handler);
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}

const bridge = { paired: false, canStart: true, requests: [] };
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
          appearance: { theme: 'dark', accent: '#2f8cf0', revision: 'dark:#2f8cf0' }, extensionBuild: null, canStart: bridge.canStart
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
<p>Pastebin style: <a id="split-magnet" href="magnet:?xt=urn" target="_blank" rel="nofollow noopener noreferrer">magnet:?xt=urn</a>:btih:d4a1b2c3e5f60718293a4b5c6d7e8f9012345678&amp;dn=split.iso&amp;tr=udp%3A%2F%2Ftracker.example.org%3A80 end</p>
<p><a id="torrent-file" href="/get?id=7">get torrent</a></p>
<iframe id="frame" src="/frame.html" width="300" height="60"></iframe>
<p><a id="page" href="/other.html">another page</a></p>
<video id="video" src="/files/movie.mp4" controls width="320" height="180"></video>
</body></html>`);
    return;
  }
  if (path === '/frame.html') {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
    res.end('<!doctype html><title>frame</title><a id="frame-magnet" href="magnet:?xt=urn:btih:a1b2c3d4e5f60718293a4b5c6d7e8f9012345678&amp;dn=frame.iso">frame magnet</a>');
    return;
  }
  if (path === '/get') {
    res.writeHead(200, { 'content-type': 'application/x-bittorrent', 'content-length': 64, 'content-disposition': 'attachment; filename="linux.torrent"' });
    res.end(Buffer.alloc(64, 3));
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
if (firefox) {
  const built = spawnSync(process.execPath, [join(root, 'scripts', 'extension-builds.mjs')], { cwd: root, encoding: 'utf8' });
  if (built.status !== 0) throw new Error(`scripts/extension-builds.mjs failed: ${built.stderr || built.stdout}`);
}
cpSync(join(root, firefox ? join('extension-build', 'firefox') : 'extension'), extDir, { recursive: true });
const bgPath = join(extDir, 'background.js');
const bg = readFileSync(bgPath, 'utf8');
if (!bg.includes('port: 6801,')) throw new Error('background.js no longer has "port: 6801," in DEFAULTS; update this test');
writeFileSync(bgPath, bg.replace('port: 6801,', `port: ${bridgePort},`));

const driver = firefox ? firefoxDriver({ work, extDir, fail, site: siteUrl }) : chromeDriver({ work, fail, site: siteUrl });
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
let base = '';
let page = null;
const statusText = `document.getElementById('status-text')?.textContent ?? ''`;

try {
  await driver.start();
  console.log(`Extension test: ${driver.name}, fake app on port ${bridgePort}`);

  await step('the extension loads', async () => {
    base = await driver.install(extDir);
    await waitFor('the first ping', async () => requestsTo('/api/ping').length > 0, 15000);
  });

  await step('requests come from the extension origin', async () => {
    const bad = bridge.requests.filter((r) => r.origin !== base);
    if (bad.length) throw new Error(`${bad.length} request(s) had origin ${bad[0].origin}`);
  });

  await step('the popup asks to connect and pairs', async () => {
    const tab = await driver.open(`${base}/popup.html`);
    await waitFor('the popup status', async () => {
      const text = await driver.eval(tab, statusText).catch(() => '');
      return text && !/Checking/.test(text);
    });
    if (!bridge.paired) {
      await waitFor('the Connect button', async () => driver.eval(tab, `!document.getElementById('connect').hidden`));
      await driver.eval(tab, `document.getElementById('connect').click()`);
      await waitFor('the pair request', async () => requestsTo('/api/pair').length > 0);
    }
    if (!bridge.paired) throw new Error('the extension did not pair');
    await driver.close(tab);
  });

  await step('the content script runs on a web page', async () => {
    page = await driver.open(pageUrl);
    await waitFor('the page to load', async () => (await driver.eval(page, 'document.readyState').catch(() => '')) === 'complete');
    await waitFor('the content script', async () => driver.contentScript(page).catch(() => false), 15000);
    await sleep(500);
  });

  await step('clicking a file link sends it to the app', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('zip').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['link click'] = r.body;
    const b = r.body;
    if (b.url !== `${siteUrl}/files/sample.zip`) throw new Error(`url is ${b.url}`);
    if (b.referrer !== pageUrl) throw new Error(`referrer is ${b.referrer}`);
    if (!b.cookies?.some((c) => c.name === 'session' && c.value === 'abc123')) throw new Error('the page cookie was not sent');
    if (!b.userAgent) throw new Error('no userAgent');
    await waitFor('the "Sent" message on the page', async () => /Sent to Multron/.test(await driver.eval(page, `[...document.querySelectorAll('.multron-toast')].map((e) => e.textContent).join('|')`)));
    if ((await driver.eval(page, 'location.href')) !== pageUrl) throw new Error('the page navigated away');
  });

  await step('a download attribute keeps its file name', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('iso').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['download attribute'] = r.body;
    if (r.body.filename !== 'renamed.iso') throw new Error(`filename is ${r.body.filename}`);
  });

  await step('a magnet link goes to the app without cookies', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('magnet').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['magnet click'] = r.body;
    if (!r.body.url.startsWith('magnet:?xt=urn:btih:')) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
    if (r.body.cookies?.length) throw new Error('cookies were sent with a magnet link');
  });

  await step('a magnet link split by the page is sent whole', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('split-magnet').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    const want = 'magnet:?xt=urn:btih:d4a1b2c3e5f60718293a4b5c6d7e8f9012345678&dn=split.iso&tr=udp%3A%2F%2Ftracker.example.org%3A80';
    if (r.body.url !== want) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
  });

  await step('a magnet link inside a frame is caught', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('frame').contentDocument.getElementById('frame-magnet').click()`);
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    if (!r.body.url.includes('dn=frame.iso')) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
  });

  await step('a page script cannot send a magnet without a click', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `(() => { document.dispatchEvent(new CustomEvent('multron-magnet', { detail: 'magnet:?xt=urn:btih:d1b2c3d4e5f60718293a4b5c6d7e8f9012345678&dn=forged.iso', cancelable: true })); return true; })()`);
    await sleep(1500);
    if (requestsTo('/api/download').length !== before) throw new Error('a magnet was sent without a user gesture');
  });

  await step('a magnet opened by the page script is caught', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `(() => { const a = document.createElement('a'); a.href = 'magnet:?xt=urn:btih:b1b2c3d4e5f60718293a4b5c6d7e8f9012345678&dn=script.iso'; a.click(); return true; })()`, { gesture: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    if (!r.body.url.includes('dn=script.iso')) throw new Error(`url is ${r.body.url}`);
    const mid = requestsTo('/api/download').length;
    await driver.eval(page, `(() => { window.open('magnet:?xt=urn:btih:c1b2c3d4e5f60718293a4b5c6d7e8f9012345678&dn=open.iso'); return true; })()`, { gesture: true });
    const o = await waitFor('the window.open request', async () => requestsTo('/api/download')[mid]);
    if (!o.body.url.includes('dn=open.iso')) throw new Error(`url is ${o.body.url}`);
    if (firefox) return;
    const late = requestsTo('/api/download').length;
    await driver.eval(page, `(() => { location.href = 'magnet:?xt=urn:btih:e1b2c3d4e5f60718293a4b5c6d7e8f9012345678&dn=location.iso'; return true; })()`, { gesture: true });
    const l = await waitFor('the location request', async () => requestsTo('/api/download')[late]);
    if (!l.body.url.includes('dn=location.iso')) throw new Error(`url is ${l.body.url}`);
  });

  await step('a torrent file from a download link is sent as a torrent', async () => {
    const before = requestsTo('/api/download').length;
    const tab = await driver.open(`${siteUrl}/get?id=7`, { download: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before], 15000);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
    if (r.body.filename !== 'linux.torrent') throw new Error(`filename is ${r.body.filename}`);
  });

  await step('a normal link still opens', async () => {
    const before = requestsTo('/api/download').length;
    const tab = await driver.open(pageUrl);
    await waitFor('the page', async () => (await driver.eval(tab, 'document.readyState').catch(() => '')) === 'complete');
    await sleep(800);
    await driver.eval(tab, `document.getElementById('page').click()`);
    await waitFor('the other page', async () => (await driver.eval(tab, 'location.pathname').catch(() => '')) === '/other.html');
    if (requestsTo('/api/download').length !== before) throw new Error('a normal page link was sent to the app');
    await driver.close(tab);
  });

  await step('a browser download is taken over', async () => {
    const before = requestsTo('/api/download').length;
    const tab = await driver.open(`${siteUrl}/files/data.bin`, { download: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before], 15000);
    scenarios['browser download'] = r.body;
    if (r.body.url !== `${siteUrl}/files/data.bin`) throw new Error(`url is ${r.body.url}`);
    if (r.body.filename !== 'data.bin') throw new Error(`filename is ${r.body.filename}`);
    if (r.body.total !== BIN.length && !(firefox && r.body.total === null)) throw new Error(`total is ${r.body.total}`);
    await driver.close(tab);
  });

  await step('"Download all" sends the page links', async () => {
    const before = requestsTo('/api/batch').length;
    const tab = await driver.open(`${base}/popup.html`);
    const result = await driver.eval(tab, `(async () => { const tabs = await chrome.tabs.query({}); const t = tabs.find((x) => x.url === ${JSON.stringify(pageUrl)}); return chrome.runtime.sendMessage({ type: 'grab-page', tabId: t.id, pages: 0 }); })()`);
    await driver.close(tab);
    if (!result?.ok) throw new Error(`grab-page answered ${JSON.stringify(result)}`);
    const r = await waitFor('the batch request', async () => requestsTo('/api/batch')[before]);
    scenarios['download all'] = r.body;
    const urls = r.body.items.map((i) => i.url);
    for (const want of [`${siteUrl}/files/sample.zip`, `${siteUrl}/files/disk.iso`]) if (!urls.includes(want)) throw new Error(`${want} is missing from ${urls.join(', ')}`);
    if (!urls.some((u) => u.includes('dn=split.iso'))) throw new Error(`the split magnet is missing from ${urls.join(', ')}`);
    if (urls.includes('magnet:?xt=urn')) throw new Error('the broken half of the split magnet was sent');
    if (r.body.pageUrl !== pageUrl) throw new Error(`pageUrl is ${r.body.pageUrl}`);
  });

  await step('the popup shows the page', async () => {
    const tab = await driver.open(`${base}/popup.html`);
    await waitFor('the popup to settle', async () => /Connected|connected|ready|Ready/.test(await driver.eval(tab, statusText).catch(() => '')) || null, 8000)
      .catch(async () => {
        throw new Error(`status says "${await driver.eval(tab, statusText).catch(() => '?')}"`);
      });
    await sleep(500);
    await driver.close(tab);
  });

  await step('the popup can tell whether the app is installed', async () => {
    const tab = await driver.open(`${base}/popup.html`);
    const state = await driver.eval(tab, `chrome.runtime.sendMessage({ type: 'app-state' })`);
    await driver.close(tab);
    if (!state || !('installed' in state) || ![true, false, null].includes(state.installed)) throw new Error(`app-state answered ${JSON.stringify(state)}`);
    scenarios['app installed'] = state.installed;
  });

  await step('an app that cannot be started from the browser is not called missing', async () => {
    bridge.canStart = false;
    const tab = await driver.open(`${base}/popup.html`);
    await driver.eval(tab, `chrome.runtime.sendMessage({ type: 'ping', force: true })`);
    await sleep(300);
    const state = await driver.eval(tab, `chrome.runtime.sendMessage({ type: 'app-state' })`);
    await driver.close(tab);
    bridge.canStart = true;
    if (!state || state.installed !== null) throw new Error(`app-state answered ${JSON.stringify(state)}`);
  });

  await sleep(800);
} catch (e) {
  fail('run', e.message);
} finally {
  await driver.stop().catch(() => {});
  bridgeServer.close();
  site.close();
  await sleep(500);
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
    const nullable = (a === 'null' && typeof b === 'string') || (b === 'null' && typeof a === 'string');
    if (!nullable && JSON.stringify(a) !== JSON.stringify(b)) out.push(`${path || '.'}: ${JSON.stringify(b)} is now ${JSON.stringify(a)}`);
    return out;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (!(k in b)) out.push(`${path}.${k}: new field`);
    else if (!(k in a)) out.push(`${path}.${k}: no longer sent`);
    else differences(a[k], b[k], `${path}.${k}`, out);
  }
  return out;
}

const captured = Object.fromEntries(Object.entries(normalize(scenarios)).map(([k, v]) => [driver.key + k, v]));
const expected = ['link click', 'download attribute', 'magnet click', 'browser download', 'download all'].map((k) => driver.key + k);
const rerun = `node scripts/extension-smoke.mjs${firefox ? ' --firefox' : ''} --write`;
if (expected.every((k) => k in captured)) {
  const saved = existsSync(fixture) ? JSON.parse(readFileSync(fixture, 'utf8')) : null;
  if (write) {
    writeFileSync(fixture, JSON.stringify({ ...(saved ?? {}), ...captured }, null, 2) + '\n');
    console.log(`  wrote ${fixture.replace(root, '').replace(/^[\\/]/, '')}`);
  } else if (!saved) {
    fail('requests', `scripts/extension-requests.json is missing; run ${rerun}`);
  } else {
    for (const k of expected) {
      if (!(k in saved)) {
        fail(`requests "${k}"`, `scripts/extension-requests.json has no "${k}"; run ${rerun}`);
        continue;
      }
      const diff = differences(shape(captured[k]), shape(saved[k]));
      if (diff.length) fail(`requests "${k}"`, `the extension now sends other fields than scripts/extension-requests.json (${diff.slice(0, 4).join('; ')}). Run ${rerun}, then cargo test the_extension_requests to check the app reads them`);
    }
  }
}

if (problems.length && verbose) console.log(driver.log().split('\n').slice(-20).join('\n'));
console.log(`${steps.length} steps, ${bridge.requests.length} requests to the app, ${problems.length} problem(s)`);
for (const p of problems) console.log(`  FAIL ${p}`);
if (problems.length) {
  console.log('Extension test failed');
  process.exit(1);
}
console.log('Extension test passed');
process.exit(0);
