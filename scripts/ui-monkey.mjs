#!/usr/bin/env node
import { sleep, startBrowser, startVite } from './ui/browser.mjs';
import { downloads, languages, responses, settings, stats, stub } from './ui/sample-app.mjs';
import { fullDownloads, fullResponses, fullSettings } from './ui/full-app.mjs';
import { CLOSED, DIALOGS, READY, VIEWS } from './ui/views.mjs';

const option = (name, other) => {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : other;
};
const seed = Number(option('--seed', 1));
const rounds = Number(option('--rounds', 60));
const each = Number(option('--each', 50));
const onlyRound = option('--round');
const wanted = option('--lang', 'en,de,ar,ja').split(',');

function dice(start) {
  let a = start >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

async function play({ start, count, going }) {
  const random = (() => {
    let a = start >>> 0;
    return () => {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), a | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  })();
  const pick = (list) => list[Math.floor(random() * list.length)];
  const WORDS = ['', ' ', 'x', '0', '-1', '99999999999999999999', '1e400', 'NaN', 'ğüşıöç', '日本語', 'مرحبا', '😀'.repeat(40), 'a'.repeat(3000), '<img src=x onerror=window.__hit=1>', '{{x}}', '%s%s', '..\\..\\x', 'https://example.org/a.zip', 'magnet:?xt=urn:btih:' + 'a'.repeat(40), 'one\ntwo\nthree', '25:99', '2026-02-31', '(', '[a-', '*', '\\', '"', '#zzzzzz'];
  const KEYS = ['Escape', 'Enter', 'Tab', ' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageDown', 'PageUp', 'Delete', 'Backspace', 'F2', 'F5', 'a', 'k', 'f', 'n', ',', '?'];
  const story = [];
  const seen = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && e.getBoundingClientRect().width > 0;
  const named = (e) => `${e.tagName.toLowerCase()} "${(e.getAttribute('aria-label') ?? e.title ?? e.placeholder ?? '').slice(0, 30) || e.textContent.trim().slice(0, 30)}"`;
  const at = (e) => {
    const r = e.getBoundingClientRect();
    return { bubbles: true, cancelable: true, clientX: r.x + r.width * random(), clientY: r.y + r.height * random(), pointerId: 1 };
  };
  const press = async (e, more = {}) => {
    if (!e.isConnected || e.disabled) return;
    const where = { ...at(e), ...more };
    e.dispatchEvent(new PointerEvent('pointerdown', { ...where, button: 0, buttons: 1 }));
    e.dispatchEvent(new MouseEvent('mousedown', where));
    e.focus?.({ preventScroll: true });
    await going();
    if (!e.isConnected || e.disabled) return;
    e.dispatchEvent(new PointerEvent('pointerup', where));
    e.dispatchEvent(new MouseEvent('mouseup', where));
    e.dispatchEvent(new MouseEvent('click', where));
  };
  for (let i = 0; i < count; i++) {
    const app = window.__multronApp;
    const all = [...document.querySelectorAll('#app button, #app input, #app select, #app textarea, #app a, #app [role], #app tr, #app th, #app .download-card, #app label')].filter(seen);
    if (!all.length) return { story, why: 'nothing to press on the page' };
    const top = [...document.querySelectorAll('[role=dialog], [role=menu], .download-menu, .torrent-menu')].filter(seen).pop();
    const inside = top && random() < 0.7 ? all.filter((e) => top.contains(e)) : all;
    const e = pick(inside.length ? inside : all);
    const way = random();
    const was = named(e);
    const tag = e.tagName;
    const open = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
    if (open && !e.disabled && way < 0.75) {
      if (tag === 'SELECT') e.selectedIndex = Math.floor(random() * e.options.length);
      else if (e.type === 'checkbox' || e.type === 'radio') {
        story.push(`press ${was}`);
        await press(e);
        await going();
        continue;
      } else e.value = pick(WORDS);
      story.push(`${tag === 'SELECT' ? 'choose' : 'type'} "${String(e.value).slice(0, 24)}" in ${was}`);
      e.dispatchEvent(new Event('input', { bubbles: true }));
      e.dispatchEvent(new Event('change', { bubbles: true }));
    } else if (way < 0.62) {
      story.push(`press ${was}`);
      await press(e, random() < 0.1 ? { ctrlKey: true } : random() < 0.1 ? { shiftKey: true } : {});
    } else if (way < 0.72) {
      story.push(`right press ${was}`);
      e.dispatchEvent(new MouseEvent('contextmenu', { ...at(e), button: 2 }));
    } else if (way < 0.78) {
      story.push(`double press ${was}`);
      await press(e);
      await going();
      await press(e);
      e.isConnected && e.dispatchEvent(new MouseEvent('dblclick', at(e)));
    } else if (way < 0.9) {
      const key = pick(KEYS);
      const more = { ctrlKey: random() < 0.2, shiftKey: random() < 0.15, altKey: random() < 0.05 };
      const on = document.activeElement && random() < 0.6 ? document.activeElement : document.body;
      story.push(`key ${more.ctrlKey ? 'Ctrl+' : ''}${more.shiftKey ? 'Shift+' : ''}${key}`);
      for (const type of ['keydown', 'keyup']) on.dispatchEvent(new KeyboardEvent(type, { key, bubbles: true, cancelable: true, ...more }));
    } else if (way < 0.94) {
      const pane = pick([...document.querySelectorAll('#app *')].filter((x) => x.scrollHeight > x.clientHeight + 40 && /auto|scroll/.test(getComputedStyle(x).overflowY)));
      story.push('scroll');
      if (pane) pane.scrollTop = random() * pane.scrollHeight;
    } else if (way < 0.97) {
      const d = app.downloads[Math.floor(random() * app.downloads.length)];
      story.push('progress arrives');
      if (d) window.__smokeEmit('downloads://progress', [{ id: d.id, downloaded: Math.floor(random() * 1e9), speed: Math.floor(random() * 1e7), uploaded: 5, uploadSpeed: 0, eta: random() < 0.5 ? null : 50, connections: 3 }]);
    } else {
      const d = app.downloads[Math.floor(random() * app.downloads.length)];
      const gone = random() < 0.3;
      story.push(gone ? 'a download disappears' : 'a download changes');
      if (d && app.downloads.length > 6) {
        if (gone) app.downloads = app.downloads.filter((x) => x.id !== d.id);
        else app.downloads = app.downloads.map((x) => (x.id === d.id ? { ...x, status: pick(['queued', 'downloading', 'paused', 'completed', 'failed', 'seeding']), error: null } : x));
      }
    }
    await going();
    if (window.__hit) return { story, why: 'typed text ran as code' };
    if (!document.querySelector('.app-shell') && !document.querySelector('#app button, #app input')) return { story, why: 'the page is blank' };
  }
  return { story };
}

const vite = await startVite();
const browser = await startBrowser();
const problems = new Map();
let done = 0;
try {
  const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
  const s = (method, params) => browser.send(method, params, sessionId);
  let errors = [];
  browser.on((m) => {
    if (m.sessionId !== sessionId) return;
    if (m.method === 'Runtime.exceptionThrown') {
      const d = m.params.exceptionDetails;
      errors.push((d.exception?.description ?? d.text ?? '').slice(0, 600));
    }
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push(m.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 600));
    if (m.method === 'Page.javascriptDialogOpening') s('Page.handleJavaScriptDialog', { accept: false }).catch(() => {});
  });
  await s('Runtime.enable');
  await s('Page.enable');
  const evaluate = async (expression) => {
    const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result?.value;
  };
  let scriptId = null;
  const open = async (code, theme, full, size) => {
    if (scriptId) await s('Page.removeScriptToEvaluateOnNewDocument', { identifier: scriptId });
    const own = { language: code, theme, motion: 'off', cloudScanAccepted: true, extensionSetupDone: true };
    const data = full
      ? { settings: { ...fullSettings, ...own }, downloads: fullDownloads, stats, platform: 'linux', languages, responses: fullResponses }
      : { settings: { ...settings, ...own }, downloads, stats, platform: 'windows', languages, responses };
    ({ identifier: scriptId } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${stub})(${JSON.stringify(data)});` }));
    await s('Emulation.setDeviceMetricsOverride', { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: false });
    for (let tries = 0; tries < 4; tries++) {
      await s('Page.navigate', { url: 'about:blank' });
      await s('Page.navigate', { url: vite.url });
      for (let t = 0; t < 150; t++) {
        await sleep(100);
        if (await evaluate(`!!(${READY})`).catch(() => false)) return;
      }
    }
    throw new Error(`the app did not start in ${code}, ${theme}`);
  };
  const places = [...VIEWS, ...DIALOGS];
  const list = onlyRound !== undefined ? [Number(onlyRound)] : Array.from({ length: rounds }, (_, i) => i);
  let last = null;
  for (const round of list) {
    const random = dice(seed * 100003 + round);
    const pick = (l) => l[Math.floor(random() * l.length)];
    const group = Math.floor(round / 10);
    const wide = dice(seed * 7919 + group);
    if (group !== last || problems.dirty) {
      last = group;
      problems.dirty = false;
      await open(wanted[group % wanted.length], wide() < 0.5 ? 'dark' : 'light', wide() < 0.5, wide() < 0.4 ? [900, 560] : [1280, 800]);
    }
    const [name, code] = onlyRound === undefined && round < places.length ? places[round] : pick(places);
    errors = [];
    let result = null;
    try {
      await evaluate(`(() => { const app = window.__multronApp; ${CLOSED}; ${code}; })()`);
      await sleep(200);
      const begin = Math.floor(random() * 2 ** 31);
      result = await Promise.race([evaluate(`(${play})({ start: ${begin}, count: ${each}, going: () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0))) })`), sleep(60000).then(() => ({ why: 'the page did not answer for a minute', story: [] }))]);
    } catch (e) {
      result = { why: `the page stopped: ${e.message.slice(0, 300)}`, story: [] };
    }
    await sleep(60);
    done += each;
    const found = [...new Set([...(result.why ? [result.why] : []), ...errors])];
    for (const f of found) {
      const key = f.split('\n')[0].slice(0, 200);
      if (!problems.has(key)) problems.set(key, { times: 0, text: f, where: `--seed ${seed} --round ${round} (${name})`, story: result.story.slice(-10) });
      problems.get(key).times++;
      problems.dirty = true;
    }
  }
} finally {
  browser.close();
  await vite.server.close();
}
for (const [, p] of problems) console.log(`FAIL ${p.times}x ${p.where}: ${p.text}\n     ${p.story.join(' > ')}`);
console.log(`${done} random actions, ${problems.size} problem(s)`);
process.exit(problems.size ? 1 : 0);
