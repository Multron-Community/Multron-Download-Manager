import { sleep, waitFor } from '../browser-drivers.mjs';

const HASH = 'c12fe1c06bba254a9dc9f519b335aa7c1367a88a';
const MAGNET = `magnet:?xt=urn:btih:${HASH}`;
const LINKS = [
  ['a plain file', 'href="/files/a.zip"', { url: '/files/a.zip', kind: 'auto' }],
  ['a type in capitals', 'href="/files/A.ZIP"', { url: '/files/A.ZIP' }],
  ['a question mark after the name', 'href="/files/a.zip?v=1&amp;x=2"', { url: '/files/a.zip?v=1&x=2' }],
  ['a mark after the name', 'href="/files/a.iso#sha"', { url: '/files/a.iso#sha' }],
  ['a name in Cyrillic', 'href="/files/%D0%9F.zip"', { url: '/files/%D0%9F.zip' }],
  ['a name with a broken sign', 'href="/files/%zz.zip"', { url: '/files/%zz.zip' }],
  ['a name with spaces', 'href="/files/my file.zip"', { url: '/files/my%20file.zip' }],
  ['a double ending', 'href="/files/a.tar.gz"', { url: '/files/a.tar.gz' }],
  ['a relative address', 'href="files/../files/a.7z"', { url: '/files/a.7z' }],
  ['a program', 'href="/files/setup.exe"', { url: '/files/setup.exe' }],
  ['a video', 'href="/files/film.mkv"', { url: '/files/film.mkv' }],
  ['a sound', 'href="/files/song.flac"', { url: '/files/song.flac' }],
  ['a book', 'href="/files/book.epub"', { url: '/files/book.epub' }],
  ['a Linux package', 'href="/files/a.rpm"', { url: '/files/a.rpm' }],
  ['a torrent file', 'href="/files/linux.torrent"', { url: '/files/linux.torrent', kind: 'torrent' }],
  ['a page that is marked as a file', 'href="/get?id=1" download="report.csv"', { url: '/get?id=1', filename: 'report.csv' }],
  ['a file without a name', 'href="/get?id=2" download', { url: '/get?id=2', filename: null }],
  ['a torrent by its given name', 'href="/get?id=3" download="a.torrent"', { url: '/get?id=3', kind: 'torrent' }],
  ['a PDF that is marked as a file', 'href="/files/a.pdf" download', { url: '/files/a.pdf' }],
  ['a link for a new tab', 'href="/files/new.zip" target="_blank" rel="noopener"', { url: '/files/new.zip' }],
  ['a picture inside the link', 'href="/files/pic.zip"', { url: '/files/pic.zip' }, { inside: '<img alt="x" width="30" height="30">' }],
  ['a deep part inside the link', 'href="/files/deep.zip"', { url: '/files/deep.zip' }, { inside: '<span><b><i>x</i></b></span>' }],
  ['a link inside a web component', 'href="/files/shadow.zip"', { url: '/files/shadow.zip' }, { shadow: true }],
  ['a PDF to read', 'href="/files/a.pdf"', null],
  ['a page', 'href="/other.html"', null],
  ['a folder that is called like a file', 'href="/files/a.zip/"', null],
  ['a name only in the question', 'href="/get?file=a.zip"', null],
  ['a site that is called like a file', 'href="http://localhost.zip/"', null],
  ['an e-mail address', 'href="mailto:a@b.zip"', null],
  ['a file server', 'href="ftp://localhost/a.zip"', null],
  ['a file made by the page', 'href="blob:http://localhost/1" download="a.zip"', null],
  ['a file inside the page', 'href="data:application/zip;base64,AAAA" download="a.zip"', null],
  ['a script', 'href="javascript:void 0//a.zip"', null],
  ['a jump inside the page', 'href="#a.zip"', null],
  ['Ctrl and click', 'href="/files/a.zip"', null, { event: { ctrlKey: true } }],
  ['Shift and click', 'href="/files/a.zip"', null, { event: { shiftKey: true } }],
  ['Alt and click', 'href="/files/a.zip"', null, { event: { altKey: true } }],
  ['Meta and click', 'href="/files/a.zip"', null, { event: { metaKey: true } }],
  ['a click the page already used', 'href="/files/a.zip"', null, { used: true }],
  ['a skipped type', 'href="/files/a.zip"', null, { local: { skipExtensions: '*.zip' } }],
  ['another type than the skipped one', 'href="/files/a.7z"', { url: '/files/a.7z' }, { local: { skipExtensions: 'zip' } }],
  ['a skipped site', 'href="/files/a.zip"', null, { local: { skipDomains: 'http://localhost/' } }],
  ['another site than the skipped one', 'href="/files/a.zip"', { url: '/files/a.zip' }, { local: { skipDomains: 'example.org' } }],
  ['taking over turned off', 'href="/files/a.zip"', null, { local: { intercept: false } }],
  ['taking over turned on again', 'href="/files/a.zip"', { url: '/files/a.zip' }],
  ['a file the app does not want', 'href="/files/a.zip"', { url: '/files/a.zip' }, { answer: { ok: false, browser: true }, then: 'browser' }],
  ['a file of a busy server', 'href="/files/a.zip"', { url: '/files/a.zip' }, { answer: { ok: false, browser: true, busy: true }, then: 'browser' }],
  ['a magnet', `href="${MAGNET}&amp;dn=My+File"`, { kind: 'torrent', pageTitle: 'My File' }],
  ['a magnet in capitals', `href="MAGNET:?xt=urn:btih:${HASH.toUpperCase()}"`, { kind: 'torrent' }],
  ['a magnet in base 32', 'href="magnet:?xt=urn:btih:YNCKHTQCWBTRNJIVBLDAL3CJFLKAZRHO"', { kind: 'torrent' }],
  ['a magnet of the second version', `href="magnet:?xt=urn:btmh:1220${HASH}${HASH.slice(0, 24)}"`, { kind: 'torrent' }],
  ['a magnet of both versions', `href="${MAGNET}&amp;xt=urn:btmh:1220${HASH}${HASH.slice(0, 24)}"`, { kind: 'torrent' }],
  ['a magnet whose hash comes last', `href="magnet:?dn=a&amp;tr=udp%3A%2F%2Ft.example%3A80&amp;xt=urn:btih:${HASH}"`, { kind: 'torrent', pageTitle: 'a' }],
  ['a magnet with 200 trackers', `href="${MAGNET}${'&amp;tr=udp%3A%2F%2Ftracker.example.org%3A80'.repeat(200)}"`, { kind: 'torrent' }],
  ['a magnet with an unreadable name', `href="${MAGNET}&amp;dn=%E0%A4%A"`, { kind: 'torrent' }],
  ['the middle button on a magnet', `href="${MAGNET}"`, { kind: 'torrent' }, { type: 'auxclick', event: { button: 1 } }],
  ['a magnet inside a web component', `href="${MAGNET}"`, { kind: 'torrent' }, { shadow: true }],
  ['a magnet with a part inside', `href="${MAGNET}"`, { kind: 'torrent' }, { inside: '<span>x</span>' }],
  ['the right button on a magnet', `href="${MAGNET}"`, null, { type: 'auxclick', event: { button: 2 } }],
  ['a magnet without a hash', 'href="magnet:?dn=a"', null],
  ['a magnet with a short hash', 'href="magnet:?xt=urn:btih:abc"', null],
  ['magnets turned off', `href="${MAGNET}"`, null, { local: { interceptMagnets: false } }]
];

const STYLES = {
  'every margin and padding': '* { margin: 13px; padding: 9px; }',
  'large letters everywhere': '* { font-size: 31px; line-height: 3; letter-spacing: 4px; word-spacing: 9px; }',
  'Tailwind': "*,::before,::after{box-sizing:border-box;border:0 solid} button,[type='button']{-webkit-appearance:button;background-color:transparent;background-image:none;padding:0;color:inherit} svg{display:block;vertical-align:middle}",
  'Bootstrap': 'button{border-radius:0;margin:0;font-family:inherit;font-size:inherit;text-transform:none} [type=button]:not(:disabled){cursor:pointer} svg{vertical-align:middle}',
  'big buttons': "button, button[type='button'] { min-width: 300px; min-height: 90px; text-transform: uppercase; border: 5px solid red; background: red; color: yellow; border-radius: 0; box-shadow: none; }",
  'strange boxes': 'div { float: left; display: inline-table; position: relative; width: 50%; background: pink; border: 3px dashed; }',
  'hidden empty parts': 'div:empty, span:empty { display: none; }',
  'signs before everything': 'div::before, span::before, button::before, button::after { content: "»"; display: inline-block; width: 40px; }',
  'coloured words': 'span { color: red; text-decoration: underline; background: yellow; display: block; max-width: 20px; }',
  'large drawings': 'svg { width: 100%; height: auto; fill: red; stroke: none; margin: 20px; transform: rotate(90deg); } path { fill: red; stroke: blue; stroke-width: 20; }',
  'right to left': 'html, body { direction: rtl; text-align: right; }',
  'slow changes': '* { transition: all 9s linear; animation-duration: 9s; }',
  'small root letters': 'html { font-size: 5px; } body { font: italic 700 50px serif; }',
  'names like ours': '.btn, [class*="btn"], [class*="menu"], [class*="close"], [class*="video"] { display: none; opacity: 0; width: 1px; height: 1px; overflow: hidden; }',
  'no pointer': '* { pointer-events: auto; cursor: none; user-select: text; }',
  'filters': 'html > * { filter: blur(6px); opacity: 0.2; mix-blend-mode: difference; }',
  'children of the root': 'html > div { display: none; position: static; transform: scale(3); z-index: 0; clip-path: inset(50%); }',
  'invisible parts': 'button, span, div { visibility: hidden; } body, body * { visibility: visible; }',
  'grids': 'div { display: grid; grid-template-columns: repeat(9, 1fr); gap: 50px; } button { grid-column: span 9; }',
  'dark pages turned over': 'html { color-scheme: dark; background: #000; color: #000; accent-color: red; }'
};

const SKINS = [['dark', 'on'], ['dark', 'off'], ['light', 'on'], ['light', 'off']];

const POPUP = [
  ['port', '', 6801], ['port', 'abc', 6801], ['port', '0', 6801], ['port', '80', 6801], ['port', '-6801', 6801], ['port', '70000', 6801], ['port', '6801.5', 6801],
  ['port', '1024', 1024], ['port', '65535', 65535],
  ['minSizeKB', '', 0], ['minSizeKB', '-5', 0], ['minSizeKB', '1.9', 1], ['minSizeKB', 'x', 0], ['minSizeKB', '512', 512], ['minSizeKB', '0', 0]
];

const PAGES = {
  '/cases.html': () => '<title>Cases</title><style>body{margin:60px 20px}</style><p id="room"></p>',
  '/styles.html': () => '<title>Styles</title><style>body{margin:120px 40px}</style><video id="video" src="/files/movie.mp4" width="480" height="270"></video>'
};

export const casePage = (path) => (PAGES[path] ? `<!doctype html><html><head><meta charset="utf-8"></head><body>${PAGES[path]()}</body></html>` : null);

const LOOK = `(() => {
  const all = [];
  const see = (e, name) => {
    const s = getComputedStyle(e), b = e.getBoundingClientRect();
    all.push([name, Math.round(b.width), Math.round(b.height), s.display, s.visibility, s.color, s.backgroundColor, s.backgroundImage.slice(0, 60), e.tagName === 'path' ? '' : [s.fontSize, s.fontWeight, s.fontStyle].join(' '), e.tagName === 'path' ? s.strokeWidth : [s.lineHeight, s.letterSpacing, s.textTransform, s.textDecorationLine, s.padding, s.margin, s.borderWidth, s.borderRadius, s.float, s.cursor].join(' '), s.stroke, s.fill, s.transform, s.filter, s.opacity, getComputedStyle(e, '::before').content].join(' | '));
  };
  const o = document.querySelector('.multron-video');
  if (!o) return null;
  see(o, 'box');
  see(o.querySelector('.multron-btn'), 'button');
  see(o.querySelector('.multron-btn svg'), 'arrow');
  see(o.querySelector('.multron-btn path'), 'line of the arrow');
  see(o.querySelector('.multron-btn span'), 'words');
  see(o.querySelector('.multron-close'), 'close');
  see(o.querySelector('.multron-menu'), 'menu');
  [...o.querySelectorAll('.multron-chip')].slice(0, 2).forEach((e) => see(e, 'format'));
  [...o.querySelectorAll('.multron-menu button:not(.multron-chip)')].slice(0, 2).forEach((e) => { see(e, 'quality'); [...e.children].forEach((c) => see(c, 'part of a quality')); });
  return all;
})()`;

const contrast = (find) => `(() => {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 1;
  const pen = canvas.getContext('2d', { willReadFrequently: true });
  const paint = (colors) => {
    pen.globalCompositeOperation = 'source-over';
    for (const c of colors) { pen.fillStyle = c; pen.fillRect(0, 0, 1, 1); }
    return [...pen.getImageData(0, 0, 1, 1).data].slice(0, 3);
  };
  const light = (rgb) => {
    const [r, g, b] = rgb.map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const behind = (e) => {
    const layers = [];
    for (let n = e; n && n !== document.documentElement; n = n.parentElement) {
      const s = getComputedStyle(n);
      layers.unshift(s.backgroundColor);
    }
    return layers;
  };
  const worst = (e) => {
    const color = getComputedStyle(e).color;
    return Math.min(...['#fff', '#000'].map((page) => {
      const back = paint([page, ...behind(e)]), front = paint([page, ...behind(e), color]);
      const [a, b] = [light(back), light(front)].sort((x, y) => y - x);
      return Math.round(((a + 0.05) / (b + 0.05)) * 100) / 100;
    }));
  };
  const out = {};
  ${find}
  return out;
})()`;

const BUTTON_TEXTS = `
  const o = document.querySelector('.multron-video');
  const parts = { button: '.multron-btn span', quality: '.multron-menu button:not(.multron-chip) > span', size: '.multron-size:not(.loading)', format: '.multron-chip:not(.on)', 'chosen format': '.multron-chip.on', message: '.multron-menu-status', 'caught title': '.multron-caught-title' };
  for (const [name, where] of Object.entries(parts)) { const e = o.querySelector(where); if (e) out[name] = worst(e); }
  const toast = document.querySelector('.multron-toast');
  if (toast) out['note on the page'] = worst(toast);`;
const PAGE_TEXTS = `
  for (const e of document.querySelectorAll('body *')) {
    const text = [...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join(' ').trim();
    if (!text || !e.getClientRects().length || e.closest('option, script, style')) continue;
    const ratio = worst(e);
    const name = text.slice(0, 40);
    out[name] = Math.min(out[name] ?? 99, ratio);
  }`;

export async function caseTests({ driver, step, bridge, requestsTo, siteUrl, extensionBase, ownPort, fail, count, workerNotes }) {
  const downloads = () => requestsTo('/api/download');
  const openPage = async (path) => {
    const tab = await driver.open(`${siteUrl}${path}`);
    await waitFor('the content script', async () => driver.contentScript(tab).catch(() => false), 15000);
    await sleep(400);
    return tab;
  };
  const popup = await driver.open(`${extensionBase}/popup.html`);
  const setLocal = (values) => driver.eval(popup, `chrome.storage.local.set(${JSON.stringify(values)}).then(() => true)`);
  const scene = async (group, name, fn) => {
    count();
    try {
      await fn();
    } catch (e) {
      fail(`${group}: ${name}`, e.message);
    }
  };

  driver.expect?.(/Failed to launch|unknown url scheme|Not allowed to/);

  await step('links: every kind goes where it belongs', async () => {
    const tab = await openPage('/cases.html');
    await driver.eval(tab, `(window.addEventListener('click', (e) => { window.__left = e.composedPath().some((n) => n.id === 'it'); e.preventDefault(); }), window.addEventListener('auxclick', (e) => { window.__left = true; e.preventDefault(); }), true)`);
    for (const [name, attributes, want, more = {}] of LINKS) {
      await scene('links', name, async () => {
        if (more.local) {
          await setLocal(more.local);
          await sleep(250);
        }
        if (more.answer) bridge.answer = more.answer;
        const before = downloads().length;
        const html = `<a id="it" ${attributes}>${more.inside ?? 'x'}</a>`;
        await driver.eval(tab, `(() => {
          window.__left = null;
          const room = document.getElementById('room');
          room.replaceChildren();
          let home = room;
          if (${!!more.shadow}) home = room.appendChild(document.createElement('div')).attachShadow({ mode: 'open' });
          home.innerHTML = ${JSON.stringify(html)};
          const link = home.querySelector('#it');
          if (${!!more.used}) window.addEventListener('click', (e) => e.preventDefault(), { capture: true, once: true });
          let target = link;
          while (target.firstElementChild) target = target.firstElementChild;
          target.dispatchEvent(new MouseEvent(${JSON.stringify(more.type ?? 'click')}, { bubbles: true, cancelable: true, composed: true, ...${JSON.stringify(more.event ?? {})} }));
          return true;
        })()`, { gesture: true });
        if (want) {
          await waitFor('the app to get it', async () => downloads().length > before, 12000).catch(async (e) => {
            const seen = await driver.eval(tab, '`the browser ${window.__left ? "got" : "did not get"} the click, ${navigator.userActivation?.isActive ? "with" : "without"} a sign of the user, page ${document.visibilityState}`');
            throw new Error(`${e.message}; ${seen}; ${(await workerNotes()).slice(-6).join('; ')}`);
          });
          const sent = downloads().at(-1).body;
          for (const [key, value] of Object.entries(want)) {
            const expected = key === 'url' ? siteUrl + value : value;
            if (sent[key] !== expected) throw new Error(`${key} is ${JSON.stringify(sent[key])} instead of ${JSON.stringify(expected)}`);
          }
        } else {
          await sleep(60);
          if (downloads().length > before) throw new Error(`the app got ${downloads().at(-1).body.url.slice(0, 80)}`);
          if (!more.used && !(await driver.eval(tab, 'window.__left'))) throw new Error('the click was lost: neither the app nor the browser got it');
        }
        if (more.then === 'browser') await sleep(400);
      });
      bridge.answer = null;
      if (more.local) {
        await setLocal({ skipExtensions: '', skipDomains: '', intercept: true, interceptMagnets: true });
        await sleep(250);
      }
      if (!(await driver.eval(tab, `location.pathname`).catch(() => '')).endsWith('/cases.html')) throw new Error(`${name}: the page went away`);
    }
    await driver.close(tab);
  });

  await step('styles of a site never change the button', async () => {
    const tab = await openPage('/styles.html');
    const show = `(async () => {
      const o = document.querySelector('.multron-video');
      if (!o.querySelector('.multron-menu.open')) o.querySelector('.multron-btn').click();
      return true;
    })()`;
    await waitFor('the video button', async () => driver.eval(tab, `!!document.querySelector('.multron-video .multron-btn')`));
    await driver.eval(tab, show);
    let plain = null;
    await waitFor('the menu to stand still', async () => {
      const before = JSON.stringify(plain);
      plain = await driver.eval(tab, LOOK);
      await sleep(700);
      return before === JSON.stringify(plain) && !(await driver.eval(tab, `!!document.querySelector('.multron-video .loading, .multron-video .busy')`));
    }, 20000);
    if (!plain || plain.length < 12) throw new Error(`only ${plain?.length} parts were found`);
    for (const [name, css] of Object.entries(STYLES)) {
      await scene('styles', name, async () => {
        const dress = async (text) => {
          await driver.eval(tab, `(document.getElementById('site')?.remove(), document.head.insertAdjacentHTML('beforeend', '<style id="site"></style>'), document.getElementById('site').textContent = ${JSON.stringify(text)}, true)`);
          await sleep(120);
          return driver.eval(tab, LOOK);
        };
        let now = await dress(css);
        if (JSON.stringify(now) !== JSON.stringify(plain)) {
          plain = await dress('');
          now = await dress(css);
        }
        const other = plain.map((p, i) => [p, now?.[i]]).filter(([a, b]) => a !== b);
        if (other.length) {
          const [a, b] = other[0].map((x) => String(x).split(' | '));
          throw new Error(`${other.length} parts changed, first "${a[0]}": ${a.map((x, i) => (x === b[i] ? '' : `${x} → ${b[i]}`)).filter(Boolean).slice(0, 4).join(', ')}`);
        }
      });
    }
    await driver.close(tab);
  });

  await step('every text can be read in every look', async () => {
    const tab = await openPage('/styles.html');
    await waitFor('the video button', async () => driver.eval(tab, `!!document.querySelector('.multron-video .multron-btn')`));
    await driver.eval(tab, `(document.querySelector('.multron-video .multron-btn').click(), true)`);
    await driver.eval(tab, `(() => {
      const menu = document.querySelector('.multron-video .multron-menu');
      const add = (className, text) => { const e = document.createElement('div'); e.className = className; e.textContent = text; menu.append(e); };
      add('multron-menu-status', 'x');
      add('multron-caught-title', 'x');
      const toast = document.createElement('div');
      toast.className = 'multron-toast';
      toast.textContent = 'x';
      document.documentElement.append(toast);
      return true;
    })()`);
    await sleep(900);
    for (const [theme, glass] of SKINS) {
      await driver.eval(tab, `(document.documentElement.dataset.multronTheme = ${JSON.stringify(theme)}, document.documentElement.dataset.multronGlass = ${JSON.stringify(glass)}, true)`);
      await sleep(350);
      const seen = await driver.eval(tab, contrast(BUTTON_TEXTS));
      if (Object.keys(seen).length < 7) throw new Error(`only ${Object.keys(seen).join(', ')} were found`);
      for (const [part, ratio] of Object.entries(seen)) {
        await scene('contrast', `${part}, ${theme}, glass ${glass}`, async () => {
          if (ratio < 4.5) throw new Error(`only ${ratio} to 1`);
        });
      }
    }
    await driver.close(tab);
  });

  await step('every text of the popup can be read in every look', async () => {
    for (const [theme, glass] of SKINS) {
      await setLocal({ themeMode: theme, overlayStyle: glass === 'on' ? 'glass' : 'solid' });
      await sleep(400);
      for (const view of ['main', 'settings']) {
        const look = await driver.eval(popup, `(async () => {
          const was = document.body.dataset.view;
          document.body.dataset.view = ${JSON.stringify(view)};
          await new Promise((r) => setTimeout(r, 450));
          const seen = ${contrast(PAGE_TEXTS)};
          document.body.dataset.view = was;
          return seen;
        })()`);
        if (Object.keys(look).length < 5) throw new Error(`${view}: only ${Object.keys(look).join(', ')} were found`);
        await scene('popup contrast', `${view}, ${theme}, glass ${glass}`, async () => {
          const weak = Object.entries(look).filter(([, ratio]) => ratio < 4.5);
          if (weak.length) throw new Error(weak.map(([name, ratio]) => `"${name}" ${ratio}`).join(', '));
        });
      }
    }
    await setLocal({ themeMode: 'multron', overlayStyle: 'glass' });
  });

  await step('the popup keeps only sensible values', async () => {
    const own = await driver.eval(popup, `chrome.storage.local.get({ port: null }).then((s) => s.port)`);
    for (const [field, typed, wanted] of POPUP) {
      const want = wanted === 6801 ? ownPort : wanted;
      await scene('popup', `${field} "${typed}"`, async () => {
        const got = await driver.eval(popup, `(async () => {
          const e = document.getElementById(${JSON.stringify(field)});
          e.value = ${JSON.stringify(typed)};
          e.dispatchEvent(new Event('change', { bubbles: true }));
          await new Promise((r) => setTimeout(r, 80));
          return { shown: Number(e.value), kept: (await chrome.storage.local.get(${JSON.stringify(field)}))[${JSON.stringify(field)}] };
        })()`);
        if (got.shown !== want || got.kept !== want) throw new Error(`${JSON.stringify(got)} instead of ${want}`);
      });
    }
    await driver.eval(popup, own === null ? `chrome.storage.local.remove('port').then(() => true)` : `chrome.storage.local.set({ port: ${own} }).then(() => true)`);
    await driver.eval(popup, `chrome.runtime.sendMessage({ type: 'ping', force: true }).then(() => true)`);
  });

  await step('the keyboard and Escape work on the button', async () => {
    const tab = await openPage('/styles.html');
    await waitFor('the video button', async () => driver.eval(tab, `!!document.querySelector('.multron-video .multron-btn')`));
    const state = `(() => { const o = document.querySelector('.multron-video'); return { open: !!o.querySelector('.multron-menu.open'), told: o.querySelector('.multron-btn').getAttribute('aria-expanded') }; })()`;
    const act = async (name, code, open) => scene('keyboard', name, async () => {
      await driver.eval(tab, `(${code}, true)`);
      await sleep(120);
      const got = await driver.eval(tab, state);
      if (got.open !== open || got.told !== String(open)) throw new Error(JSON.stringify(got));
    });
    const button = `document.querySelector('.multron-video .multron-btn')`;
    const key = (k) => `document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)}, bubbles: true }))`;
    await act('a click opens the menu', `${button}.click()`, true);
    await act('another key leaves it open', key('a'), true);
    await act('Escape closes it', key('Escape'), false);
    await act('it opens again', `${button}.click()`, true);
    await act('a second click closes it', `${button}.click()`, false);
    await act('and once more', `${button}.click()`, true);
    await act('a click on the page closes it', `document.body.click()`, false);
    await scene('keyboard', 'the button and every choice can take the focus', async () => {
      await driver.eval(tab, `(${button}.click(), true)`);
      const missed = await driver.eval(tab, `[${button}, ...document.querySelectorAll('.multron-video .multron-menu button')].filter((b) => { if (b.hidden) return false; b.focus(); return document.activeElement !== b; }).map((b) => b.textContent)`);
      if (missed.length) throw new Error(missed.join(', '));
    });
    await driver.close(tab);
  });

  await driver.close(popup);
}
