const $ = (id) => document.getElementById(id);
const APP_PORT = 6801;

let tab = null;

let uiMessages = null;

function fill(text, subs) {
  return subs.reduce((s, v, i) => s.split('$' + (i + 1)).join(String(v)), text);
}

function tr(text, ...subs) {
  const id = text.replace(/[^A-Za-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 120);
  if (uiMessages?.[id]) return fill(uiMessages[id], subs);
  let out = '';
  try {
    out = chrome.i18n.getMessage(id, subs.map(String));
  } catch {
    out = '';
  }
  return out || fill(text, subs);
}

function localize() {
  for (const el of document.querySelectorAll('[data-i18n]')) {
    const sub = el.dataset.i18nSub;
    if (!el.dataset.i18n) el.dataset.i18n = el.textContent.trim();
    el.textContent = tr(el.dataset.i18n, ...(sub ? [sub] : []));
  }
  for (const el of document.querySelectorAll('[data-i18n-title]')) {
    if (!el.dataset.i18nTitle) el.dataset.i18nTitle = el.title;
    el.title = tr(el.dataset.i18nTitle);
  }
  for (const el of document.querySelectorAll('[data-i18n-aria]')) {
    if (!el.dataset.i18nAria) el.dataset.i18nAria = el.getAttribute('aria-label') || '';
    el.setAttribute('aria-label', tr(el.dataset.i18nAria));
  }
  for (const el of document.querySelectorAll('[data-i18n-placeholder]')) {
    if (!el.dataset.i18nPlaceholder) el.dataset.i18nPlaceholder = el.placeholder;
    el.placeholder = tr(el.dataset.i18nPlaceholder);
  }
}

localize();

MultronAppearance.watch((a) => {
  const root = document.documentElement;
  root.setAttribute('data-theme', a.theme);
  root.style.setProperty('--accent', a.accent);
  root.style.setProperty('--accent-strong', a.accentStrong);
  root.style.setProperty('--on-accent', a.onAccent);
});

async function loadAppearanceControls() {
  const s = await chrome.storage.local.get(MultronAppearance.DEFAULTS).catch(() => MultronAppearance.DEFAULTS);
  $('themeMode').value = s.themeMode;
  $('accentMode').value = s.accentMode;
  $('accentCustom').value = MultronAppearance.HEX.test(s.accentCustom) ? s.accentCustom : '#2f8cf0';
  $('overlayStyle').value = s.overlayStyle;
  $('accentCustom').hidden = s.accentMode !== 'custom';
}
for (const id of ['themeMode', 'accentMode', 'overlayStyle']) {
  $(id).addEventListener('change', () => {
    if (id === 'accentMode') $('accentCustom').hidden = $(id).value !== 'custom';
    chrome.storage.local.set({ [id]: $(id).value }).catch(() => {});
  });
}
$('accentCustom').addEventListener('input', () => {
  const value = $('accentCustom').value.toLowerCase();
  if (MultronAppearance.HEX.test(value)) chrome.storage.local.set({ accentCustom: value }).catch(() => {});
});
loadAppearanceControls();

chrome.storage.local.get({ uiMessages: null }).then(({ uiMessages: m }) => {
  if (m && typeof m === 'object') {
    uiMessages = m;
    localize();
    refreshStatus();
  }
}).catch(() => {});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'local' && changes.uiMessages?.newValue) {
    uiMessages = changes.uiMessages.newValue;
    localize();
    refreshStatus();
  }
});

let msgTimer = 0;

function msg(text) {
  const box = $('msg');
  clearTimeout(msgTimer);
  box.textContent = text;
  box.classList.toggle('show', !!text);
  if (text) msgTimer = setTimeout(() => box.classList.remove('show'), 6000);
}

function showView(view) {
  document.body.dataset.view = view;
  const focus = view === 'settings' ? $('close-settings') : $('open-settings');
  focus?.focus({ preventScroll: true });
  window.scrollTo(0, 0);
}

$('open-settings').addEventListener('click', () => showView('settings'));
$('close-settings').addEventListener('click', () => showView('main'));
$('settings-done').addEventListener('click', () => showView('main'));
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && document.body.dataset.view === 'settings') {
    e.preventDefault();
    showView('main');
  }
});

async function ask(message, tries = 3) {
  try {
    return await chrome.runtime.sendMessage(message);
  } catch {
    if (tries <= 1) return null;
    await new Promise((r) => setTimeout(r, 200));
    return ask(message, tries - 1);
  }
}

async function refreshStatus(force = false) {
  const info = await ask({ type: 'ping', force });
  const dot = document.querySelector('.dot');
  dot.className = 'dot';
  let missing = false;
  if (!info) {
    const state = await ask({ type: 'app-state' });
    missing = state?.installed === false;
    dot.classList.add('bad');
    $('status-text').textContent = missing ? tr('Not installed') : tr('App not running');
    $('connect').hidden = true;
  } else if (!info.paired) {
    dot.classList.add('warn');
    $('status-text').textContent = tr('Not approved · v$1', info.version);
    $('connect').hidden = false;
  } else {
    dot.classList.add('ok');
    $('status-text').textContent = tr('Connected · v$1', info.version);
    $('connect').hidden = true;
  }
  $('launch').hidden = !!info || missing;
  $('get-app').hidden = !missing;
  document.body.classList.toggle('app-missing', missing);
  return info;
}

async function showSizes(url) {
  const options = [...$('quality').options];
  const names = options.map((o) => o.textContent);
  const status = $('size-status');
  status.hidden = false;
  status.classList.add('busy');
  status.textContent = tr('Checking sizes…');
  const { videoContainer } = (await ask({ type: 'settings' })) ?? {};
  let shown = null;
  const paint = () => {
    if (!shown) return;
    options.forEach((o, i) => {
      const size = MultronSites.sizeText(MultronSites.sizeOf(shown, o.value, MultronSites.everywhere($('container').value, videoContainer)));
      o.textContent = size ? `${names[i]} · ${size}` : names[i];
    });
  };
  $('container').addEventListener('change', paint);
  const show = (info) => {
    if (!Object.keys(info?.sizes || {}).length) return;
    shown = info.sizes;
    paint();
    status.classList.remove('busy');
    status.textContent = '';
    status.hidden = true;
  };
  const page = ask({ type: 'page-sizes', url, tab }).then((info) => {
    if (!shown) show(info);
  });
  const info = await ask({ type: 'sizes', url, tab });
  show(info);
  if (!shown) await page;
  if (shown) return;
  status.classList.remove('busy');
  status.textContent = [tr('Sizes are not available for this page'), info?.error].filter(Boolean).join(': ');
}

async function loadOptions() {
  const s = (await ask({ type: 'settings' })) ?? {};
  for (const key of ['intercept', 'interceptMagnets', 'mediaButton', 'sendCookies']) {
    $(key).checked = !!s[key];
    $(key).addEventListener('change', () => chrome.storage.local.set({ [key]: $(key).checked }));
  }
  const least = s.appMinSizeKB || 0;
  $('minSizeKB').min = least;
  $('minSizeKB').value = Math.max(least, s.minSizeKB || 0);
  $('minSizeKB').addEventListener('change', () => {
    const size = Math.max(least, Math.floor(Number($('minSizeKB').value)) || 0);
    $('minSizeKB').value = size;
    chrome.storage.local.set({ minSizeKB: size });
  });
  $('port').value = s.port || APP_PORT;
  $('port').addEventListener('change', async () => {
    const asked = Number($('port').value);
    const port = Number.isInteger(asked) && asked >= 1024 && asked <= 65535 ? asked : APP_PORT;
    $('port').value = port;
    await chrome.storage.local.set({ port });
    refreshStatus(true);
  });
  $('skipDomains').value = s.skipDomains || '';
  $('skipDomains').addEventListener('change', () => chrome.storage.local.set({ skipDomains: $('skipDomains').value }));
  $('skipExtensions').value = s.skipExtensions || '';
  $('skipExtensions').addEventListener('change', () => chrome.storage.local.set({ skipExtensions: $('skipExtensions').value }));
}

async function sendDownload(payload) {
  msg(tr('Sending…'));
  const ok = await chrome.runtime.sendMessage({ type: 'download', payload, tab }).catch(() => false);
  msg(ok ? `${tr('Sent to Multron Download Manager')} ✓` : tr('Multron Download Manager did not accept it — check the app.'));
}

document.addEventListener('DOMContentLoaded', async () => {
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  await loadOptions();
  await refreshStatus(true);

  const media = MultronSites.mediaSite(tab?.url);
  if (media) {
    $('page-box').hidden = false;
    $('page-label').textContent = tab.title || tr('This page');
    if (MultronSites.mediaPage(tab.url)) showSizes(tab.url);
  } else if (MultronSites.fileSite(tab?.url)) {
    $('page-box').hidden = false;
    $('quality').hidden = true;
    $('page-label').textContent = tr('File on this page');
  }

  $('container').hidden = !media;
  chrome.storage.local.get('videoFormat').then((v) => ($('container').value = v?.videoFormat || 'default')).catch(() => {});
  $('container').addEventListener('change', () => chrome.storage.local.set({ videoFormat: $('container').value }));

  $('send-page').addEventListener('click', () => {
    const quality = media ? $('quality').value : null;
    const container = $('container').value;
    sendDownload({
      url: tab.url,
      kind: media ? 'media' : 'http',
      quality,
      container: media && !String(quality).startsWith('audio') && container !== 'default' ? container : undefined,
      pageTitle: tab.title,
      referrer: tab.url
    });
  });

  $('grab').addEventListener('click', async () => {
    if (!tab?.id) return;
    const pages = Number($('grab-pages').value) || 0;
    $('grab').disabled = true;
    msg(pages ? tr('Scrolling and collecting…') : tr('Collecting…'));
    const r = await chrome.runtime.sendMessage({ type: 'grab-page', tabId: tab.id, pages }).catch(() => null);
    $('grab').disabled = false;
    msg(r?.ok ? tr('Found $1 items. Pick them in Multron.', r.count) : r?.error ?? tr('Something went wrong.'));
  });

  $('send-link').addEventListener('click', () => {
    const url = $('link').value.trim();
    if (!/^(https?:\/\/|magnet:)/i.test(url)) return msg(tr('Enter an http(s) or magnet link.'));
    sendDownload({ url, kind: 'auto', referrer: tab?.url ?? null });
  });
  $('link').addEventListener('keydown', (e) => e.key === 'Enter' && $('send-link').click());

  const ALL_SITES = { origins: ['<all_urls>'] };
  const hasAccess = await chrome.permissions.contains(ALL_SITES).catch(() => true);
  $('perm-box').hidden = hasAccess;
  $('grant').addEventListener('click', async () => {
    const ok = await chrome.permissions.request(ALL_SITES).catch(() => false);
    $('perm-box').hidden = ok;
    msg(ok ? tr('Access granted. Reload the page to see the button.') : tr('Access was not granted.'));
  });

  $('get-app-btn').addEventListener('click', async () => {
    await chrome.runtime.sendMessage({ type: 'get-app' }).catch(() => null);
    window.close();
  });

  $('launch').addEventListener('click', async () => {
    $('launch').disabled = true;
    $('status-text').textContent = tr('Checking…');
    const info = await chrome.runtime.sendMessage({ type: 'launch' }).catch(() => null);
    $('launch').disabled = false;
    if (!info) msg(tr('Multron Download Manager is not running and could not be started. Start the app and try again.'));
    await refreshStatus(true);
  });

  $('connect').addEventListener('click', async () => {
    const r = await ask({ type: 'pair' });
    msg(r?.paired ? tr('Connected ✓') : tr('Approve the request in the Multron Download Manager window.'));
    setTimeout(() => refreshStatus(true), 1500);
  });
});

MultronAppearance.watchDirection((rtl) => (document.documentElement.dir = rtl ? 'rtl' : 'ltr'));
