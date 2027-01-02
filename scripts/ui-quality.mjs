#!/usr/bin/env node
import { sleep, startBrowser, startVite } from './ui/browser.mjs';
import { audit, MEANING as LOOK_MEANING } from './ui/audit.mjs';
import { downloads, languages, responses, settings, stats, stub } from './ui/sample-app.mjs';
import { fullDownloads, fullResponses, fullSettings } from './ui/full-app.mjs';
import { LOOK_PAGES, LOOKS } from './ui/looks.mjs';
import { plantFaults, plantScrollFaults } from './ui/proof.mjs';
import { scrollAudit, SCROLL_MEANING } from './ui/scroll-audit.mjs';
import { CLOSED, DIALOGS, READY, scrolled, VIEWS, WINDOW_READY, windows } from './ui/views.mjs';

const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const only = option('--only')?.split(',');
const wanted = (part) => !only || only.includes(part);
const chosen = option('--lang')?.split(',') ?? ['en', 'de', 'ru', 'ar', 'ja'];
const asked = option('--size')
  ?.split(',')
  .map((size) => size.split('x').map(Number));
const SIZES = asked ?? [
  [1180, 760],
  [900, 560]
];
const WIDTHS = asked?.map(([width]) => width) ?? [1180, 900];
const MEANING = { ...LOOK_MEANING, ...SCROLL_MEANING };
const NAMES_OF_THINGS = [
  ...['Google Chrome', 'Chromium', 'Microsoft Edge', 'Brave', 'Firefox'],
  ...['LinkGrabber', 'SmartScreen', 'VirusTotal', 'DistroWatch', 'Internet Archive', 'yt-dlp', 'FFmpeg', 'Deno', 'WebTorrent', 'BT BlockLists', 'iBlocklist Level 1', 'iBlocklist Level 2', 'Spamhaus DROP'],
  ...['Multron Download Manager', 'GitHub', 'Discord', 'Multron', 'stun.l.google.com:19302', 'GPL-3.0-or-later', 'Linux'],
  ...['udp://tracker.opentrackr.org:1337/announce', 'Multron Download Manager 0.0.0', '+ linux'],
  ...['hcaptcha', 'The server did not answer in time', 'Example Ltd', 'Multron Cloud', 'example.org', 'ZIP', 'Files', 'Holiday', 'Esc', 'Enter', '40.0 MB', ...Array.from({ length: 12 }, (_, i) => `File ${i}`)],
  ...['zip', 'iso', 'exe', 'bin', 'pdf', 'linux', 'Germany', 'HTTP 404 Not Found', 'The download folder was not found', 'Video title.mp4', 'b'.repeat(64)]
];
const EVERYTHING = ['contrast', 'unnamed', 'twice', 'tiny', 'native', 'cut', 'narrow', 'outside', 'covered', 'overlap'];
const LIMITS = { sort: 700, filter: 700, search: 900, scroll: 120, patch: 250 };

function unmarked(known) {
  const out = new Set();
  const skip = new Set(known);
  for (const e of document.getElementById('app').querySelectorAll('*')) {
    if (e.closest('svg, script, style, code, kbd, .mono, [data-untranslated], [data-private], bdi, textarea, #splash') || !e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const own = [...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).filter(Boolean);
    const said = [...own, ...['title', 'aria-label', 'placeholder'].map((a) => e.getAttribute(a) ?? '')];
    for (const text of said) {
      const label = e.matches('[data-shortcut]') ? text.split(': ')[0] : text;
      const bare = label.replace(/⟦[^⟧]*⟧/g, ' ').replace(/^[\s:·●]+|[\s:·●]+$/g, '');
      const words = bare.split(/ · /).filter((w) => !skip.has(w) && !w.startsWith('©')).join(' ').match(/[A-Za-z][a-z]{2,}/g);
      if (!words || /^A message that is|^Ctrl\+/.test(bare) || /^(https?:|magnet:|\/|[A-Z]:\\|\.)|@|^#[0-9a-f]{6}$|^[\w.-]+\.[a-z0-9]{2,6}$/.test(bare)) continue;
      out.add(bare.slice(0, 90));
    }
  }
  return [...out];
}

async function run() {
  const vite = await startVite();
  const browser = await startBrowser();
  const problems = new Map();
  const report = (kind, text, at) => {
    const key = `${kind}: ${text}`;
    if (!problems.has(key)) problems.set(key, new Set());
    problems.get(key).add(at);
  };
  let looked = 0;
  try {
    const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
    const s = (method, params) => browser.send(method, params, sessionId);
    await s('Runtime.enable');
    await s('Page.enable');
    const evaluate = async (expression) => {
      const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result?.value;
    };
    const press = async (key, code, modifiers = 0) => {
      for (const type of ['keyDown', 'keyUp']) await s('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, modifiers, ...(type === 'keyDown' && key === 'Enter' ? { text: '\r' } : {}) });
    };
    let scriptId = null;
    const open = async (code, theme, width = WIDTHS[0], more = {}, page = { hash: '', height: 800, ready: READY }) => {
      if (scriptId) await s('Page.removeScriptToEvaluateOnNewDocument', { identifier: scriptId });
      const data = { settings: { ...settings, language: code, theme, motion: 'off', cloudScanAccepted: true }, downloads, stats, platform: 'linux', languages, responses, ...more };
      ({ identifier: scriptId } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `(${stub})(${JSON.stringify(data)});` }));
      await s('Emulation.setDeviceMetricsOverride', { width, height: page.height, deviceScaleFactor: 1, mobile: false });
      for (let tries = 0; tries < 4; tries++) {
        await s('Page.navigate', { url: 'about:blank' });
        await s('Page.navigate', { url: vite.url + page.hash });
        for (let t = 0; t < 150; t++) {
          await sleep(100);
          if (await evaluate(`!!(${page.ready})`).catch(() => false)) return;
        }
      }
      throw new Error(`the app did not start in ${code}, ${theme}`);
    };
    const go = async (code) => {
      await evaluate(`(() => { const app = window.__multronApp; ${CLOSED}; ${code}; })()`);
      await sleep(DIALOGS.some((d) => d[1] === code) ? 320 : 90);
    };
    const look = async (at, kinds, check = audit) => {
      looked++;
      for (let page = 0; page < 14; page++) {
        const found = await evaluate(`(${check})()`);
        for (const kind of kinds) for (const f of found[kind]) report(kind, typeof f === 'string' ? f : `${f.r} instead of ${f.need}: ${f.e}`, at);
        if (!(await evaluate(`(${scrolled})()`))) break;
        await sleep(40);
      }
      await evaluate(`(${scrolled})(true)`);
    };
    const full = { settings: null, downloads: fullDownloads, responses: fullResponses };

    if (wanted('proof')) {
      await open('en', 'dark');
      await go(VIEWS[0][1]);
      const before = await evaluate(`(${audit})()`);
      const planted = await evaluate(`(${plantFaults})()`);
      const after = await evaluate(`(${audit})()`);
      looked++;
      for (const kind of planted) if (after[kind].length <= before[kind].length) report('proof', `the check "${MEANING[kind]}" misses a fault that was put there on purpose`, 'proof');
      const still = await evaluate(`(${scrollAudit})()`);
      const planned = await evaluate(`(${plantScrollFaults})()`);
      const moved = await evaluate(`(${scrollAudit})()`);
      for (const [kind, sign] of planned) if (moved[kind].filter((f) => f.includes(sign)).length <= still[kind].filter((f) => f.includes(sign)).length) report('proof', `the check "${MEANING[kind]}" misses "${sign}", put there on purpose`, 'proof');
      const words = await evaluate(`(${unmarked})([])`);
      if (!words.some((w) => w.includes('hard to read'))) report('proof', 'the check for untranslated texts misses one', 'proof');
    }
    if (wanted('look')) {
      for (const theme of ['light', 'dark']) {
        await open('en', theme);
        for (const [name, code] of [...VIEWS, ...DIALOGS]) {
          await go(code);
          await look(`${name}, ${theme}`, EVERYTHING);
        }
      }
    }
    if (wanted('full')) {
      for (const theme of ['light', 'dark']) {
        await open('en', theme, WIDTHS[0], { ...full, settings: { ...fullSettings, language: 'en', theme, motion: 'off', cloudScanAccepted: true, extensionSetupDone: true } });
        for (const [name, code] of [...VIEWS, ...DIALOGS]) {
          await go(code);
          await look(`${name}, full, ${theme}`, EVERYTHING);
        }
      }
    }
    if (wanted('colours')) {
      for (const theme of ['light', 'dark']) {
        await open('en', theme, WIDTHS[0], { ...full, settings: { ...fullSettings, language: 'en', theme, motion: 'off', cloudScanAccepted: true, extensionSetupDone: true } });
        await evaluate(`window.__plain = JSON.parse(JSON.stringify(window.__multronApp.settings))`);
        for (const [name, change] of LOOKS) {
          await evaluate(`window.__multronApp.settings = { ...window.__plain, accentColor: 'blue', lightBrightness: 0, darkBrightness: 0, ...${JSON.stringify(change)} }`);
          for (const [page, code] of VIEWS.filter((v) => LOOK_PAGES.includes(v[0]))) {
            await go(code);
            await look(`${page}, ${name}, ${theme}`, ['contrast']);
          }
        }
      }
    }
    if (wanted('windows')) {
      for (const [code, theme] of [['en', 'light'], ['en', 'dark'], ...chosen.filter((c) => c !== 'en' && c !== 'all').map((c) => [c, 'dark'])]) {
        const own = { ...settings, language: code, theme, motion: 'off', cloudScanAccepted: true };
        for (const w of windows(own)) {
          await open(code, theme, w.size[0], { responses: { ...responses, ...w.responses } }, { hash: w.hash, height: w.size[1], ready: WINDOW_READY });
          for (const [step, act] of w.steps) {
            await evaluate(`(() => { ${act}; })()`);
            await sleep(200);
            await look(`window ${w.name}, ${step}, ${code}, ${theme}`, EVERYTHING);
            await look(`window ${w.name}, ${step}, ${code}, ${theme}`, Object.keys(SCROLL_MEANING), scrollAudit);
          }
        }
      }
    }
    if (wanted('words')) {
      const mark = (text) => `⟦${text}⟧`;
      const made = { code: 'en', name: 'English', english: 'English', strings: Object.fromEntries(Object.entries(languages.find((l) => l.code === 'en').strings).map(([key, text]) => [key, mark(text)])) };
      const others = languages.filter((l) => l.code !== 'en').slice(0, 2);
      await open('en', 'dark', WIDTHS[0], { languages: [made, ...others] });
      const known = [...others.flatMap((l) => [l.name, l.english]), 'English', ...NAMES_OF_THINGS];
      for (const [name, code] of [...VIEWS, ...DIALOGS]) {
        await go(code);
        looked++;
        for (const text of await evaluate(`(${unmarked})(${JSON.stringify(known)})`)) report('words', text, name);
      }
    }
    if (wanted('fit')) {
      for (const code of chosen.includes('all') ? languages.map((l) => l.code) : chosen) {
        for (const width of WIDTHS) {
          await open(code, 'dark', width);
          for (const [name, step] of [...VIEWS, ...DIALOGS]) {
            await go(step);
            await look(`${name}, ${code}, ${width} px`, ['cut', 'narrow', 'outside', 'overlap', 'covered']);
          }
        }
      }
    }
    if (wanted('long')) {
      for (const theme of ['dark', 'light']) {
        const [width, height] = SIZES.at(-1);
        await open('en', theme, width, { ...full, settings: { ...fullSettings, language: 'en', theme, motion: 'off', cloudScanAccepted: true, extensionSetupDone: true } }, { hash: '', height, ready: READY });
        for (const [name, step] of [...VIEWS, ...DIALOGS]) {
          await go(step);
          await look(`${name}, full, ${theme}, ${width}×${height}`, Object.keys(SCROLL_MEANING), scrollAudit);
          await look(`${name}, full, ${theme}, ${width}×${height}`, ['outside', 'covered']);
        }
      }
    }
    if (wanted('scroll')) {
      for (const code of option('--lang') ? chosen : ['en', 'de', 'ru', 'ar']) {
        for (const [width, height, theme] of [...SIZES.map((x) => [...x, 'dark']), ...(code === 'en' ? [[...SIZES.at(-1), 'light']] : [])]) {
          await open(code, theme, width, {}, { hash: '', height, ready: READY });
          for (const [name, step] of [...VIEWS, ...DIALOGS]) {
            await go(step);
            const at = `${name}, ${code}, ${theme}, ${width}×${height}`;
            await look(at, Object.keys(SCROLL_MEANING), scrollAudit);
            if (height < 700) await look(at, ['outside', 'covered']);
          }
        }
      }
    }
    if (wanted('keys')) {
      await open('en', 'dark');
      for (const [name, code] of [VIEWS[0], VIEWS[1], VIEWS.find((v) => v[0] === 'settings general') ?? VIEWS[9], VIEWS.find((v) => v[0] === 'settings cloud')]) {
        await go(code);
        await evaluate(`document.activeElement?.blur(); window.__reached = new Set(); window.__unseen = []`);
        const all = await evaluate(`(() => { const shown = (e) => { const r = e.getBoundingClientRect(); return r.width > 1 && r.height > 1 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true }); }; window.__targets = [...document.querySelectorAll('.app-shell :is(button, a[href], input, select, textarea)')].filter((e) => shown(e) && !e.disabled && e.tabIndex >= 0); return window.__targets.length; })()`);
        let stuck = 0;
        let last = '';
        for (let n = 0; n < all * 2 + 60; n++) {
          await press('Tab', 9);
          const now = await evaluate(`(() => { const e = document.activeElement; if (!e || e === document.body) return 'body'; window.__reached.add(e); const s = getComputedStyle(e); const ring = (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0) || s.boxShadow !== 'none' || !!e.closest('[class*="focus-within:border"]'); if (!ring) window.__unseen.push('<' + e.tagName.toLowerCase() + ' class="' + String(e.className).slice(0, 70) + '"> ' + (e.getAttribute('aria-label') || e.innerText || e.title || '').trim().slice(0, 40)); return String([...document.querySelectorAll('*')].indexOf(e)); })()`);
          stuck = now === last && now !== 'body' ? stuck + 1 : 0;
          if (stuck > 3) {
            report('keys', 'the Tab key does not leave a control', name);
            break;
          }
          last = now;
          if (now === 'body' && n > all) break;
        }
        const { missed, unseen } = await evaluate(`(() => ({ missed: window.__targets.filter((e) => e.isConnected && !window.__reached.has(e) && !(e.type === 'radio')).map((e) => (e.getAttribute('aria-label') || e.innerText || e.title || e.className || '').trim().slice(0, 50)), unseen: [...new Set(window.__unseen)] }))()`);
        for (const m of missed) report('keys', `cannot be reached with the Tab key: ${m}`, name);
        for (const u of unseen) report('keys', `nothing shows that it has the focus: ${u}`, name);
      }
    }
    if (wanted('speed')) {
      await open('en', 'dark');
      const took = await evaluate(`(async () => {
        const app = window.__multronApp;
        const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
        const kinds = app.downloads.filter((d) => d.kind === 'torrent').map((d) => JSON.parse(JSON.stringify(d)));
        const plain = app.downloads.filter((d) => d.kind !== 'torrent').map((d) => JSON.parse(JSON.stringify(d)));
        app.downloads = Array.from({ length: 20000 }, (_, i) => { const from = i % 2 ? kinds : plain; return { ...from[i % from.length], id: 'n' + i, name: 'file ' + ((i * 7919) % 20000) + '.iso', queueOrder: i, createdAt: Date.now() - i * 1000 }; });
        app.view = 'downloads';
        app.section = 'torrents';
        await frame();
        await frame();
        const out = {};
        const time = async (name, act, n = 5) => { const all = []; for (let i = 0; i < n; i++) { const t = performance.now(); act(i); await frame(); all.push(performance.now() - t); } all.sort((a, b) => a - b); out[name] = Math.round(all[Math.floor(n / 2)]); };
        const heads = [...document.querySelectorAll('[data-torrent-view] thead th')];
        await time('sort', (i) => heads[1 + (i % 3)].click());
        await time('filter', (i) => (app.torrentFilter = ['downloading', 'completed', 'stopped', 'errored', 'all'][i]));
        await time('search', (i) => (app.search = ['1', '19', '199', '19', ''][i]));
        const box = document.querySelector('[data-torrent-view] .overflow-auto');
        await time('scroll', (i) => (box.scrollTop = (box.scrollHeight / 21) * (i + 1)), 20);
        const some = app.downloads.filter((_, i) => i % 200 === 1).map((d) => ({ ...JSON.parse(JSON.stringify(d)), speed: 1000 }));
        await time('patch', (i) => window.__smokeEmit('downloads://patch', some.map((d) => ({ ...d, speed: i * 1000 }))));
        return out;
      })()`);
      console.log('20,000 downloads, milliseconds:', JSON.stringify(took));
      for (const [what, most] of Object.entries(LIMITS)) if (!(took[what] <= most)) report('speed', `${what} takes ${took[what]} ms, at most ${most} ms are allowed`, '20,000 downloads');
    }
  } finally {
    browser.close();
    await vite.server.close();
  }
  for (const [text, places] of problems) {
    const kind = text.split(':')[0];
    console.log(`  FAIL ${MEANING[kind] ? MEANING[kind] + ': ' + text.slice(kind.length + 2) : text}  (${[...places].slice(0, 3).join('; ')}${places.size > 3 ? ` and ${places.size - 3} more` : ''})`);
  }
  console.log(`${looked} pages looked at, ${problems.size} problem(s)`);
  if (problems.size) process.exit(1);
}

run().catch((e) => {
  console.error(e.stack || String(e));
  process.exit(1);
});
