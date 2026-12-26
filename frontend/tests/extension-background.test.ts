import assert from 'node:assert/strict';
import fs from 'node:fs';
import { describe, test } from 'node:test';
import { PING, world, type Options } from './extension-world.ts';

const FILE = 'https://files.example.org/setup.zip';
const MAGNET = 'magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=test';
const down = () => ({ fail: true });
const says = (answer: { status?: number; data?: any }) => (path: string) => (path === 'download' || path === 'batch' ? answer : undefined);

describe('a download that the browser started', () => {
  const cases: [string, Options, Record<string, any>, 'app' | 'browser'][] = [
    ['goes to the app', {}, { url: FILE }, 'app'],
    ['stays when taking over is turned off', { local: { intercept: false } }, { url: FILE }, 'browser'],
    ['a torrent still goes over then', { local: { intercept: false } }, { url: FILE, filename: 'linux.torrent' }, 'app'],
    ['a torrent stays when both are turned off', { local: { intercept: false, interceptMagnets: false } }, { url: FILE, filename: 'linux.torrent' }, 'browser'],
    ['stays when the file is smaller than the limit', { local: { minSizeKB: 100 } }, { url: FILE, totalBytes: 99 * 1024 }, 'browser'],
    ['goes over when it is exactly as large as the limit', { local: { minSizeKB: 100 } }, { url: FILE, totalBytes: 100 * 1024 }, 'app'],
    ['goes over when its size is unknown', { local: { minSizeKB: 100 } }, { url: FILE, totalBytes: -1 }, 'app'],
    ['a small torrent file goes over in spite of the limit', { local: { minSizeKB: 100 } }, { url: FILE, filename: 'a.torrent', totalBytes: 900 }, 'app'],
    ['stays on a skipped site', { local: { skipDomains: 'example.org' } }, { url: FILE }, 'browser'],
    ['stays on a skipped site written with www', { local: { skipDomains: 'www.example.org' } }, { url: 'https://www.example.org/a.zip' }, 'browser'],
    ['stays on a skipped site written as an address', { local: { skipDomains: 'https://example.org/downloads' } }, { url: FILE }, 'browser'],
    ['goes over from a site that only ends alike', { local: { skipDomains: 'ample.org' } }, { url: FILE }, 'app'],
    ['stays for a skipped type', { local: { skipExtensions: 'pdf zip' } }, { url: FILE }, 'browser'],
    ['stays for a skipped type written as *.zip', { local: { skipExtensions: '*.ZIP; *.pdf' } }, { url: FILE }, 'browser'],
    ['the type comes from the name the server gave', { local: { skipExtensions: 'pdf' } }, { url: 'https://files.example.org/get?id=1', filename: 'C:\\Users\\me\\Downloads\\bill.PDF' }, 'browser'],
    ['stays when the app is closed', { app: down }, { url: FILE }, 'browser'],
    ['stays when the app refuses the link', { app: says({ data: { ok: false, browser: true } }) }, { url: FILE }, 'browser'],
    ['stays when the app answers with an error', { app: says({ status: 500, data: { error: 'no' } }) }, { url: FILE }, 'browser'],
    ['stays when the app no longer knows this browser', { app: says({ status: 401 }) }, { url: FILE }, 'browser'],
    ['a video of the app itself is never taken', {}, { url: 'http://127.0.0.1:6801/play/abc/film.mkv' }, 'browser'],
    ['a picture made by the page stays', {}, { url: 'blob:https://example.org/1-2-3' }, 'browser'],
    ['the end of a redirect counts, not its start', { local: { skipDomains: 'example.org' } }, { url: 'https://short.example.net/x', finalUrl: FILE }, 'browser']
  ];
  for (const firefox of [false, true]) {
    for (const [name, options, item, where] of cases) {
      if (firefox && item.url.startsWith('blob:')) continue;
      test(`${firefox ? 'Firefox' : 'Chrome'}: ${name}`, async () => {
        const w = world({ ...options, firefox });
        assert.equal(await w.download(item), where);
        assert.equal(w.to('download').length > 0 && where === 'app', where === 'app');
      });
    }
  }

  test('Firefox tells the size of a file a moment later', async () => {
    for (const [sizeLater, where] of [[99 * 1024, 'browser'], [100 * 1024, 'app']] as const) {
      const w = world({ firefox: true, sizeLater, local: { minSizeKB: 100 } });
      assert.equal(await w.download({ url: FILE, totalBytes: -1 }), where);
    }
  });

  test('the limit set in the app counts too, and the larger one wins', async () => {
    const app = (path: string) => (path === 'ping' ? { data: { ...PING, minSizeKB: 100 } } : undefined);
    for (const [minSizeKB, kb, where] of [[0, 99, 'browser'], [0, 100, 'app'], [200, 199, 'browser'], [50, 99, 'browser']] as const) {
      const w = world({ app, local: { minSizeKB } });
      await w.ask({ type: 'ping', force: true });
      await w.until('the limit of the app', () => w.local.content.appMinSizeKB === 100);
      assert.equal(await w.download({ url: FILE, totalBytes: kb * 1024 }), where, `${minSizeKB} ${kb}`);
      assert.equal(w.local.content.minSizeKB, minSizeKB);
    }
  });

  test('a clicked link is asked for its size first, but only with a limit', async () => {
    const asked: any[] = [];
    const web = (size: number) => (url: string, options: any) => (asked.push({ url, ...options }), { size });
    const click = (w: any, payload = {}, tab = {}) => w.ask({ type: 'link-download', payload: { url: FILE, kind: 'auto', ...payload } }, { tab: { id: 1, ...tab } });
    assert.equal(await click(world({ web: web(9) })), true);
    assert.equal(asked.length, 0);
    const local = { minSizeKB: 100 };
    const small = world({ local, web: web(99 * 1024) });
    assert.equal(await click(small), 'navigate');
    assert.equal(small.to('download').length, 0);
    assert.deepEqual([asked[0].url, asked[0].method, asked[0].credentials], [FILE, 'HEAD', 'include']);
    assert.equal(await click(small, {}, { incognito: true }), 'navigate');
    assert.equal(asked[1].credentials, 'omit');
    assert.equal(await click(small, { kind: 'torrent' }), true);
    assert.equal(await click(world({ local, web: web(100 * 1024) })), true);
    assert.equal(await click(world({ local, web: () => ({ status: 405, size: 5 }) })), true);
    assert.equal(await click(world({ local })), true);
  });

  test('nothing is asked twice and the request says where it came from', async () => {
    const w = world({ cookies: [{ url: FILE, name: 'login' }] });
    await w.download({ url: FILE, filename: '/home/me/setup.zip', referrer: 'https://example.org/page', totalBytes: 5000 });
    const [sent, ...more] = w.to('download');
    assert.equal(more.length, 0);
    assert.deepEqual([sent.url, sent.kind, sent.filename, sent.referrer, sent.total, sent.browserFallback], [FILE, 'auto', 'setup.zip', 'https://example.org/page', 5000, true]);
    assert.deepEqual(sent.cookies.map((c: any) => c.name), ['login']);
    assert.match(sent.requestId, /^[0-9a-f-]{36}$/);
  });

  test('a file from a sent form stays in the browser', async () => {
    const w = world();
    w.on.request.fire({ method: 'POST', url: 'https://bank.example/export' });
    assert.equal(await w.download({ url: 'https://bank.example/export', filename: 'list.csv' }), 'browser');
    w.on.request.fire({ method: 'GET', url: 'https://bank.example/export' });
    assert.equal(await w.download({ url: 'https://bank.example/export', filename: 'list.csv' }), 'app');
  });

  test('a sent form is still known after the extension slept', async () => {
    const w = world({ session: { formPosts: ['https://bank.example/export'] } });
    assert.equal(await w.download({ url: 'https://bank.example/export' }), 'browser');
  });

  test('only the last thirty forms are kept', async () => {
    const w = world();
    for (let i = 0; i < 90; i++) w.on.request.fire({ method: 'POST', url: `https://a.example/${i}` });
    await w.settle();
    assert.equal(w.session.content.formPosts.length, 30);
    assert.equal(w.session.content.formPosts.at(-1), 'https://a.example/89');
  });

  test('a busy server gets the browser out of the way first', async () => {
    let asked = 0;
    const w = world({ app: (path) => (path === 'download' ? { data: ++asked === 1 ? { ok: false, browser: true, busy: true } : { ok: true } } : undefined) });
    assert.equal(await w.download({ url: FILE }), 'app');
    await w.until('the second question', () => asked === 2);
    assert.ok(!w.browser.some((b) => b.did.startsWith('download')));
  });

  test('a server that stays busy leaves the file to the browser', async () => {
    const w = world({ app: says({ data: { ok: false, browser: true, busy: true } }) });
    await w.download({ url: FILE });
    await w.until('the browser to download it', () => w.browser.some((b) => b.did === `download ${FILE}`));
    const asked = w.to('download').length;
    assert.equal(await w.download({ url: FILE }), 'browser');
    assert.equal(w.to('download').length, asked, 'it went back to the app in a circle');
  });

  for (const [name, from] of [['a private window', { incognito: true }], ['a Firefox container', { cookieStoreId: 'firefox-container-2' }]] as const) {
    test(`a busy server never moves a file out of ${name}`, async () => {
      const w = world({ app: says({ data: { ok: false, browser: true, busy: true } }), stores: [{ id: '0', tabIds: [] }, { id: '1', tabIds: [] }] });
      assert.equal(await w.download({ url: FILE, ...from }), 'browser');
      assert.ok(!w.browser.some((b) => b.did.startsWith('download')));
    });
  }

  test('twenty at the same time each get their own answer', async () => {
    const w = world({ app: (path, body) => (path === 'download' ? { wait: Math.random() * 900, data: body.url.endsWith('5.zip') ? { ok: false, browser: true } : { ok: true } } : undefined) });
    const got = await Promise.all(Array.from({ length: 20 }, (_, i) => w.download({ url: `https://a.example/${i}.zip` })));
    assert.deepEqual(got, Array.from({ length: 20 }, (_, i) => (String(i).endsWith('5') ? 'browser' : 'app')));
    assert.equal(new Set(w.to('download').map((r) => r.requestId)).size, 20);
  });
});

describe('the way to the app', () => {
  test('a connection that breaks five times is used again with the same id', async () => {
    let tries = 0;
    const w = world({ app: (path) => (path === 'download' && ++tries < 6 ? { fail: true } : undefined) });
    assert.equal(await w.download({ url: FILE }), 'app');
    const ids = w.to('download').map((r) => r.requestId);
    assert.equal(ids.length, 6);
    assert.equal(new Set(ids).size, 1);
  });

  test('a connection that stays broken gives up and says so', async () => {
    const w = world({ app: (path) => (path === 'download' ? { fail: true } : undefined) });
    assert.equal(await w.download({ url: FILE }), 'browser');
    assert.equal(w.to('download').length, 6);
    assert.equal(w.said.length, 1);
  });

  test('one lost question does not make the app look closed', async () => {
    let pings = 0;
    const w = world({ app: (path) => (path === 'ping' && ++pings % 2 ? { fail: true } : undefined) });
    assert.equal(await w.download({ url: FILE }), 'app');
  });

  for (const lost of [2, 3]) {
    test(`${lost} lost questions in a row do not make the app look closed`, async () => {
      let pings = 0;
      const w = world({ app: (path) => (path === 'ping' && ++pings <= lost ? { fail: true } : undefined) });
      assert.equal(await w.download({ url: FILE }), 'app');
      assert.equal(w.to('download').length, 1);
    });
  }

  test('a browser that holds all requests for three seconds does not make the app look closed', async () => {
    let pings = 0;
    const w = world({ app: (path) => (path === 'ping' && ++pings > 1 && pings < 4 ? { data: PING, wait: 3000 } : undefined) });
    assert.equal(await w.download({ url: FILE }), 'app');
    assert.equal(w.to('download').length, 1);
  });

  test('a request that breaks off after a while is asked once more when the app was there', async () => {
    let pings = 0;
    const w = world({ app: (path) => (path === 'ping' && ++pings === 2 ? { fail: true, wait: 1200 } : undefined) });
    await w.ask({ type: 'ping', force: true });
    assert.equal(await w.download({ url: FILE }), 'app');
  });

  test('a closed app is not asked again and again before it is started', async () => {
    let pings = 0;
    let starts = 0;
    const w = world({
      app: (path) => (path === 'ping' && !starts ? (pings++, { fail: true, wait: 2000 }) : undefined),
      native: () => (starts++, { ok: true })
    });
    assert.equal(await w.download({ url: FILE }), 'app');
    assert.ok(pings <= 2, `${pings} questions`);
    assert.equal(starts, 1);
  });

  test('sizes are asked again when the connection breaks', async () => {
    let asked = 0;
    const w = world({ app: (path) => (path === 'sizes' ? (++asked < 3 ? { fail: true } : { data: { sizes: { best: { size: 5, exact: true } } } }) : undefined) });
    const got = await w.ask({ type: 'sizes', url: FILE }, { tab: { id: 1, url: FILE } });
    assert.equal(got.sizes.best.size, 5);
    assert.equal(asked, 3);
  });

  test('a network that changes all the time loses and doubles nothing', async () => {
    let n = 0;
    const taken = new Set<string>();
    const w = world({
      app: (path, body) => {
        const lost = (n = (n * 7 + 3) % 11) < 5;
        if (path !== 'download') return lost ? { fail: true } : undefined;
        if (n % 2) taken.add(body.requestId);
        return lost ? { fail: true } : (taken.add(body.requestId), { data: { ok: true } });
      }
    });
    const got: string[] = [];
    for (let i = 0; i < 12; i++) got.push(await w.download({ url: `https://a.example/${i}.zip` }));
    assert.deepEqual(got, Array(12).fill('app'));
    assert.equal(taken.size, 12);
  });

  test('a closed app is started once for many downloads', async () => {
    let running = false;
    let starts = 0;
    const w = world({
      app: (path) => (path === 'ping' && !running ? { fail: true } : undefined),
      native: () => {
        starts++;
        setTimeout(() => (running = true), 40);
        return { ok: true };
      }
    });
    const got = await Promise.all([1, 2, 3, 4].map((i) => w.download({ url: `https://a.example/${i}.zip` })));
    assert.deepEqual(got, ['app', 'app', 'app', 'app']);
    assert.equal(starts, 1);
  });

  test('an app that is not installed leads to the download page, but not again and again', async () => {
    const w = world({ app: down, native: () => Promise.reject(new Error('Specified native messaging host not found.')) });
    for (let i = 0; i < 3; i++) assert.equal(await w.ask({ type: 'download', payload: { url: MAGNET, kind: 'torrent' } }), false);
    assert.equal(w.opened.length, 1);
    assert.match(w.opened[0], /#install$/);
  });

  test('a Turkish browser gets the Turkish download page', async () => {
    const w = world({ app: down, language: 'tr-TR', native: () => Promise.reject(new Error('No such native application')) });
    await w.ask({ type: 'get-app' });
    assert.match(w.opened[0], /README\.tr\.md/);
  });

  test('an app that cannot be started from the browser is not called missing', async () => {
    const w = world({ app: down, local: { canStart: false }, native: () => Promise.reject(new Error('Specified native messaging host not found.')) });
    assert.deepEqual({ ...(await w.ask({ type: 'app-state' })) }, { installed: null });
    await w.ask({ type: 'download', payload: { url: MAGNET } });
    assert.equal(w.opened.length, 0);
    assert.equal(w.said.length, 1);
  });

  test('an unknown browser asks to connect and waits for the yes', async () => {
    let paired = false;
    const w = world({ app: (path) => (path === 'ping' ? { data: { ...PING, paired } } : path === 'pair' ? { data: {} } : undefined) });
    setTimeout(() => (paired = true), 150);
    assert.equal(await w.download({ url: FILE }), 'app');
    assert.ok(w.to('pair').length > 0);
    assert.equal(w.said.length, 1);
  });

  test('without the yes the file stays in the browser', async () => {
    const w = world({ app: (path) => (path === 'ping' ? { data: { ...PING, paired: false } } : { data: {} }) });
    assert.equal(await w.download({ url: FILE }), 'browser');
    assert.equal(w.to('download').length, 0);
  });

  for (const [info, text] of [[null, '!'], [{ ...PING, paired: false }, '?'], [PING, '']] as const) {
    test(`the icon shows "${text}" when the app is ${!info ? 'closed' : info.paired ? 'connected' : 'not connected'}`, async () => {
      const w = world({ app: (path) => (path === 'ping' ? (info ? { data: info } : { fail: true }) : { data: {} }) });
      w.badge.text = 'x';
      await w.ask({ type: 'ping', force: true });
      await w.until('the icon', () => w.badge.text !== 'x' || text === 'x');
      assert.equal(w.badge.text, text);
    });
  }

  test('a newer app makes the extension reload once, not for ever', async () => {
    const newer = { app: (path: string) => (path === 'ping' ? { data: { ...PING, version: '1.5.0' } } : undefined) };
    const w = world(newer);
    await w.until('the reload', () => w.opened.includes('reload'));
    const again = world({ ...newer, local: w.local.content });
    await again.settle(60);
    assert.ok(!again.opened.includes('reload'));
  });

  test('removing the app removes the extension', async () => {
    const w = world({ app: (path) => (path === 'ping' ? { data: { ...PING, uninstall: true } } : undefined) });
    await w.until('it to go', () => w.opened.includes('uninstall'));
  });

  for (const [name, data] of Object.entries({ text: 'hello', number: 7, list: [], nothing: null, 'wrong types': { version: {}, theme: 5, appearance: 'x', language: 9, extensionBuild: [], paired: 'yes' } })) {
    test(`an answer that is nonsense (${name}) breaks nothing`, async () => {
      const w = world({ app: (path) => (path === 'ping' ? { data } : undefined) });
      await w.settle();
      assert.ok(['app', 'browser'].includes(await w.download({ url: FILE })));
      assert.notEqual(await w.ask({ type: 'settings' }), undefined);
    });
  }
});

describe('logins', () => {
  const stores = [{ id: '0', tabIds: [1] }, { id: '1', tabIds: [7] }];
  const cookies = [{ url: FILE, name: 'normal' }, { url: FILE, name: 'private', store: '1' }, { url: FILE, name: 'work', store: 'firefox-container-2' }, { url: 'https://other.example/', name: 'other' }];
  const cases: [string, any, string[]][] = [
    ['a normal tab uses its own', { id: 1 }, ['normal']],
    ['a private window uses its own', { id: 7, incognito: true }, ['private']],
    ['a private tab opened later still uses the private ones', { id: 8, incognito: true }, ['private']],
    ['a Firefox container uses its own', { id: 3, cookieStoreId: 'firefox-container-2' }, ['work']]
  ];
  for (const [name, tab, want] of cases) {
    test(name, async () => {
      const w = world({ stores, cookies });
      await w.ask({ type: 'download', payload: { url: FILE } }, { tab: { url: 'https://files.example.org/', ...tab } });
      assert.deepEqual(w.to('download')[0].cookies.map((c: any) => c.name), want);
    });
    test(`${name}, also from the popup`, async () => {
      const w = world({ stores, cookies });
      await w.ask({ type: 'download', payload: { url: FILE }, tab });
      assert.deepEqual(w.to('download')[0].cookies.map((c: any) => c.name), want);
    });
  }

  test('no login at all when the private one cannot be found', async () => {
    const w = world({ cookies });
    await w.ask({ type: 'download', payload: { url: FILE } }, { tab: { id: 9, incognito: true } });
    assert.deepEqual(w.to('download')[0].cookies, []);
  });

  test('none are sent when the setting is off', async () => {
    const w = world({ cookies, local: { sendCookies: false } });
    await w.ask({ type: 'download', payload: { url: FILE } });
    assert.deepEqual(w.to('download')[0].cookies, []);
  });

  test('a magnet never carries any, not even those of the page', async () => {
    const w = world({ cookies });
    await w.ask({ type: 'download', payload: { url: MAGNET, kind: 'torrent', referrer: FILE } });
    assert.deepEqual(w.to('download')[0].cookies, []);
  });

  test('a file on another site gets no login of a third one', async () => {
    const w = world({ cookies });
    await w.ask({ type: 'download', payload: { url: FILE, referrer: 'https://page.example/' } });
    assert.ok(!w.to('download')[0].cookies.some((c: any) => c.name === 'other'));
  });

  test('a link in a private window is left to that window when the app is closed', async () => {
    const w = world({ app: down });
    assert.equal(await w.ask({ type: 'link-download', payload: { url: FILE } }, { tab: { id: 7, incognito: true } }), 'navigate');
    assert.ok(!w.browser.some((b) => b.did.startsWith('download')));
    assert.equal(await w.ask({ type: 'link-download', payload: { url: FILE } }, { tab: { id: 1 } }), 'browser');
    assert.ok(w.browser.some((b) => b.did === `download ${FILE}`));
  });

  test('YouTube is asked without the login for a private window', async () => {
    const asked: string[] = [];
    const web = (_: string, init: any) => (asked.push(init.credentials), { text: '' });
    const url = 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
    await world({ web }).ask({ type: 'page-sizes', url }, { tab: { id: 7, incognito: true } });
    await world({ web }).ask({ type: 'page-sizes', url }, { tab: { id: 1 } });
    assert.deepEqual(asked, ['omit', 'include']);
  });

  test('sizes are first asked without a login, and with one only when that failed', async () => {
    const w = world({ cookies, app: (path, body) => (path === 'sizes' ? (body.cookies ? { data: { sizes: { best: { size: 9 } } } } : { status: 502, data: { error: 'ERROR: Sign in' } }) : undefined) });
    const got = await w.ask({ type: 'sizes', url: FILE }, { tab: { id: 1, url: FILE } });
    assert.equal(got.sizes.best.size, 9);
    assert.deepEqual(w.to('sizes').map((b) => !!b.cookies), [false, true]);
  });
});

describe('menus', () => {
  test('are made once, in the language of the app', async () => {
    const w = world({ app: (path) => (path === 'ping' ? { data: { ...PING, language: 'tr' } } : undefined) });
    w.on.installed.fire({ reason: 'update' });
    w.on.startup.fire();
    const turkish = JSON.parse(fs.readFileSync(new URL('../../extension/_locales/tr/messages.json', import.meta.url), 'utf8')).Download_with_Multron.message;
    await w.until('the Turkish menu', () => w.menus.find((m) => m.id === 'multron-torrent-download')?.title === turkish);
    await w.settle();
    assert.equal(w.menus.length, 10);
    assert.deepEqual(w.menuErrors, []);
  });

  test('stay as they are when the extension wakes up', async () => {
    const w = world();
    await w.until('the menus', () => w.session.content.menus);
    const again = world({ session: w.session.content });
    await again.settle(60);
    assert.equal(again.menus.length, 0, 'they were made again');
  });

  const page = 'https://www.youtube.com/watch?v=aqz-KE-bpKQ';
  const clicks: [string, Record<string, any>, Record<string, any> | null][] = [
    ['a link', { menuItemId: 'multron-link', linkUrl: FILE, pageUrl: page }, { url: FILE, kind: 'auto', referrer: page }],
    ['a video link', { menuItemId: 'multron-link-media', linkUrl: page }, { url: page, kind: 'media' }],
    ['a picture', { menuItemId: 'multron-media', srcUrl: 'https://a.example/p.png', pageUrl: 'https://a.example/' }, { url: 'https://a.example/p.png', kind: 'auto' }],
    ['a picture on a video site', { menuItemId: 'multron-media', srcUrl: 'https://i.example/p.png', pageUrl: page }, { url: 'https://i.example/p.png', kind: 'media' }],
    ['a video made by the page', { menuItemId: 'multron-media', srcUrl: 'blob:x', pageUrl: page }, { url: page, kind: 'media' }],
    ['the page', { menuItemId: 'multron-page', pageUrl: page }, { url: page, kind: 'media', pageTitle: 'Title' }],
    ['a selected address', { menuItemId: 'multron-selection', selectionText: `  ${FILE} ` }, { url: FILE, kind: 'auto' }],
    ['a selected magnet', { menuItemId: 'multron-selection', selectionText: MAGNET }, { url: MAGNET }],
    ['selected words', { menuItemId: 'multron-selection', selectionText: 'hello' }, null],
    ['a selected script', { menuItemId: 'multron-selection', selectionText: 'javascript:alert(1)' }, null],
    ['a torrent link', { menuItemId: 'multron-torrent-download', linkUrl: MAGNET }, { url: MAGNET, kind: 'torrent' }],
    ['a page as torrent', { menuItemId: 'multron-torrent-download', linkUrl: 'https://a.example/' }, null]
  ];
  for (const [name, info, want] of clicks) {
    test(`a click on ${name}`, async () => {
      const w = world();
      w.on.menu.fire(info, { id: 1, url: page, title: 'Title' });
      if (want) {
        const sent = await w.until('the request', () => w.to('download')[0]);
        for (const [key, value] of Object.entries(want)) assert.equal(sent[key], value, key);
      } else {
        await w.until('the message', () => w.said.length);
        assert.equal(w.to('download').length, 0);
      }
    });
  }

  test('watching a torrent opens the player with what the app answered', async () => {
    const w = world({ app: (path) => (path === 'play' ? { data: { id: 'a/b?c' } } : undefined) });
    w.on.menu.fire({ menuItemId: 'multron-torrent-browser', linkUrl: MAGNET }, { id: 1 });
    await w.until('the player', () => w.opened.length);
    assert.equal(w.opened[0], 'extension://test/preview.html?id=a%2Fb%3Fc');
  });
});

describe('messages', () => {
  test('a tab cannot send more than sixty downloads in ten seconds', async () => {
    const w = world();
    const all = await Promise.all(Array.from({ length: 90 }, (_, i) => w.ask({ type: 'download', payload: { url: `https://a.example/${i}.zip` } }, { tab: { id: 5 } })));
    assert.equal(all.filter(Boolean).length, 60);
    assert.equal(await w.ask({ type: 'download', payload: { url: FILE } }, { tab: { id: 6 } }), true);
  });

  for (const url of ['https://a.example/x.torrent', 'javascript:alert(1)', 'magnet:?dn=nothing', '', 'MAGNET:']) {
    test(`a frame cannot send ${JSON.stringify(url)} as a magnet`, async () => {
      const w = world();
      assert.equal(await w.ask({ type: 'frame-magnet', payload: { url } }, { tab: { id: 1 } }), false);
      assert.equal(w.to('download').length, 0);
    });
  }

  test('a frame says on its page whether the magnet arrived', async () => {
    const w = world();
    assert.equal(await w.ask({ type: 'frame-magnet', payload: { url: MAGNET.replace('magnet', 'MAGNET') } }, { tab: { id: 4 } }), true);
    assert.ok(w.sentToTabs.some((s) => s.tab === 4 && s.message.type === 'multron-toast' && s.message.ok));
  });

  for (const msg of [null, {}, { type: 'nonsense' }, { type: 'download' }, { type: 'title' }, { type: 'sizes', url: 5 }, { type: 'grab-page', tabId: 'x' }]) {
    test(`an odd message ${JSON.stringify(msg)} gets an answer`, async () => {
      const w = world();
      const got = await Promise.race([w.ask(msg), new Promise((r) => setTimeout(() => r('silence'), 1500))]);
      assert.notEqual(got, 'silence');
    });
  }

  test('very long names are cut but keep their ending', async () => {
    const w = world();
    await w.ask({ type: 'download', payload: { url: FILE, filename: `${'a'.repeat(5000)}.tar.gz`, pageTitle: 'b'.repeat(5000) } });
    const sent = w.to('download')[0];
    assert.ok(sent.filename.length <= 300 && sent.filename.endsWith('.tar.gz'));
    assert.ok(sent.pageTitle.length <= 300);
  });

  test('another extension cannot remove this one', async () => {
    const w = world();
    let answered = false;
    w.on.external.fire({ type: 'multron-store-copy' }, { id: 'stranger' }, () => (answered = true));
    w.on.external.fire({ type: 'download', payload: { url: FILE } }, { id: 'stranger' }, () => (answered = true));
    await w.settle();
    assert.ok(!answered && !w.opened.includes('uninstall') && w.to('download').length === 0);
  });

  test('"Download all" sends the items of the page', async () => {
    const tab = { id: 1, url: 'https://a.example/', grab: { pageUrl: 'https://a.example/', pageTitle: 'A', items: [{ url: FILE, name: 'x'.repeat(900) }] } };
    const w = world({ tabs: [tab], cookies: [{ url: FILE, name: 'c' }] });
    assert.equal((await w.ask({ type: 'grab-page', tabId: 1 })).count, 1);
    const sent = w.to('batch')[0];
    assert.ok(sent.items[0].name.length <= 300);
    assert.deepEqual(sent.cookies.map((c: any) => c.name), ['c']);
  });

  test('"Download all" explains an empty page and a page it cannot reach', async () => {
    const w = world({ tabs: [{ id: 1, url: 'https://a.example/', grab: { items: [] } }, { id: 2, url: 'https://b.example/' }] });
    assert.ok((await w.ask({ type: 'grab-page', tabId: 1 })).error);
    assert.ok((await w.ask({ type: 'grab-page', tabId: 2 })).error);
  });
});

describe('streams caught on a page', () => {
  const heard = (url: string, type = '', more: Record<string, any> = {}) => ({
    tabId: 1, url, statusCode: 200, ...more,
    responseHeaders: [{ name: 'Content-Type', value: type }, ...Object.entries(more.headers ?? {}).map(([name, value]) => ({ name, value }))]
  });
  const big = { headers: { 'content-length': String(5 << 20) } };
  const cases: [string, any, string | null][] = [
    ['an HLS list by its name', heard('https://v.example/live/master.m3u8?t=1'), 'hls'],
    ['an HLS list by its type', heard('https://v.example/play', 'application/vnd.apple.mpegurl'), 'hls'],
    ['a DASH list', heard('https://v.example/a', 'application/dash+xml; charset=utf-8'), 'dash'],
    ['a whole video', heard('https://v.example/film', 'video/mp4', big), 'file'],
    ['a video asked in parts', heard('https://v.example/film.mp4', 'video/mp4', { statusCode: 206, headers: { 'content-range': 'bytes 0-1/99999999' } }), 'file'],
    ['a piece of a stream', heard('https://v.example/seg-12.ts', 'video/mp2t', big), null],
    ['a piece with a number', heard('https://v.example/chunk_4.mp4', 'video/mp4', big), null],
    ['a short sound of the page', heard('https://v.example/click.mp3', 'audio/mpeg', { headers: { 'content-length': '9000' } }), null],
    ['an advertisement', heard('https://ad.doubleclick.net/a.mp4', 'video/mp4', big), null],
    ['a missing video', heard('https://v.example/film.mp4', 'video/mp4', { ...big, statusCode: 404 }), null],
    ['a plain page', heard('https://v.example/a.html', 'text/html', big), null],
    ['something outside every tab', heard('https://v.example/film.mp4', 'video/mp4', { ...big, tabId: -1 }), null]
  ];
  for (const [name, d, kind] of cases) {
    test(`${name}: ${kind ?? 'ignored'}`, async () => {
      const w = world({ tabs: [{ id: 1, url: 'https://v.example/' }] });
      w.on.headers.fire(d);
      await w.settle();
      const list = await w.ask({ type: 'streams' }, { tab: { id: 1 } });
      assert.deepEqual([...list].map((s: any) => s.kind), kind ? [kind] : []);
    });
  }

  test('only the last fifteen are kept, and a second look updates the size', async () => {
    const w = world({ tabs: [{ id: 1, url: 'https://v.example/' }] });
    for (let i = 0; i < 40; i++) w.on.headers.fire(heard(`https://v.example/${i}.mp4`, 'video/mp4', big));
    w.on.headers.fire(heard('https://v.example/39.mp4', 'video/mp4', { headers: { 'content-length': String(9 << 20) } }));
    await w.settle();
    const list = await w.ask({ type: 'streams' }, { tab: { id: 1 } });
    assert.equal(list.length, 15);
    assert.equal(list.at(-1).size, 9 << 20);
  });

  test('those of the last page are gone on the next one, also after a sleep', async () => {
    const tabs = [{ id: 1, url: 'https://v.example/one' }];
    const w = world({ tabs });
    w.on.headers.fire(heard('https://v.example/film.mp4', 'video/mp4', big));
    await w.until('them to be saved', () => w.session.content.streams?.[1]);
    const later = world({ tabs, session: w.session.content });
    later.on.tabUpdated.fire(1, { url: 'https://v.example/one#comments' });
    await later.settle();
    assert.equal((await later.ask({ type: 'streams' }, { tab: { id: 1 } })).length, 1, 'a jump inside the page lost them');
    later.on.tabUpdated.fire(1, { url: 'https://v.example/two' });
    await later.settle();
    assert.equal((await later.ask({ type: 'streams' }, { tab: { id: 1 } })).length, 0);
  });
});
