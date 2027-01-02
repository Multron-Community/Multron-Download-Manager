#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromeDriver, firefoxDriver, sleep, waitFor } from './browser-drivers.mjs';
import { casePage, caseTests } from './extension-tests/cases.mjs';
import { diceTests } from './extension-tests/dice.mjs';
import { hardPage, hardTests } from './extension-tests/hard.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const fixture = join(root, 'scripts', 'extension-requests.json');
const args = process.argv.slice(2);
const write = args.includes('--write');
const firefox = args.includes('--firefox');
const verbose = args.includes('--verbose');
const value = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : null);
const only = args.includes('--dice') ? /^dice/ : value('--only') ? new RegExp(value('--only'), 'i') : null;
const times = Number(value('--times')) || 1;
const amount = Number(value('--dice')) || 0;
const seed = Number(value('--seed')) || 1;
const ALWAYS = /^(the extension loads|the popup asks to connect|the content script runs)/;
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

const bridge = { paired: false, canStart: true, requests: [], down: null, slow: null, raw: null };
const bridgeServer = await listen((req, res) => {
  if (bridge.down) return req.socket.destroy();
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
    if (req.method !== 'OPTIONS') bridge.requests.push({ method: req.method, path, origin, body: json, browser: firefox ? req.headers['user-agent'] : new URL(req.url, 'http://app').searchParams.get('browser') ?? '' });
    log('bridge', req.method, path, body.slice(0, 160));
    const headers = { 'content-type': 'application/json' };
    if (origin) {
      headers['access-control-allow-origin'] = origin;
      headers['access-control-allow-methods'] = 'GET, POST, OPTIONS';
      headers['access-control-allow-headers'] = 'content-type';
    }
    const slow = path === '/api/sizes' && bridge.slow ? bridge.slow : 0;
    const answer = (status, value) => {
      setTimeout(() => {
        res.writeHead(status, headers);
        res.end(value === undefined ? '' : bridge.raw ?? JSON.stringify(value));
      }, slow);
    };
    if (req.method === 'OPTIONS') return answer(204);
    if (origin && !/^(chrome|moz)-extension:\/\//.test(origin)) return answer(403, { error: 'forbidden' });
    switch (path) {
      case '/api/ping':
        return answer(200, {
          name: 'multron', version: '0.0.0', uninstall: false, paired: bridge.paired, askSha256: false, mediaEnabled: true,
          torrentEnabled: true, fullscreenButton: true, availableQualities: true, preloadSizes: false, siteOptions: true, minSizeKB: bridge.minSizeKB ?? 0, videoContainer: 'mp4-h264',
          language: 'en', theme: 'dark', browserJobs: false,
          appearance: { theme: 'dark', accent: '#2f8cf0', revision: 'dark:#2f8cf0' }, extensionBuild: null, canStart: bridge.canStart
        });
      case '/api/pair':
        bridge.paired = true;
        return answer(200, { paired: true });
      case '/api/download':
        if (!bridge.paired) return answer(401, { error: 'pairing_required' });
        return answer(200, bridge.answer ?? { ok: true, id: `test-${bridge.requests.length}` });
      case '/api/batch':
        if (!bridge.paired) return answer(401, { error: 'pairing_required' });
        return answer(200, { ok: true, items: json?.items?.length ?? 0 });
      case '/api/sizes':
        if (json?.url?.includes('needs-login') && !json.cookies?.some((c) => c.name === 'session' && c.value === 'abc123')) return answer(502, { error: 'ERROR: Sign in first' });
        if (json?.url?.includes('broken')) return answer(502, { error: 'yt-dlp failed\nERROR: Sign in to confirm your age' });
        return answer(200, { sizes: { best: { size: 7340032, exact: true } }, heights: [], audioOnly: false });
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
  const hard = hardPage(path) ?? casePage(path);
  if (hard) {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
    res.end(hard);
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

const WORKER_NOTES = `{
  const notes = [];
  const note = (text) => {
    notes.push(new Date().toISOString().slice(14, 23) + ' ' + text);
    notes.splice(0, notes.length - 40);
    chrome.storage.session?.set({ testNotes: notes }).catch(() => {});
  };
  chrome.storage.session?.get('testNotes').then((old) => notes.unshift(...(old.testNotes ?? [])), () => {});
  note('worker starts');
  chrome.runtime.onMessage.addListener((m) => { note('asked for ' + m?.type); });
  const ask = self.fetch;
  self.fetch = async (...of) => {
    const start = Date.now();
    const what = String(of[0]?.url ?? of[0]).slice(-24);
    try {
      const answer = await ask(...of);
      note(what + ' ' + answer.status + ' in ' + (Date.now() - start) + ' ms');
      return answer;
    } catch (e) {
      note(what + ' failed in ' + (Date.now() - start) + ' ms: ' + e?.message);
      throw e;
    }
  };
}
`;
const workerNotes = async () => {
  const tab = await driver.open(`${base}/popup.html`);
  const notes = await driver.eval(tab, `chrome.storage.session.get('testNotes').then((v) => v.testNotes ?? [])`);
  await driver.close(tab);
  return notes;
};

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
if (!bg.includes('const PER_TAB = 60;')) throw new Error('background.js no longer has "const PER_TAB = 60;"; update this test');
writeFileSync(bgPath, WORKER_NOTES + bg.replace('port: 6801,', `port: ${bridgePort},`).replace('const PER_TAB = 60;', `const PER_TAB = ${amount ? 1000000 : 60};`));
const popupPath = join(extDir, 'popup.js');
const popupCode = readFileSync(popupPath, 'utf8');
if (!popupCode.includes('APP_PORT = 6801;')) throw new Error('popup.js no longer has "APP_PORT = 6801;"; update this test');
writeFileSync(popupPath, popupCode.replace('APP_PORT = 6801;', `APP_PORT = ${bridgePort};`));

const driver = firefox ? firefoxDriver({ work, extDir, fail, site: siteUrl }) : chromeDriver({ work, fail, site: siteUrl });
const requestsTo = (path) => bridge.requests.filter((r) => r.path === path);

const steps = [];
let cases = 0;
async function step(name, fn) {
  const always = ALWAYS.test(name);
  if (only && !always && !only.test(name)) return;
  const before = problems.length;
  try {
    for (let i = 0; i < (only && !always ? times : 1); i++) await fn();
  } catch (e) {
    fail(name, e.message);
  }
  steps.push(name);
  console.log(`  ${problems.length > before ? 'FAIL' : 'ok  '} ${name}`);
  if (problems.length > before && base) for (const line of await workerNotes().catch(() => [])) console.log(`       ${line}`);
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
    const named = requestsTo('/api/ping')[0].browser;
    if (!(firefox ? /Firefox\// : /Chrom/).test(named)) throw new Error(`the app cannot tell which browser this is: ${named}`);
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

  await step('the video button sits outside the video and can be dragged anywhere', async () => {
    const boxes = `(() => {
      const b = document.querySelector('.multron-video')?.getBoundingClientRect();
      const v = document.getElementById('video').getBoundingClientRect();
      return b && { b: { left: b.left, top: b.top, right: b.right, bottom: b.bottom }, v: { left: v.left, top: v.top, right: v.right, bottom: v.bottom } };
    })()`;
    const overlaps = ({ b, v }) => b.left < v.right && b.right > v.left && b.top < v.bottom && b.bottom > v.top;
    const first = await waitFor('the video button', async () => driver.eval(page, boxes), 10000);
    if (overlaps(first)) throw new Error(`the button covers the video at first: ${JSON.stringify(first)}`);
    const drag = (dx, dy) => `(() => {
      const h = document.querySelector('.multron-video .multron-btn');
      const r = h.getBoundingClientRect();
      const x = r.left + 10, y = r.top + 10;
      const ev = (type, cx, cy) => h.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 7, button: 0, buttons: type === 'pointerup' ? 0 : 1, clientX: cx, clientY: cy }));
      ev('pointerdown', x, y);
      for (let i = 1; i <= 10; i++) ev('pointermove', x + (${dx} * i) / 10, y + (${dy} * i) / 10);
      ev('pointerup', x + ${dx}, y + ${dy});
      return true;
    })()`;
    const v = first.v;
    await driver.eval(page, `(() => { window.__leaks = []; for (const t of ['pointerdown', 'pointermove', 'pointerup', 'mousedown', 'mousemove', 'click']) document.addEventListener(t, (e) => window.__leaks.push(t)); return true; })()`);
    const inside = { left: (v.left + v.right) / 2 - 60, top: (v.top + v.bottom) / 2 };
    for (const to of [{ left: v.right + 40, top: first.b.top }, inside, { left: 30, top: v.bottom + 20 }]) {
      const from = (await driver.eval(page, boxes)).b;
      await driver.eval(page, drag(to.left - from.left, to.top - from.top));
      await sleep(250);
      const at = await driver.eval(page, `({ ...(${boxes}), w: innerWidth, h: innerHeight })`);
      const wantLeft = Math.min(at.w - 8 - (at.b.right - at.b.left), Math.max(8, to.left));
      const wantTop = Math.min(at.h - 8 - (at.b.bottom - at.b.top), Math.max(8, to.top));
      if (Math.abs(at.b.left - wantLeft) > 3 || Math.abs(at.b.top - wantTop) > 3) throw new Error(`the button did not stay where it was dropped (${JSON.stringify(to)}): ${JSON.stringify(at)}`);
      await driver.eval(page, `(document.body.style.minHeight = '4000px', window.scrollBy(0, 120), true)`);
      await sleep(250);
      const kept = (await driver.eval(page, boxes)).b;
      await driver.eval(page, `(window.scrollTo(0, 0), true)`);
      if (Math.abs(kept.left - at.b.left) > 2 || Math.abs(kept.top - at.b.top) > 2) throw new Error(`the button did not float above the page while it scrolled: ${JSON.stringify({ at: at.b, kept })}`);
    }
    const leaks = await driver.eval(page, 'window.__leaks');
    if (leaks.length) throw new Error(`the page below received ${[...new Set(leaks)].join(', ')} while the button was dragged`);
    await driver.eval(page, `(document.querySelector('.multron-video .multron-btn').dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true })), true)`);
    await sleep(300);
    const back = await driver.eval(page, boxes);
    if (Math.abs(back.b.top - first.b.top) > 2 || Math.abs(back.b.right - first.b.right) > 2) throw new Error(`double-click did not put it back: ${JSON.stringify(back)}`);
  });

  await step('the button and its menu stay out of the video in every layout', async () => {
    const size = await driver.eval(page, '({ w: innerWidth, h: innerHeight })');
    const layouts = {
      'room above': [40, 120, size.w - 400, size.h - 260],
      'at the top edge': [40, 0, size.w - 400, size.h - 200],
      'at the top, full width': [0, 0, size.w, size.h - 160],
      'at the right edge': [400, 0, size.w - 400, size.h],
      'at the left edge': [0, 0, size.w - 300, size.h],
      'half scrolled away': [40, -120, size.w - 400, 320],
      small: [size.w / 2 - 170, 200, 340, 200]
    };
    const before = await driver.eval(page, `document.getElementById('video').getAttribute('style') || ''`);
    for (const [name, [x, y, w, h]] of Object.entries(layouts)) {
      const got = await driver.eval(page, `(async () => {
        const v = document.getElementById('video');
        v.style.cssText = 'position:fixed;margin:0;max-width:none;max-height:none;left:${x}px;top:${y}px;width:${w}px;height:${h}px';
        window.dispatchEvent(new Event('scroll'));
        await new Promise((r) => setTimeout(r, 700));
        const o = document.querySelector('.multron-video');
        if (!o) return null;
        const menu = o.querySelector('.multron-menu');
        if (!menu.classList.contains('open')) o.querySelector('.multron-btn').click();
        await new Promise((r) => setTimeout(r, 400));
        const box = (e) => { const b = e.getBoundingClientRect(); return { left: b.left, top: b.top, right: b.right, bottom: b.bottom }; };
        const out = { b: box(o), m: box(menu), v: box(v), w: innerWidth, h: innerHeight };
        menu.classList.remove('open');
        return out;
      })()`);
      if (!got) throw new Error(`${name}: no button`);
      const hits = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1;
      const out = (b) => b.left < 0 || b.top < 0 || b.right > got.w + 1 || b.bottom > got.h + 1;
      if (hits(got.b, got.v)) throw new Error(`${name}: the button covers the video: ${JSON.stringify(got)}`);
      if (out(got.b) || out(got.m)) throw new Error(`${name}: the button or its menu leaves the window: ${JSON.stringify(got)}`);
      if (hits(got.b, got.m)) throw new Error(`${name}: the menu covers the button: ${JSON.stringify(got)}`);
      if (!/full width|small/.test(name) && hits(got.m, got.v)) throw new Error(`${name}: the menu covers the video: ${JSON.stringify(got)}`);
    }
    const waiting = await driver.eval(page, `(async () => {
      const v = document.getElementById('video');
      const mark = document.createComment('');
      v.replaceWith(mark);
      const player = document.createElement('div');
      player.id = 'movie_player';
      player.style.cssText = 'position:fixed;overflow:hidden;left:40px;top:80px;width:${size.w - 400}px;height:${size.h - 200}px';
      v.style.cssText = 'position:absolute;margin:0;max-width:none;left:0;top:-${size.h - 200}px;width:100%;height:100%';
      player.append(v);
      document.body.append(player);
      window.dispatchEvent(new Event('scroll'));
      await new Promise((r) => setTimeout(r, 1500));
      const o = document.querySelector('.multron-video')?.getBoundingClientRect();
      const p = player.getBoundingClientRect();
      mark.replaceWith(v);
      player.remove();
      return o && { inside: Math.min(o.right, p.right) - Math.max(o.left, p.left) > 1 && Math.min(o.bottom, p.bottom) - Math.max(o.top, p.top) > 1, o, p };
    })()`);
    if (!waiting) throw new Error('a player that hides its video until it starts gets no button');
    if (waiting.inside) throw new Error(`the button covers a player that hides its video until it starts: ${JSON.stringify(waiting)}`);
    await driver.eval(page, `(document.getElementById('video').setAttribute('style', ${JSON.stringify(before)}), document.body.style.minHeight = '', window.dispatchEvent(new Event('scroll')), true)`);
    await sleep(400);
  });

  await step('clicking a file link sends it to the app', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('zip').click()`, { gesture: true });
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
    await driver.eval(page, `document.getElementById('iso').click()`, { gesture: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['download attribute'] = r.body;
    if (r.body.filename !== 'renamed.iso') throw new Error(`filename is ${r.body.filename}`);
  });

  await step('a magnet link goes to the app without cookies', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('magnet').click()`, { gesture: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    scenarios['magnet click'] = r.body;
    if (!r.body.url.startsWith('magnet:?xt=urn:btih:')) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
    if (r.body.cookies?.length) throw new Error('cookies were sent with a magnet link');
  });

  await step('a magnet link split by the page is sent whole', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('split-magnet').click()`, { gesture: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    const want = 'magnet:?xt=urn:btih:d4a1b2c3e5f60718293a4b5c6d7e8f9012345678&dn=split.iso&tr=udp%3A%2F%2Ftracker.example.org%3A80';
    if (r.body.url !== want) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
  });

  await step('a magnet link inside a frame is caught', async () => {
    const before = requestsTo('/api/download').length;
    await driver.eval(page, `document.getElementById('frame').contentDocument.getElementById('frame-magnet').click()`, { gesture: true });
    const r = await waitFor('the download request', async () => requestsTo('/api/download')[before]);
    if (!r.body.url.includes('dn=frame.iso')) throw new Error(`url is ${r.body.url}`);
    if (r.body.kind !== 'torrent') throw new Error(`kind is ${r.body.kind}`);
  });

  await step('a page script cannot send a magnet without a click', async () => {
    await sleep(5500);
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
    await driver.open(`${siteUrl}/get?id=7`, { download: true });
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

  await step('files under the size limit stay in the browser', async () => {
    const popup = await driver.open(`${base}/popup.html`);
    const limit = async (own, app) => {
      bridge.minSizeKB = app;
      await driver.eval(popup, `chrome.storage.local.set({ minSizeKB: ${own} }).then(() => chrome.runtime.sendMessage({ type: 'ping', force: true }))`);
      await waitFor('the size limit', async () => (await driver.eval(popup, `chrome.storage.local.get('appMinSizeKB').then((s) => s.appMinSizeKB)`)) === app, 15000);
    };
    const taken = () => requestsTo('/api/download').length;
    const page = await driver.open(pageUrl);
    await waitFor('the page', async () => (await driver.eval(page, 'document.readyState').catch(() => '')) === 'complete');
    await sleep(800);
    for (const [own, app] of [[0, 3], [3, 0]]) {
      await limit(own, app);
      const before = taken();
      const tab = await driver.open(`${siteUrl}/files/data.bin`, { download: true });
      await sleep(firefox ? 3500 : 1500);
      if (taken() !== before) throw new Error(`a file of 2 KB was sent to the app with the limits ${own} and ${app}`);
      await driver.close(tab);
    }
    await limit(0, 5);
    const before = taken();
    await driver.eval(page, `document.getElementById('iso').click()`, { gesture: true });
    await sleep(firefox ? 3500 : 1500);
    if (taken() !== before) throw new Error('a clicked file of 4 KB was sent to the app with a limit of 5 KB');
    await limit(0, 4);
    await driver.eval(page, `document.getElementById('iso').click()`, { gesture: true });
    await waitFor('the download request', async () => requestsTo('/api/download')[before], 15000);
    await limit(0, 0);
    await driver.close(page);
    await driver.close(popup);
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

  await step('the popup shows the sizes, or why there are none', async () => {
    const tab = await driver.open(`${base}/popup.html`);
    const look = (url) => `(async () => { await showSizes('${url}'); return { best: [...document.getElementById('quality').options].find((o) => o.value === 'best')?.textContent || '', status: document.getElementById('size-status').textContent }; })()`;
    await waitFor('the popup script', async () => (await driver.eval(tab, `typeof showSizes === 'function'`).catch(() => false)) || null, 8000);
    const good = await driver.eval(tab, look('https://video.example/good'));
    if (!good.best.includes('7.0 MB') || good.status) throw new Error(`the size is missing: ${JSON.stringify(good)}`);
    const signedIn = await driver.eval(tab, look(`${siteUrl}/needs-login`));
    if (!signedIn.best.includes('7.0 MB') || signedIn.status) throw new Error(`the browser session did not help: ${JSON.stringify(signedIn)}`);
    const asked = requestsTo('/api/sizes').filter((r) => r.body.url.endsWith('/needs-login'));
    if (asked.length !== 2 || asked[0].body.cookies || !asked[1].body.userAgent) throw new Error(`asked ${asked.length} times: ${JSON.stringify(asked.map((r) => Object.keys(r.body)))}`);
    const bad = await driver.eval(tab, look('https://video.example/broken'));
    if (!bad.status.endsWith(': Sign in to confirm your age')) throw new Error(`the reason is missing: ${JSON.stringify(bad)}`);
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
    await waitFor('the answer of the app', async () => driver.eval(tab, `chrome.runtime.sendMessage({ type: 'ping', force: true })`), 15000);
    await sleep(300);
    const state = await driver.eval(tab, `chrome.runtime.sendMessage({ type: 'app-state' })`);
    await driver.close(tab);
    bridge.canStart = true;
    if (!state || state.installed !== null) throw new Error(`app-state answered ${JSON.stringify(state)}`);
  });

  await caseTests({ driver, step, bridge, requestsTo, siteUrl, extensionBase: base, ownPort: bridgePort, fail, count: () => cases++, workerNotes });
  await hardTests({ driver, step, bridge, requestsTo, siteUrl, extensionBase: base });
  if (amount) await diceTests({ driver, step, requestsTo, siteUrl, extensionBase: base, fail, count: () => cases++, amount, seed });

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
    for (const [k, x] of Object.entries(v)) out[k] = { userAgent: 'Mozilla/5.0 (test)', requestId: 'one-request' }[k] ?? normalize(x);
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

const captured = Object.fromEntries(Object.entries(normalize(scenarios)).filter(([, v]) => v && typeof v === 'object').map(([k, v]) => [driver.key + k, v]));
const expected = ['link click', 'download attribute', 'magnet click', 'browser download', 'download all'].map((k) => driver.key + k);
const rerun = `node scripts/extension-smoke.mjs${firefox ? ' --firefox' : ''} --write`;
if (!only && expected.every((k) => k in captured)) {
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
console.log(`${steps.length} steps, ${cases} cases, ${bridge.requests.length} requests to the app, ${problems.length} problem(s)`);
for (const p of problems) console.log(`  FAIL ${p}`);
if (problems.length) {
  console.log('Extension test failed');
  process.exit(1);
}
console.log('Extension test passed');
process.exit(0);
