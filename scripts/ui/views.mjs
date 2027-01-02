import { MB, sectionIds } from './sample-app.mjs';

export const VIEWS = [
  ['downloads', `app.view = 'downloads'; app.section = 'downloads'`],
  ['torrents', `app.view = 'downloads'; app.section = 'torrents'`],
  ['download details', `app.view = 'downloads'; app.section = 'downloads'; app.selectedId = 'd3'`],
  ['torrent details', `app.view = 'downloads'; app.section = 'torrents'; app.selectedId = 'd1'`],
  ...['search', 'rss', 'grabber', 'history', 'stats'].map((v) => [v, `app.view = '${v}'`]),
  ...sectionIds.map((id) => [`settings ${id}`, `app.view = 'settings'; app.settingsSection = '${id}'`])
];

const later = (code, ms = 80) => `setTimeout(() => { ${code} }, ${ms})`;
const list = (section) => `app.view = 'downloads'; app.section = '${section}'`;
const click = (selector) => `document.querySelector('${selector}')?.click()`;
const menu = (selector, x = 420, y = 160) => `document.querySelector('${selector}')?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: ${x}, clientY: ${y} }))`;
const card = '[data-row="d3"] .download-card';
const row = '[data-torrent-view] tbody tr[data-id=d1]';
const sub = (selector, name) => `${list('downloads')}; ${later(menu(selector))}; ${later(click(`.download-menu [data-sub=${name}]`), 160)}`;

export const CLOSED = `
  app.selectedId = null; app.checked = []; app.downloadMenu = null; app.addOpen = false; app.addPrefill = null; app.paletteOpen = false;
  app.createTorrentOpen = false; app.extensionSetupOpen = false; app.removeTargets = []; app.renaming = null; app.startTarget = null;
  app.playback = null; app.loginFor = null; app.passwordFor = null; app.categoryDialog = null; app.vtResult = null; app.vtFilesFor = null;
  app.cloudEulaFor = null; app.cloudPasswordFor = null; app.cloudReportFor = null; app.cloudWrong = null; app.startTimeFor = null; app.newLinks = { waiting: [], quietUntil: 0 };
  app.captchaPanel = false; app.captchas = []; app.cloudReports = {}; app.grabbed = []; app.appUpdate = null; app.updateReady = null; app.pairOrigins = [];
  app.batch = null; app.categoryLanguage = null; app.toasts = []; app.search = ''; app.mandatoryUpdate = null; app.itemDrag = null;
  document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`;

export function scrolled(back = false) {
  let moved = false;
  for (const e of document.querySelectorAll('#app *')) {
    if (e.scrollHeight <= e.clientHeight + 8 || e.clientHeight < 60 || !/auto|scroll/.test(getComputedStyle(e).overflowY)) continue;
    const before = e.scrollTop;
    e.scrollTop = back ? 0 : before + e.clientHeight * 0.85;
    if (Math.abs(e.scrollTop - before) > 4) moved = true;
  }
  return moved;
}

export const DIALOGS = [
  ...['General', 'Speed', 'Files', 'Options', 'Sources', 'Peers', 'Pieces', 'Privacy', 'Tags & notes', 'Log'].map((name, i) => [
    `torrent tab ${name}`,
    `${list('torrents')}; app.selectedId = 'd8'; ${later(`document.querySelectorAll('button.tab')[${i}]?.click()`, 120)}`
  ]),
  ...[0, 1, 2, 3, 4, 5].map((i) => [`download tab ${i + 1}`, `${list('downloads')}; app.selectedId = 'd3'; ${later(`document.querySelectorAll('button.tab')[${i}]?.click()`, 120)}`]),
  ...['protection', 'scan', 'quarantine', 'history', 'advanced'].map((id) => [`cloud ${id}`, `app.view = 'settings'; app.settingsSection = 'cloud'; ${later(click(`[data-cloud-open=${id}]`))}`]),
  ['download menu', `${list('downloads')}; ${later(menu(card))}`],
  ['priority menu', sub(card, 'priority')],
  ['speed menu', sub(card, 'speed')],
  ['torrent menu', `${list('torrents')}; ${later(menu(row))}`],
  ['columns menu', `${list('torrents')}; ${later(menu('[data-torrent-view] thead tr', 700, 120))}`],
  ['order menu', `${list('downloads')}; ${later(click('[data-list-order] button'))}`],
  ['sidebar menu', `${list('downloads')}; ${later(menu('aside [oncontextmenu], aside nav button, aside button.sidebar-tile, aside button.glow-target', 60, 700))}`],
  ['new torrent', `app.addOpen = true; ${later(`document.querySelectorAll('form button.tab, .tab')[2]?.click()`, 160)}`],
  ['new media', `app.addOpen = true; ${later(`document.querySelectorAll('form button.tab, .tab')[1]?.click()`, 160)}`],
  ['captchas', `app.captchas = [0, 1, 2].map((id) => ({ id, url: 'https://files.example.org/captcha' + id, site: 'files.example.org', kind: 'hcaptcha', download: null, createdAt: Date.now() })); app.captchaPanel = true`],
  ['messages', `['success', 'error', 'info', 'warn'].forEach((tone) => app.toast(tone, 'A message that is a little longer than the others, so that it needs two lines: ' + tone))`],
  ['found links', `app.grabbed = ['https://files.example.org/one.zip', 'https://files.example.org/some/folder/a-really-long-file-name-that-goes-on-and-on.zip']`],
  ['update offered', `app.appUpdate = { current: '1.3.1', latest: '1.4.0', hasUpdate: true, url: 'https://example.org', notes: 'New things', publishedAt: null, error: null }`],
  ['update screen', `app.mandatoryUpdate = { version: '1.4.0', phase: 'downloading', error: null, asksPassword: true }`],
  ['update failed', `app.mandatoryUpdate = { version: '1.4.0', phase: 'failed', error: 'The server did not answer in time', asksPassword: false, page: 'https://example.com' }`],
  ['update did not install twice', `app.toasts = [{ id: -1, kind: 'warning', message: 'The server did not answer in time', page: 'https://example.com' }]`],
  ['clear menu', `${list('downloads')}; ${later(click('[data-list-order] ~ .relative .icon-btn'))}`],
  ['several downloads', `${list('downloads')}; app.checked = ['d2', 'd3', 'd7']`],
  ['nothing found', `${list('downloads')}; app.search = 'zzzzzz'`],
  ['new download', `app.addOpen = true`],
  ['command palette', `app.paletteOpen = true`],
  ['create torrent', `app.createTorrentOpen = true`],
  ['extension setup', `app.extensionSetupOpen = true`],
  ['remove', `app.removeTargets = [app.downloads[1]]`],
  ['remove several', `app.removeTargets = app.downloads.slice(0, 6)`],
  ['start question', `app.startTarget = app.downloads[4]`],
  ['start time', `app.startTimeFor = ['d7']`],
  ['new link', `app.newLinks = { waiting: ['d6', 'd7'], quietUntil: 0 }`],
  ['rename', `app.renaming = { id: 'd3', index: null, value: 'a new name.zip' }`],
  ['category', `app.categoryDialog = { index: null }`],
  ['login', `app.loginFor = app.downloads[2]`],
  ['archive password', `app.passwordFor = app.downloads[2]`],
  ['cloud agreement', `app.cloudEulaFor = 'd3'`],
  ['cloud password', `app.cloudPasswordFor = 'd3'`],
  ['wrong result', `app.cloudWrong = { sha256: '${'a'.repeat(64)}', name: 'setup.exe', missed: false }`],
  ['virustotal files', `${list('torrents')}; app.vtFilesFor = 'd8'`],
  ['virustotal result', `app.vtResult = { state: 'found', name: 'setup.exe', sha256: '${'b'.repeat(64)}', link: 'https://www.virustotal.com/', malicious: 3, suspicious: 1, harmless: 0, undetected: 60, engines: 64, label: 'Trojan.Test' }`],
  ['category language', `app.categoryLanguage = { from: 'en', to: 'de', folders: [['Video', 'Videos'], ['Music', 'Musik'], ['Programs', 'Programme']] }`],
  ['page files', `app.batch = { pageUrl: 'https://example.org/files', pageTitle: 'Files', items: Array.from({ length: 12 }, (_, i) => ({ url: 'https://example.org/f' + i + '.zip', kind: 'auto', mediaType: 'file', name: 'File ' + i, filename: 'f' + i + '.zip' })) }`],
  ['playback', `app.playback = { id: 'p', state: 'choose', mode: 'stream', title: 'Holiday', files: [{ index: 0, name: 'one.mkv', size: 734003200 }, { index: 1, name: 'two.mkv', size: 734003200 }], file: null, url: null, downloadId: null, reused: false, temporary: true, opened: false, error: null }`]
];

export const READY = `window.__multronApp?.ready && document.querySelector('.app-shell') && !document.getElementById('splash')`;
export const WINDOW_READY = `document.querySelector('#app button')`;

const tabs = (n) => Array.from({ length: n }, (_, i) => [`tab ${i + 1}`, `document.querySelectorAll('button[class*="border-b-2"]')[${i}]?.click()`]);
const link = { url: 'https://files.example.org/some/folder/a-really-long-file-name-that-goes-on-and-on.zip', filename: 'a-really-long-file-name-that-goes-on-and-on.zip', total: 700 * MB, kind: 'http' };
const said = (id, kind, tone) => ({ id, kind, tone, title: 'A title that is a little longer than most', body: 'a-really-long-file-name-that-goes-on-and-on.zip is ready in the folder you chose for it', download: 'd2' });

export const windows = (settings) => [
  { name: 'ask link', hash: '#ask=1', size: [560, 600], responses: { ask_request: [link, settings] }, steps: [['new', '']] },
  { name: 'ask media', hash: '#ask=1', size: [560, 600], responses: { ask_request: [{ ...link, kind: 'media', url: 'https://www.youtube.com/watch?v=example' }, settings] }, steps: [['new', '']] },
  { name: 'ask torrent', hash: '#ask=1', size: [560, 600], responses: { ask_request: [{ ...link, kind: 'torrent', url: 'magnet:?xt=urn:btih:' + 'a'.repeat(40) + '&dn=example' }, settings] }, steps: [['new', '']] },
  { name: 'progress running', hash: '#ask=1', size: [560, 420], responses: { ask_request: null, ask_progress: ['d3', settings] }, steps: tabs(5) },
  { name: 'progress media', hash: '#ask=1', size: [560, 420], responses: { ask_request: null, ask_progress: ['d4', settings] }, steps: tabs(4) },
  { name: 'progress done', hash: '#ask=1', size: [560, 420], responses: { ask_request: null, ask_progress: ['d2', settings] }, steps: tabs(4) },
  { name: 'progress failed', hash: '#ask=1', size: [440, 300], responses: { ask_request: null, ask_progress: ['d6', settings] }, steps: tabs(4) },
  { name: 'start question', hash: '#confirm=1', size: [460, 440], responses: { ask_confirm: 'd5' }, steps: [['ask', '']] },
  { name: 'start question small', hash: '#confirm=1', size: [380, 320], responses: { ask_confirm: 'd5' }, steps: [['ask', '']] },
  { name: 'notices', hash: '#notice', size: [360, 520], responses: { notice_list: [said(1, 'completed', 'ok'), said(2, 'failed', 'bad'), said(3, 'threat', 'bad'), said(4, 'started', 'accent')] }, steps: [['list', '']] }
];
