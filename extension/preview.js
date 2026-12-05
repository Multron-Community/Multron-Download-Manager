const $ = (id) => document.getElementById(id);
let uiMessages = null;
let id = new URLSearchParams(location.search).get('id') || '';
let view = null;
let timer = null;
let closing = false;

function fill(text, subs) {
  return subs.reduce((s, v, i) => s.split('$' + (i + 1)).join(String(v)), text);
}

function tr(text, ...subs) {
  const key = text.replace(/[^A-Za-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 120);
  if (uiMessages?.[key]) return fill(uiMessages[key], subs);
  let out = '';
  try {
    out = chrome.i18n.getMessage(key, subs.map(String));
  } catch {
    out = '';
  }
  return out || fill(text, subs);
}

function localize() {
  for (const el of document.querySelectorAll('[data-i18n]')) {
    if (!el.dataset.i18n) el.dataset.i18n = el.textContent.trim();
    el.textContent = tr(el.dataset.i18n);
  }
}

function bytes(n) {
  if (!n) return '';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toFixed(i ? 1 : 0)} ${units[i]}`;
}

MultronAppearance.watch((a) => {
  const root = document.documentElement;
  root.setAttribute('data-theme', a.theme);
  root.style.setProperty('--accent', a.accent);
  root.style.setProperty('--accent-strong', a.accentStrong);
  root.style.setProperty('--on-accent', a.onAccent);
});

async function api(path, body) {
  const { port } = await chrome.storage.local.get({ port: 6801 });
  const res = await fetch(`http://127.0.0.1:${port}/api/${path}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
    keepalive: closing
  });
  let data = null;
  try {
    data = await res.json();
  } catch {
    data = null;
  }
  if (res.status === 401) throw new Error(tr('Approve this browser in the Multron Download Manager window, then try again.'));
  if (!res.ok) throw new Error(data?.error || `HTTP ${res.status}`);
  return data;
}

async function storedRequest() {
  const key = `play:${id}`;
  const got = await chrome.storage.session?.get(key).catch(() => ({}));
  return got?.[key] ?? null;
}

function status(text, { busy = false, bad = false } = {}) {
  $('status-text').textContent = text;
  $('spinner').hidden = !busy;
  $('status').classList.toggle('bad', bad);
}

function done() {
  $('cancel').hidden = true;
  $('close').hidden = false;
}

async function restart(patch) {
  const req = await storedRequest();
  if (!req) {
    status(tr('Start again from the link in the page.'), { bad: true });
    done();
    return;
  }
  const next = { ...req, ...patch };
  const old = id;
  const v = await api('play', next);
  id = v.id;
  await chrome.storage.session?.set({ [`play:${id}`]: next }).catch(() => {});
  history.replaceState(null, '', `?id=${encodeURIComponent(id)}`);
  if (old && old !== id && patch.mode !== 'system') api(`play/${old}/cancel`, {}).catch(() => {});
  render(v);
  poll();
}

function render(v) {
  view = v;
  $('title').textContent = v.title || 'Multron Download Manager';
  document.title = v.title || 'Multron Download Manager';
  $('files').hidden = v.state !== 'choose';
  if (v.state === 'resolving') status(tr('Getting the torrent’s file list…'), { busy: true });
  else if (v.state === 'adding') status(tr('Preparing the file for playback…'), { busy: true });
  else if (v.state === 'choose') {
    status(tr('This torrent has several videos. Choose one:'));
    const list = $('files');
    list.replaceChildren();
    for (const f of v.files) {
      const b = document.createElement('button');
      const name = document.createElement('span');
      name.className = 'name';
      name.textContent = f.name;
      name.title = f.name;
      const size = document.createElement('span');
      size.className = 'size';
      size.textContent = bytes(f.size);
      b.append(name, size);
      b.addEventListener('click', () => restart({ file: f.index }).catch((e) => status(e.message, { bad: true })));
      list.append(b);
    }
  } else if (v.state === 'ready') {
    done();
    if (v.mode === 'browser') {
      status(tr('Plays while it downloads. Keep Multron Download Manager running.'));
      const video = $('video');
      if (video.dataset.src !== v.url) {
        video.dataset.src = v.url;
        video.src = v.url;
        video.hidden = false;
        video.play().catch(() => {});
      }
      $('external').hidden = false;
    } else {
      status(v.opened ? tr('Opened in your media player.') : tr('No app is set to open .m3u playlists. Show the playlist and open it with your player, for example VLC.'), { bad: !v.opened });
      $('note').textContent = tr('The file downloads while it plays, so keep Multron Download Manager running.');
      $('note').hidden = false;
      if (v.opened) setTimeout(() => window.close(), 5000);
    }
  } else if (v.state === 'cancelled') {
    status(tr('Cancelled.'));
    done();
  } else if (v.state === 'failed') {
    status(v.error || tr('The video could not be prepared.'), { bad: true });
    done();
  }
}

function poll() {
  clearTimeout(timer);
  if (!view || ['choose', 'ready', 'failed', 'cancelled'].includes(view.state)) return;
  timer = setTimeout(async () => {
    try {
      render(await api(`play/${id}`));
    } catch (e) {
      status(e.message || tr('Multron Download Manager is not running and could not be started. Start the app and try again.'), { bad: true });
      done();
      return;
    }
    poll();
  }, 800);
}

$('video').addEventListener('error', () => {
  if (!$('video').src) return;
  status(tr('Your browser cannot play this format. Open it in the system player instead.'), { bad: true });
});

$('external').addEventListener('click', async () => {
  const req = await storedRequest();
  if (!view || !req) return;
  try {
    let v = await api('play', { ...req, mode: 'system', file: view.file });
    for (let i = 0; i < 120 && !['ready', 'failed', 'cancelled'].includes(v.state); i++) {
      await new Promise((r) => setTimeout(r, 700));
      v = await api(`play/${v.id}`);
    }
    if (v.state === 'ready') {
      $('video').pause();
      status(v.opened ? tr('Opened in your media player.') : tr('No app is set to open .m3u playlists. Show the playlist and open it with your player, for example VLC.'), { bad: !v.opened });
    } else {
      status(v.error || tr('The video could not be prepared.'), { bad: true });
    }
  } catch (e) {
    status(e.message, { bad: true });
  }
});

$('cancel').addEventListener('click', async () => {
  closing = true;
  if (id) await api(`play/${id}/cancel`, {}).catch(() => {});
  window.close();
});

$('close').addEventListener('click', () => window.close());

window.addEventListener('pagehide', () => {
  if (view && !['ready', 'failed', 'cancelled'].includes(view.state) && id) {
    closing = true;
    api(`play/${id}/cancel`, {}).catch(() => {});
  }
});

chrome.storage.local
  .get({ uiMessages: null })
  .then(({ uiMessages: m }) => {
    if (m && typeof m === 'object') uiMessages = m;
    localize();
  })
  .catch(localize);

if (!id) {
  status(tr('Start again from the link in the page.'), { bad: true });
  done();
} else {
  api(`play/${id}`)
    .then((v) => {
      render(v);
      poll();
    })
    .catch((e) => {
      status(e.message, { bad: true });
      done();
    });
}

MultronAppearance.watchDirection((rtl) => (document.documentElement.dir = rtl ? 'rtl' : 'ltr'));
