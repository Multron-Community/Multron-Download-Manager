if (typeof importScripts === 'function') {
  importScripts('sites.js');
  importScripts('jobs.js');
}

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

async function insist(ask, most) {
  for (let tries = 1; ; tries++) {
    try {
      return await ask();
    } catch (e) {
      if (tries >= most || e?.name === 'AbortError') throw e;
      await sleep(Math.min(1200, 150 * 2 ** (tries - 1)));
    }
  }
}

function deliver(path, body) {
  const request = { ...body, requestId: crypto.randomUUID() };
  return insist(() => call(path, request, 15000), 6);
}

const PING_PATIENCE = 4500;
const SEEN_LATELY = 60000;
let appSeen = 0;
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
    const r = await call('ping', {}, PING_PATIENCE);
    value = r.ok ? r.data : null;
    if (value) appSeen = Date.now();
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

async function findApp() {
  let slow = 0;
  for (const wait of [100, 250, 500, 0]) {
    const asked = Date.now();
    const info = await ping(true);
    if (Date.now() - asked > 600) slow += Date.now() - appSeen < SEEN_LATELY ? 1 : 2;
    if (info || !wait || slow > 1) return info;
    await sleep(wait);
  }
  return null;
}

async function ensureRunning() {
  const info = await findApp();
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

function failureReason(text) {
  const line = String(text || '')
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean)
    .pop();
  const reason = (line || '').replace(/^ERROR:\s*/, '');
  return reason.length > 180 ? `${reason.slice(0, 179)}…` : reason;
}

const hasSizes = (info) => Object.keys(info?.sizes || {}).length > 0;

async function askSizes(url, more) {
  try {
    const r = await insist(() => call('sizes', { url, ...more }, 100000), 4);
    if (r.ok && r.data?.sizes) return { sizes: r.data.sizes, heights: r.data.heights || [], audioOnly: r.data.audioOnly === true };
    return { error: failureReason(r.data?.error), refused: r.status === 401 || r.status === 403 };
  } catch {
    return { error: '', refused: true };
  }
}

async function findSizes(url, tab) {
  const first = await askSizes(url);
  if (hasSizes(first) || first.refused) return first;
  const cookies = await cookiesFor([url], tab);
  if (!cookies.length) return first;
  const second = await askSizes(url, { cookies, referrer: tab?.url || null, userAgent: navigator.userAgent });
  if (hasSizes(second)) return second;
  return first.sizes ? first : { error: second.error || first.error };
}

function cached(store, url, look) {
  if (!store.has(url)) {
    const pending = look().then((info) => {
      if (!hasSizes(info)) store.delete(url);
      return info;
    });
    store.set(url, pending);
    if (store.size > 50) store.delete(store.keys().next().value);
  }
  return store.get(url);
}

const qualitySizes = (url, tab) => (url ? cached(sizeCache, url, () => findSizes(url, tab)) : Promise.resolve(null));

const pageSizeCache = new Map();
const SIZE_HEIGHTS = [6480, 4320, 2880, 2160, 1440, 1080, 720, 480, 360, 240, 144];

function youtubeVideo(url) {
  if (!isOn(url, 'youtube.com') && !isOn(url, 'youtu.be')) return null;
  const u = new URL(url);
  const id = u.searchParams.get('v') || u.pathname.split('/').filter(Boolean).pop() || '';
  return /^[\w-]{11}$/.test(id) ? id : null;
}

function objectAt(text, start) {
  let depth = 0;
  let quoted = false;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '\\') i++;
      else if (c === '"') quoted = false;
    } else if (c === '"') quoted = true;
    else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return JSON.parse(text.slice(start, i + 1));
  }
  return null;
}

function playerSizes(player) {
  const data = player?.streamingData;
  if (!data || player.videoDetails?.isLive) return null;
  const seconds = Number(player.videoDetails?.lengthSeconds) || 0;
  const formats = [...(data.adaptiveFormats || []), ...(data.formats || [])].map((f) => {
    const codecs = /codecs="([^"]*)"/.exec(f.mimeType || '')?.[1] || '';
    const bytes = Number(f.contentLength) || 0;
    const rate = Number(f.averageBitrate || f.bitrate) || 0;
    return {
      height: Number(f.height) || 0,
      codecs,
      both: codecs.includes(','),
      size: bytes || Math.round(((Number(f.approxDurationMs) / 1000 || seconds) * rate) / 8),
      exact: bytes > 0,
      rate,
      fps: Number(f.fps) || 0,
      channels: Number(f.audioChannels) || 0,
      plain: !/HDR/.test(f.qualityLabel || ''),
      own: f.audioTrack ? f.audioTrack.audioIsDefault === true : true,
      even: f.isDrc !== true
    };
  }).filter((f) => f.size > 0 && f.channels <= 2);
  const best = (list, rank) => list.reduce((a, b) => {
    if (!a) return b;
    const [x, y] = [rank(a), rank(b)];
    const at = x.findIndex((v, i) => v !== y[i]);
    return at >= 0 && y[at] > x[at] ? b : a;
  }, null);
  const videos = formats.filter((f) => f.height > 0);
  const sound = (codec) => best(formats.filter((f) => !f.height), (f) => [+f.codecs.startsWith(codec), +f.own, +f.even, f.rate]);
  const codecRank = (f) => (/^avc1/.test(f.codecs) ? 3 : /^vp0?9/.test(f.codecs) ? 2 : /^av01/.test(f.codecs) ? 1 : 0);
  const aac = sound('mp4a');
  const opus = sound('opus');
  const sizes = {};
  const tell = (id, cap) => {
    const within = videos.filter((f) => f.height <= cap);
    const pool = within.length ? within : videos;
    if (!pool.length) return;
    const top = within.length ? Math.max(...pool.map((f) => f.height)) : Math.min(...pool.map((f) => f.height));
    const video = best(pool.filter((f) => f.height === top), (f) => [+f.plain, codecRank(f), f.fps, f.rate]);
    if (!video.both && !aac) return;
    sizes[id] = video.both ? { size: video.size, exact: video.exact } : { size: video.size + aac.size, exact: video.exact && aac.exact };
  };
  tell('best', Infinity);
  for (const h of SIZE_HEIGHTS) tell(String(h), h);
  if (aac) {
    sizes['audio-m4a'] = { size: aac.size, exact: aac.exact };
    sizes['audio-aac'] = { size: aac.size, exact: false };
  }
  if (opus) sizes['audio-opus'] = { size: opus.size, exact: false };
  if (seconds) for (const [id, rate] of [['mp3', 30625], ['vorbis', 48000], ['wav', 192000], ['flac', 200000], ['alac', 200000]]) sizes[`audio-${id}`] = { size: seconds * rate, exact: false };
  return videos.length || aac ? { sizes, heights: [...new Set(videos.map((f) => f.height))].sort((a, b) => b - a), audioOnly: false } : null;
}

async function readPageSizes(url, tab) {
  const id = youtubeVideo(url);
  if (!id) return null;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 12000);
  try {
    const res = await fetch(`https://www.youtube.com/watch?v=${id}`, { signal: ctrl.signal, credentials: tab?.incognito ? 'omit' : 'include' });
    const page = res.ok ? await res.text() : '';
    const at = /ytInitialPlayerResponse\s*=\s*\{/.exec(page);
    return at ? playerSizes(objectAt(page, at.index + at[0].length - 1)) : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

const pageSizes = (url, tab) => cached(pageSizeCache, url, () => readPageSizes(url, tab));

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
const textsReady = chrome.storage.local
  .get({ uiMessages: null })
  .then(({ uiMessages: m }) => {
    if (m && typeof m === 'object') uiMessages ??= m;
  })
  .catch(() => {});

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

const ownLogin = (from) => !!from?.incognito || !!(from?.cookieStoreId && from.cookieStoreId !== 'firefox-default');

async function cookieStore(from) {
  if (from?.cookieStoreId) return from.cookieStoreId;
  if (!from?.incognito) return undefined;
  const stores = await chrome.cookies.getAllCookieStores().catch(() => []);
  return (stores.find((s) => s.tabIds?.includes(from.tabId ?? from.id)) ?? stores.find((s) => s.id !== '0'))?.id ?? null;
}

async function cookiesFor(urls, from) {
  const { sendCookies } = await settings();
  if (!sendCookies) return [];
  const storeId = await cookieStore(from);
  if (storeId === null) return [];
  const seen = new Map();
  for (const url of urls.filter(Boolean)) {
    try {
      const list = await chrome.cookies.getAll(storeId ? { url, storeId } : { url });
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

const LONGEST_NAME = 300;
const short = (s) => (typeof s === 'string' && s.length > LONGEST_NAME ? s.slice(0, LONGEST_NAME - 20) + s.slice(-20) : s);

const PER_TAB = 60;
const PER_TAB_TIME = 10000;
const sentByTab = new Map();
function tooMany(tabId) {
  if (tabId == null) return false;
  const now = Date.now();
  const recent = (sentByTab.get(tabId) ?? []).filter((t) => now - t < PER_TAB_TIME);
  if (recent.length < PER_TAB) recent.push(now);
  else return true;
  sentByTab.set(tabId, recent);
  return false;
}
chrome.tabs.onRemoved.addListener((tabId) => sentByTab.delete(tabId));

async function send(req, from) {
  const cookieUrls = [req.url, req.referrer];
  if (req.kind === 'media' && isOn(req.url, 'instagram.com')) cookieUrls.push('https://www.instagram.com/');
  if (req.kind === 'media' && (isOn(req.url, 'youtube.com') || isOn(req.url, 'youtu.be'))) cookieUrls.push('https://www.youtube.com/');
  const body = {
    userAgent: navigator.userAgent,
    ...req,
    ...('pageTitle' in req ? { pageTitle: short(req.pageTitle) } : {}),
    ...('filename' in req ? { filename: short(req.filename) } : {}),
    cookies: /^magnet:/i.test(req.url) ? [] : await cookiesFor(cookieUrls, from)
  };
  let r;
  try {
    await ensureRunning();
    r = await deliver('download', body);
  } catch {
    if (!(await sendToDownloadPage())) notify(tr('Multron Download Manager is not running and could not be started. Start the app and try again.'));
    return false;
  }
  if (r.status === 401) {
    notify(tr('Approve this browser in the Multron Download Manager window, then try again.'), tr('Multron Download Manager: connection request'));
    forgetPing();
    return false;
  }
  if (r.ok && r.data?.browser) return r.data.busy ? 'busy' : 'browser';
  if (!r.ok) {
    notify(r.data?.error ?? tr('The app rejected the download (HTTP $1).', r.status));
    return false;
  }
  return true;
}

async function grabPage(tabId, pages = 0) {
  const tab = await chrome.tabs.get(tabId).catch(() => null);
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
  const items = page.items.map((i) => ('name' in i ? { ...i, name: short(i.name) } : i));
  const body = { ...page, pageTitle: short(page.pageTitle), items, userAgent: navigator.userAgent, cookies: await cookiesFor(hosts, tab) };
  let r;
  try {
    await ensureRunning();
    r = await deliver('batch', body);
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

let menusMade = Promise.resolve();
const createMenus = () => (menusMade = menusMade.then(makeMenus).catch(() => {}));

function menuItems() {
  const items = [];
  const add = (id, title, contexts, parentId) => items.push({ id, title, contexts, ...(parentId && { parentId }) });
  add('multron-link', tr('Download link with Multron Download Manager'), ['link']);
  add('multron-link-media', tr('Download video/audio from link with Multron Download Manager'), ['link']);
  add('multron-media', tr('Download this media with Multron Download Manager'), ['video', 'audio', 'image']);
  add('multron-page', tr('Download video on this page with Multron Download Manager'), ['page']);
  add('multron-grab', tr('Download all from this page with Multron Download Manager…'), ['page']);
  add('multron-selection', tr('Download selected link with Multron Download Manager'), ['selection']);
  add('multron-torrent', tr('Torrent with Multron Download Manager'), ['link']);
  add('multron-torrent-download', tr('Download with Multron'), ['link'], 'multron-torrent');
  add('multron-torrent-system', tr('Watch in system player'), ['link'], 'multron-torrent');
  add('multron-torrent-browser', tr('Watch in browser'), ['link'], 'multron-torrent');
  return items;
}

async function makeMenus() {
  await textsReady;
  const items = menuItems();
  const wanted = JSON.stringify(items);
  const { menus } = (await chrome.storage.session?.get('menus')) ?? {};
  if (menus === wanted) return;
  await new Promise((done) => chrome.contextMenus.removeAll(done));
  for (const item of items) chrome.contextMenus.create(item, () => void chrome.runtime.lastError);
  await chrome.storage.session?.set({ menus: wanted });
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
    if (!(await findApp()) && (await appInstalled()) === false) await openDownloadPage(true);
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
      await send({ url: info.linkUrl, kind: 'auto', referrer: page }, tab);
      break;
    case 'multron-link-media':
      await send({ url: info.linkUrl, kind: 'media', referrer: page }, tab);
      break;
    case 'multron-media': {
      const src = info.srcUrl || '';
      if (!src || src.startsWith('blob:') || src.startsWith('data:')) {
        await send({ url: page, kind: 'media', pageTitle: title, referrer: page }, tab);
      } else {
        await send({ url: src, kind: MultronSites.mediaSite(page) ? 'media' : 'auto', referrer: page, pageTitle: title }, tab);
      }
      break;
    }
    case 'multron-page':
      await send({ url: page, kind: 'media', pageTitle: title, referrer: page }, tab);
      break;
    case 'multron-grab':
      if (tab?.id !== undefined) await grabPage(tab.id, 0);
      break;
    case 'multron-torrent-download':
      if (isTorrentLink(info.linkUrl)) await send({ url: info.linkUrl, kind: 'torrent', referrer: page }, tab);
      else notify(tr('This link is not a magnet or torrent link.'));
      break;
    case 'multron-torrent-system':
      await watchTorrent(info.linkUrl, 'system', page, info.selectionText || null, tab);
      break;
    case 'multron-torrent-browser':
      await watchTorrent(info.linkUrl, 'browser', page, info.selectionText || null, tab);
      break;
    case 'multron-selection': {
      const text = (info.selectionText || '').trim();
      if (/^(https?:\/\/|magnet:)/i.test(text)) await send({ url: text, kind: 'auto', referrer: page }, tab);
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

async function watchTorrent(url, mode, page, title, from) {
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
    cookies: /^magnet:/i.test(url) ? [] : await cookiesFor([url, page], from)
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

const FORMS = ['main_frame', 'sub_frame'];
let formPosts = null;

async function formsSent() {
  formPosts ??= Promise.resolve(chrome.storage.session?.get({ formPosts: [] }))
    .then((v) => new Set(v?.formPosts ?? []))
    .catch(() => new Set());
  return formPosts;
}

chrome.webRequest?.onBeforeRequest.addListener(
  (d) => {
    formsSent().then((sent) => {
      if (d.method !== 'POST' && !sent.has(d.url)) return;
      sent.delete(d.url);
      if (d.method === 'POST') sent.add(d.url);
      if (sent.size > 30) sent.delete(sent.values().next().value);
      chrome.storage.session?.set({ formPosts: [...sent] }).catch(() => {});
    });
  },
  { urls: ['http://*/*', 'https://*/*'], types: FORMS }
);

async function dropFromBrowser(id) {
  try {
    await chrome.downloads.cancel(id);
    await chrome.downloads.erase({ id });
  } catch {}
}

async function takeOver(item, url, giveBack) {
  if (isOwnStream(url) || (await formsSent()).has(url)) return giveBack();
  const s = await settings();
  const name = item.filename ? item.filename.split(/[\\/]/).pop() : '';
  const torrent = name.toLowerCase().endsWith('.torrent') || pathOfUrl(item.finalUrl || url).endsWith('.torrent');
  if (!s.intercept && !(torrent && s.interceptMagnets)) return giveBack();
  if (MultronSites.skippedSite(s.skipDomains, url)) return giveBack();
  if (MultronSites.skippedType(s.skipExtensions, extensionOf(item.filename) || extensionOf(item.finalUrl || url))) return giveBack();
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize;
  if (!torrent && s.minSizeKB > 0 && size > 0 && size < s.minSizeKB * 1024) return giveBack();

  const info = await ensureRunning();
  if (!info) return giveBack();
  if (!info.paired) {
    call('pair', {}, 4000).catch(() => {});
    notify(tr('Approve this browser in the Multron Download Manager window. The download waits until then.'), tr('Multron Download Manager: connection request'));
    if (!(await waitForApproval(60000))) return giveBack();
  }

  const request = {
    url,
    kind: torrent ? 'torrent' : 'auto',
    filename: name || null,
    referrer: item.referrer || null,
    total: item.totalBytes > 0 ? item.totalBytes : null,
    browserFallback: true
  };
  const answer = await send(request, item);
  if (answer === true) return dropFromBrowser(item.id);
  if (answer !== 'busy' || ownLogin(item)) return giveBack();
  await dropFromBrowser(item.id);
  if ((await send(request, item)) === true) return;
  ownDownloads.add(url);
  chrome.downloads.download({ url }).catch(() => ownDownloads.delete(url));
}

const STREAM_LIMIT = 15;
const MANIFEST_TYPES = /^(application\/(vnd\.apple\.mpegurl|x-mpegurl)|audio\/(mpegurl|x-mpegurl))$/;
const MEDIA_EXT = /\.(mp4|m4v|webm|mkv|mov|flv|m4a|mp3|ogg|oga|opus|wav|flac)$/;
const SEGMENT = /\.(ts|m4s|aac|cmfv|cmfa|vtt)$|\/(seg|segment|chunk|frag|fragment)[-_]?\d|[?&](range|bytes|segment)=/i;
const SKIP_HOSTS = /(^|\.)(googlevideo\.com|youtube\.com|ytimg\.com|doubleclick\.net|googlesyndication\.com)$/;
const streams = new Map();
const tabPages = new Map();
let streamsLoaded = null;

function loadStreams() {
  streamsLoaded ??= (chrome.storage.session?.get(['streams', 'streamPages']) ?? Promise.resolve({}))
    .then((v) => {
      for (const [tab, list] of Object.entries(v?.streams || {})) streams.set(Number(tab), list);
      for (const [tab, page] of Object.entries(v?.streamPages || {})) if (!tabPages.has(Number(tab))) tabPages.set(Number(tab), page);
    })
    .catch(() => {});
  return streamsLoaded;
}

let saveTimer = 0;
function saveStreams() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    const streamPages = Object.fromEntries([...tabPages].filter(([tab]) => streams.has(tab)));
    chrome.storage.session?.set({ streams: Object.fromEntries(streams), streamPages }).catch(() => {});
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
    loadStreams().then(async () => {
      if (!tabPages.has(d.tabId)) {
        const page = (await chrome.tabs.get(d.tabId).catch(() => null))?.url;
        if (page && !tabPages.has(d.tabId)) tabPages.set(d.tabId, page.split('#')[0]);
      }
      const list = streams.get(d.tabId) || [];
      const known = list.find((s) => s.url === found.url);
      if (known) {
        if (found.size <= known.size) return;
        known.size = found.size;
        saveStreams();
        notifyStreams(d.tabId);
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

chrome.tabs.onUpdated.addListener((tabId, info) => {
  if (!info.url) return;
  const page = info.url.split('#')[0];
  loadStreams().then(() => {
    if (tabPages.get(tabId) === page) return;
    tabPages.set(tabId, page);
    if (!streams.delete(tabId)) return;
    saveStreams();
    notifyStreams(tabId);
  });
});
chrome.tabs.onRemoved.addListener((tabId) => {
  loadStreams().then(() => {
    tabPages.delete(tabId);
    if (streams.delete(tabId)) saveStreams();
  });
});

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  const answer = async () => {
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
        if (tooMany(sender?.tab?.id)) {
          reply(false);
          break;
        }
        const payload = { referrer: sender?.tab?.url ?? null, ...msg.payload, browserFallback: true };
        if (!(await ensureRunning())) {
          if (ownLogin(sender?.tab)) {
            reply('navigate');
            break;
          }
          ownDownloads.add(payload.url);
          chrome.downloads.download({ url: payload.url }).catch(() => ownDownloads.delete(payload.url));
          reply('browser');
        } else {
          const result = await send(payload, sender?.tab);
          reply(result === 'browser' || result === 'busy' ? 'navigate' : result);
        }
        break;
      }
      case 'download':
        reply(!tooMany(sender?.tab?.id) && (await send({ referrer: sender?.tab?.url ?? null, ...msg.payload }, sender?.tab ?? msg.tab)));
        break;
      case 'frame-magnet': {
        const payload = msg.payload || {};
        if (!/^magnet:\?/i.test(String(payload.url || '')) || !isTorrentLink(payload.url) || tooMany(sender?.tab?.id)) {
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
        reply(await qualitySizes(String(msg.url || ''), sender?.tab ?? msg.tab));
        break;
      case 'page-sizes':
        reply(await pageSizes(String(msg.url || ''), sender?.tab ?? msg.tab));
        break;
      default:
        reply(null);
    }
  };
  answer().catch(() => reply(null));
  return true;
});

chrome.alarms?.create('multron-ping', { periodInMinutes: 1 });
chrome.alarms?.onAlarm.addListener((alarm) => {
  if (alarm.name === 'multron-ping') ping(true);
});

createMenus();
ping(true);
