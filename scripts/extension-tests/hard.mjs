import { sleep, waitFor } from '../browser-drivers.mjs';

export const LIMITS = { buttonMs: 2500, menuMs: 400, sendMs: 1500, pause: 120, busyShare: 0.08, grabMs: 2500, nodes: 80 };

const LONG = 'A'.repeat(60000);
const TRICKY = '\u202Egnp.exe \u0000<img src=x onerror="window.__pwned=1">"\'`${1}\\..\\..\\';

const PAGES = {
  '/big.html': () => {
    const links = Array.from({ length: 20000 }, (_, i) => `<a href="/files/part${i}.zip">part ${i}</a> `).join('');
    const pictures = Array.from({ length: 600 }, (_, i) => `<img alt="" width="20" height="20" data-n="${i}">`).join('');
    const videos = Array.from({ length: 40 }, (_, i) => `<video src="/files/movie.mp4?${i}" width="320" height="180"></video>`).join('');
    return `<title>Big page</title>${videos}<div>${pictures}</div><div>${links}</div>`;
  },
  '/hostile.html': () => `<title>${LONG}</title><meta property="og:title" content="">
<script>window.__pwned = 0; document.querySelector('meta').content = ${JSON.stringify(TRICKY)} + ${JSON.stringify(LONG)};</script>
<p><a id="climb" href="/files/a.zip" download="../../../../Windows/evil.exe">climb</a></p>
<p><a id="script" href="javascript:window.__clicked=1//a.zip">script</a></p>
<p><a id="data" href="data:application/zip;base64,AAAA" download="a.zip">data</a></p>
<p><a id="local" href="file:///etc/passwd.zip">local</a></p>
<p><a id="tricky" href="/files/b.zip">tricky</a></p>
<p><a id="magnet" href="magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&amp;dn=test">magnet</a></p>
<video id="video" src="/files/movie.mp4" width="480" height="270"></video>
<script>document.getElementById('tricky').download = ${JSON.stringify(TRICKY)} + 'x.zip';</script>`,
  '/videos.html': () => `<title>Videos</title><style>body{margin:120px 40px}</style><div id="room"></div>`,
  '/player.html': () => `<title>Player</title><style>body{margin:120px 40px}#box{position:relative;width:640px;height:360px;background:#000}#box:fullscreen{width:100%;height:100%}video{width:100%;height:100%}#bar{position:absolute;left:0;right:0;bottom:0;height:60px}</style>
<div id="box"><video id="video" src="/files/movie.mp4"></video><div id="bar"></div></div>`
};

export function hardPage(path) {
  return PAGES[path] ? `<!doctype html><html><head><meta charset="utf-8"></head><body>${PAGES[path]()}</body></html>` : null;
}

const MEASURE = (ms) => `(async () => {
  const start = performance.now();
  let last = start, longest = 0, busy = 0;
  const channel = new MessageChannel();
  while (last - start < ${ms}) {
    await new Promise((r) => { channel.port1.onmessage = r; channel.port2.postMessage(0); });
    const now = performance.now();
    longest = Math.max(longest, now - last);
    if (now - last > 4) busy += now - last;
    last = now;
  }
  return { longest: Math.round(longest), busy: busy / (last - start) };
})()`;

const OWN_NODES = `document.querySelectorAll('[class*="multron"], [class*="multron"] *').length`;
const VIDEO_BUTTON = `!!document.querySelector('.multron-video .multron-btn')`;

export async function hardTests({ driver, step, bridge, requestsTo, siteUrl, extensionBase }) {
  const downloads = () => requestsTo('/api/download');
  const openPage = async (path) => {
    const tab = await driver.open(`${siteUrl}${path}`);
    await waitFor('the content script', async () => driver.contentScript(tab).catch(() => false), 15000);
    await sleep(400);
    return tab;
  };
  const click = (tab, id, options) => driver.eval(tab, `(document.getElementById(${JSON.stringify(id)}).click(), true)`, options);
  const during = async (change, fn) => {
    Object.assign(bridge, change);
    try {
      await fn();
    } finally {
      for (const key of Object.keys(change)) bridge[key] = null;
    }
  };

  driver.expect?.(/Not allowed to load local resource|ERR_FAILED|may not load or link to/);

  await step('a hostile page cannot smuggle names, addresses or code', async () => {
    const tab = await openPage('/hostile.html');
    const before = downloads().length;
    for (const id of ['climb', 'tricky']) await click(tab, id, { gesture: true });
    await waitFor('both requests', async () => downloads().length >= before + 2);
    for (const id of ['script', 'data', 'local']) await click(tab, id, { gesture: true }).catch(() => {});
    await sleep(700);
    const sent = downloads().slice(before).map((r) => r.body);
    const odd = sent.filter((b) => !/^https?:/.test(b.url));
    if (odd.length) throw new Error(`sent ${JSON.stringify(odd.map((b) => b.url.slice(0, 60)))}`);
    const heavy = sent.find((b) => JSON.stringify(b).length > 20000);
    if (heavy) throw new Error(`a page title made a request of ${JSON.stringify(heavy).length} characters`);
    await waitFor('the video button', async () => driver.eval(tab, VIDEO_BUTTON));
    await driver.eval(tab, `(document.querySelector('.multron-video .multron-btn').click(), true)`);
    await sleep(500);
    const seen = await driver.eval(tab, `({ pwned: window.__pwned, images: document.querySelectorAll('[class*="multron"] img').length, label: document.querySelector('.multron-video').textContent.length })`);
    if (seen.pwned || seen.images) throw new Error(`the page title ran as code: ${JSON.stringify(seen)}`);
    if (seen.label > 3000) throw new Error(`the button carries ${seen.label} characters`);
    await driver.close(tab);
  });

  await step('a page cannot flood the app without a click of the user', async () => {
    const tab = await openPage('/big.html');
    await sleep(6000);
    const before = downloads().length;
    const active = await driver.eval(tab, `(() => {
      const active = !!navigator.userActivation?.isActive;
      for (const a of [...document.querySelectorAll('a')].slice(0, 300)) {
        a.addEventListener('click', (e) => e.preventDefault());
        a.click();
      }
      return active;
    })()`);
    await sleep(1500);
    const sent = downloads().length - before;
    if (!active && sent > 0) throw new Error(`${sent} downloads reached the app`);
    await driver.close(tab);
  });

  await step('a page cannot open the parts of the extension', async () => {
    const tab = await openPage('/videos.html');
    const reached = await driver.eval(tab, `(async () => {
      const out = [];
      for (const file of ['popup.html', 'background.js', 'manifest.json', 'preview.js']) {
        const ok = await fetch(${JSON.stringify(extensionBase)} + '/' + file).then((r) => r.ok, () => false);
        if (ok) out.push(file);
      }
      return out;
    })()`);
    if (reached.length) throw new Error(`readable from a web page: ${reached.join(', ')}`);
    await driver.close(tab);
  });

  await step('a very large page stays smooth', async () => {
    const tab = await openPage('/big.html');
    await sleep(1500);
    const at = await driver.eval(tab, MEASURE(4000));
    const plain = await driver.open(`${extensionBase}/popup.html`);
    await driver.eval(plain, `(async () => {
      const page = await (await fetch('${siteUrl}/big.html')).text();
      document.documentElement.innerHTML = '<base href="${siteUrl}/">' + page;
      return document.querySelectorAll('video').length;
    })()`);
    await sleep(1900);
    const alone = await driver.eval(plain, MEASURE(4000));
    await driver.close(plain);
    const share = at.busy - alone.busy;
    const percent = (part) => (part * 100).toFixed(1);
    console.log(`         20,000 links, 40 videos: longest pause ${at.longest} ms, busy ${percent(at.busy)} %, without the extension ${alone.longest} ms, ${percent(alone.busy)} %`);
    if (at.longest > LIMITS.pause + alone.longest) throw new Error(`the page stood still for ${at.longest} ms, ${alone.longest} ms without the extension`);
    if (share > LIMITS.busyShare) throw new Error(`the extension keeps the page busy for ${percent(share)} % of the time`);
    const nodes = await driver.eval(tab, OWN_NODES);
    if (nodes > LIMITS.nodes) throw new Error(`the extension added ${nodes} elements`);
    await driver.close(tab);
  });

  await step('"Download all" copes with 20,000 links', async () => {
    const tab = await openPage('/big.html');
    const popup = await driver.open(`${extensionBase}/popup.html`);
    const found = await driver.eval(popup, `(async () => {
      const [tab] = (await chrome.tabs.query({})).filter((t) => (t.url ?? '').endsWith('/big.html'));
      const start = performance.now();
      const r = await chrome.tabs.sendMessage(tab.id, { type: 'grab', pages: 0 }, { frameId: 0 });
      return { ms: Math.round(performance.now() - start), items: r.items.length };
    })()`);
    console.log(`         ${found.items} links in ${found.ms} ms`);
    if (found.items < 1000 || found.items > 2000) throw new Error(`${found.items} links were offered`);
    if (found.ms > LIMITS.grabMs) throw new Error(`took ${found.ms} ms`);
    await driver.close(popup);
    await driver.close(tab);
  });

  await step('videos that come and go leave nothing behind', async () => {
    const tab = await openPage('/videos.html');
    const appears = await driver.eval(tab, `(async () => {
      const room = document.getElementById('room');
      const add = () => { room.innerHTML = '<video src="/files/movie.mp4" width="480" height="270"></video>'; };
      add();
      const start = performance.now();
      while (!(${VIDEO_BUTTON}) && performance.now() - start < 8000) await new Promise((r) => setTimeout(r, 25));
      return performance.now() - start;
    })()`);
    if (appears > LIMITS.buttonMs) throw new Error(`the button needed ${Math.round(appears)} ms`);
    await sleep(500);
    const first = await driver.eval(tab, OWN_NODES);
    await driver.eval(tab, `(async () => {
      const room = document.getElementById('room');
      for (let i = 0; i < 120; i++) {
        room.innerHTML = i % 2 ? '' : '<video src="/files/movie.mp4?' + i + '" width="' + (320 + i) + '" height="240"></video>';
        window.dispatchEvent(new Event('scroll'));
        await new Promise((r) => setTimeout(r, 30));
      }
      room.innerHTML = '<video src="/files/movie.mp4?last" width="480" height="270"></video>';
      return true;
    })()`);
    await sleep(1500);
    const after = await driver.eval(tab, `({ nodes: ${OWN_NODES}, buttons: document.querySelectorAll('.multron-video').length })`);
    if (after.buttons !== 1 || after.nodes > first + 2) throw new Error(`${first} elements became ${after.nodes}, ${after.buttons} buttons`);
    await driver.eval(tab, `(document.getElementById('room').innerHTML = '', true)`);
    await waitFor('the button to leave with its video', async () => !(await driver.eval(tab, VIDEO_BUTTON)), 4000);
    await driver.close(tab);
  });

  await step('the menu opens at once, also while the app is slow', async () => {
    await during({ slow: 6000 }, async () => {
      const tab = await openPage('/player.html');
      await waitFor('the video button', async () => driver.eval(tab, VIDEO_BUTTON));
      const at = await driver.eval(tab, `(async () => {
        const start = performance.now();
        document.querySelector('.multron-video .multron-btn').click();
        while (!document.querySelector('.multron-video .multron-menu.open') && performance.now() - start < 5000) await new Promise((r) => setTimeout(r, 10));
        const opened = performance.now() - start;
        const b = document.querySelector('.multron-video .multron-menu').getBoundingClientRect();
        return { opened, height: b.height, items: document.querySelectorAll('.multron-video .multron-menu button').length };
      })()`);
      if (at.opened > LIMITS.menuMs) throw new Error(`opened after ${Math.round(at.opened)} ms`);
      if (at.height < 40 || !at.items) throw new Error(`the menu is empty while the sizes load: ${JSON.stringify(at)}`);
      await driver.close(tab);
    });
  });

  await step('links still work while the app is closed, and go to it again afterwards', async () => {
    const tab = await openPage('/hostile.html');
    const arrived = downloads().length;
    await during({ down: true }, async () => {
      await click(tab, 'climb', { gesture: true });
      const said = await waitFor('an answer on the page', async () => driver.eval(tab, `document.querySelector('.multron-toast')?.textContent ?? ''`), 12000);
      if (!said) throw new Error('nothing was said');
    });
    if (downloads().length !== arrived) throw new Error('a closed app got a request');
    await sleep(500);
    await waitFor('the app to be used again', async () => {
      await click(tab, 'tricky', { gesture: true });
      await sleep(1200);
      return downloads().length > arrived;
    }, 25000);
    await driver.close(tab);
  });

  await step('nonsense from the app breaks nothing', async () => {
    const answers = { html: '<html><script>window.__pwned=1</script>', cut: '{"sizes":{"best":{"size"', wrong: '{"sizes":7,"heights":"x","name":{},"theme":[],"appearance":"no","accent":1}', list: '[]', nothing: 'null' };
    for (const [name, raw] of Object.entries(answers)) {
      await during({ raw }, async () => {
        const tab = await openPage('/player.html');
        const popup = await driver.open(`${extensionBase}/popup.html`);
        await sleep(900);
        const text = await driver.eval(popup, `document.getElementById('status-text')?.textContent ?? ''`);
        if (!text) throw new Error(`${name}: the popup is empty`);
        await waitFor('the video button', async () => driver.eval(tab, VIDEO_BUTTON));
        await driver.eval(tab, `(document.querySelector('.multron-video .multron-btn').click(), true)`);
        await sleep(400);
        if (!(await driver.eval(tab, `document.querySelectorAll('.multron-video .multron-menu button').length`))) throw new Error(`${name}: the menu is empty`);
        await driver.close(popup);
        await driver.close(tab);
      });
    }
    const popup = await driver.open(`${extensionBase}/popup.html`);
    await driver.eval(popup, `chrome.runtime.sendMessage({ type: 'ping', force: true })`);
    await driver.close(popup);
  });

  await step('the button in full screen leaves the player controls free and hides by itself', async () => {
    const tab = await openPage('/player.html');
    await waitFor('the video button', async () => driver.eval(tab, VIDEO_BUTTON));
    const entered = await driver.eval(tab, `document.getElementById('box').requestFullscreen().then(() => true, (e) => String(e))`, { gesture: true });
    if (entered !== true) throw new Error(`full screen was refused: ${entered}`);
    const at = await waitFor('the small button', async () => driver.eval(tab, `(() => {
      const m = document.querySelector('.multron-mini');
      if (!m) return null;
      const a = m.getBoundingClientRect(), b = document.getElementById('bar').getBoundingClientRect();
      return { covers: a.bottom > b.top && a.top < b.bottom, big: !!document.querySelector('.multron-video'), width: a.width, height: a.height };
    })()`));
    if (at.covers) throw new Error(`it covers the player controls: ${JSON.stringify(at)}`);
    if (at.big) throw new Error('the large button stayed in full screen');
    await waitFor('it to fade', async () => driver.eval(tab, `document.querySelector('.multron-mini')?.classList.contains('multron-idle')`), 6000);
    await driver.eval(tab, `document.exitFullscreen().then(() => true, () => true)`);
    await waitFor('the normal button', async () => driver.eval(tab, `!document.querySelector('.multron-mini') && ${VIDEO_BUTTON}`));
    await driver.close(tab);
  });

  if (driver.stopWorker) {
    await step('the extension wakes up again after the browser put it to sleep', async () => {
      const tab = await openPage('/hostile.html');
      const times = [];
      for (let i = 0; i < 3; i++) {
        await driver.stopWorker();
        await sleep(300);
        const before = downloads().length;
        const start = Date.now();
        await driver.eval(tab, `(document.getElementById('climb').href = '/files/wake${i}.zip', true)`);
        await click(tab, 'climb', { gesture: true });
        await waitFor(`request ${i + 1}`, async () => downloads().length > before, 15000);
        times.push(Date.now() - start);
      }
      if (Math.min(...times) > LIMITS.sendMs * 2) throw new Error(`needed ${times.join(', ')} ms`);
      await driver.close(tab);
    });
  }

  if (driver.reload) {
    await step('links on open pages keep working after the extension was updated', async () => {
      const tab = await openPage('/hostile.html');
      await driver.eval(tab, `(window.__left = 0, document.addEventListener('click', (e) => { if (!e.defaultPrevented) window.__left++; e.preventDefault(); }), true)`);
      await driver.reload();
      await sleep(1500);
      const before = downloads().length;
      await click(tab, 'climb', { gesture: true });
      await sleep(1500);
      const left = await driver.eval(tab, 'window.__left');
      if (!left && downloads().length === before) throw new Error('the click was swallowed: neither the app nor the browser got it');
      await driver.close(tab);
    });
  }
}
