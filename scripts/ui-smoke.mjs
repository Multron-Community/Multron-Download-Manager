#!/usr/bin/env node
import { writeFileSync } from 'node:fs';
import { sleep, startBrowser, startVite } from './ui/browser.mjs';
import { shortcutChecks } from './ui/shortcuts.mjs';
import { loadingScreen } from './ui/loading-screen.mjs';
import { downloads, languages, MB, responses, sectionIds, settings, stats, stub } from './ui/sample-app.mjs';

const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const onlyLanguages = option('--lang')?.split(',');
const turn = Number(option('--turn') ?? 0);
const pause = Number(option('--wait') ?? 150);
const verbose = args.includes('--verbose');

function chaos(seed) {
  let state = seed >>> 0 || 1;
  const next = () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 4294967296;
  };
  const below = (n) => Math.floor(next() * n);
  const pick = (list) => list[below(list.length)];
  const app = window.__multronApp;
  const NAMES = ['a', '', ' ', '../../etc/passwd', '<img src=x onerror=alert(1)>', '{braces} {0} %s', 'x'.repeat(4000), 'مرحبا بالعالم.zip', 'שלום.iso', '日本語のファイル.7z', '👩‍👩‍👧‍👦🏳️‍🌈.mp4', 'a\u202egpj.exe', 'line\nbreak\ttab', 'ŞĞİıöç', '\u0000null', '.hidden', 'CON', '1e999'];
  const SIZES = [0, 1, 1023, 1024, 5 * 1024 ** 3, Number.MAX_SAFE_INTEGER, 2 ** 60];
  const STATUSES = ['active', 'queued', 'paused', 'completed', 'failed'];
  const kinds = [...new Map(app.downloads.map((d) => [d.kind, d])).values()].map((d) => JSON.parse(JSON.stringify(d)));
  let model = JSON.parse(JSON.stringify(app.downloads));
  let made = 0;
  const twist = (d) => {
    for (let n = 1 + below(6); n > 0; n--) {
      const what = below(18);
      if (what === 0) d.name = pick(NAMES);
      else if (what === 1) d.status = pick(STATUSES);
      else if (what === 2) d.total = next() < 0.3 ? null : pick(SIZES);
      else if (what === 3) d.downloaded = pick(SIZES);
      else if (what === 4) d.speed = pick(SIZES);
      else if (what === 5) d.eta = next() < 0.3 ? null : pick(SIZES);
      else if (what === 6) d.error = next() < 0.5 ? null : pick(NAMES);
      else if (what === 7) d.tags = Array.from({ length: below(12) }, () => pick(NAMES));
      else if (what === 8) d.segments = Array.from({ length: below(64) }, (_, i) => ({ start: i * 10, end: i * 10 + 9, downloaded: below(12) }));
      else if (what === 9) d.queueOrder = below(50);
      else if (what === 10) d.createdAt = pick([0, 1, Date.now(), Date.now() + 1e12]);
      else if (what === 11) d.completedAt = next() < 0.5 ? null : pick([0, Date.now()]);
      else if (what === 12) d.peers = below(100000);
      else if (what === 13) d.seeding = !d.seeding;
      else if (what === 14) d.note = pick(NAMES);
      else if (what === 15) d.uploadSpeed = pick(SIZES);
      else if (d.torrent && what === 16) {
        const files = Array.from({ length: pick([0, 1, 3, 400]) }, (_, i) => ({ name: 'dir/' + pick(NAMES) + i, length: pick(SIZES), included: next() < 0.7 }));
        Object.assign(d.torrent, { files, uploaded: pick(SIZES), onlyFiles: next() < 0.5 ? null : [] });
      } else if (d.torrent) {
        Object.assign(d.torrent, { trackers: Array.from({ length: below(30) }, (_, i) => 'udp://t' + i + '.example:80'), infoHash: next() < 0.2 ? null : 'c'.repeat(40), activeMs: pick(SIZES), seenComplete: next() < 0.5 ? null : 0, private: next() < 0.5 });
      }
    }
    return d;
  };
  const fresh = () => {
    const d = JSON.parse(JSON.stringify(pick(kinds)));
    d.id = 'chaos' + made++;
    return twist(d);
  };
  const draw = () => new Promise((r) => setTimeout(r, 25));
  const ordered = (v) => JSON.stringify(v, (_, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));
  return async () => {
    const said = [];
    const act = below(10);
    if (act < 6 && model.length) {
      const some = [...new Set(Array.from({ length: 1 + below(Math.min(40, model.length)) }, () => pick(model)))];
      for (const d of some) twist(d);
      window.__smokeEmit('downloads://patch', some);
    } else if (act === 6) {
      for (let n = below(60); n > 0; n--) model.splice(below(model.length + 1), 0, fresh());
      window.__smokeEmit('downloads://changed', model);
    } else if (act === 7) {
      model = model.filter(() => next() < 0.6);
      window.__smokeEmit('downloads://changed', model);
    } else if (act === 8) {
      model.sort(() => next() - 0.5);
      window.__smokeEmit('downloads://changed', model);
    } else {
      model = next() < 0.15 ? [] : [...model, fresh()];
      window.__smokeEmit('downloads://changed', model);
    }
    const seen = below(9);
    if (seen === 0) app.section = pick(['downloads', 'torrents']);
    else if (seen === 1) app.torrentFilter = pick(['all', 'downloading', 'seeding', 'completed', 'stopped', 'active', 'errored']);
    else if (seen === 2) app.selectedId = model.length && next() < 0.8 ? pick(model).id : null;
    else if (seen === 3) app.search = pick(['', '', 'a', '日', '(', '\\', '.*', '👩']);
    else if (seen === 4) document.querySelectorAll('button.tab')[below(8)]?.click();
    else if (seen === 5) document.querySelectorAll('[data-torrent-view] thead th')[below(12)]?.click();
    await draw();
    for (const box of document.querySelectorAll('[data-torrent-view] *, [data-download-list]')) if (box.scrollHeight > box.clientHeight + 50 && box.clientHeight > 100) box.scrollTop = below(box.scrollHeight);
    await draw();
    if (app.downloads.length !== model.length) said.push('the page holds ' + app.downloads.length + ' downloads instead of ' + model.length);
    else {
      const wrong = model.findIndex((d, i) => ordered(d) !== ordered(app.downloads[i]));
      if (wrong >= 0) said.push('download ' + model[wrong].id + ' differs: ' + Object.keys(model[wrong]).filter((k) => ordered(model[wrong][k]) !== ordered(app.downloads[wrong][k])).join(', '));
    }
    const rows = [...document.querySelectorAll('[data-torrent-view] tbody tr[data-id]')].map((r) => r.dataset.id);
    const known = new Set(model.map((d) => d.id));
    if (new Set(rows).size !== rows.length) said.push('a torrent is drawn twice');
    const gone = rows.find((id) => !known.has(id));
    if (gone) said.push('the removed torrent ' + gone + ' is still drawn');
    if (document.querySelector('img[src="x"]')) said.push('a name was used as HTML');
    if (/\bNaN\b|undefined|\[object Object\]|Infinity/.test(document.querySelector('.app-shell').innerText)) said.push('broken text: ' + document.querySelector('.app-shell').innerText.match(/.{0,40}(\bNaN\b|undefined|\[object Object\]|Infinity).{0,40}/)?.[0]);
    return said;
  };
}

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
      const theme = (i + turn) % 2 ? 'dark' : 'light';
      const platform = ['windows', 'linux', 'macos'][(i + turn) % 3];
      current = { lang: lang.code, step: `start (${theme}, ${platform})` };
      if (scriptId) await s('Page.removeScriptToEvaluateOnNewDocument', { identifier: scriptId });
      const data = { settings: { ...settings, language: lang.code, theme }, downloads, stats, platform, languages, responses };
      if (i === 0) {
        steps++;
        await loadingScreen({ s, evaluate, report, url: vite.url, data });
      }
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
      steps++;
      const covered = await evaluate(`(async () => { for (let t = 0; t < 30 && document.getElementById('splash'); t++) await new Promise((r) => setTimeout(r, 50)); return !!document.getElementById('splash'); })()`);
      if (covered) report('loading screen', 'it still covers the app 1.5 s after it is ready');
      const remembered = await evaluate(`JSON.stringify(Object.values(JSON.parse(localStorage.getItem('mdm-splash') || '{}').texts ?? {}))`);
      if (JSON.parse(remembered).filter(Boolean).length !== 5) report('loading screen', 'its texts were not remembered: ' + remembered);
      const step = async (name, code, reset) => {
        current.step = name;
        steps++;
        await evaluate(`(async () => { const app = window.__multronApp; ${code}; })()`);
        await sleep(pause);
        if (reset) {
          await evaluate(`(() => { const app = window.__multronApp; ${reset}; })()`);
          await sleep(30);
        }
      };
      for (const d of downloads) await step(`details of ${d.id} (${d.kind}, ${d.status})`, `app.selectedId = '${d.id}'`, `app.selectedId = null`);
      await step('server of a download', `app.selectedId = 'd3'`);
      const server = await evaluate(`[document.querySelector('[data-server-row]')?.textContent ?? '', document.querySelectorAll('.download-card [data-country=DE]').length].join('|')`);
      if (!/DE.*42 ms.*203\.0\.113\.9.*\|1$/s.test(server)) report('server of a download', `the details and the card show ${server}`);
      await step('server info off', `app.settings.showServerInfo = false`);
      if (await evaluate(`document.querySelectorAll('[data-server-info]').length`)) report('server info off', 'the country is still shown');
      await step('server info on', `app.settings.showServerInfo = true`);
      const menuOn = (id) => `document.querySelector('[data-row="${id}"] .download-card')?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: innerWidth - 30, clientY: innerHeight - 30 }))`;
      await step('download menu', `app.selectedId = null; ${menuOn('d3')}`);
      if (await evaluate(`window.__multronApp.selectedId !== null`)) report('download menu', 'a right click opens the details');
      const menu = await evaluate(`(() => { const m = document.querySelector('.download-menu'); if (!m) return 'no menu'; const r = m.getBoundingClientRect(); return [r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight ? '' : 'outside the window', [...m.querySelectorAll('[data-act], [data-sub]')].some((b) => b.scrollWidth > b.clientWidth + 1) ? 'text cut off' : ''].filter(Boolean).join(', '); })()`);
      if (menu) report('download menu', menu);
      await step('download priority menu', `document.querySelector('.download-menu [data-sub=priority]').click()`);
      await step('download priority high', `document.querySelector('.download-menu [data-act=priority-1]').click()`);
      const sentPriority = await evaluate(`JSON.stringify(window.__smokeLast) + !!document.querySelector('.download-menu')`);
      if (sentPriority !== '{"cmd":"set_download_priority","args":{"ids":["d3"],"priority":1}}false') report('download priority high', `the app sent ${sentPriority}`);
      await step('start time menu', menuOn('d7'));
      await step('start time dialog', `document.querySelector('.download-menu [data-act=start-at]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-start-time] [data-start-at]')?.value`))) report('start time dialog', 'it did not open with a time');
      await step('start time chosen', `document.querySelector('[data-quick=morning]').click(); await new Promise((r) => setTimeout(r, 50)); document.querySelector('[data-start-time] form').requestSubmit()`);
      if (!(await evaluate(`window.__smokeLast?.cmd === 'set_start_time' && window.__smokeLast.args.at > Date.now() && window.__smokeLast.args.ids.join() === 'd7'`))) report('start time chosen', 'the start time was not sent');
      await step('start time on the card', `const d = app.downloads.find((x) => x.id === 'd7'); d.startAt = Date.now() + 3600000`);
      if (!(await evaluate(`!!document.querySelector('[data-starts-at]')`))) report('start time on the card', 'the card does not show it');
      await step('start time removed', `const d = app.downloads.find((x) => x.id === 'd7'); d.startAt = undefined`);
      await step('new link menu', menuOn('d6'));
      await step('new link window', `document.querySelector('.download-menu [data-act=new-link]').click()`);
      if ((await evaluate(`document.querySelector('[data-new-link]')?.dataset.newLink + ' ' + window.__smokeLinkFor`)) !== 'd6 d6') report('new link window', 'it did not open for the download');
      const typeLink = (link) => `const f = document.querySelector('[data-new-link-field]'); f.value = '${link}'; f.dispatchEvent(new Event('input', { bubbles: true })); await new Promise((r) => setTimeout(r, 50))`;
      await step('new link half typed', typeLink('files.example.com/x'));
      if (!(await evaluate(`document.querySelector('[data-new-link-save]').disabled`))) report('new link half typed', 'half a link can be sent');
      await step('new link that is gone', `${typeLink('https://files.example.com/gone')}; document.querySelector('[data-new-link-save]').click()`);
      if (!(await evaluate(`document.querySelector('[data-new-link-error]')?.textContent.includes('410')`))) report('new link that is gone', 'the reason is not shown');
      await step('new link to another file', `${typeLink('https://files.example.com/other')}; document.querySelector('[data-new-link-save]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-new-link-other]') && !!document.querySelector('[data-new-link-over]')`))) report('new link to another file', 'it does not ask');
      await step('new link from the start', `document.querySelector('[data-new-link-over]').click()`);
      if ((await evaluate(`JSON.stringify(window.__smokeLast.args) + !!document.querySelector('[data-new-link]') + window.__smokeLinkFor`)) !== '{"id":"d6","link":"https://files.example.com/other","startOver":true}falsenull') report('new link from the start', `the app sent ${await evaluate(`JSON.stringify(window.__smokeLast) + window.__smokeLinkFor`)}`);
      await step('new link button on the row', `document.querySelector('[data-ask-link=d6]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-new-link=d6]')`))) report('new link button on the row', 'the button opens nothing');
      await step('new link closed', `window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))`);
      if (await evaluate(`!!document.querySelector('[data-new-link]')`)) report('new link closed', 'Escape does not close it');
      await step('waiting download menu', menuOn('d7'));
      await step('start now', `document.querySelector('.download-menu [data-act=now]').click()`);
      if ((await evaluate(`JSON.stringify(window.__smokeLast)`)) !== '{"cmd":"start_download_now","args":{"id":"d7"}}') report('start now', `the app sent ${await evaluate(`JSON.stringify(window.__smokeLast)`)}`);
      await step('speed limit menu', menuOn('d7'));
      await step('speed limit list', `document.querySelector('.download-menu [data-sub=speed]').click()`);
      await step('speed limit chosen', `document.querySelector('.download-menu [data-act=speed-512]').click()`);
      if (!/"d7".*512/.test(await evaluate(`JSON.stringify(window.__smokeLast)`))) report('speed limit chosen', `the app sent ${await evaluate(`JSON.stringify(window.__smokeLast)`)}`);
      await step('priority shown', `app.downloads = app.downloads.map((d) => (d.id === 'd7' ? { ...d, priority: 1 } : d))`);
      if ((await evaluate(`document.querySelectorAll('[data-priority]').length`)) !== 1) report('priority shown', 'the card does not show the priority');
      for (const id of ['d2', 'd4', 'd5', 'd6']) {
        await step(`menu of ${id}`, menuOn(id));
        for (const sub of ['queue', 'speed', 'threads', 'category', 'tags', 'copy', 'select']) await step(`menu of ${id}: ${sub}`, `document.querySelector('.download-menu [data-sub=${sub}]')?.click()`);
        await step(`menu of ${id} closed`, `window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
        if (await evaluate(`!!document.querySelector('.download-menu')`)) report(`menu of ${id} closed`, 'Escape does not close the menu');
      }
      const cards = () => evaluate(`[...document.querySelectorAll('.download-card h3')].map((h) => h.title).join()`);
      await step('sort menu', `document.querySelector('[data-list-order] button').click()`);
      await step('sort by name', `document.querySelector('[data-order=sort-name]').click()`);
      const byName = await cards();
      if (byName !== [...byName.split(',')].sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })).join()) report('sort by name', `the order is ${byName}`);
      await step('sort reversed', `document.querySelector('[data-order=reverse]').click()`);
      if ((await cards()) !== byName.split(',').reverse().join()) report('sort reversed', 'the order did not turn around');
      for (const group of ['date', 'site', 'category', 'status']) {
        await step(`group by ${group}`, `document.querySelector('[data-order=group-${group}]').click()`);
        const [heads, shown] = JSON.parse(await evaluate(`JSON.stringify([document.querySelectorAll('[data-group]').length, document.querySelectorAll('.download-card').length])`));
        if (!heads || shown !== byName.split(',').length) report(`group by ${group}`, `${heads} groups with ${shown} downloads`);
      }
      const inGroups = (await cards()).split(',').length;
      await step('group closed', `document.querySelector('[data-group]').click()`);
      if ((await cards()).split(',').length >= inGroups) report('group closed', 'the downloads of the group are still shown');
      await step('group opened', `document.querySelector('[data-group]').click()`);
      await step('order back', `app.setOrder({ sort: 'added', reverse: false, group: 'none' }); window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
      await step('several downloads', `app.checked = ['d2', 'd3', 'd7']`);
      await step('several downloads menu', `document.querySelector('[data-more-actions]').click()`);
      if (!(await evaluate(`!!document.querySelector('.download-menu')`))) report('several downloads menu', 'More does not open the menu');
      if (!(await evaluate(`document.querySelector('.download-menu')?.textContent.includes('3')`))) report('several downloads menu', 'the menu is not for the three selected downloads');
      await step('several downloads done', `app.downloadMenu = null; app.checked = []`);
      await step('nothing found', `app.search = 'zzzzzz'`);
      if (!(await evaluate(`!!document.querySelector('[data-nothing-found]')`))) report('nothing found', 'an empty search result is not explained');
      await step('search cleared', `app.search = ''`);
      await step('clear menu', `document.querySelector('[data-list-order] ~ .relative .icon-btn').click()`);
      await step('retry failed', `document.querySelector('[data-retry-failed]')?.click()`);
      if (!(await evaluate(`window.__smokeCalls.includes('resume_download')`))) report('retry failed', 'the failed downloads were not started again');
      const wide = await evaluate(`(() => { const h = document.querySelector('[data-list-order]').closest('header, .header, div.flex'); return h.scrollWidth - h.clientWidth; })()`);
      if (wide > 1) report('header', `the header is ${wide} px too wide`);
      await step('names blurred', `app.saveSettings({ ...app.settings, privacyBlurNames: true })`);
      if (!(await evaluate(`/blur/.test(getComputedStyle(document.querySelector('.download-card h3')).filter)`))) report('names blurred', 'the names can still be read');
      await step('names readable again', `app.saveSettings({ ...app.settings, privacyBlurNames: false })`);
      await step('slow torrent', `app.selectedId = 'd1'`);
      if (!(await evaluate(`!!document.querySelector('[data-advice]')`))) report('slow torrent', 'the reason is not shown');
      const tabs = await evaluate(`document.querySelectorAll('button.tab').length`);
      for (let n = 0; n < tabs; n++) await step(`torrent tab ${n + 1}`, `document.querySelectorAll('button.tab')[${n}]?.click()`);
      await step('slow torrent closed', `app.selectedId = null`);
      const torrentIds = downloads.filter((d) => d.kind === 'torrent').map((d) => d.id).sort().join(',');
      const shownIds = () => evaluate(`[...document.querySelectorAll('[data-torrent-view] tbody tr[data-id]')].map((r) => r.dataset.id).sort().join(',')`);
      const mixed = await evaluate(`window.__multronApp.filtered.filter((d) => d.kind === 'torrent').length`);
      if (mixed !== 0) report('torrent section', `${mixed} torrent(s) are listed under Downloads`);
      if (!(await evaluate(`!!document.querySelector('[data-section=torrents]')`))) report('torrent section', 'the Downloads/Torrents switch is missing');
      const wantBusy = await evaluate(`JSON.stringify(['downloads', 'torrents'].map((s) => window.__multronApp.downloads.filter((d) => d.status === 'active' && d.phase !== 'checking' && (d.kind === 'torrent') === (s === 'torrents')).length))`);
      const gotBusy = await evaluate(`JSON.stringify(['downloads', 'torrents'].map((s) => Number(document.querySelector('[data-section=' + s + '] .section-busy')?.textContent.trim() || 0)))`);
      if (gotBusy !== wantBusy) report('running downloads on the section buttons', `shows ${gotBusy}, expected ${wantBusy}`);
      await step('open the torrents section', `document.querySelector('[data-section=torrents]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-torrent-view]') && !!document.querySelector('[data-torrent-sidebar]')`))) report('torrent section', 'the torrent list or its sidebar did not open');
      if ((await shownIds()) !== torrentIds) report('torrent section', `All torrents shows ${await shownIds()}, expected ${torrentIds}`);
      const expect = { downloading: 'd1,d9', seeding: 'd8', completed: 'd8', running: 'd1,d8,d9', stopped: 'd10', active: 'd1,d8', inactive: 'd10,d11,d9', stalled: 'd9', stalledUp: '', stalledDown: 'd9', checking: '', errored: 'd11' };
      for (const [f, ids] of Object.entries(expect)) {
        await step(`torrent filter ${f}`, `document.querySelector('[data-torrent-filter=${f}]').click()`);
        const got = await shownIds();
        if (got !== ids) report(`torrent filter ${f}`, `shows "${got}", expected "${ids}"`);
      }
      await step('torrent filter all', `document.querySelector('[data-torrent-filter=all]').click()`);
      await step('trackerless torrents', `app.trackerFilter = ''`);
      if ((await shownIds()) !== 'd9') report('trackerless', `shows ${await shownIds()}`);
      await step('torrents of one tracker', `app.trackerFilter = 'tracker.example.org'`);
      if ((await shownIds()) !== 'd1,d10,d11,d8') report('tracker filter', `shows ${await shownIds()}`);
      await step('torrents with a tag', `app.trackerFilter = null; app.tagFilter = 'linux'`);
      if ((await shownIds()) !== 'd9') report('tag filter', `shows ${await shownIds()}`);
      await step('empty torrent list', `app.tagFilter = 'nothing'`);
      if (!(await evaluate(`!document.querySelector('[data-torrent-view] tbody') && !!document.querySelector('[data-torrent-view] .btn-primary')`))) report('empty torrent list', 'no empty message');
      await step('torrent list again', `app.tagFilter = null`);
      for (const col of ['name', 'size', 'progress', 'status', 'ratio']) {
        await step(`sort torrents by ${col}`, `[...document.querySelectorAll('[data-torrent-view] th:not([data-tools-head])')].find((th) => th.textContent.trim().length && th.cellIndex === ${['name', 'size', 'progress', 'status', 'seeds', 'peers', 'down', 'up', 'eta', 'ratio'].indexOf(col)})?.click()`);
      }
      const order = await evaluate(`[...document.querySelectorAll('[data-torrent-view] tbody tr[data-id]')].map((r) => r.dataset.id).join(',')`);
      const ratios = await evaluate(`JSON.stringify(window.__multronApp.settings.torrentSort)`);
      if (!/ratio/.test(ratios)) report('torrent sorting', `the sort was not saved: ${ratios}`);
      if (!order.startsWith('d8') && !order.endsWith('d8')) report('torrent sorting', `sorting by ratio put debian.iso in the middle: ${order}`);
      const endless = () =>
        evaluate(`new Promise((r) => requestAnimationFrame(() => setTimeout(() => { const all = document.getAnimations().filter((a) => a.effect?.getTiming().iterations === Infinity && !a.effect.target?.closest('.splash')); r(all.length ? [...new Set(all.map((a) => a.playState))].sort().join('+') : 'none'); }, 50)))`);
      await evaluate(`window.__smokeStill = ['motion-off', 'dq-still'].filter((c) => document.documentElement.classList.contains(c)); document.documentElement.classList.remove('motion-off', 'dq-still'); window.dispatchEvent(new Event('focus'))`);
      const awake = await endless();
      await evaluate(`window.dispatchEvent(new Event('blur'))`);
      const resting = await endless();
      await evaluate(`window.dispatchEvent(new Event('focus'))`);
      const again = await endless();
      await evaluate(`document.documentElement.classList.add(...window.__smokeStill)`);
      if (`${awake}, ${resting}, ${again}` !== 'running, paused, running') report('endless animations', `they should run, rest while the window is in the background and run again: ${awake}, ${resting}, ${again}`);
      const mark = () =>
        evaluate(`(() => { const m = document.querySelector('[data-torrent-view] tr[data-id=d1] .magnet-mark'); const c = m?.querySelector('.magnet-catch'); const moving = c ? c.getAnimations({ subtree: true }).filter((a) => a.playState === 'running').map((a) => a.animationName) : [];
          return [c ? (c.classList.contains('is-wait') ? 'wait' : c.classList.contains('is-drop') ? 'drop' : 'catch') : 'still', moving.some((n) => n?.startsWith('magnet-catch')) ? 'moving' : 'at rest', m ? getComputedStyle(m.querySelector('.magnet-mark-still')).visibility : 'missing'].join(', '); })()`);
      const magnet = async (name, code, wanted) => {
        await step(`torrent magnet ${name}`, code);
        let got = await mark();
        for (let tries = 0; got !== wanted && tries < 20; tries++) {
          await evaluate(`document.documentElement.classList.remove('motion-off')`);
          await new Promise((r) => setTimeout(r, 100));
          got = await mark();
        }
        if (got !== wanted) report(`torrent magnet ${name}`, `expected "${wanted}", got "${got}"`);
      };
      await evaluate(`document.documentElement.classList.remove('motion-off')`);
      await magnet('while metadata is missing', `app.downloads.find((d) => d.id === 'd1').phase = 'metadata'`, 'wait, moving, hidden');
      await magnet('when the metadata arrives', `app.downloads.find((d) => d.id === 'd1').phase = null`, 'catch, moving, hidden');
      await magnet('on an error', `app.downloads.find((d) => d.id === 'd1').error = 'test'`, 'drop, moving, hidden');
      await evaluate(`new Promise((r) => setTimeout(r, 2100))`);
      await magnet('afterwards', `app.downloads.find((d) => d.id === 'd1').error = null`, 'still, at rest, visible');
      await magnet('without motion', `document.documentElement.classList.add('motion-off'); app.downloads.find((d) => d.id === 'd1').phase = 'metadata'`, 'wait, at rest, visible');
      await evaluate(`document.documentElement.classList.remove('motion-off'); window.__multronApp.downloads.find((d) => d.id === 'd1').phase = null; new Promise((r) => setTimeout(r, 2100))`);
      await step('torrent context menu', `document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 }))`);
      if (!(await evaluate(`!!document.querySelector('.torrent-menu')`))) report('torrent context menu', 'did not open');
      for (const [i, sub] of ['queue', 'category', 'copy'].entries()) {
        await step(`torrent menu ${sub}`, `document.querySelectorAll('.torrent-menu button[aria-expanded]')[${i}]?.click()`);
        if ((await evaluate(`document.querySelectorAll('.torrent-menu button[aria-expanded=true]').length`)) !== 1) report(`torrent menu ${sub}`, 'the submenu did not open');
      }
      await step('torrent context menu closed', `document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))`);
      await step('torrent force start menu', `document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 }))`);
      if (!(await evaluate(`[...document.querySelectorAll('.torrent-menu button')].some((b) => b.textContent.includes(window.__multronT('Force start')))`))) report('torrent force start', 'the menu has no Force start item');
      await step('torrent force start', `[...document.querySelectorAll('.torrent-menu button')].find((b) => b.textContent.includes(window.__multronT('Force start')))?.click()`);
      await new Promise((r) => setTimeout(r, 150));
      const forced = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
      if (!/"torrent_force_start".*"id":"d1".*"on":true/.test(forced)) report('torrent force start', `the menu did not ask to force start d1: ${forced}`);
      for (const [label, want] of [['Download in sequential order', /"torrent_piece_order".*"id":"d1".*"sequential":true.*"firstLast":false/], ['Download first and last pieces first', /"torrent_piece_order".*"id":"d1".*"sequential":false.*"firstLast":true/]]) {
        await step(`torrent menu ${label}`, `window.__smokeLast = null, document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 }))`);
        await step(`torrent ${label}`, `[...document.querySelectorAll('.torrent-menu button')].find((b) => b.textContent.includes(window.__multronT(${JSON.stringify(label)})))?.click()`);
        await new Promise((r) => setTimeout(r, 150));
        const sent = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (!want.test(sent)) report(`torrent ${label}`, `the menu sent ${sent}`);
        await evaluate(`(() => { const d = window.__multronApp.downloads.find((x) => x.id === 'd1'); if (d?.torrent) { d.torrent.sequential = false; d.torrent.firstLast = false; } })()`);
      }
      const calls = async (label, code, want) => {
        await step(label, `window.__smokeLast = null; ${code}`);
        await new Promise((r) => setTimeout(r, 200));
        const sent = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (want && !want.test(sent)) report(label, `the button sent ${sent}`);
      };
      const tools = await evaluate(`(() => { const row = document.querySelector('[data-torrent-view] tbody tr[data-id=d8]'); row?.dispatchEvent(new PointerEvent('pointerenter', { bubbles: false })); return new Promise((r) => setTimeout(() => { const box = document.querySelector('[data-row-tools]'); if (!box) return r(null); const list = document.querySelector('[data-torrent-view] .overflow-auto').getBoundingClientRect(); const b = box.getBoundingClientRect(); r({ tools: [...box.querySelectorAll('[data-tool]')].map((x) => x.dataset.tool), inside: b.left >= list.left - 1 && b.right <= list.right + 1 && b.width > 60, named: [...box.querySelectorAll('[data-tool]')].every((x) => x.getAttribute('aria-label') || x.title) }); }, 150)); })()`);
      if (!tools) report('torrent hover buttons', 'nothing appears when the pointer is on a torrent');
      else {
        for (const need of ['folder', 'move', 'rename', 'scan', 'virustotal', 'remove']) if (!tools.tools.includes(need)) report('torrent hover buttons', `the ${need} button is missing: ${tools.tools}`);
        if (!tools.inside) report('torrent hover buttons', 'the buttons are outside the table');
        if (!tools.named) report('torrent hover buttons', 'a button has no name');
        await step('torrent virustotal', `window.__smokeLast = null; document.querySelector('[data-row-tools] [data-tool=virustotal]')?.click()`);
        await new Promise((r) => setTimeout(r, 200));
        const files = await evaluate(`document.querySelector('[data-vt-files]') ? document.querySelectorAll('[data-vt-files] .chip-btn').length : -1`);
        if (files < 0) {
          const single = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
          if (!/"virustotal_(open|check)".*"id":"d8"/.test(single)) report('torrent virustotal', `neither a file list nor a check: ${single}`);
        }
        await step('torrent virustotal closed', `app.vtFilesFor = null`);
      }
      const explained = await evaluate(`(async () => { const app = window.__multronApp; const d = app.downloads.find((x) => x.id === 'd11'); const keep = d.error; const out = {}; for (const error of ['No space left on device (os error 28)', 'HTTP 503 Service Unavailable', 'something nobody has seen before']) { d.error = error; await new Promise((r) => setTimeout(r, 80)); const row = document.querySelector('[data-torrent-view] tbody tr[data-id=d11]'); out[error] = [...row.querySelectorAll('[title]')].map((e) => e.title).join('|'); } d.error = keep; return out; })()`);
      const [full, busy, odd] = Object.values(explained);
      const inWords = async (text, vars) => evaluate(`window.__multronT(${JSON.stringify(text)}, ${JSON.stringify(vars ?? {})})`);
      if (!full.includes(await inWords('The drive is full. Free some space, then press Resume.'))) report('failure explained', `a full drive shows ${full}`);
      if (!busy.includes(await inWords('The server is busy or has a problem (HTTP {code}). Try again later.', { code: 503 }))) report('failure explained', `HTTP 503 shows ${busy}`);
      if (!odd.includes('something nobody has seen before')) report('failure explained', `an unknown error is hidden: ${odd}`);
      const markNow = (change) => evaluate(`(async () => { const d = window.__multronApp.downloads.find((x) => x.id === 'd8'); const keep = { ...d }; Object.assign(d, ${change}); await new Promise((r) => setTimeout(r, 120)); const cell = document.querySelector('[data-torrent-view] tbody tr[data-id=d8]'); const marks = [...cell.querySelectorAll('[data-mark]')].map((m) => ({ id: m.dataset.mark, named: !!m.getAttribute('aria-label') && !!m.title, seen: m.getBoundingClientRect().width > 6 })); const percent = cell.querySelector('[data-extract-percent]')?.textContent ?? null; for (const k of Object.keys(${change})) d[k] = keep[k]; await new Promise((r) => setTimeout(r, 60)); return { marks, percent }; })()`);
      for (const [change, want] of [
        [`({ extractState: 'extracting', extractDone: 42, extractTotal: 100 })`, 'extract'],
        [`({ extractState: 'done', extractDetail: '3\\n/home/user/Downloads/x' })`, 'extract'],
        [`({ extractState: 'failed', extractDetail: 'damaged' })`, 'extract'],
        [`({ extractState: 'password' })`, 'extract'],
        [`({ scanState: 'threat', scanDetail: 'Eicar' })`, 'antivirus'],
        [`({ quarantined: true })`, 'quarantine'],
        [`({ note: 'keep this one' })`, 'note'],
        [`({ status: 'paused', later: true })`, 'start']
      ]) {
        const { marks, percent } = await markNow(change);
        const mark = marks.find((m) => m.id === want);
        if (!mark?.seen || !mark.named) report('torrent state marks', `${change} is not shown in the table: ${JSON.stringify(marks)}`);
        if (change.includes('extracting') && percent !== '42%') report('torrent state marks', `the extraction shows ${percent}`);
      }
      await step('virustotal files', `const d = app.downloads.find((x) => x.id === 'd8'); window.__smokeFiles = d.torrent.files; d.torrent.files = [{ index: 0, name: 'Pack/read me.txt', length: 10, included: true, progress: 10 }, { index: 1, name: 'Pack/setup.exe', length: 20, included: true, progress: 20 }, { index: 2, name: 'Pack/left out.exe', length: 20, included: false, progress: 0 }]; app.virusTotal(d)`);
      const offered = await evaluate(`[...document.querySelectorAll('[data-vt-files] .chip-btn')].map((b) => b.parentElement.textContent.trim().replace(/\\s+/g, ' ')).join('|')`);
      if (!/setup\.exe.*\|.*read me\.txt/.test(offered) || offered.includes('left out')) report('virustotal files', `the list shows ${offered || 'nothing'}`);
      await calls('virustotal file picked', `document.querySelector('[data-vt-files] .chip-btn')?.click()`, /"virustotal_(open|check)".*"id":"d8".*"file":"Pack\/setup\.exe"/);
      await step('virustotal files closed', `app.vtFilesFor = null; app.downloads.find((x) => x.id === 'd8').torrent.files = window.__smokeFiles`);
      const row = (name, verdict) => ({ download: 'd8', path: '/x/' + name, name, verdict, detail: verdict === 'malicious' ? 'Trojan.Test' : verdict === 'error' ? 'the archive is damaged or not complete: end of file' : '', route: 'hash', size: 1000, sha256: 'ab'.repeat(32) });
      const scanned = [row('Pack/read me.txt', 'clean'), row('Pack/a.zip › bin/bad.exe', 'malicious'), row('Pack/a.zip › bin/worse.exe', 'malicious'), row('Pack/a.zip › b.txt', 'clean'), row('Pack/broken.7z', 'error'), ...Array.from({ length: 3000 }, (_, n) => row(`Pack/many/${n}.dll`, 'unknown'))];
      const scan = { id: 'd8', name: 'Pack', running: false, stopped: false, total: scanned.length, done: scanned.length, current: null, clean: 2, threats: 2, suspicious: 0, unknown: 3000, notChecked: 1, findings: scanned.filter((f) => ['malicious', 'error'].includes(f.verdict)).map((f) => ({ ...f, path: '/x/Pack/a.zip' })), summary: 'Trojan.Test', state: 'threat', ids: ['d8'], stage: '', stageSent: 0, stageTotal: 0, startedMs: 1, finishedMs: 5000, known: 3005, uploaded: 0, uploadedBytes: 0, recent: scanned };
      await step('scan unpacking', `app.cloudReports = { ...app.cloudReports, d8: ${JSON.stringify({ ...scan, running: true, done: 0, total: 1, findings: [], recent: [], threats: 0, clean: 0, unknown: 0, notChecked: 0, state: '', stage: 'unpacking', stageSent: 0, stageTotal: 3, current: 'Pack/a.zip' })} }; app.cloudReportFor = 'd8'`);
      await step('scan results', `app.cloudReports = { ...app.cloudReports, d8: ${JSON.stringify(scan)} }`);
      await step('scan results files', `document.querySelector('[data-scan-show]')?.click()`);
      await new Promise((r) => setTimeout(r, 300));
      const listed = await evaluate(`(() => { const u = document.querySelector('[data-scan-files]'); return u ? { total: Number(u.dataset.scanFiles), drawn: u.children.length, folders: [...u.querySelectorAll('[data-scan-folder]')].map((f) => f.dataset.scanFolder) } : null; })()`);
      if (!listed) report('scan results files', 'the list of scanned files is not shown');
      else {
        if (listed.total !== scanned.length + 4) report('scan results files', `${listed.total} rows instead of ${scanned.length + 4}`);
        if (listed.drawn > 90) report('scan results files', `${listed.drawn} rows are drawn; only the ones on screen should be`);
        if (listed.folders[0] !== 'Pack/a.zip › bin') report('scan results files', `the folder with the threats is not first: ${listed.folders}`);
        await step('scan results folder closed', `document.querySelector('[data-scan-folder] button').click()`);
        const left = await evaluate(`Number(document.querySelector('[data-scan-files]').dataset.scanFiles)`);
        if (left !== listed.total - 2) report('scan results folder closed', `${left} rows are left instead of ${listed.total - 2}`);
      }
      await step('wrong result', `document.querySelector('[data-scan-safe]')?.click()`);
      const wrong = await evaluate(`(() => { const a = window.__multronApp.cloudWrong; return document.querySelector('[data-cloud-wrong]') ? JSON.parse(JSON.stringify(a)) : null; })()`);
      if (!wrong || wrong.missed || wrong.sha256 !== 'ab'.repeat(32)) report('wrong result', `the report window is wrong: ${JSON.stringify(wrong)}`);
      await step('wrong result sent', `document.querySelector('[data-cloud-wrong] .btn-accent')?.click()`);
      if ((await evaluate(`window.__smokeLast?.cmd`)) !== 'cloud_report_wrong') report('wrong result sent', 'nothing was sent');
      if (await evaluate(`!!document.querySelector('[data-cloud-wrong]')`)) report('wrong result sent', 'the window stayed open');
      await step('missed threat', `document.querySelector('[data-scan-wrong]')?.click()`);
      await step('missed threat closed', `app.cloudWrong = null`);
      await step('scan results closed', `app.cloudReportFor = null; const { d8, ...rest } = app.cloudReports; app.cloudReports = rest`);
      const renameIn = async (label, value) => {
        if (!(await evaluate(`!!document.querySelector('[data-rename-dialog] input')`))) return report(label, 'the rename dialog did not open');
        const picked = await evaluate(`(() => { const i = document.querySelector('[data-rename-dialog] input'); return [i.value, i.selectionStart, i.selectionEnd]; })()`);
        if (picked[0].includes('.') && picked[2] > picked[0].lastIndexOf('.')) report(label, `the extension is selected too: ${JSON.stringify(picked)}`);
        await step(`${label} typed`, `(() => { const i = document.querySelector('[data-rename-dialog] input'); i.value = ${JSON.stringify(value)}; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
        await step(`${label} sent`, `document.querySelector('[data-rename-dialog] button[type=submit]').click()`);
        await new Promise((r) => setTimeout(r, 200));
        if (await evaluate(`!!document.querySelector('[data-rename-dialog]')`)) report(label, 'the rename dialog stayed open');
        return evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
      };
      await step('torrent rename menu', `window.__smokeLast = null, document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 }))`);
      if (!(await evaluate(`[...document.querySelectorAll('.torrent-menu button')].some((b) => b.textContent.includes(window.__multronT('Move…')))`))) report('torrent move', 'the menu has no Move item');
      await step('torrent rename', `[...document.querySelectorAll('.torrent-menu button')].find((b) => b.textContent.includes(window.__multronT('Rename…')))?.click()`);
      const renamedTorrent = await renameIn('torrent rename', 'Renamed torrent');
      if (!/"rename_download".*"id":"d1".*"name":"Renamed torrent"/.test(renamedTorrent)) report('torrent rename', `the menu sent ${renamedTorrent}`);
      await step('torrent rename escape', `document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 })); [...document.querySelectorAll('.torrent-menu button')].find((b) => b.textContent.includes(window.__multronT('Rename…')))?.click()`);
      await step('torrent rename cancelled', `document.querySelector('[data-rename-dialog] input')?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
      if (await evaluate(`!!document.querySelector('[data-rename-dialog]')`)) report('torrent rename', 'Escape did not close the rename dialog');
      await step('auto management menu', `window.__smokeLast = null; document.querySelector('[data-torrent-view] tbody tr[data-id=d1]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 300, clientY: 200 })); [...document.querySelectorAll('.torrent-menu button')].find((b) => b.textContent.includes(window.__multronT('Automatic torrent management')))?.click()`);
      await new Promise((r) => setTimeout(r, 200));
      const managed = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
      if (!/"torrent_auto_manage".*"id":"d1".*"on":true/.test(managed)) report('auto management menu', `the menu sent ${managed}`);
      await step('torrent columns menu', `document.querySelector('[data-torrent-view] thead tr').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 400, clientY: 120 }))`);
      const before = await evaluate(`document.querySelectorAll('[data-torrent-view] th:not([data-tools-head])').length`);
      await step('add every column', `document.querySelectorAll('.columns-menu input[type=checkbox]:not(:checked):not(:disabled)').forEach((c) => c.click())`);
      const after = await evaluate(`document.querySelectorAll('[data-torrent-view] th:not([data-tools-head])').length`);
      const boxes = await evaluate(`document.querySelectorAll('.columns-menu input[type=checkbox]').length`);
      if (after !== boxes || after < 36) report('torrent columns', `${after} columns shown after turning all on (was ${before}, ${boxes} in the menu)`);
      const oddCell = await evaluate(`[...document.querySelectorAll('[data-torrent-view] tbody td')].map((e) => e.textContent).join(' ').match(/NaN|undefined|Invalid Date|null/)?.[0] ?? ''`);
      if (oddCell) report('torrent columns', `a cell shows "${oddCell}" with every column on`);
      await step('reset columns', `[...document.querySelectorAll('.columns-menu button')].pop().click()`);
      if ((await evaluate(`document.querySelectorAll('[data-torrent-view] th:not([data-tools-head])').length`)) !== 11) report('torrent columns', 'reset did not bring back the default columns');
      for (const id of ['d1', 'd8', 'd9', 'd10', 'd11']) {
        await step(`torrent details ${id}`, `document.querySelector('[data-torrent-view] tbody tr[data-id=${id}]').click()`);
        if (!(await evaluate(`!!document.querySelector('.details-in')`))) report(`torrent details ${id}`, 'the details pane did not open');
        const odd = await evaluate(`[...document.querySelectorAll('.details-in')].map((e) => e.textContent).join(' ').match(/NaN|undefined|Infinity|null|\\d{7,}\\.\\d/)?.[0] ?? ''`);
        if (odd) report(`torrent details ${id}`, `the details show "${odd}"`);
      }
      await step('torrent options row', `document.querySelector('[data-torrent-view] tbody tr[data-id=d8]').click()`);
      await step('torrent options tab', `[...document.querySelectorAll('.details-in [role=tab], .details-in button')].find((b) => b.textContent.trim() === window.__multronT('Options'))?.click()`);
      await new Promise((r) => setTimeout(r, 150));
      if (!(await evaluate(`!!document.querySelector('.details-in [data-own-upload]')`))) report('torrent upload limit', 'the Options tab has no upload limit for the torrent');
      else {
        await step('torrent upload limit', `(() => { const up = document.querySelector('.details-in [data-own-upload]'); up.value = '250'; up.dispatchEvent(new Event('input', { bubbles: true })); up.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); })()`);
        await new Promise((r) => setTimeout(r, 250));
        const sent = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (!/"set_torrent_upload_limit".*"id":"d8".*"kib":250/.test(sent)) report('torrent upload limit', `the upload limit was not sent: ${sent}`);
      }
      if (!(await evaluate(`!!document.querySelector('.details-in [data-own-share]') && !!document.querySelector('.details-in [data-own-slots]') && !!document.querySelector('.details-in [data-own-super]')`))) report('torrent sharing', 'the Options tab has no sharing options');
      else {
        await step('torrent sharing custom', `(() => { const sel = document.querySelector('.details-in [data-own-share]'); sel.value = 'custom'; sel.dispatchEvent(new Event('change', { bubbles: true })); })()`);
        await new Promise((r) => setTimeout(r, 120));
        await step('torrent sharing values', `(() => { const set = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); }; set(document.querySelector('.details-in [data-own-ratio]'), '1.5'); set(document.querySelector('.details-in [data-own-slots]'), '4'); const sup = document.querySelector('.details-in [data-own-super]'); sup.checked = true; sup.dispatchEvent(new Event('change', { bubbles: true })); window.__smokeLast = null; document.querySelector('.details-in [data-save-sharing]').click(); })()`);
        await new Promise((r) => setTimeout(r, 250));
        const shared = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (!/"torrent_sharing".*"slots":4.*"superSeed":true.*"ratio":1\.5/.test(shared)) report('torrent sharing', `the sharing options sent ${shared}`);
        await step('torrent sharing global', `(() => { const sel = document.querySelector('.details-in [data-own-share]'); sel.value = 'global'; sel.dispatchEvent(new Event('change', { bubbles: true })); const sl = document.querySelector('.details-in [data-own-slots]'); sl.value = ''; sl.dispatchEvent(new Event('input', { bubbles: true })); window.__smokeLast = null; document.querySelector('.details-in [data-save-sharing]').click(); })()`);
        await new Promise((r) => setTimeout(r, 250));
        const back = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (!/"torrent_sharing".*"slots":null.*"share":null/.test(back)) report('torrent sharing', `going back to the global limits sent ${back}`);
      }
      if (!(await evaluate(`!!document.querySelector('.details-in [data-own-dht]') && !!document.querySelector('.details-in [data-own-web]')`))) report('torrent sources', 'the Options tab has no DHT switch or web sources');
      else {
        await step('torrent sources', `(() => { document.querySelector('.details-in [data-own-dht]').click(); const w = document.querySelector('.details-in [data-own-web]'); w.value = ' https://a.example/files/ \\n\\nhttp://b.example/x'; w.dispatchEvent(new Event('input', { bubbles: true })); setTimeout(() => document.querySelector('.details-in [data-save-sources]').click(), 60); })()`);
        await new Promise((r) => setTimeout(r, 300));
        const sources = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
        if (!/"torrent_sources".*"noDht":true,"noPex":false,"noLsd":false,"webSeeds":\["https:\/\/a.example\/files\/","http:\/\/b.example\/x"\]/.test(sources)) report('torrent sources', `the sources sent ${sources}`);
      }
      await step('torrent search view', `app.selectedId = null; app.clearChecks(); app.view = 'search'`, `app.view = 'downloads'`);
      await step('hide the torrents section', `document.querySelector('[data-section=downloads]').click(); await new Promise((r) => setTimeout(r, 60)); app.settings = { ...app.settings, showTorrentsSection: false }`);
      await new Promise((r) => setTimeout(r, 150));
      const hasTorrents = await evaluate(`window.__multronApp.downloads.some((d) => d.kind === 'torrent')`);
      const switchShown = await evaluate(`!!document.querySelector('.section-switch')`);
      if (!hasTorrents && switchShown) report('hide the torrents section', 'the section switch is still shown with no torrents');
      await step('only torrents', `app.settings = { ...app.settings, showTorrentsSection: true, showDownloadsSection: false }; app.openSection('downloads')`);
      await new Promise((r) => setTimeout(r, 150));
      if (!(await evaluate(`window.__multronApp.downloads.some((d) => d.kind !== 'torrent')`)) && (await evaluate(`window.__multronApp.section`)) !== 'torrents') report('hide the downloads section', 'the app stayed in the hidden Downloads section');
      if (await evaluate(`window.__multronApp.sectionShown('downloads') === false && window.__multronApp.sectionShown('torrents') === false`)) report('hide both sections', 'both sections are hidden');
      await step('both sections back', `app.settings = { ...app.settings, showTorrentsSection: true, showDownloadsSection: true }; app.openSection('downloads')`);
      await step('download rename button', `window.__smokeLast = null; const b = document.querySelector('[data-rename]'); b?.closest('.download-card')?.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true })); b?.click()`);
      if (await evaluate(`!!document.querySelector('[data-rename]')`)) {
        const sentDownload = await renameIn('download rename', 'renamed file.zip');
        if (!/"rename_download".*"name":"renamed file.zip"/.test(sentDownload)) report('download rename', `the card sent ${sentDownload}`);
      } else report('download rename', 'no download card has a Rename button');
      if (await evaluate(`!!document.querySelector('[data-torrent-view]')`)) report('torrent section', 'the torrent list stayed open in Downloads');
      await step('torrents in the normal list', `app.settings = { ...app.settings, torrentsSeparate: false }`);
      if ((await evaluate(`window.__multronApp.filtered.filter((d) => d.kind === 'torrent').length`)) !== 5 || (await evaluate(`!!document.querySelector('[data-section]')`))) report('torrent section off', 'turning the section off did not bring torrents back to the normal list');
      await step('torrent section on again', `app.settings = { ...app.settings, torrentsSeparate: true }`);
      if (i === 0) {
        const frames = `new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 250))))`;
        await step('a long list', `window.__smokeEula = app.cloudEulaFor; window.__smokeExt = app.extensionSetupOpen; app.cloudEulaFor = null; app.extensionSetupOpen = false; window.__smokeSaved = app.downloads; const http = app.downloads.find((d) => d.id === 'd2'); const tor = app.downloads.find((d) => d.id === 'd8'); app.downloads = [...Array(3000)].flatMap((_, n) => [{ ...http, id: 'big' + n, name: 'file ' + n + '.zip', createdAt: Date.now() - n * 1000, queueOrder: n }, { ...tor, id: 'bigt' + n, name: 'torrent ' + n + '.iso', createdAt: Date.now() - n * 1000, queueOrder: 3000 + n, torrent: { ...tor.torrent, infoHash: n.toString(16).padStart(40, '0') } }])`);
        await evaluate(frames);
        const coverage = (list, item) => `(() => { const box = document.querySelector('${list}'); if (!box) return 'no list'; const r = box.getBoundingClientRect(); const head = box.querySelector('thead')?.getBoundingClientRect().height ?? 0; const out = []; for (const y of [r.top + head + 24, r.top + box.clientHeight / 2, r.top + box.clientHeight - 24]) { const el = [0, 7, -7].map((d) => document.elementFromPoint(r.left + Math.min(200, r.width / 2), y + d)).find((e) => e?.closest('${item}')) ?? document.elementFromPoint(r.left + Math.min(200, r.width / 2), y); if (!el?.closest('${item}')) out.push(Math.round(y - r.top) + ':' + (el?.closest('.fixed.inset-0') ? 'a dialog (' + el.closest('.fixed.inset-0').innerText.replace(/\\s+/g, ' ').slice(0, 60) + ')' : el?.className?.toString().slice(0, 40) ?? 'nothing')); } return out.join(' '); })()`;
        if (process.env.MULTRON_LAZY_REPORT) console.log('  long list: ' + (await evaluate(`(async () => { if (window.gc) window.gc(); await new Promise((r) => setTimeout(r, 500)); return document.querySelectorAll('*').length + ' elements, ' + Math.round((performance.memory?.usedJSHeapSize ?? 0) / 1048576) + ' MB JS heap'; })()`)));
        const drawn = await evaluate(`(() => { const b = document.querySelector('[data-download-list] [data-shown]'); return b ? [Number(b.dataset.shown), Number(b.dataset.total), document.querySelectorAll('*').length] : null; })()`);
        if (!drawn) report('lazy download list', 'the list was not drawn');
        else {
          if (drawn[1] !== 3000) report('lazy download list', `the list says ${drawn[1]} downloads instead of 3000`);
          if (drawn[0] > 80) report('lazy download list', `${drawn[0]} of 3000 cards are drawn; only the ones on screen should be`);
          if (drawn[2] > 6000) report('lazy download list', `${drawn[2]} elements in the page with 3000 downloads`);
        }
        const fullHeight = await evaluate(`document.querySelector('[data-download-list]').scrollHeight`);
        if (!(fullHeight > 3000 * 50)) report('lazy download list', `the list is only ${fullHeight} px high, so the scrollbar does not match 3000 downloads`);
        for (const [name, where] of [['middle', 0.5], ['near the end', 0.93], ['end', 1], ['top', 0]]) {
          await step(`long list ${name}`, `const m = document.querySelector('[data-download-list]'); m.scrollTop = (m.scrollHeight - m.clientHeight) * ${where}`);
          await evaluate(frames);
          const gaps = await evaluate(coverage('[data-download-list]', '[data-download-list] [data-shown] > div'));
          if (gaps) report(`lazy download list ${name}`, `empty space instead of downloads at ${gaps}`);
        }
        await step('long list end', `const m = document.querySelector('[data-download-list]'); m.scrollTop = m.scrollHeight`);
        await evaluate(frames);
        if (!(await evaluate(`[...document.querySelectorAll('[data-download-list] [data-shown] > div')].some((e) => e.textContent.includes('file 2999.zip'))`))) report('lazy download list', 'the last download is not shown at the end of the list');
        await step('long list steady', `const m = document.querySelector('[data-download-list]'); m.scrollTop = Math.round(m.scrollHeight * 0.37)`);
        await evaluate(frames);
        const steady = async (name, list, row) => {
          for (const part of [0.37, 0.71, 0.12]) {
            await evaluate(`(() => { const m = document.querySelector('${list}'); m.scrollTop = Math.round(m.scrollHeight * ${part}); })()`);
            await evaluate(frames);
            const held = await evaluate(`(async () => { const m = document.querySelector('${list}'); const top = m.getBoundingClientRect().top; const el = [90, 100, 110].map((y) => document.elementFromPoint(m.getBoundingClientRect().left + 120, top + y)?.closest('${row}')).find(Boolean); if (!el) return 'nothing under the pointer'; const before = el.getBoundingClientRect().top; for (let k = 0; k < 6; k++) { m.scrollTop += 37; await new Promise((r) => requestAnimationFrame(r)); } for (let k = 0; k < 6; k++) { m.scrollTop -= 37; await new Promise((r) => requestAnimationFrame(r)); } await new Promise((r) => setTimeout(r, 300)); if (!el.isConnected) return ''; return Math.abs(el.getBoundingClientRect().top - before) > 3 ? 'a card moved by ' + Math.round(el.getBoundingClientRect().top - before) + ' px' : ''; })()`);
            if (held) report(name, `at ${part}: ${held}`);
          }
        };
        await steady('lazy download list', '[data-download-list]', '[data-download-list] [data-shown] > div');
        await step('long torrent list', `document.querySelector('[data-section=torrents]').click()`);
        await evaluate(frames);
        const rowsDrawn = await evaluate(`(() => { const b = document.querySelector('[data-torrent-view] tbody'); return b ? [Number(b.dataset.shown), Number(b.dataset.total), b.querySelectorAll('tr[data-id]').length] : null; })()`);
        if (!rowsDrawn) report('lazy torrent list', 'the table was not drawn');
        else {
          if (rowsDrawn[1] !== 3000) report('lazy torrent list', `the table says ${rowsDrawn[1]} torrents instead of 3000`);
          if (rowsDrawn[2] > 120) report('lazy torrent list', `${rowsDrawn[2]} of 3000 rows are drawn; only the ones on screen should be`);
        }
        await steady('lazy torrent list', '[data-torrent-view] .overflow-auto', '[data-torrent-view] tbody tr[data-id]');
        for (const [name, where] of [['middle', 0.5], ['end', 1], ['top', 0]]) {
          await step(`long torrent list ${name}`, `const m = document.querySelector('[data-torrent-view] .overflow-auto'); m.scrollTop = (m.scrollHeight - m.clientHeight) * ${where}`);
          await evaluate(frames);
          const gaps = await evaluate(coverage('[data-torrent-view] .overflow-auto', '[data-torrent-view] tbody tr[data-id]'));
          if (gaps) report(`lazy torrent list ${name}`, `empty space instead of torrents at ${gaps}`);
        }
        const stripes = await evaluate(`(() => { const rows = [...document.querySelectorAll('[data-torrent-view] tbody tr[data-id]')].slice(0, 6); const bg = rows.map((r) => getComputedStyle(r).backgroundColor); return bg.every((c, k) => k === 0 || c !== bg[k - 1]) ? '' : bg.join(' | '); })()`);
        if (stripes) report('lazy torrent list', `the rows lost their alternating colors: ${stripes}`);
        await step('long torrent list middle again', `const m = document.querySelector('[data-torrent-view] .overflow-auto'); m.scrollTop = Math.round(m.scrollHeight * 0.41)`);
        await evaluate(frames);
        const stripes2 = await evaluate(`(() => { const rows = [...document.querySelectorAll('[data-torrent-view] tbody tr[data-id]')].slice(0, 6); const bg = rows.map((r) => getComputedStyle(r).backgroundColor); return bg.every((c, k) => k === 0 || c !== bg[k - 1]) ? '' : bg.join(' | '); })()`);
        if (stripes2) report('lazy torrent list', `the rows lost their alternating colors in the middle: ${stripes2}`);
        await step('long torrent list select', `document.querySelector('[data-torrent-view] tbody tr[data-id]').click()`);
        for (let k = 0; k < 60; k++) await evaluate(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }))`);
        await evaluate(frames);
        const seen = await evaluate(`(() => { const id = window.__multronApp.selectedId; const row = document.querySelector('[data-torrent-view] tbody tr[data-id="' + id + '"]'); if (!row) return 'the selected torrent ' + id + ' is not drawn'; const box = document.querySelector('[data-torrent-view] .overflow-auto').getBoundingClientRect(); const head = document.querySelector('[data-torrent-view] thead').getBoundingClientRect().height; const r = row.getBoundingClientRect(); return r.top >= box.top + head - 1 && r.bottom <= box.bottom + 1 ? '' : 'the selected torrent is outside the view (' + Math.round(r.top - box.top) + ' px)'; })()`);
        if (seen) report('lazy torrent list keyboard', seen);
        await step('long torrent details', `app.selectedId = null; window.__smokeAnswers = {}`);
        await evaluate(`(async () => { const base = await window.__TAURI_INTERNALS__.invoke('torrent_details', { id: 'bigt0' }) ?? {}; window.__smokeAnswers.torrent_details = { ...base, files: [...Array(5000)].map((_, n) => ({ ...(base.files?.[0] ?? {}), index: n, name: 'folder/part ' + n + '.mkv', length: 1048576 * (n + 1), progress: 0 })), peers: [...Array(400)].map((_, n) => ({ ...(base.peers?.[0] ?? {}), addr: '198.51.100.' + (n % 250) + ':' + (6000 + n), country: n % 3 ? 'TR' : null, client: 'Client ' + n, state: 'live', name: n % 10 === 1 ? 'abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrst.b32.i2p' : null, connection: n % 10 === 2 ? 'webrtc' : n % 10 === 1 ? 'i2p' : 'tcp', downloaded: n, uploaded: 0, errors: 0 })), sources: [{ kind: 'tracker', details: 'udp://keep.example:1337/announce', status: 'OK', ip: '203.0.113.7', country: 'FR', ms: 135 }, { kind: 'tracker', details: 'udp://old.example:80/announce', status: 'OK' }, { kind: 'dht', details: 'DHT', status: 'Enabled' }] }; window.__smokeAnswers.download_history = [...Array(5000)].map((_, n) => ({ id: 'h' + n, at: Date.now() - n * 1000, name: 'old file ' + n + '.zip', url: 'https://example.org/' + n, host: 'example.org', size: 1000 + n, kind: 'http', dir: '' })); })()`);
        await step('long torrent files', `document.querySelector('[data-section=torrents]')?.click(); app.selectedId = 'bigt0'`);
        await evaluate(frames);
        await step('long torrent files tab', `[...document.querySelectorAll('button.tab')][2]?.click()`);
        await new Promise((r) => setTimeout(r, 1500));
        for (const [tab, index, last, total] of [['files', 2, 'folder/part 4999.mkv', 5000], ['peers', 5, '198.51.100.149:6399', 400]]) {
          await step(`long torrent ${tab} tab`, `[...document.querySelectorAll('button.tab')][${index}]?.click()`);
          await new Promise((r) => setTimeout(r, 1200));
          const info = await evaluate(`(() => { const b = [...document.querySelectorAll('tbody[data-total]')].find((x) => Number(x.dataset.total) === ${total}); return b ? [Number(b.dataset.shown), b.querySelectorAll('tr:not(.virtual-gap)').length] : null; })()`);
          if (!info) report(`lazy torrent ${tab}`, `the ${tab} table with ${total} rows was not found`);
          else if (info[1] > 120) report(`lazy torrent ${tab}`, `${info[1]} of ${total} rows are drawn`);
          if (tab === 'files') {
          await step('torrent file rename', `window.__smokeLast = null; document.querySelector('[data-rename-file="7"]')?.click()`);
          const sentFile = await renameIn('torrent file rename', 'folder/new name.mkv');
          if (!/"torrent_rename_file".*"index":7.*"name":"folder\/new name.mkv"/.test(sentFile)) report('torrent file rename', `the Files tab sent ${sentFile}`);
          const options = await evaluate(`[...(document.querySelector('[data-file-priority="7"]')?.options ?? [])].map((o) => o.value).join(',')`);
          if (options !== '1,2,3') report('torrent file priority', `the priority menu offers ${options || 'nothing'}`);
          await step('torrent file priority', `window.__smokeLast = null; (() => { const s = document.querySelector('[data-file-priority="7"]'); s.value = '3'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
          await new Promise((r) => setTimeout(r, 150));
          const sentRank = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
          if (!/"torrent_file_priority".*"files":\[7\].*"rank":3/.test(sentRank)) report('torrent file priority', `the priority menu sent ${sentRank}`);
        }
          if (tab === 'peers') {
            const target = await evaluate(`document.querySelector('[data-ban-peer]')?.dataset.banPeer ?? ''`);
            await step('ban a peer', `document.querySelector('[data-ban-peer]')?.click()`);
            await new Promise((r) => setTimeout(r, 300));
            const banned = await evaluate(`JSON.stringify(window.__multronApp.settings?.torrentBannedPeers ?? null)`);
            const ip = target.split(':')[0];
            if (!target) report('ban a peer', 'no peer row has a ban button');
            else if (!banned?.includes(`"${ip}"`) || banned.includes(target)) report('ban a peer', `banning ${target} made the list ${banned}`);
            const kinds = await evaluate(`[...document.querySelectorAll('[data-ban-peer]')].map((b) => b.closest('tr').innerText).join(' / ')`);
            if (!kinds.includes('webrtc') || !kinds.includes('abcdefghijkl….i2p')) report('peer kinds', `the peers tab shows ${kinds}`);
            if (!(await evaluate(`[...document.querySelectorAll('[data-peer-country] [data-country]')].some((c) => c.dataset.country === 'TR')`))) report('peer country', 'the peers tab shows no country');
            await step('trackers tab', `[...document.querySelectorAll('button.tab')][4]?.click()`);
            await new Promise((r) => setTimeout(r, 400));
            const place = await evaluate(`[document.querySelector('[data-tracker-country] [data-country]')?.dataset.country, document.querySelector('[data-tracker-ping] [data-ping]')?.textContent, document.querySelector('[data-tracker-country]')?.title].join('|')`);
            if (!/^FR\|135 ms\|.+203\.0\.113\.7/.test(place)) report('tracker country and ping', `the trackers tab shows ${place}`);
            if (await evaluate(`!!document.querySelector('[data-tracker-remove="DHT"]')`)) report('tracker buttons', 'DHT got a remove button');
            await step('remove a tracker', `window.__smokeLast = null; document.querySelector('[data-tracker-remove="udp://old.example:80/announce"]')?.click()`);
            await new Promise((r) => setTimeout(r, 200));
            const removed = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
            if (!/"torrent_edit_tracker".*"old":"udp:\/\/old.example:80\/announce".*"new":null/.test(removed)) report('remove a tracker', `removing sent ${removed}`);
            await step('edit a tracker', `document.querySelector('[data-tracker-change="udp://keep.example:1337/announce"]')?.click()`);
            await new Promise((r) => setTimeout(r, 150));
            await step('edit a tracker save', `window.__smokeLast = null; (() => { const i = document.querySelector('[data-tracker-edit]'); i.value = 'udp://new.example:6969/announce'; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); })()`);
            await new Promise((r) => setTimeout(r, 200));
            const edited = await evaluate(`JSON.stringify(window.__smokeLast ?? null)`);
            if (!/"torrent_edit_tracker".*"old":"udp:\/\/keep.example:1337\/announce".*"new":"udp:\/\/new.example:6969\/announce"/.test(edited)) report('edit a tracker', `editing sent ${edited}`);
            await step('back to peers tab', `[...document.querySelectorAll('button.tab')][5]?.click()`);
            await new Promise((r) => setTimeout(r, 600));
          }
        await step(`long torrent ${tab} end`, `const b = [...document.querySelectorAll('tbody[data-total]')].find((x) => Number(x.dataset.total) === ${total}); let box = b?.parentElement; while (box && !/auto|scroll/.test(getComputedStyle(box).overflowY)) box = box.parentElement; if (box) box.scrollTop = box.scrollHeight`);
          await evaluate(frames);
          await evaluate(frames);
          if (!(await evaluate(`[...document.querySelectorAll('tbody[data-total] tr')].some((r) => r.textContent.includes(${JSON.stringify(last)}))`))) report(`lazy torrent ${tab}`, `the last row (${last}) is not shown at the end`);
        }
        await step('long history', `app.selectedId = null; document.querySelector('[data-section=downloads]')?.click(); app.view = 'history'`);
        await new Promise((r) => setTimeout(r, 800));
        const hist = await evaluate(`(async () => { for (let t = 0; t < 60 && !document.querySelector('[data-total="5000"]'); t++) await new Promise((r) => setTimeout(r, 50)); const b = document.querySelector('[data-total="5000"]'); return b ? [Number(b.dataset.shown), Number(b.dataset.total)] : null; })()`);
        if (!hist) report('lazy history', 'the history list with 5000 entries was not found (it used to stop at 1000)');
        else if (hist[0] > 80) report('lazy history', `${hist[0]} of 5000 entries are drawn`);
        await step('long history end', `const b = document.querySelector('[data-total="5000"]'); let box = b?.parentElement; while (box && !/auto|scroll/.test(getComputedStyle(box).overflowY)) box = box.parentElement; if (box) box.scrollTop = box.scrollHeight`);
        await evaluate(frames);
        await evaluate(frames);
        const endShown = await evaluate(`(async () => { for (let t = 0; t < 40; t++) { if (document.body.innerText.includes('old file 4999.zip')) return true; await new Promise((r) => setTimeout(r, 25)); } return false; })()`);
        if (!endShown) report('lazy history', 'the last entry is not shown at the end');
        await step('long history closed', `app.view = 'downloads'; window.__smokeAnswers = null`);
        await step('long lists done', `app.selectedId = null; app.downloads = window.__smokeSaved; app.cloudEulaFor = window.__smokeEula; app.extensionSetupOpen = window.__smokeExt; document.querySelector('[data-section=downloads]')?.click()`);
        await evaluate(frames);
      }
      for (const f of ['active', 'completed', 'failed', 'paused', 'queued']) await step(`filter ${f}`, `app.statusFilter = '${f}'`, `app.statusFilter = 'all'`);
      await step('new download window', `app.addOpen = true`, `app.addOpen = false`);
      await shortcutChecks({ s, step, evaluate, report, everything: i === 0 && turn % 4 === 0 });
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
      await step('cloud page', `window.__smokeAnswers = { ...window.__smokeAnswers, cloud_status: { online: true, engine: 'OPEN-EDR', ms: 84, message: '', reports: true }, cloud_history: [{ id: 2, download: 'all', name: 'All downloads', state: 'threat', detail: 'Trojan.Test', files: 1200, threats: 2, at: Date.now(), quarantined: true }, { id: 1, download: 'd5', name: 'setup.exe', state: 'clean', detail: '', files: 1, threats: 0, at: Date.now() - 1e8, quarantined: false }], quarantine_list: [{ id: 3, download: 'd5', name: 'bad.exe', original: '/x/bad.exe', stored: '/q/3', detail: 'Trojan.Test', sha256: 'ab'.repeat(32), size: 5000, at: Date.now() }] }; app.settingsSection = 'about'`);
      await step('cloud page opened', `app.settingsSection = 'cloud'`);
      await evaluate(`(async () => { for (let t = 0; t < 50 && !document.querySelector('[data-cloud-umbrella] .cloud-umbrella-top'); t++) await new Promise((r) => setTimeout(r, 100)); })()`);
      await new Promise((r) => setTimeout(r, 200));
      const hero = await evaluate(`(() => { const h = document.querySelector('[data-cloud-umbrella]'); return h && h.querySelector('.cloud-umbrella-top') ? { level: h.dataset.cloudUmbrella, text: h.textContent } : null; })()`);
      if (!hero || !/1.?201/.test(hero.text)) report('cloud page opened', `the numbers at the top are wrong: ${JSON.stringify(hero)}`);
      const canopy = () => evaluate(`(async () => { const h = document.querySelector('[data-cloud-umbrella]'); await new Promise((r) => setTimeout(r, 900)); return [h.dataset.cloudUmbrella, getComputedStyle(h.querySelector('.cloud-umbrella-canopy')).transform]; })()`);
      const closed = await canopy();
      const rain = () => evaluate(`(async () => { const c = document.querySelector('canvas.cloud-rain'); const wet = () => c.width > 0 && c.getContext('2d').getImageData(0, 0, c.width, c.height).data.some((v, i) => i % 4 === 3 && v > 40); let falls = false; for (let t = 0; t < 40 && !falls; t++) { falls = wet(); await new Promise((r) => setTimeout(r, 50)); } return [falls ? 'rain' : 'dry', c.dataset.fall].join(); })()`);
      const rainClosed = await rain();
      if (closed[0] !== 'off' || !/^matrix\(0\.24/.test(closed[1])) report('cloud umbrella', `without the agreement the umbrella is ${closed}`);
      const link = () => evaluate(`(() => { const b = document.querySelector('[data-cloud-status]'); return [b.dataset.cloudStatus, b.disabled, b.textContent.trim()]; })()`);
      const linkOff = await link();
      const askedOff = await evaluate(`window.__smokeCloudAsked === true`);
      if (linkOff[0] !== 'off' || !linkOff[1] || /84/.test(linkOff[2]) || askedOff) report('cloud disconnected', `while the cloud is off the page shows ${linkOff}, asked the server: ${askedOff}`);
      if (lang === 'en' && linkOff[2] !== 'Disconnected from Multron Cloud') report('cloud disconnected', `the text is "${linkOff[2]}"`);
      await step('cloud agreement accepted', `document.querySelector('[data-cloud-tab=protection] input[type=checkbox]:not(.toggle)').click(); app.settings.cloudScanAccepted = true`);
      const opened = await canopy();
      const rainOpen = await rain();
      if (rainClosed !== 'rain,117' || rainOpen !== 'rain,50') report('cloud umbrella', `the rain is ${rainClosed} while closed and ${rainOpen} while open`);
      const realtime = `[...document.querySelectorAll('[data-cloud-tab=protection] input.toggle')][0].click()`;
      await step('cloud umbrella other state', realtime);
      const other = await canopy();
      await step('cloud umbrella back', realtime);
      const states = Object.fromEntries([opened, other, await canopy()]);
      if (states.on !== 'none' || !/^matrix\(0\.24/.test(states.partly ?? '')) report('cloud umbrella', `the umbrella is not open only while protected: ${JSON.stringify(states)}`);
      const pinged = () => evaluate(`document.querySelector('[data-cloud-status]').textContent`);
      if (!(await pinged()).includes('84')) report('cloud page opened', `the response time is not shown by itself: ${await pinged()}`);
      const answer = (value) => `window.__smokeAnswers = { ...window.__smokeAnswers, cloud_status: ${value} }`;
      await step('cloud does not answer', `${answer(`{ online: false, engine: '', ms: 0, message: 'refused', reports: false }`)}; document.querySelector('[data-cloud-status]').click()`);
      const linkFailed = await link();
      if (linkFailed[0] !== 'failed' || linkFailed[1]) report('cloud does not answer', `the page shows ${linkFailed}`);
      await step('cloud answers again', `${answer(`{ online: true, engine: 'OPEN-EDR', ms: 84, message: '', reports: true }`)}; document.querySelector('[data-cloud-status]').click()`);
      const linkOn = await link();
      if (linkOn[0] !== 'on') report('cloud answers again', `the page shows ${linkOn}`);
      await step('cloud turned off', `document.querySelector('[data-cloud-tab=protection] input[type=checkbox]:not(.toggle)').click()`);
      const linkAgain = await link();
      if (linkAgain[0] !== 'off') report('cloud turned off', `the page shows ${linkAgain}`);
      await step('cloud turned on again', `document.querySelector('[data-cloud-tab=protection] input[type=checkbox]:not(.toggle)').click(); if (![...document.querySelectorAll('[data-cloud-tab=protection] input.toggle')][0].checked) ${realtime}`);
      await new Promise((r) => setTimeout(r, 200));
      if ((await link())[0] !== 'on') report('cloud turned on again', `the page shows ${await link()}`);
      await step('cloud connection', `document.querySelector('[data-cloud-status]').click()`);
      if (!(await evaluate(`document.querySelector('[data-cloud-status]').textContent.includes('84')`))) report('cloud connection', 'the state of the server is not shown');
      for (const tab of ['protection', 'scan', 'quarantine', 'history', 'advanced']) {
        await step(`cloud tab ${tab}`, `document.querySelector('[data-cloud-open=${tab}]').click()`);
        const open = await evaluate(`[...document.querySelectorAll('[data-cloud-tab]')].filter((e) => e.offsetParent).map((e) => e.dataset.cloudTab).join()`);
        if (open !== tab) report(`cloud tab ${tab}`, `shown: ${open}`);
      }
      await step('cloud schedule', `document.querySelector('[data-cloud-open=scan]').click(); document.querySelector('[data-cloud-schedule=weekly]').click()`);
      if (!(await evaluate(`document.querySelector('[data-cloud-schedule=weekly]').getAttribute('aria-checked') === 'true'`))) report('cloud schedule', 'the choice was not kept');
      await step('cloud exclusion', `const i = document.querySelector('[data-cloud-excluded] + div input'); i.value = '*.iso'; i.dispatchEvent(new Event('input', { bubbles: true })); setTimeout(() => i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })), 20)`);
      await new Promise((r) => setTimeout(r, 80));
      if ((await evaluate(`document.querySelector('[data-cloud-excluded]').dataset.cloudExcluded`)) !== '1') report('cloud exclusion', 'the file type was not added');
      await step('settings seeding fields', `app.settingsSection = 'seeding'`);
      await new Promise((r) => setTimeout(r, 120));
      if (!(await evaluate(`!!document.querySelector('[data-seed-inactive]') && !!document.querySelector('[data-upload-slots]')`))) report('settings seeding fields', 'the idle limit or the upload slots field is missing');
      await step('settings networks', `app.settingsSection = 'torrent'`);
      await new Promise((r) => setTimeout(r, 200));
      const networks = await evaluate(`['[data-webtorrent] [data-stun]', '[data-i2p] [data-i2p-host]', '[data-i2p] [data-i2p-port]', '[data-ssl-settings] [data-ssl-port]'].filter((q) => !document.querySelector(q)).join(', ')`);
      if (networks) report('settings networks', `missing: ${networks}`);
      const usable = await evaluate(`['[data-webtorrent]', '[data-i2p]', '[data-ssl-settings]'].filter((q) => !document.querySelector(q)?.classList.contains('pointer-events-none')).join(', ')`);
      if (usable) report('settings networks', `usable although turned off: ${usable}`);
      await step('settings trackers page', `app.settingsSection = 'trackers'`);
      await new Promise((r) => setTimeout(r, 200));
      if (!(await evaluate(`!!document.querySelector('[data-embedded-tracker] [data-tracker-port]')`))) report('embedded tracker settings', 'the tracker port field is missing');
      if (!(await evaluate(`document.querySelector('[data-embedded-tracker]')?.classList.contains('pointer-events-none')`))) report('embedded tracker settings', 'the tracker options are usable while the tracker is off');
      await step('settings torrent connection', `app.settingsSection = 'torrent'`);
      await new Promise((r) => setTimeout(r, 150));
      const enc = await evaluate(`[...(document.querySelector('[data-encryption]')?.options ?? [])].map((o) => o.value).join(',')`);
      if (enc !== 'allow,require,off') report('encryption mode', `the encryption menu offers ${enc || 'nothing'}`);
      const lacking = async (name, fields) => {
        const gone = await evaluate(`${JSON.stringify(fields)}.filter((q) => !document.querySelector(q)).join(', ')`);
        if (gone) report(name, `missing: ${gone}`);
      };
      await lacking('connection settings', ['[data-dials]', '[data-out-ports] input', '[data-dht-nodes]', '[data-torrent-finished-copy]']);
      await step('settings tracker options', `app.settingsSection = 'trackers'`);
      await new Promise((r) => setTimeout(r, 150));
      await lacking('tracker options', ['[data-tracker-url]', '[data-announce-ip]']);
      await step('settings queue options', `app.settingsSection = 'queue'`);
      await new Promise((r) => setTimeout(r, 150));
      await lacking('queue options', ['[data-max-active]', '[data-slow]']);
      if (!(await evaluate(`document.querySelector('[data-slow]')?.classList.contains('pointer-events-none')`))) report('queue options', 'the slow torrent speeds are usable while the option is off');
      await step('category with its own limits', `window.__smokeCats = app.settings.customCategories; app.settings.customCategories = [{ name: 'Smoke', extensions: ['smk'], folder: '', icon: '', share: { ratio: 1.5, minutes: 30, inactiveMinutes: 5 } }]; app.categoryDialog = { index: 0 }`);
      await new Promise((r) => setTimeout(r, 150));
      const limits = await evaluate(`[...document.querySelectorAll('[data-category-limits] input[type=number]')].map((i) => i.value).join(',')`);
      if (limits !== '1.5,30,5') report('category limits', `the limits of the category show as ${limits || 'nothing'}`);
      await step('close the category', `app.categoryDialog = null; app.settings.customCategories = window.__smokeCats`);
      const updateScreen = (phase, error = null, asksPassword = false) => `window.__smokeEmit('app://mandatory-update', ${phase ? JSON.stringify({ version: '9.9.9', phase, error, asksPassword }) : 'null'})`;
      const updateButtons = () => evaluate(`document.querySelectorAll('[role=alertdialog] button').length + '|' + document.querySelectorAll('[data-update-later]').length`);
      await evaluate(`document.querySelector('link[href$="splash.css"]')?.remove()`);
      await step('update downloading', updateScreen('downloading'));
      const early = await evaluate(`getComputedStyle(document.querySelector('[role=alertdialog]')).backgroundColor`);
      if (early === 'rgba(0, 0, 0, 0)') report('update downloading', 'the update screen has no background until its picture is loaded');
      const seeThrough = (cover) => evaluate(`(() => { const root = document.documentElement; const was = root.style.getPropertyValue('--color-bg'); root.style.setProperty('--color-bg', 'rgba(10, 20, 30, 0.4)'); const color = getComputedStyle(document.querySelector('${cover}')).backgroundColor; if (was) root.style.setProperty('--color-bg', was); else root.style.removeProperty('--color-bg'); return /rgba|\\/ /.test(color) ? color : ''; })()`);
      const scene = () => evaluate(`(async () => { for (const end = Date.now() + 6500; Date.now() < end && !document.querySelector('[data-update-scene] .stage'); ) await new Promise((r) => setTimeout(r, 50)); const at = document.querySelector('[data-update-scene] .stage'); window.__smokeStage ??= at; const box = at?.getBoundingClientRect(); return !at ? 'missing' : at !== window.__smokeStage ? 'drawn again' : box.left < 0 || box.right > innerWidth || box.height < 100 ? 'does not fit' : 'ok'; })()`);
      await evaluate(`delete window.__smokeStage`);
      const sceneStart = await scene();
      const drawnBelow = await evaluate(`getComputedStyle(document.querySelector('.app-shell')).visibility`);
      if (drawnBelow !== 'hidden') report('update downloading', 'the app is still drawn below the update screen, which makes its picture slow');
      const light = await evaluate(`(() => { const root = document.documentElement; const had = root.classList.contains('dq-still'); const ended = () => [...document.querySelectorAll('[data-update-scene] .stage *')].filter((el) => { const s = getComputedStyle(el); return s.animationName !== 'none' && !s.animationIterationCount.includes('infinite'); }).length; const before = ended(); root.classList.add('dq-still'); const more = ended() - before; if (!had) root.classList.remove('dq-still'); return more; })()`);
      if (light) report('update downloading', light + ' parts of the picture stop moving with the light drawing');
      const thin = await seeThrough('[role=alertdialog]');
      if (thin) report('update downloading', 'the app can be seen through the update screen: ' + thin);
      if (sceneStart !== 'ok') report('update downloading', 'the picture of the update screen: ' + sceneStart);
      if ((await updateButtons()) !== '1|1') report('update downloading', 'the update screen cannot be put off');
      await step('update put off', `document.querySelector('[data-update-later]').click()`);
      if ((await updateButtons()) !== '0|0' || (await evaluate(`!window.__smokeCalls.includes('mandatory_update_later')`))) report('update put off', 'Later did not close the update screen or was not sent');
      await step('update installing', updateScreen('installing'));
      if ((await updateButtons()) !== '0|0') report('update installing', 'there are buttons while the update is installed');
      await evaluate(`delete window.__smokeStage`);
      const sceneInstall = await scene();
      if (sceneInstall !== 'ok') report('update installing', 'the picture of the update screen: ' + sceneInstall);
      const said = () => evaluate(`document.querySelector('[role=alertdialog] p')?.textContent.length ?? 0`);
      const plain = await said();
      await step('update asks for a password', updateScreen('installing', null, true));
      const scenePassword = await scene();
      if (scenePassword !== 'ok') report('update asks for a password', 'the picture of the update screen: ' + scenePassword);
      if ((await said()) <= plain) report('update asks for a password', 'the update screen does not say that a password may be needed');
      await step('update without animations', `window.__smokeMotion = app.settings.motion; app.settings.motion = 'off'`);
      if (await evaluate(`!!document.querySelector('[data-update-scene]') || !document.querySelector('[role=alertdialog]')`)) report('update without animations', 'the picture is still shown although animations are off');
      await step('animations on again', `app.settings.motion = window.__smokeMotion`);
      await step('update failed', updateScreen('failed', 'the connection was closed too early'));
      if ((await updateButtons()) !== '2|0') report('update failed', 'a failed update does not offer to go on and to try again');
      if (await evaluate(`!!document.querySelector('[data-update-scene]')`)) report('update failed', 'the picture is still shown after a failure');
      const thinCard = await seeThrough('[role=alertdialog]');
      if (thinCard) report('update failed', 'the app can be seen through the update screen: ' + thinCard);
      await step('update screen closed', updateScreen(null));
      await step('settings ip filter page', `app.settingsSection = 'ipfilters'`);
      await new Promise((r) => setTimeout(r, 150));
      if (!(await evaluate(`!!document.querySelector('[data-banned-peers]')`))) report('banned peers settings', 'the banned peers list is missing');
      const updateAnswer = (app) => `window.__smokeAnswers = { ...window.__smokeAnswers, check_updates: ${JSON.stringify({ app: { current: '0.0.0', latest: null, hasUpdate: false, url: 'https://example.com', notes: null, publishedAt: null, error: null, ...app }, appManagedBy: null, components: [], checkedAt: Date.now() })} }; document.querySelector('[data-check-updates]').click()`;
      const updatePage = () => evaluate(`JSON.stringify({ tone: document.querySelector('[data-update-panel]')?.dataset.updatePanel, kind: document.querySelector('[data-update-kind]')?.dataset.updateKind ?? '', held: document.querySelector('[data-held-update]')?.dataset.heldUpdate ?? '', now: !!document.querySelector('[data-update-now]'), picked: document.querySelector('[data-choices=update-kinds] [aria-checked=true]')?.dataset.choice, choices: document.querySelectorAll('[data-choices=update-kinds] [role=radio]').length, notes: document.querySelectorAll('[data-notes-list] > *').length })`).then(JSON.parse);
      await step('updates page', `app.settingsSection = 'about'`);
      const first = await updatePage();
      if (first.picked !== 'all' || first.choices !== 3) report('updates page', `${first.choices} choices, "${first.picked}" is selected`);
      await step('updates: big version found', updateAnswer({ latest: '9.9.9', hasUpdate: true, kind: 'big', notes: '## News\n- **One** [link](https://example.com)\n- Two', publishedAt: '2026-12-20T10:00:00Z', asset: { name: 'a.exe', size: 12000000 } }));
      await step('updates: what is new', `document.querySelector('[data-update-notes]')?.click()`);
      const found = await updatePage();
      if (found.tone !== 'warn' || found.kind !== 'big' || !found.now || found.notes !== 3) report('updates: big version found', JSON.stringify(found));
      await step('updates: small only', `document.querySelector('[data-choices=update-kinds] [data-choice=small]').click()`);
      if ((await updatePage()).picked !== 'small') report('updates: small only', 'the choice was not taken');
      for (const [why, kind] of [['kind', 'big'], ['kind', 'small'], ['skipped', 'big'], ['new', 'small']]) {
        await step(`updates: held back (${why}, ${kind})`, updateAnswer({ latest: '0.0.0', held: { version: '9.9.9', kind, why, until: Date.now() + 86400000, url: 'https://example.com' } }));
        const page = await updatePage();
        if (page.held !== why || page.now || page.tone !== 'ok') report(`updates: held back (${why}, ${kind})`, JSON.stringify(page));
      }
      await step('updates: check failed', updateAnswer({ error: 'error sending request' }));
      if ((await updatePage()).tone !== 'bad') report('updates: check failed', 'the failed check looks fine');
      await step('updates: no automatic check', `document.querySelector('[data-auto-check]').click()`);
      if (!(await evaluate(`document.querySelector('[data-auto-install]').disabled`))) report('updates: no automatic check', 'automatic installing can still be changed');
      await step('updates: all again', `document.querySelector('[data-auto-check]').click(); document.querySelector('[data-choices=update-kinds] [data-choice=all]').click()`);
      await step('privacy page', `app.settingsSection = 'anonymity'`);
      const privacy = () => evaluate(`document.querySelector('[data-choices=privacy-level] [aria-checked=true]')?.dataset.choice + '|' + document.querySelector('[data-referrer]').value`);
      if ((await privacy()) !== 'standard|full') report('privacy page', `starts with ${await privacy()}`);
      for (const [level, referrer] of [['more', 'site'], ['most', 'none']]) {
        await step(`privacy: ${level}`, `document.querySelector('[data-choices=privacy-level] [data-choice=${level}]').click()`);
        if ((await privacy()) !== `${level}|${referrer}`) report(`privacy: ${level}`, `shows ${await privacy()}`);
      }
      await step('privacy: own mix', `const s = document.querySelector('[data-referrer]'); s.value = 'full'; s.dispatchEvent(new Event('change', { bubbles: true }))`);
      if ((await privacy()) !== 'undefined|full') report('privacy: own mix', `shows ${await privacy()}`);
      await step('privacy: normal', `document.querySelector('[data-choices=privacy-level] [data-choice=standard]').click()`);
      const plan = `(() => { const c = [...document.querySelectorAll('[data-week-plan] [data-cell]')].map((x) => x.dataset.hour).join(''); return c.length === 168 ? c : 'cells: ' + c.length; })()`;
      const count = async (brush) => [...(await evaluate(plan))].filter((c) => c === brush).length;
      await step('schedule page', `app.cloudEulaFor = null; app.settingsSection = 'scheduler'`);
      await step('schedule: none', `document.querySelector('[data-choices=schedule-mode] [data-choice=off]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-plan-state=off]') && !document.querySelector('[data-plan-hold]')`))) report('schedule: none', 'the schedule still counts as running');
      await step('schedule: week', `document.querySelector('[data-choices=schedule-mode] [data-choice=week]').click()`);
      if ((await count('0')) !== 168) report('schedule: week', `a new plan is not free: ${await evaluate(plan)}`);
      await step('schedule: night only', `const s = document.querySelector('[data-ready-plan]'); s.value = 'night'; s.dispatchEvent(new Event('change', { bubbles: true }))`);
      if ((await count('2')) !== 112) report('schedule: night only', await evaluate(plan));
      await step('schedule: whole day', `document.querySelector('[data-brush="0"]').click(); document.querySelector('[data-week-plan] [data-day="6"]').click()`);
      if ((await count('2')) !== 96) report('schedule: whole day', await evaluate(plan));
      await step('schedule: whole hour', `document.querySelector('[data-brush="1"]').click(); document.querySelector('[data-week-plan] [data-column="3"]').click()`);
      if ((await count('1')) !== 7) report('schedule: whole hour', await evaluate(plan));
      await step('schedule: drag', `document.querySelector('[data-week-plan]').scrollIntoView({ block: 'center', behavior: 'instant' }); document.querySelector('[data-brush="2"]').click(); await new Promise((r) => setTimeout(r, 50)); const at = (n) => { const b = document.querySelector('[data-cell="' + n + '"]').getBoundingClientRect(); return { bubbles: true, cancelable: true, pointerId: 1, clientX: b.x + b.width / 2, clientY: b.y + b.height / 2 }; }; document.querySelector('[data-cell="0"]').dispatchEvent(new PointerEvent('pointerdown', at(0))); window.dispatchEvent(new PointerEvent('pointermove', at(26))); window.dispatchEvent(new PointerEvent('pointerup', at(26)))`);
      if ((await evaluate(plan)).slice(0, 3) !== '222' || (await evaluate(plan)).slice(24, 28) !== '2221') report('schedule: drag', await evaluate(plan));
      await step('schedule: keyboard', `const c = document.querySelector('[data-cell="0"]'); c.focus(); c.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true })); document.querySelector('[data-brush="0"]').click(); await new Promise((r) => setTimeout(r, 50)); document.activeElement.closest('[data-cell]')?.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true })); document.querySelector('[data-cell="24"]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
      if ((await evaluate(plan))[24] !== '0') report('schedule: keyboard', await evaluate(plan));
      await step('schedule: skip', `document.querySelector('[data-plan-hold=on]').click()`);
      if (!(await evaluate(`window.__multronApp.settings.scheduleHoldUntil > Date.now() && !!document.querySelector('[data-plan-hold=off]')`))) report('schedule: skip', 'the schedule is not put on hold');
      if (await evaluate(`window.__multronApp.settings.weekPlanEnabled`)) report('schedule: skip', 'putting it on hold also saved the unsaved plan');
      await step('schedule: again', `document.querySelector('[data-plan-hold=off]').click()`);
      if (await evaluate(`window.__multronApp.settings.scheduleHoldUntil !== 0`)) report('schedule: again', 'the schedule stays on hold');
      await step('schedule: times', `document.querySelector('[data-choices=schedule-mode] [data-choice=times]').click()`);
      if (!(await evaluate(`document.querySelector('[data-scheduler]')?.checked && !!document.querySelector('[data-catch-up]')`))) report('schedule: times', 'the start and stop times are not shown');
      await step('schedule: off again', `document.querySelector('[data-choices=schedule-mode] [data-choice=off]').click()`);
      await step('security page', `app.settingsSection = 'security'`);
      const badge = () => evaluate(`document.querySelector('[data-security-panel]')?.dataset.securityPanel + ' ' + document.querySelectorAll('[data-check][data-ok=false]').length`);
      await step('security: certificates off', `[...document.querySelectorAll('.settings-row')].find((r) => r.textContent.includes(window.__multronT('Accept invalid TLS certificates'))).querySelector('input').click()`);
      if (!(await badge()).startsWith('bad')) report('security: certificates off', `the panel says ${await badge()}`);
      await step('security: fix all', `document.querySelector('[data-security-fix]')?.click()`);
      if (await evaluate(`[...document.querySelectorAll('[data-check][data-ok=false]')].some((x) => x.dataset.check !== 'cloud')`)) report('security: fix all', `still weak: ${await badge()}`);
      await step('security: blocked types', `const i = document.querySelector('[data-tags=types] input'); i.value = '*.EXE, .scr'; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
      const tags = (name) => evaluate(`[...document.querySelectorAll('[data-tags=${name}] bdi')].map((x) => x.textContent).join(',')`);
      if ((await tags('types')) !== 'exe,scr') report('security: blocked types', await tags('types'));
      await step('security: script types', `document.querySelector('[data-block-programs]').click()`);
      if (!(await tags('types')).includes('vbs')) report('security: script types', await tags('types'));
      await step('security: site list', `const s = document.querySelector('[data-site-mode]'); s.value = 'allow'; s.dispatchEvent(new Event('change', { bubbles: true })); await new Promise((r) => setTimeout(r, 50)); const i = document.querySelector('[data-tags=sites] input'); i.value = 'https://www.Example.com/page?x=1'; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
      if ((await tags('sites')) !== 'example.com') report('security: site list', await tags('sites'));
      await step('security: lists cleared', `const s = document.querySelector('[data-site-mode]'); s.value = 'off'; s.dispatchEvent(new Event('change', { bubbles: true })); for (let b; (b = document.querySelector('[data-tags=types] button')); ) { b.click(); await new Promise((r) => setTimeout(r, 5)); }`);
      const type = (field, text) => `(() => { const i = document.querySelector('[data-lock-${field}]'); i.value = '${text}'; i.dispatchEvent(new Event('input', { bubbles: true })); })();`;
      await step('app lock: set', `${type('new', 'secret')} ${type('again', 'secret')} await new Promise((r) => setTimeout(r, 50)); document.querySelector('[data-lock-save]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-app-lock=on]')`))) report('app lock: set', 'the lock is not on');
      await step('app lock: locked', `document.querySelector('[data-lock-now]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-lock-screen]')`))) report('app lock: locked', 'the lock screen is missing');
      else {
        const thinLock = await seeThrough('[data-lock-screen]');
        if (thinLock) report('app lock: locked', 'the app can be seen through the lock screen: ' + thinLock);
      }
      await step('app lock: wrong password', `${type('password', 'nope')} await new Promise((r) => setTimeout(r, 50)); document.querySelector('[data-lock-screen] form').requestSubmit()`);
      if (!(await evaluate(`!!document.querySelector('[data-lock-screen] [role=alert]')`))) report('app lock: wrong password', 'a wrong password opens the app or says nothing');
      await step('app lock: opened', `${type('password', 'secret')} await new Promise((r) => setTimeout(r, 50)); document.querySelector('[data-lock-screen] form').requestSubmit()`);
      if (await evaluate(`!!document.querySelector('[data-lock-screen]')`)) report('app lock: opened', 'the right password does not open the app');
      await step('app lock: removed', `document.querySelector('[data-lock-change]').click(); await new Promise((r) => setTimeout(r, 50)); ${type('current', 'secret')} await new Promise((r) => setTimeout(r, 50)); document.querySelector('[data-lock-remove]').click()`);
      if (!(await evaluate(`!!document.querySelector('[data-app-lock=off]')`))) report('app lock: removed', 'the lock is still on');
      await step('privacy page again', `app.settingsSection = 'anonymity'`);
      await step('privacy: delete traces', `document.querySelector('[data-clear-traces]').click()`);
      await step('cloud advanced fields', `app.settingsSection = 'cloud'`);
      const missingCloud = await evaluate(`['[data-cloud-uploads]', '[data-cloud-upload-speed]', '[data-cloud-readers]'].filter((s) => !document.querySelector(s)).join()`);
      if (missingCloud) report('cloud advanced fields', `missing: ${missingCloud}`);
      await step('settings torrent folders', `app.settingsSection = 'torrent'`);
      await new Promise((r) => setTimeout(r, 120));
      const stopOptions = await evaluate(`[...(document.querySelector('[data-stop-condition]')?.options ?? [])].map((o) => o.value).join(',')`);
      if (stopOptions !== 'none,metadata,checked') report('settings stop condition', `the stop condition offers "${stopOptions}"`);
      await step('back to downloads', `app.view = 'downloads'`);
      if (i === 0) {
        const seed = Number(option('--seed')) || 1400;
        const rounds = Number(option('--chaos')) || 120;
        await step('random changes', `app.cloudEulaFor = null; app.extensionSetupOpen = false; window.__smokeKept = app.downloads; window.__smokeChaos = (${chaos})(${seed})`);
        const broken = new Set();
        for (let n = 0; n < rounds; n += 10) {
          current.step = `random changes (seed ${seed}, rounds ${n}-${n + 9})`;
          const said = await evaluate(`(async () => { const all = []; for (let n = 0; n < 10; n++) all.push(...(await window.__smokeChaos())); return all; })()`);
          for (const text of said ?? []) if (broken.size < 8 && !broken.has(text)) broken.add(text) && report('random changes', text);
        }
        await step('after random changes', `app.downloads = window.__smokeKept; app.search = ''; app.torrentFilter = 'all'; app.section = 'downloads'; app.selectedId = null`);
      }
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
