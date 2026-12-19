const DEFAULTS = {
  port: 6801,
  intercept: true,
  minSizeKB: 0,
  sendCookies: true,
  mediaButton: true,
  fullscreenButton: true,
  availableQualities: true,
  preloadSizes: true,
  siteOptions: true,
  interceptMagnets: true,
  skipDomains: '',
  skipExtensions: ''
};

const MEDIA_HOSTS = [
  'youtube.com', 'youtu.be', 'music.youtube.com', 'reddit.com', 'redd.it', 'instagram.com',
  'tiktok.com', 'twitter.com', 'x.com', 'facebook.com', 'fb.watch', 'vimeo.com',
  'dailymotion.com', 'twitch.tv', 'soundcloud.com', 'bilibili.com', 'streamable.com',
  'threads.net', 'kick.com', 'pinterest.com', 'bandcamp.com'
];

const NATIVE_HOST = 'com.multron.downloadmanager';
const ownDownloads = new Set();
let launching = null;
let pingCache = { at: 0, value: null };

let settingsCache = null;
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && Object.keys(changes).some((k) => k in DEFAULTS)) settingsCache = null;
});

async function settings() {
  settingsCache ??= chrome.storage.local.get(DEFAULTS).then(
    (stored) => ({ ...DEFAULTS, ...stored }),
    (e) => {
      settingsCache = null;
      throw e;
    }
  );
  return { ...(await settingsCache) };
}

function hostOf(url) {
  try {
    return new URL(url).hostname.replace(/^www\./, '').replace(/^m\./, '');
  } catch {
    return '';
  }
}

function isOn(url, domain) {
  const h = hostOf(url);
  return h === domain || h.endsWith('.' + domain);
}

function isMediaUrl(url) {
  return MEDIA_HOSTS.some((d) => isOn(url, d));
}

async function call(path, body, timeoutMs = 4000) {
  const { port } = await settings();
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetch(`http://127.0.0.1:${port}/api/${path}`, {
      method: body === undefined ? 'GET' : 'POST',
      headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: ctrl.signal
    });
    let data = null;
    try {
      data = await res.json();
    } catch {
      data = null;
    }
    return { ok: res.ok, status: res.status, data };
  } finally {
    clearTimeout(timer);
  }
}

let pingRunning = null;
let pingSeq = 0;
let lastPingText = '';

async function ping(force = false) {
  if (!force && Date.now() - pingCache.at < 4000) return pingCache.value;
  if (!pingRunning) {
    const run = askApp().finally(() => {
      if (pingRunning === run) pingRunning = null;
    });
    pingRunning = run;
  }
  return pingRunning;
}

function forgetPing() {
  settingsCache = null;
  pingRunning = null;
  pingCache.at = 0;
}

async function askApp() {
  const seq = ++pingSeq;
  let value = null;
  try {
    const r = await call('ping', {}, 1500);
    value = r.ok ? r.data : null;
  } catch {
    value = null;
  }
  if (seq !== pingSeq) return value;
  pingCache = { at: Date.now(), value };
  if (value?.uninstall) {
    removeSelf();
    return null;
  }
  if (value && !value.paired) autoPair();
  const text = JSON.stringify(value);
  if (text === lastPingText) return value;
  lastPingText = text;
  updateBadge(value);
  if (value?.version) reloadIfUpdated(value.version);
  if (value?.extensionBuild) reloadIfRebuilt(value.extensionBuild);
  if (typeof value?.fullscreenButton === 'boolean') syncFullscreenButton(value.fullscreenButton);
  for (const key of ['availableQualities', 'siteOptions', 'preloadSizes', 'canStart']) {
    if (typeof value?.[key] === 'boolean') {
      chrome.storage.local.get({ [key]: true }).then((s) => s[key] !== value[key] && chrome.storage.local.set({ [key]: value[key] })).catch(() => {});
    }
  }
  if (value?.language) syncLanguage(value.language);
  syncDesktopAppearance(value);
  syncBrowserJobs(value);
  return value;
}

async function syncFullscreenButton(on) {
  const { fullscreenButton } = await chrome.storage.local.get({ fullscreenButton: true });
  if (fullscreenButton !== on) await chrome.storage.local.set({ fullscreenButton: on });
}

function versionParts(v) {
  return String(v).split('-')[0].split('.').map((n) => parseInt(n, 10) || 0);
}

function isNewer(a, b) {
  const x = versionParts(a);
  const y = versionParts(b);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

async function ownBuild() {
  const session = chrome.storage.session;
  const saved = session ? (await session.get('loadedBuild')).loadedBuild : null;
  if (saved) return saved;
  let build = null;
  try {
    const res = await fetch(chrome.runtime.getURL('build.json'));
    build = (await res.json()).build || null;
  } catch {
    build = null;
  }
  if (build && session) await session.set({ loadedBuild: build });
  return build;
}

ownBuild();

async function reloadIfRebuilt(appBuild) {
  const mine = await ownBuild();
  if (!mine || mine === appBuild) return;
  const { reloadedForBuild } = await chrome.storage.local.get('reloadedForBuild');
  if (reloadedForBuild === appBuild) return;
  await chrome.storage.local.set({ reloadedForBuild: appBuild });
  chrome.runtime.reload();
}

async function reloadIfUpdated(appVersion) {
  if (!isNewer(appVersion, chrome.runtime.getManifest().version)) return;
  const { reloadedFor } = await chrome.storage.local.get('reloadedFor');
  if (reloadedFor === appVersion) return;
  await chrome.storage.local.set({ reloadedFor: appVersion });
  chrome.runtime.reload();
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function ensureRunning() {
  const info = await ping(true);
  if (info) return info;
  if (!chrome.runtime.sendNativeMessage) return null;
  if (!launching) {
    launching = (async () => {
      try {
        const r = await chrome.runtime.sendNativeMessage(NATIVE_HOST, { action: 'launch' });
        if (!r?.ok) return null;
      } catch {
        return null;
      }
      for (let i = 0; i < 40; i++) {
        await sleep(500);
        const v = await ping(true);
        if (v) return v;
      }
      return null;
    })().finally(() => setTimeout(() => (launching = null), 0));
  }
  return launching;
}

const DOWNLOAD_PAGE = 'https://github.com/Multron-Community/Multron-Download-Manager#install';
const DOWNLOAD_PAGE_TR = 'https://github.com/Multron-Community/Multron-Download-Manager/blob/main/README.tr.md#kurulum';
const DOWNLOAD_PAGE_GAP = 10 * 60 * 1000;

function downloadPageUrl() {
  const lang = String(chrome.i18n?.getUILanguage?.() || '').toLowerCase();
  return lang === 'tr' || lang.startsWith('tr-') ? DOWNLOAD_PAGE_TR : DOWNLOAD_PAGE;
}

async function appInstalled() {
  if (!chrome.runtime.sendNativeMessage) return null;
  const { canStart } = await chrome.storage.local.get({ canStart: true }).catch(() => ({ canStart: true }));
  if (canStart === false) return null;
  try {
    await chrome.runtime.sendNativeMessage(NATIVE_HOST, { action: 'status' });
    return true;
  } catch (e) {
    return /native messaging host not found|no such native application/i.test(String(e?.message ?? e)) ? false : null;
  }
}

async function openDownloadPage(force = false) {
  const { downloadPageAt = 0 } = await chrome.storage.local.get({ downloadPageAt: 0 }).catch(() => ({}));
  if (!force && Date.now() - downloadPageAt < DOWNLOAD_PAGE_GAP) return true;
  await chrome.storage.local.set({ downloadPageAt: Date.now() }).catch(() => {});
  await chrome.tabs.create({ url: downloadPageUrl() }).catch(() => {});
  return true;
}

async function sendToDownloadPage() {
  if ((await appInstalled()) !== false) return false;
  return openDownloadPage();
}

function removeSelf() {
  const management = chrome.management;
  if (!management?.uninstallSelf) return;
  Promise.resolve(management.uninstallSelf({ showConfirmDialog: false })).catch(() => {});
}

const titleCache = new Map();

function oembedUrl(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  const h = u.hostname.replace(/^www\./, '').replace(/^m\./, '');
  const enc = (v) => encodeURIComponent(v);
  if (h === 'youtu.be' || h === 'youtube.com' || h.endsWith('.youtube.com')) {
    const id = h === 'youtu.be' ? u.pathname.slice(1).split('/')[0] : u.searchParams.get('v') || u.pathname.match(/^\/(shorts|live)\/([\w-]{6,})/)?.[2];
    return id ? 'https://www.youtube.com/oembed?format=json&url=' + enc('https://www.youtube.com/watch?v=' + id) : null;
  }
  if (h === 'vimeo.com' || h.endsWith('.vimeo.com')) return 'https://vimeo.com/api/oembed.json?url=' + enc(url);
  if (h === 'tiktok.com' || h.endsWith('.tiktok.com')) return 'https://www.tiktok.com/oembed?url=' + enc(url);
  if (h === 'soundcloud.com') return 'https://soundcloud.com/oembed?format=json&url=' + enc(url);
  if (h === 'dailymotion.com') return 'https://www.dailymotion.com/services/oembed?format=json&url=' + enc(url);
  if (h === 'reddit.com' || h.endsWith('.reddit.com')) return 'https://www.reddit.com/oembed?url=' + enc(url);
  if (h === 'x.com' || h === 'twitter.com') return 'https://publish.twitter.com/oembed?omit_script=1&url=' + enc(url);
  return null;
}

const sizeCache = new Map();

function qualitySizes(url) {
  if (!url) return Promise.resolve(null);
  if (!sizeCache.has(url)) {
    const pending = call('sizes', { url }, 100000)
      .then((r) => (r.ok && r.data?.sizes ? { sizes: r.data.sizes, heights: r.data.heights || [], audioOnly: r.data.audioOnly === true } : null))
      .catch(() => null)
      .then((info) => {
        if (!info) sizeCache.delete(url);
        return info;
      });
    sizeCache.set(url, pending);
    if (sizeCache.size > 50) sizeCache.delete(sizeCache.keys().next().value);
  }
  return sizeCache.get(url);
}

async function lookupTitle(url) {
  if (titleCache.has(url)) return titleCache.get(url);
  const endpoint = oembedUrl(url);
  let title = null;
  if (endpoint) {
    try {
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), 6000);
      const res = await fetch(endpoint, { signal: ctrl.signal, credentials: 'omit' });
      clearTimeout(timer);
      if (res.ok) {
        const data = await res.json();
        title = data.title || null;
        if (!title && data.html) {
          const textOnly = String(data.html).replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim();
          title = textOnly.split(' — ')[0].slice(0, 120) || null;
        }
        if (!title && data.author_name) title = data.author_name;
      }
    } catch {
      title = null;
    }
  }
  if (titleCache.size > 500) titleCache.clear();
  titleCache.set(url, title);
  return title;
}

async function autoPair() {
  const { autoPairPending } = await chrome.storage.local.get({ autoPairPending: false });
  if (!autoPairPending) return;
  await chrome.storage.local.set({ autoPairPending: false });
  try {
    await call('pair', {}, 4000);
  } catch {
    await chrome.storage.local.set({ autoPairPending: true });
  }
}

function updateBadge(info) {
  const text = !info ? '!' : info.paired ? '' : '?';
  chrome.action.setBadgeText({ text }).catch(() => {});
  chrome.action.setBadgeBackgroundColor({ color: !info ? '#ff5a52' : '#ffb340' }).catch(() => {});
}

let uiMessages = null;

function fill(text, subs) {
  return subs.reduce((s, v, i) => s.split('$' + (i + 1)).join(String(v)), text);
}

function tr(text, ...subs) {
  const id = text.replace(/[^A-Za-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 120);
  if (uiMessages) return fill(uiMessages[id] || text, subs);
  let out = '';
  try {
    out = chrome.i18n.getMessage(id, subs.map(String));
  } catch {
    out = '';
  }
  return out || fill(text, subs);
}

const LOCALE_REVISION = 3;
const LOCALE_DIRS = { en: 'en', de: 'de', es: 'es', fr: 'fr', it: 'it', ja: 'ja', ko: 'ko', ru: 'ru', tr: 'tr', 'pt-br': 'pt_BR', 'zh-cn': 'zh_CN', 'zh-tw': 'zh_TW', pl: 'pl', nl: 'nl', uk: 'uk', cs: 'cs', sv: 'sv', ro: 'ro', hu: 'hu', el: 'el', id: 'id', vi: 'vi', th: 'th', hi: 'hi', bn: 'bn', ms: 'ms', da: 'da', fi: 'fi', nb: 'no', bg: 'bg', sk: 'sk', hr: 'hr', sr: 'sr', lt: 'lt', ca: 'ca', fa: 'fa', ar: 'ar' };

chrome.storage.local.get({ uiMessages: null }).then(({ uiMessages: m }) => {
  if (m && typeof m === 'object') uiMessages = m;
}).catch(() => {});

async function syncDesktopAppearance(value) {
  const a = value?.appearance;
  const theme = typeof a?.theme === 'string' ? a.theme : typeof value?.theme === 'string' ? value.theme : null;
  if (!theme) return;
  const accent = /^#[0-9a-f]{6}$/i.test(a?.accent || '') ? a.accent : null;
  const revision = typeof a?.revision === 'string' ? a.revision : `${theme}:${accent ?? ''}`;
  const { desktopAppearance } = await chrome.storage.local.get({ desktopAppearance: null }).catch(() => ({ desktopAppearance: null }));
  if (desktopAppearance?.revision === revision) return;
  await chrome.storage.local.set({ desktopAppearance: { theme, accent, revision } }).catch(() => {});
}

async function syncLanguage(lang) {
  const dir = LOCALE_DIRS[String(lang || '').toLowerCase()];
  if (!dir) return;
  const cacheKey = `${dir}@${chrome.runtime.getManifest().version}@${LOCALE_REVISION}`;
  const { uiLang } = await chrome.storage.local.get({ uiLang: '' });
  if (uiLang === cacheKey && uiMessages) return;
  try {
    const raw = await (await fetch(chrome.runtime.getURL(`_locales/${dir}/messages.json`))).json();
    const flat = {};
    for (const [k, v] of Object.entries(raw)) if (v && typeof v.message === 'string') flat[k] = v.message;
    uiMessages = flat;
    await chrome.storage.local.set({ uiLang: cacheKey, uiMessages: flat });
    createMenus();
  } catch {
    return;
  }
}

function extensionOf(name) {
  const base = String(name || '').split(/[?#]/)[0].split(/[\\/]/).pop() || '';
  const dot = base.lastIndexOf('.');
  return dot > 0 ? base.slice(dot + 1).toLowerCase() : '';
}

function notify(message, title = 'Multron Download Manager') {
  chrome.notifications
    .create({ type: 'basic', iconUrl: 'icons/icon128.png', title, message })
    .catch(() => {});
}

async function cookiesFor(urls) {
  const { sendCookies } = await settings();
  if (!sendCookies) return [];
  const seen = new Map();
  for (const url of urls.filter(Boolean)) {
    try {
      const list = await chrome.cookies.getAll({ url });
      for (const c of list) {
        seen.set(`${c.domain}|${c.path}|${c.name}`, {
          name: c.name,
          value: c.value,
          domain: c.domain,
          path: c.path,
          secure: c.secure,
          httpOnly: c.httpOnly,
          expirationDate: c.expirationDate
        });
      }
    } catch {
    }
  }
  return [...seen.values()];
}

async function send(req) {
  const cookieUrls = [req.url, req.referrer];
  if (req.kind === 'media' && isOn(req.url, 'instagram.com')) cookieUrls.push('https://www.instagram.com/');
  if (req.kind === 'media' && (isOn(req.url, 'youtube.com') || isOn(req.url, 'youtu.be'))) cookieUrls.push('https://www.youtube.com/');
  const body = {
    userAgent: navigator.userAgent,
    ...req,
    cookies: req.url.startsWith('magnet:') ? [] : await cookiesFor(cookieUrls)
  };
  let r;
  try {
    await ensureRunning();
    r = await call('download', body, 15000);
  } catch {
    if (!(await sendToDownloadPage())) notify(tr('Multron Download Manager is not running and could not be started. Start the app and try again.'));
    return false;
  }
  if (r.status === 401) {
    notify(tr('Approve this browser in the Multron Download Manager window, then try again.'), tr('Multron Download Manager: connection request'));
    forgetPing();
    return false;
  }
  if (r.ok && r.data?.browser) return 'browser';
  if (!r.ok) {
    notify(r.data?.error ?? tr('The app rejected the download (HTTP $1).', r.status));
    return false;
  }
  return true;
}

async function grabPage(tabId, pages = 0) {
  let page;
  try {
    page = await chrome.tabs.sendMessage(tabId, { type: 'grab', pages });
  } catch {
    return { error: 'Reload the page and try again (the extension is not active on it yet).' };
  }
  if (!page?.items?.length) {
    notify(tr('Nothing to download was found on this page.'));
    return { error: tr('Nothing to download was found on this page.') };
  }
  const hosts = [...new Set([page.pageUrl, ...page.items.map((i) => i.url)].map((u) => {
    try {
      return new URL(u).origin + '/';
    } catch {
      return null;
    }
  }).filter(Boolean))].slice(0, 12);
  const body = { ...page, userAgent: navigator.userAgent, cookies: await cookiesFor(hosts) };
  let r;
  try {
    await ensureRunning();
    r = await call('batch', body, 15000);
  } catch {
    if (!(await sendToDownloadPage())) notify(tr('Multron Download Manager is not running. Start the app and try again.'));
    return { error: 'Multron Download Manager is not running.' };
  }
  if (r.status === 401) {
    notify(tr('Approve this browser in the Multron Download Manager window, then try again.'), tr('Multron Download Manager: connection request'));
    return { error: 'Approve this browser in Multron Download Manager first.' };
  }
  if (!r.ok) return { error: r.data?.error ?? `HTTP ${r.status}` };
  return { ok: true, count: page.items.length };
}

function createMenus() {
  chrome.contextMenus.removeAll(() => {
    const add = (id, title, contexts) => chrome.contextMenus.create({ id, title, contexts });
    add('multron-link', tr('Download link with Multron Download Manager'), ['link']);
    add('multron-link-media', tr('Download video/audio from link with Multron Download Manager'), ['link']);
    add('multron-media', tr('Download this media with Multron Download Manager'), ['video', 'audio', 'image']);
    add('multron-page', tr('Download video on this page with Multron Download Manager'), ['page']);
    add('multron-grab', tr('Download all from this page with Multron Download Manager…'), ['page']);
    add('multron-selection', tr('Download selected link with Multron Download Manager'), ['selection']);
    add('multron-torrent', tr('Torrent with Multron Download Manager'), ['link']);
    const child = (id, title) => chrome.contextMenus.create({ id, title, contexts: ['link'], parentId: 'multron-torrent' });
    child('multron-torrent-download', tr('Download with Multron'));
    child('multron-torrent-system', tr('Watch in system player'));
    child('multron-torrent-browser', tr('Watch in browser'));
  });
}

const STORE_ID = 'hgkcmkfmkomikbfpgihbmilcbmbejlme';
const FOLDER_ID = 'ielbgieljlboakmkjbcclbbcdamibmed';
const isStoreCopy = chrome.runtime.id === STORE_ID;

function leaveForStoreCopy() {
  chrome.management?.uninstallSelf?.({ showConfirmDialog: false })?.catch?.(() => {});
}

chrome.runtime.onMessageExternal?.addListener((msg, sender, reply) => {
  if (msg?.type !== 'multron-store-copy') return;
  if (isStoreCopy && sender.id === FOLDER_ID) reply({ ok: true });
  else if (!isStoreCopy && chrome.runtime.id === FOLDER_ID && sender.id === STORE_ID) leaveForStoreCopy();
});

async function checkStoreCopy() {
  const other = isStoreCopy ? FOLDER_ID : chrome.runtime.id === FOLDER_ID ? STORE_ID : null;
  if (!other) return;
  const answer = await chrome.runtime.sendMessage(other, { type: 'multron-store-copy' }).catch(() => null);
  if (!isStoreCopy && answer?.ok) leaveForStoreCopy();
}

chrome.runtime.onInstalled.addListener(async (details) => {
  checkStoreCopy();
  createMenus();
  if (details.reason === 'install') {
    await chrome.storage.local.set({ autoPairPending: true });
    const access = await chrome.permissions.contains({ origins: ['<all_urls>'] }).catch(() => true);
    if (!access) chrome.tabs.create({ url: chrome.runtime.getURL('popup.html') });
    if (!(await ping(true)) && (await appInstalled()) === false) await openDownloadPage(true);
    return;
  }
  ping(true);
});
chrome.runtime.onStartup?.addListener(() => {
  checkStoreCopy();
  createMenus();
  ping(true);
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const page = info.pageUrl || tab?.url || '';
  const title = tab?.title || null;
  switch (info.menuItemId) {
    case 'multron-link':
      await send({ url: info.linkUrl, kind: 'auto', referrer: page });
      break;
    case 'multron-link-media':
      await send({ url: info.linkUrl, kind: 'media', referrer: page });
      break;
    case 'multron-media': {
      const src = info.srcUrl || '';
      if (!src || src.startsWith('blob:') || src.startsWith('data:')) {
        await send({ url: page, kind: 'media', pageTitle: title, referrer: page });
      } else {
        await send({ url: src, kind: isMediaUrl(page) ? 'media' : 'auto', referrer: page, pageTitle: title });
      }
      break;
    }
    case 'multron-page':
      await send({ url: page, kind: 'media', pageTitle: title, referrer: page });
      break;
    case 'multron-grab':
      if (tab?.id !== undefined) await grabPage(tab.id, 0);
      break;
    case 'multron-torrent-download':
      if (isTorrentLink(info.linkUrl)) await send({ url: info.linkUrl, kind: 'torrent', referrer: page });
      else notify(tr('This link is not a magnet or torrent link.'));
      break;
    case 'multron-torrent-system':
      await watchTorrent(info.linkUrl, 'system', page, info.selectionText || null);
      break;
    case 'multron-torrent-browser':
      await watchTorrent(info.linkUrl, 'browser', page, info.selectionText || null);
      break;
    case 'multron-selection': {
      const text = (info.selectionText || '').trim();
      if (/^(https?:\/\/|magnet:)/i.test(text)) await send({ url: text, kind: 'auto', referrer: page });
      else notify(tr('The selection is not a link.'));
      break;
    }
  }
});

const decidesFilename = !!chrome.downloads.onDeterminingFilename;

if (decidesFilename) {
  chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
    const url = item.finalUrl || item.url || '';
    if (ownDownloads.has(url) || !/^https?:/i.test(url)) {
      ownDownloads.delete(url);
      suggest();
      return;
    }
    takeOver(item, url, () => suggest()).catch(() => suggest());
    return true;
  });
} else {
  chrome.downloads.onCreated.addListener((item) => {
    const url = item.finalUrl || item.url || '';
    if (ownDownloads.has(url)) {
      ownDownloads.delete(url);
      return;
    }
    if (!/^https?:/i.test(url)) return;
    chrome.downloads.pause(item.id).catch(() => {});
    const resume = () => chrome.downloads.resume(item.id).catch(() => {});
    takeOver(item, url, resume).catch(resume);
  });
}

async function waitForApproval(ms) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    await new Promise((r) => setTimeout(r, 2000));
    const info = await ping(true);
    if (info?.paired) return true;
  }
  return false;
}

const TRACKERS = {
  rutracker: { origin: 'https://rutracker.org', torrent: '/forum/dl.php', torrentKey: 't' },
  nnmclub: { origin: 'https://nnmclub.to', torrent: '/forum/download.php', torrentKey: 'id' }
};
let jobsPolling = false;
let jobsWanted = false;
const ownTrackerTabs = new Map();

function jobAllowed(job) {
  const t = TRACKERS[job?.provider];
  if (!t || job.version !== 1) return false;
  let u;
  try {
    u = new URL(job.url);
  } catch {
    return false;
  }
  if (u.origin !== t.origin) return false;
  if (job.op === 'search') return u.pathname === '/forum/tracker.php';
  if (job.op === 'check') return u.pathname === '/forum/index.php';
  if (job.op === 'torrent') return u.pathname === t.torrent && u.searchParams.has(t.torrentKey);
  return false;
}

function toBase64(buf) {
  const bytes = new Uint8Array(buf);
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

async function workerFetch(url) {
  const res = await fetch(url, { credentials: 'include', redirect: 'follow', signal: AbortSignal.timeout(30000) });
  const buf = await res.arrayBuffer();
  if (buf.byteLength > 12 * 1024 * 1024) return { error: 'the answer from the site is too large' };
  return {
    status: res.status,
    finalUrl: res.url,
    contentType: res.headers.get('content-type'),
    cfMitigated: res.headers.get('cf-mitigated'),
    retryAfter: res.headers.get('retry-after'),
    body: toBase64(buf)
  };
}

function waitForTab(tabId, timeoutMs) {
  return new Promise((resolve) => {
    const done = (ok) => {
      clearTimeout(timer);
      chrome.tabs.onUpdated.removeListener(listener);
      chrome.tabs.onRemoved.removeListener(removed);
      resolve(ok);
    };
    const listener = (id, info) => id === tabId && info.status === 'complete' && done(true);
    const removed = (id) => id === tabId && done(false);
    const timer = setTimeout(() => done(false), timeoutMs);
    chrome.tabs.onUpdated.addListener(listener);
    chrome.tabs.onRemoved.addListener(removed);
  });
}

async function siteTab(origin, open) {
  const tabs = await chrome.tabs.query({ url: `${origin}/*` }).catch(() => []);
  const tab = tabs.find((t) => t.status === 'complete') || tabs[0];
  if (tab) return tab.id;
  if (!open) return null;
  const own = ownTrackerTabs.get(origin);
  if (own !== undefined) {
    const still = await chrome.tabs.get(own).catch(() => null);
    if (still) return own;
  }
  const created = await chrome.tabs.create({ url: `${origin}/forum/index.php`, active: false });
  ownTrackerTabs.set(origin, created.id);
  await waitForTab(created.id, 25000);
  return created.id;
}

async function askTab(tabId, job) {
  try {
    return await chrome.tabs.sendMessage(tabId, { type: 'multron-fetch', url: job.url });
  } catch {
    return null;
  }
}

const challenged = (r) => r && !r.error && ((r.cfMitigated || '').toLowerCase() === 'challenge' || r.status === 403 || r.status === 503);

async function runJob(job) {
  const origin = TRACKERS[job.provider].origin;
  const existing = await siteTab(origin, false);
  let r = existing !== null ? await askTab(existing, job) : null;
  if (!r) r = await workerFetch(job.url).catch(() => null);
  if (!r || challenged(r)) {
    const tabId = await siteTab(origin, true);
    const fromTab = tabId !== null ? await askTab(tabId, job) : null;
    if (fromTab) r = fromTab;
  }
  if (!r) return { error: 'network error' };
  return r;
}

async function handleJob(job, port) {
  const result = { id: job.id, ok: false };
  try {
    if (!jobAllowed(job)) throw new Error('not_allowed');
    const r = await runJob(job);
    if (r.error) throw new Error(r.error);
    Object.assign(result, r, { ok: true });
  } catch (e) {
    result.error = e?.message || 'network error';
  }
  await fetch(`http://127.0.0.1:${port}/api/jobs/result`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(result)
  }).catch(() => {});
}

async function pollJobs() {
  if (jobsPolling) return;
  jobsPolling = true;
  try {
    while (jobsWanted) {
      const { port } = await settings();
      let res;
      try {
        res = await fetch(`http://127.0.0.1:${port}/api/jobs/next`, { signal: AbortSignal.timeout(35000) });
      } catch {
        await sleep(15000);
        continue;
      }
      if (res.status === 204) continue;
      if (!res.ok) {
        await sleep(res.status === 401 ? 30000 : 10000);
        continue;
      }
      const job = await res.json().catch(() => null);
      if (job?.id) handleJob(job, port);
    }
  } finally {
    jobsPolling = false;
  }
}

function syncBrowserJobs(value) {
  const wanted = !!value?.browserJobs && !!value?.paired;
  if (wanted === jobsWanted && (!wanted || jobsPolling)) return;
  jobsWanted = wanted;
  if (jobsWanted) {
    chrome.alarms?.create('multron-jobs', { periodInMinutes: 1 });
    pollJobs();
  } else {
    chrome.alarms?.clear('multron-jobs');
  }
}

chrome.alarms?.onAlarm.addListener((alarm) => {
  if (alarm.name === 'multron-jobs') ping(true).catch(() => {});
});

function isOwnStream(url) {
  try {
    const u = new URL(url);
    return ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname) && /^\/(play|stream)\//.test(u.pathname);
  } catch {
    return false;
  }
}

function isTorrentLink(url) {
  const s = String(url || '').trim();
  if (/^magnet:\?/i.test(s)) return /xt=urn:bt(ih|mh):/i.test(s);
  let u;
  try {
    u = new URL(s);
  } catch {
    return false;
  }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
  const p = u.pathname.toLowerCase();
  const q = u.search.toLowerCase();
  return (
    p.endsWith('.torrent') ||
    (p.endsWith('/dl.php') && q.includes('t=')) ||
    (p.endsWith('/download.php') && (q.includes('id=') || q.includes('t='))) ||
    p.includes('/torrent/download/') ||
    p.includes('/download/torrent/')
  );
}

async function watchTorrent(url, mode, page, title) {
  if (!isTorrentLink(url)) {
    notify(tr('This link is not a magnet or torrent link.'));
    return;
  }
  const body = {
    source: url,
    mode,
    title,
    referrer: page || null,
    userAgent: navigator.userAgent,
    cookies: url.startsWith('magnet:') ? [] : await cookiesFor([url, page])
  };
  let r;
  try {
    await ensureRunning();
    r = await call('play', body, 15000);
  } catch {
    if (!(await sendToDownloadPage())) notify(tr('Multron Download Manager is not running and could not be started. Start the app and try again.'));
    return;
  }
  if (r.status === 401) {
    notify(tr('Approve this browser in the Multron Download Manager window, then try again.'), tr('Multron Download Manager: connection request'));
    await ping(true);
    return;
  }
  if (!r.ok || !r.data?.id) {
    notify(r.data?.error || tr('The video could not be prepared.'));
    return;
  }
  await chrome.storage.session?.set({ [`play:${r.data.id}`]: body }).catch(() => {});
  const big = mode === 'browser';
  await chrome.windows
    .create({ url: chrome.runtime.getURL(`preview.html?id=${encodeURIComponent(r.data.id)}`), type: 'popup', width: big ? 980 : 460, height: big ? 640 : 380 })
    .catch(() => chrome.tabs.create({ url: chrome.runtime.getURL(`preview.html?id=${encodeURIComponent(r.data.id)}`) }));
}

function pathOfUrl(u) {
  try {
    return new URL(u).pathname.toLowerCase();
  } catch {
    return '';
  }
}

async function takeOver(item, url, giveBack) {
  if (isOwnStream(url)) return giveBack();
  const s = await settings();
  const name = item.filename ? item.filename.split(/[\\/]/).pop() : '';
  const torrent = name.toLowerCase().endsWith('.torrent') || pathOfUrl(item.finalUrl || url).endsWith('.torrent');
  if (!s.intercept && !(torrent && s.interceptMagnets)) return giveBack();
  const host = hostOf(url);
  const skip = s.skipDomains
    .split(/[\s,]+/)
    .map((d) => d.trim().toLowerCase())
    .filter(Boolean);
  if (skip.some((d) => host === d || host.endsWith('.' + d))) return giveBack();
  const skipTypes = String(s.skipExtensions || '')
    .split(/[\s,]+/)
    .map((e) => e.trim().replace(/^\./, '').toLowerCase())
    .filter(Boolean);
  const type = extensionOf(item.filename) || extensionOf(item.finalUrl || url);
  if (type && skipTypes.includes(type)) return giveBack();
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize;
  if (!torrent && s.minSizeKB > 0 && size > 0 && size < s.minSizeKB * 1024) return giveBack();

  const info = await ensureRunning();
  if (!info) return giveBack();
  if (!info.paired) {
    call('pair', {}, 4000).catch(() => {});
    notify(tr('Approve this browser in the Multron Download Manager window. The download waits until then.'), tr('Multron Download Manager: connection request'));
    if (!(await waitForApproval(60000))) return giveBack();
  }

  try {
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id });
  } catch {
  }
  const filename = item.filename ? item.filename.split(/[\\/]/).pop() : null;
  const ok = await send({
    url,
    kind: torrent ? 'torrent' : 'auto',
    filename,
    referrer: item.referrer || null,
    total: item.totalBytes > 0 ? item.totalBytes : null,
    browserFallback: true
  });
  if (ok !== true) {
    ownDownloads.add(url);
    chrome.downloads.download({ url }).catch(() => ownDownloads.delete(url));
  }
}

const STREAM_LIMIT = 15;
const MANIFEST_TYPES = /^(application\/(vnd\.apple\.mpegurl|x-mpegurl)|audio\/(mpegurl|x-mpegurl))$/;
const MEDIA_EXT = /\.(mp4|m4v|webm|mkv|mov|flv|m4a|mp3|ogg|oga|opus|wav|flac)$/;
const SEGMENT = /\.(ts|m4s|aac|cmfv|cmfa|vtt)$|\/(seg|segment|chunk|frag|fragment)[-_]?\d|[?&](range|bytes|segment)=/i;
const SKIP_HOSTS = /(^|\.)(googlevideo\.com|youtube\.com|ytimg\.com|doubleclick\.net|googlesyndication\.com)$/;
const streams = new Map();
let streamsLoaded = null;

function loadStreams() {
  streamsLoaded ??= (chrome.storage.session?.get('streams') ?? Promise.resolve({}))
    .then((v) => {
      for (const [tab, list] of Object.entries(v?.streams || {})) streams.set(Number(tab), list);
    })
    .catch(() => {});
  return streamsLoaded;
}

let saveTimer = 0;
function saveStreams() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    chrome.storage.session?.set({ streams: Object.fromEntries(streams) }).catch(() => {});
  }, 500);
}

function header(headers, name) {
  return headers?.find((h) => h.name.toLowerCase() === name)?.value || '';
}

const MEDIA_HINT = /\.(m3u8|mpd|mp4|m4v|webm|mkv|mov|flv|m4a|mp3|ogg|oga|opus|wav|flac)([?#]|$)/i;

function maybeMedia(d) {
  const type = header(d.responseHeaders, 'content-type').split(';')[0].trim().toLowerCase();
  return MANIFEST_TYPES.test(type) || type === 'application/dash+xml' || /^(video|audio)\//.test(type) || MEDIA_HINT.test(d.url);
}

function streamOf(d) {
  if (!maybeMedia(d)) return null;
  let u;
  try {
    u = new URL(d.url);
  } catch {
    return null;
  }
  if (!/^https?:$/.test(u.protocol) || SKIP_HOSTS.test(u.hostname)) return null;
  const type = header(d.responseHeaders, 'content-type').split(';')[0].trim().toLowerCase();
  const path = u.pathname.toLowerCase();
  let kind = null;
  if (MANIFEST_TYPES.test(type) || path.endsWith('.m3u8')) kind = 'hls';
  else if (type === 'application/dash+xml' || path.endsWith('.mpd')) kind = 'dash';
  else if ((/^(video|audio)\//.test(type) && type !== 'video/mp2t') || MEDIA_EXT.test(path)) kind = 'file';
  if (!kind) return null;
  if (kind === 'file' && SEGMENT.test(u.pathname + u.search)) return null;
  const range = header(d.responseHeaders, 'content-range').match(/\/(\d+)\s*$/);
  const length = Number(header(d.responseHeaders, 'content-length')) || 0;
  const size = range ? Number(range[1]) : d.statusCode === 200 ? length : 0;
  if (kind === 'file' && size && size < 512 * 1024) return null;
  const disposition = header(d.responseHeaders, 'content-disposition').match(/filename\*?=(?:UTF-8'')?"?([^";]+)/i);
  const raw = disposition ? disposition[1] : u.pathname.split('/').pop() || u.hostname;
  let name = raw;
  try {
    name = decodeURIComponent(raw);
  } catch {
  }
  return { url: d.url, kind, type, size, name, at: Date.now() };
}

function notifyStreams(tabId) {
  chrome.tabs.sendMessage(tabId, { type: 'streams', list: streams.get(tabId) || [] }, { frameId: 0 }).catch(() => {});
}

chrome.webRequest?.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0 || d.statusCode >= 400) return;
    const found = streamOf(d);
    if (!found) return;
    loadStreams().then(() => {
      const list = streams.get(d.tabId) || [];
      const known = list.find((s) => s.url === found.url);
      if (known) {
        if (found.size > known.size) known.size = found.size;
        return;
      }
      list.push(found);
      streams.set(d.tabId, list.slice(-STREAM_LIMIT));
      saveStreams();
      notifyStreams(d.tabId);
    });
  },
  { urls: ['http://*/*', 'https://*/*'], types: ['media', 'xmlhttprequest', 'other', 'object'] },
  ['responseHeaders']
);

const tabPages = new Map();
chrome.tabs.onUpdated.addListener((tabId, info) => {
  if (!info.url) return;
  const page = info.url.split('#')[0];
  if (tabPages.has(tabId) && tabPages.get(tabId) !== page) {
    loadStreams().then(() => {
      streams.delete(tabId);
      saveStreams();
      notifyStreams(tabId);
    });
  }
  tabPages.set(tabId, page);
});
chrome.tabs.onRemoved.addListener((tabId) => {
  tabPages.delete(tabId);
  loadStreams().then(() => {
    if (streams.delete(tabId)) saveStreams();
  });
});

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  (async () => {
    switch (msg?.type) {
      case 'streams':
        await loadStreams();
        reply(sender?.tab?.id != null ? streams.get(sender.tab.id) || [] : []);
        break;
      case 'ping':
        if (msg.force) forgetPing();
        reply(await ping(!!msg.force));
        break;
      case 'pair': {
        try {
          const r = await call('pair', {}, 4000);
          forgetPing();
          reply(r.data ?? { paired: false });
        } catch {
          reply(null);
        }
        break;
      }
      case 'app-state':
        reply({ installed: await appInstalled() });
        break;
      case 'launch':
        forgetPing();
        reply(await ensureRunning());
        break;
      case 'get-app':
        reply(await openDownloadPage(true));
        break;
      case 'grab-page':
        reply(await grabPage(msg.tabId, msg.pages));
        break;
      case 'link-download': {
        const payload = { referrer: sender?.tab?.url ?? null, ...msg.payload, browserFallback: true };
        if (!(await ensureRunning())) {
          ownDownloads.add(payload.url);
          chrome.downloads.download({ url: payload.url }).catch(() => ownDownloads.delete(payload.url));
          reply('browser');
        } else {
          const result = await send(payload);
          reply(result === 'browser' ? 'navigate' : result);
        }
        break;
      }
      case 'download':
        reply(await send({ referrer: sender?.tab?.url ?? null, ...msg.payload }));
        break;
      case 'frame-magnet': {
        const payload = msg.payload || {};
        if (!/^magnet:\?/i.test(String(payload.url || '')) || !isTorrentLink(payload.url)) {
          reply(false);
          break;
        }
        const ok = await send({ url: payload.url, kind: 'torrent', pageTitle: payload.pageTitle || null, referrer: sender?.tab?.url ?? null });
        if (sender?.tab?.id != null) chrome.tabs.sendMessage(sender.tab.id, { type: 'multron-toast', ok: !!ok }, { frameId: 0 }).catch(() => {});
        reply(!!ok);
        break;
      }
      case 'settings':
        ping().catch(() => {});
        reply(await settings());
        break;
      case 'title':
        reply(await lookupTitle(String(msg.url || '')));
        break;
      case 'sizes':
        reply(await qualitySizes(String(msg.url || '')));
        break;
      default:
        reply(null);
    }
  })();
  return true;
});

chrome.alarms?.create('multron-ping', { periodInMinutes: 0.5 });
chrome.alarms?.onAlarm.addListener((alarm) => {
  if (alarm.name === 'multron-ping') ping(true);
});

createMenus();
ping(true);
