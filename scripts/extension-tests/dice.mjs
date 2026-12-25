import { sleep, waitFor } from '../browser-drivers.mjs';

const FILES = 'zip rar 7z tar gz tgz bz2 xz zst iso img exe msi msix appx dmg pkg deb rpm apk appimage flatpak bin jar torrent mp4 mkv avi mov wmv webm m4v flv mp3 flac wav m4a aac ogg opus wma cab vhd vhdx ova epub mobi'.split(' ');
const PAGES = ['html', 'php', 'aspx', 'pdf', 'txt', 'jpg', 'png', 'css', 'json', 'zipx', 'tar_', 'isoo', '7', ''];
const NAMES = ['file', 'my file', 'a.b.c', 'Übung', 'файл', '文件', 'a%20b', 'a+b', "it's", 'x&y', '(1)', '[2]', '~', '-', 'a,b;c', '100%', '%E0%A4%A', '..hidden', 'e\u0301', '🎬'];
const FOLDERS = ['/files/', '/files/a/../', '/files//', '/files/a.zip/', '/files/%20/', 'files/', './files/', '/files/%2e/', '//HOST/files/', 'HTTP://HOST/files/'];
const TAILS = ['', '', '', '?v=1', '?a=b.html', '?x=/y.zip', '#top', '#a.html', '?q=1#b.zip', '?', '#'];
const KEYS = [{}, {}, {}, {}, {}, { ctrlKey: true }, { shiftKey: true }, { altKey: true }, { metaKey: true }];
const INSIDE = ['x', '', '<b>x</b>', '<span><i><b>x</b></i></span>', '<img alt="" width="9" height="9">', '<svg width="9" height="9"><path d="M0 0h9v9z"/></svg>', '\n  text  \n'];
const HOMES = ['plain', 'plain', 'plain', 'shadow', 'two shadows', 'svg', 'old svg', 'map', 'deep'];
const BASES = ['', '', '/other/folder/page.html', 'http://127.0.0.1:1/x/'];
const SKIPS = ['', '', 'zip', '*.zip', '.ZIP', 'zip, rar 7z', 'iso;img', 'html', 'exe\nmsi', '  mp4  ,, *.mkv '];
const SITES = ['', '', '', 'example.org', 'http://example.org/', 'local', 'localhost.example.org', 'localhost'];

export function dice(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), a | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return { chance: (p) => next() < p, pick: (list) => list[Math.floor(next() * list.length)], number: (n) => Math.floor(next() * n) };
}

const escape = (text) => text.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');
const decoded = (path) => {
  try {
    return decodeURIComponent(path);
  } catch {
    return path;
  }
};
const endingOf = (name) => /\.([^./]+)$/.exec(name)?.[1].toLowerCase() ?? '';
const typesOf = (list) => list.split(/[\s,;]+/).map((w) => w.replace(/^\*?\./, '').toLowerCase()).filter(Boolean);

function magnet(d, id) {
  const hash = (id + 1).toString(16).padStart(8, '0').repeat(5);
  const good = d.chance(0.8);
  const xt = good ? d.pick([`xt=urn:btih:${hash}`, `xt=urn:btih:${hash.toUpperCase()}`, `xt=urn:btmh:1220${hash}${hash.slice(0, 24)}`]) : d.pick([`xt=urn:btih:${hash.slice(0, 12)}`, 'xl=5', `xt=urn:sha1:${hash.slice(0, 32)}`]);
  const name = d.pick([null, 'My+File', '%D0%9F.iso', 'a%26b', '%E0%A4%A', '%3Cb%3E']);
  const rest = [xt, name === null ? null : `dn=${name}`, d.chance(0.5) ? `tr=udp%3A%2F%2Ftracker.example.org%3A80&tr=https%3A%2F%2Ft.example%2Fa` : null, `n=${id}`].filter(Boolean);
  if (d.chance(0.5)) rest.reverse();
  const href = `${d.pick(['magnet', 'MAGNET', 'Magnet'])}:?${rest.join('&')}`;
  const middle = d.chance(0.2);
  const right = !middle && d.chance(0.1);
  return {
    href: d.pick(['', '', '', ' ', '\n']) + href,
    type: middle || right ? 'auxclick' : 'click',
    event: { button: middle ? 1 : right ? 2 : 0 },
    want: good && !right ? { url: href, kind: 'torrent', title: new URLSearchParams(href.slice(href.indexOf('?') + 1)).get('dn') || null } : null
  };
}

function file(d, id, base, rules) {
  const ending = d.chance(0.65) ? d.pick(FILES) : d.pick(PAGES);
  const cased = d.pick([ending, ending, ending.toUpperCase(), ending.slice(0, 1).toUpperCase() + ending.slice(1)]);
  const closing = d.pick(['', '', '', '', '', '', '/', '%20', ';v=1']);
  const dot = d.chance(0.1) ? '%2E' : '.';
  const folder = d.pick(FOLDERS).replace('HOST', new URL(base).host);
  const href = `${folder}q${id}q${d.pick(NAMES)}${cased ? dot + cased : ''}${closing}${d.pick(TAILS)}`;
  const written = d.pick(['', '', '', ' ', '\n']) + href + d.pick(['', '', ' ', '\t']);
  const given = d.chance(0.25) ? d.pick(['', 'report.csv', 'a.torrent', 'x.zip', 'Имя.iso', '../../evil.exe', '.htaccess', 'a "b".7z']) : null;
  const event = { button: 0, ...d.pick(KEYS) };
  const url = new URL(href, base);
  const path = decoded(url.pathname);
  const type = endingOf(given || path);
  const plain = !event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey;
  const isFile = given !== null || FILES.includes(endingOf(path));
  const taken = plain && isFile && !rules.site && !rules.types.includes(type);
  return { href: written, given, type: 'click', event, want: taken ? { url: url.href, kind: type === 'torrent' ? 'torrent' : 'auto', filename: given || null } : null };
}

const PAGE_SIDE = `(() => {
window.__press = (list, base) => {
  document.querySelector('base')?.remove();
  if (base) document.head.appendChild(document.createElement('base')).href = base;
  window.__got = [];
  const room = document.getElementById('room');
  room.replaceChildren();
  for (const one of list) {
    let home = room.appendChild(document.createElement(/svg|map/.test(one.home) ? 'p' : 'div'));
    if (one.home === 'shadow') home = home.attachShadow({ mode: 'open' });
    if (one.home === 'two shadows') home = home.attachShadow({ mode: 'open' }).appendChild(document.createElement('div')).attachShadow({ mode: 'open' });
    if (one.home === 'deep') for (let i = 0; i < 60; i++) home = home.appendChild(document.createElement('div'));
    home.innerHTML = /svg/.test(one.home) ? '<svg width="20" height="20">' + one.html + '</svg>' : one.html;
    let target = home.querySelector('[data-it]');
    while (target.firstElementChild) target = target.firstElementChild;
    window.__now = one.id;
    target.dispatchEvent(new MouseEvent(one.type, { bubbles: true, cancelable: true, composed: true, ...one.event }));
  }
  return true;
};
for (const type of ['click', 'auxclick']) window.addEventListener(type, (e) => { window.__got.push(window.__now); e.preventDefault(); });
return true;
})()`;

export async function diceTests({ driver, step, requestsTo, siteUrl, extensionBase, fail, count, amount, seed }) {
  await step(`dice: ${amount} random links go where they belong (seed ${seed})`, async () => {
    const d = dice(seed);
    const popup = await driver.open(`${extensionBase}/popup.html`);
    const tab = await driver.open(`${siteUrl}/cases.html`);
    await waitFor('the content script', async () => driver.contentScript(tab).catch(() => false), 15000);
    await sleep(400);
    await driver.eval(tab, PAGE_SIDE);
    let wrong = 0;
    let rules = null;
    const complain = (one, message) => {
      wrong++;
      if (wrong <= 12) fail('dice', `${message}: ${JSON.stringify({ html: one.html, home: one.home, type: one.type, event: one.event, skips: rules.asked, base: rules.base }).slice(0, 420)}`);
    };
    for (let from = 0; from < amount; from += 40) {
      if (from % 400 === 0) {
        const asked = { skipExtensions: d.pick(SKIPS), skipDomains: d.pick(SITES) };
        const base = d.pick(BASES);
        rules = { asked, base, address: new URL(base, `${siteUrl}/cases.html`).href, types: typesOf(asked.skipExtensions), site: asked.skipDomains === 'localhost' };
        await driver.eval(popup, `chrome.storage.local.set(${JSON.stringify(asked)}).then(() => true)`);
        await sleep(300);
      }
      const list = Array.from({ length: Math.min(40, amount - from) }, (_, i) => {
        const id = seed * 1000000 + from + i;
        const isMagnet = d.chance(0.25);
        const one = isMagnet ? magnet(d, id) : file(d, id, rules.address, rules);
        const home = d.pick(isMagnet ? HOMES.filter((h) => h !== 'old svg') : HOMES);
        const inside = /svg/.test(home) ? '<path d="M0 0h20v20z"/>' : d.pick(INSIDE);
        const tag = home === 'map' ? 'area' : 'a';
        const more = `${one.given == null ? '' : ` download="${escape(one.given)}"`}${d.chance(0.2) ? ' target="_blank" rel="noopener"' : ''}`;
        return { ...one, id, home, html: `<${tag} data-it ${home === 'old svg' ? 'xlink:href' : 'href'}="${escape(one.href)}"${more}>${tag === 'a' ? `${inside}</a>` : ''}` };
      });
      const before = requestsTo('/api/download').length;
      const wanted = list.filter((one) => one.want).length;
      await driver.eval(tab, `__press(${JSON.stringify(list.map(({ id, home, html, type, event }) => ({ id, home, html, type, event })))}, ${JSON.stringify(rules.base)})`, { gesture: true });
      const sent = () => requestsTo('/api/download').slice(before).map((r) => r.body);
      await waitFor('the links to arrive', async () => sent().length >= wanted, 6000).catch(() => {});
      await sleep(60);
      const left = new Set(await driver.eval(tab, 'window.__got'));
      const got = sent();
      for (const one of list) {
        count();
        const mark = one.type === 'auxclick' || /^\s*magnet:/i.test(one.href) ? new RegExp(`[?&]n=${one.id}(&|$)`) : new RegExp(`q${one.id}q`);
        const mine = got.filter((b) => mark.test(b.url));
        if (!one.want) {
          if (mine.length) complain(one, 'the app got a link that belongs to the browser');
          else if (!left.has(one.id)) complain(one, 'the click was lost');
          continue;
        }
        if (mine.length !== 1) {
          complain(one, `the app got the link ${mine.length} times`);
          continue;
        }
        const [b] = mine;
        if (left.has(one.id)) complain(one, 'the browser got the click too');
        if (b.url !== one.want.url) complain(one, `the address became ${b.url.slice(0, 120)} instead of ${one.want.url.slice(0, 120)}`);
        if (b.kind !== one.want.kind) complain(one, `the kind is ${b.kind} instead of ${one.want.kind}`);
        if ('filename' in one.want && (b.filename ?? null) !== one.want.filename) complain(one, `the name is ${JSON.stringify(b.filename)} instead of ${JSON.stringify(one.want.filename)}`);
        if (one.want.title && b.pageTitle !== one.want.title) complain(one, `the title is ${JSON.stringify(b.pageTitle)} instead of ${JSON.stringify(one.want.title)}`);
      }
      const strangers = got.length - list.reduce((n, one) => n + (one.want ? 1 : 0), 0);
      if (strangers > 0) fail('dice', `${strangers} request(s) more than expected`);
      if (wrong > 40) break;
    }
    await driver.eval(popup, `chrome.storage.local.set({ skipExtensions: '', skipDomains: '' }).then(() => true)`);
    await driver.close(tab);
    await driver.close(popup);
    if (wrong) throw new Error(`${wrong} link(s) went wrong`);
  });
}
