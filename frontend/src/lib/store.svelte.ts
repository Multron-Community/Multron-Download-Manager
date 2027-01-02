import { copyText } from './copy';
import { merge } from './patch';
import { ADVICE } from './advice';
import { listen } from '@tauri-apps/api/event';
import { api, errorText } from './api';
import { i18n, setLanguage, t } from './i18n.svelte';
import { ask, message, open as openDialog } from './dialogs';
import { applyAppearance, resolveTheme, type Appearance } from './theme';
import { splashDone } from './splash';
import type { PlaybackRequest, PlaybackView, VtResult, CaptchaRequest, Duplicate, CloudReport, AddRequest, AppUpdate, CategoryFilter, Download, GlobalStats, PageBatch, ReadyUpdate, MandatoryUpdate, KindFilter, Settings, StatusFilter, ToolProgress, CategoryLanguage } from '../types';

export interface Notice {
  id: number;
  kind: 'started' | 'finished' | 'failed' | 'scan';
  downloadId: string;
  name: string;
  engine?: 'cloud';
  result?: string;
  detail?: string | null;
}

import { DISGUISED_NAME, PROGRAM_FILE } from './files';
import { date } from './format';
import { grabber } from './grabber.svelte';
import { linkBatch } from './links';
import { asked, type Asked } from './new-links';
import { play } from './sounds';
import { groupDownloads, readOrder, rowsOf, sortDownloads, type Order, type Row } from './downloads';
import { hasNewTracker, magnetTrackers, matchesFilter, trackerHosts, type TorrentFilter } from './torrents';
export { DISGUISED_NAME, PROGRAM_FILE };

export interface Toast {
  id: number;
  kind: 'info' | 'success' | 'warning' | 'error';
  message: string;
  page?: string;
}

const SECTION_KEY = 'multron.section';
const ORDER_KEY = 'multron.order';

function savedOrder(): Order {
  try {
    return readOrder(localStorage.getItem(ORDER_KEY));
  } catch {
    return readOrder(null);
  }
}

function readSection(): 'downloads' | 'torrents' {
  try {
    return localStorage.getItem(SECTION_KEY) === 'torrents' ? 'torrents' : 'downloads';
  } catch {
    return 'downloads';
  }
}

class AppState {
  ready = $state(false);
  version = $state('');
  platform = $state('');
  dataDir = $state('');
  downloads = $state<Download[]>([]);
  order = $state<Order>(savedOrder());
  closedGroups = $state<string[]>([]);
  downloadMenu = $state<{ x: number; y: number; ids: string[] } | null>(null);
  wantedTab = $state<string | null>(null);
  startTimeFor = $state<string[] | null>(null);
  newLinks = $state<Asked>({ waiting: [], quietUntil: 0 });
  settings = $state<Settings | null>(null);
  stats = $state<GlobalStats>({ downloadSpeed: 0, uploadSpeed: 0, active: 0, queued: 0, torrent: null, altSpeed: false });
  speedHistory = $state.raw<number[]>([]);
  uploadHistory = $state.raw<number[]>([]);

  statusFilter = $state<StatusFilter>('all');
  kindFilter = $state<KindFilter>('all');
  categoryFilter = $state<CategoryFilter>('all');
  search = $state('');
  selectedId = $state<string | null>(null);

  view = $state<'downloads' | 'settings' | 'rss' | 'search' | 'grabber' | 'stats' | 'history'>('downloads');
  section = $state<'downloads' | 'torrents'>(readSection());
  torrentFilter = $state<TorrentFilter>('all');
  trackerFilter = $state<string | null>(null);
  torrentTab = $state<string | null>(null);

  separate = $derived(this.settings?.torrentsSeparate !== false);
  inTorrents = $derived(this.separate && this.section === 'torrents');

  sectionShown(section: 'downloads' | 'torrents') {
    if (!this.separate) return section === 'downloads';
    const downloadsOn = this.settings?.showDownloadsSection !== false;
    const torrentsOn = this.settings?.showTorrentsSection !== false;
    const on = section === 'downloads' ? downloadsOn || !torrentsOn : torrentsOn;
    if (on) return true;
    return section === 'downloads' ? this.downloads.some((d) => d.kind !== 'torrent') : this.downloads.some((d) => d.kind === 'torrent');
  }

  openSection(section: 'downloads' | 'torrents') {
    if (this.section !== section) {
      this.section = section;
      this.selectedId = null;
      this.checked = [];
      this.search = '';
      try {
        localStorage.setItem(SECTION_KEY, section);
      } catch {
        return;
      }
    }
    this.view = 'downloads';
  }

  showsKind(d: Download) {
    if (!this.separate) return true;
    return this.section === 'torrents' ? d.kind === 'torrent' : d.kind !== 'torrent';
  }

  torrentList = $derived(this.downloads.filter((d) => d.kind === 'torrent'));

  torrentsFiltered = $derived.by(() => {
    const q = this.search.trim().toLowerCase();
    const tracker = this.trackerFilter;
    return this.torrentList.filter((d) => {
      if (!matchesFilter(d, this.torrentFilter)) return false;
      if (this.categoryFilter !== 'all' && this.categoryOf(d) !== this.categoryFilter) return false;
      if (this.tagFilter && !(d.tags ?? []).includes(this.tagFilter)) return false;
      if (tracker !== null) {
        const hosts = trackerHosts(d);
        if (tracker === '' ? hosts.length > 0 : !hosts.includes(tracker)) return false;
      }
      if (q && !d.name.toLowerCase().includes(q) && !(d.torrent?.infoHash ?? '').includes(q)) return false;
      return true;
    });
  });

  torrentCounts = $derived.by(() => {
    const c: Record<string, number> = {};
    const trackers = new Map<string, number>();
    let trackerless = 0;
    for (const d of this.torrentList) {
      const cat = 'cat:' + this.categoryOf(d);
      c[cat] = (c[cat] ?? 0) + 1;
      for (const x of d.tags ?? []) c['tag:' + x] = (c['tag:' + x] ?? 0) + 1;
      const hosts = trackerHosts(d);
      if (!hosts.length) trackerless++;
      for (const h of hosts) trackers.set(h, (trackers.get(h) ?? 0) + 1);
    }
    return { c, trackers: [...trackers.entries()].sort((a, b) => a[0].localeCompare(b[0])), trackerless };
  });
  tagFilter = $state<string | null>(null);
  paletteOpen = $state(false);
  createTorrentOpen = $state(false);
  settingsSection = $state<string>('general');
  addOpen = $state(false);
  addPrefill = $state<AddRequest | null>(null);
  addTorrentFile = $state<string | null>(null);
  addDone: ((id: string) => void) | null = null;
  pairOrigins = $state<string[]>([]);
  extensionSetupOpen = $state(false);
  extensionSetupBrowser = $state<string | null>(null);
  extensionSetupAll = $state(false);
  batch = $state<PageBatch | null>(null);
  categoryLanguage = $state<CategoryLanguage | null>(null);
  grabbed = $state<string[]>([]);
  captchas = $state<CaptchaRequest[]>([]);
  captchaPanel = $state(false);
  private captchaTimer: ReturnType<typeof setInterval> | undefined;
  appearancePreview = $state<Appearance | null>(null);
  drawPartsPreview = $state<string[] | null>(null);
  materials = $state<string[]>([]);
  removeTargets = $state<Download[]>([]);
  renaming = $state<{ id: string; index: number | null; value: string } | null>(null);
  cloudEulaFor = $state<string | null>(null);
  cloudPasswordFor = $state<string | null>(null);
  startTarget = $state<Download | null>(null);
  playback = $state<PlaybackView | null>(null);
  private playbackRequest: PlaybackRequest | null = null;
  private playbackTimer: ReturnType<typeof setTimeout> | undefined;

  async watchTorrent(request: PlaybackRequest) {
    this.stopWatching(false);
    this.playbackRequest = request;
    try {
      this.playback = await api.playbackStart(request);
      this.pollPlayback();
    } catch (e) {
      this.toast('error', errorText(e));
    }
  }

  async choosePlaybackFile(file: number) {
    if (!this.playbackRequest) return;
    const old = this.playback?.id;
    if (old) api.playbackCancel(old).catch(() => {});
    await this.watchTorrent({ ...this.playbackRequest, file });
  }

  stopWatching(cancel = true) {
    clearTimeout(this.playbackTimer);
    const current = this.playback;
    if (cancel && current && !['ready', 'failed', 'cancelled'].includes(current.state)) api.playbackCancel(current.id).catch(() => {});
    if (cancel) this.playback = null;
  }

  async stopPlayback() {
    const current = this.playback;
    if (!current) return;
    clearTimeout(this.playbackTimer);
    await api.playbackCancel(current.id);
    this.playback = null;
  }

  private pollPlayback() {
    clearTimeout(this.playbackTimer);
    const current = this.playback;
    if (!current || ['choose', 'ready', 'failed', 'cancelled'].includes(current.state)) return;
    this.playbackTimer = setTimeout(async () => {
      const next = await api.playbackStatus(current.id).catch(() => null);
      if (!next || this.playback?.id !== current.id) return;
      this.playback = next;
      this.pollPlayback();
    }, 700);
  }
  loginFor = $state<Download | null>(null);
  passwordFor = $state<Download | null>(null);
  categoryDialog = $state<{ index: number | null } | null>(null);
  vtResult = $state<VtResult | null>(null);
  vtBusy = $state<string | null>(null);
  vtFilesFor = $state<string | null>(null);
  private openAfterScan = new Set<string>();
  get confirmingOpen() {
    return this.startTarget !== null;
  }
  cloudReports = $state<Record<string, CloudReport>>({});
  cloudReportFor = $state<string | null>(null);
  cloudWrong = $state<{ sha256: string; name: string; missed: boolean } | null>(null);
  checked = $state<string[]>([]);
  checkAnchor: string | null = null;
  toasts = $state<Toast[]>([]);
  notices = $state<Notice[]>([]);
  toolProgress = $state<ToolProgress | null>(null);
  appUpdateProgress = $state<ToolProgress | null>(null);
  appUpdate = $state<AppUpdate | null>(null);
  updateReady = $state<ReadyUpdate | null>(null);
  mandatoryUpdate = $state<MandatoryUpdate | null>(null);
  updateBusy = $state(false);
  disk = $state<{ free: number; total: number } | null>(null);
  itemSpeeds = $state.raw<Record<string, { down: number[]; up: number[] }>>({});
  logs = $state<Record<string, string[]>>({});
  itemDrag = $state<{ ids: string[]; label: string; x: number; y: number; over: string | null } | null>(null);

  private toastSeq = 0;

  private extCategory = $derived.by(() => {
    const map = new Map<string, CategoryFilter>();
    for (const c of this.settings?.customCategories ?? []) {
      for (const ext of c.extensions) if (!map.has(ext)) map.set(ext, `custom:${c.name}`);
    }
    return map;
  });
  private choices = $derived.by(() => this.buildChoices());
  private choiceIds = $derived(new Set<string>(this.choices.map((c) => c.id)));

  autoCategoryOf(d: Download): CategoryFilter {
    const dot = d.name.lastIndexOf('.');
    const ext = dot > 0 ? d.name.slice(dot + 1).toLowerCase() : '';
    return (ext && this.extCategory.get(ext)) || d.category;
  }

  categoryChoices(): { id: CategoryFilter; label: string }[] {
    return this.choices;
  }

  private buildChoices(): { id: CategoryFilter; label: string }[] {
    const builtIn: [CategoryFilter, string][] = [
      ['video', 'Video'],
      ['music', 'Music'],
      ['documents', 'Documents'],
      ['archives', 'Archives'],
      ['programs', 'Programs'],
      ['images', 'Images'],
      ['other', 'Other']
    ];
    return [
      ...builtIn.map(([id, label]) => ({ id, label: t(label) })),
      ...(this.settings?.customCategories ?? []).map((c) => ({ id: `custom:${c.name}` as CategoryFilter, label: c.name }))
    ];
  }

  categoryLabel(id: CategoryFilter): string {
    return this.categoryChoices().find((c) => c.id === id)?.label ?? String(id);
  }

  categoryOf(d: Download): CategoryFilter {
    const chosen = d.categoryOverride;
    if (chosen && this.choiceIds.has(chosen)) return chosen as CategoryFilter;
    return this.autoCategoryOf(d);
  }

  async dropOnCategory(ids: string[], category: string) {
    const auto = ids.filter((id) => {
      const d = this.downloads.find((x) => x.id === id);
      return d && this.autoCategoryOf(d) === category;
    });
    const chosen = ids.filter((id) => !auto.includes(id));
    if (chosen.length) await this.setCategory(chosen, category);
    if (auto.length) await this.setCategory(auto, null);
    this.toast('success', t('{count} moved to {name}', { count: ids.length, name: this.categoryLabel(category as CategoryFilter) }));
  }

  async setCategory(ids: string[], category: string | null) {
    if (!ids.length) return;
    try {
      await api.setDownloadCategory(ids, category || null);
    } catch (e) {
      this.toast('error', errorText(e));
    }
  }

  filtered = $derived.by(() => {
    const q = this.search.trim().toLowerCase();
    const list = this.downloads.filter((d) => {
      if (!this.showsKind(d)) return false;
      if (this.statusFilter !== 'all' && d.status !== this.statusFilter) return false;
      if (this.kindFilter !== 'all' && d.kind !== this.kindFilter) return false;
      if (this.categoryFilter !== 'all' && this.categoryOf(d) !== this.categoryFilter) return false;
      if (this.tagFilter && !(d.tags ?? []).includes(this.tagFilter)) return false;
      if (q && !d.name.toLowerCase().includes(q) && !d.url.toLowerCase().includes(q)) return false;
      return true;
    });
    const { sort, reverse, group } = this.order;
    if (sort === 'added' && this.statusFilter === 'queued') {
      list.sort((a, b) => (a.queuePos ?? 0) - (b.queuePos ?? 0));
      if (reverse) list.reverse();
      return list;
    }
    const sorted = sort === 'added' && !reverse ? list : sortDownloads(list, sort, reverse);
    return group === 'none' ? sorted : this.groupsOf(sorted).flatMap((g) => g.items);
  });

  groupsOf(sorted: Download[]) {
    return groupDownloads(sorted, this.order.group, Date.now(), (d) => this.categoryOf(d));
  }

  rows = $derived.by((): Row[] => {
    if (this.order.group === 'none' || (this.order.sort === 'added' && this.statusFilter === 'queued')) {
      return this.filtered.map((item) => ({ id: item.id, group: null, item }));
    }
    return rowsOf(this.groupsOf(this.filtered), this.closedGroups);
  });

  setOrder(change: Partial<Order>) {
    this.order = { ...this.order, ...change };
    try {
      localStorage.setItem(ORDER_KEY, JSON.stringify(this.order));
    } catch {
      return;
    }
  }

  toggleGroup(id: string) {
    this.closedGroups = this.closedGroups.includes(id) ? this.closedGroups.filter((x) => x !== id) : [...this.closedGroups, id];
  }

  openDownloadMenu(id: string | null, x: number, y: number) {
    if (id !== null && !this.checked.includes(id)) {
      this.checked = [];
      this.checkAnchor = id;
      if (this.selectedId) this.selectedId = id;
    }
    const ids = this.checked.length ? [...this.checked] : id !== null ? [id] : this.selectedId ? [this.selectedId] : [];
    this.downloadMenu = { x, y, ids };
  }

  counts = $derived.by(() => {
    const shown = this.separate ? this.downloads.filter((d) => d.kind !== 'torrent') : this.downloads;
    const c: Record<string, number> = { all: shown.length };
    for (const d of shown) {
      c[d.status] = (c[d.status] ?? 0) + 1;
      c['kind:' + d.kind] = (c['kind:' + d.kind] ?? 0) + 1;
      const cat = 'cat:' + this.categoryOf(d);
      c[cat] = (c[cat] ?? 0) + 1;
    }
    return c;
  });

  selected = $derived(this.downloads.find((d) => d.id === this.selectedId) ?? null);

  checkedItems = $derived(this.downloads.filter((d) => this.checked.includes(d.id)));

  visibleOrder: string[] = [];
  reveal: ((id: string) => void) | null = null;

  pick(id: string, e: MouseEvent | KeyboardEvent) {
    if (e.shiftKey && this.checkAnchor) {
      const ids = this.visibleOrder.length ? this.visibleOrder : this.filtered.map((d) => d.id);
      const a = ids.indexOf(this.checkAnchor);
      const b = ids.indexOf(id);
      if (a >= 0 && b >= 0) {
        const range = ids.slice(Math.min(a, b), Math.max(a, b) + 1);
        this.checked = [...new Set([...this.checked, ...range])];
        return;
      }
    }
    if (e.ctrlKey || e.metaKey) {
      if (this.checked.length === 0 && this.selectedId && this.selectedId !== id) this.checked = [this.selectedId];
      this.checked = this.checked.includes(id) ? this.checked.filter((x) => x !== id) : [...this.checked, id];
      this.checkAnchor = id;
      return;
    }
    this.checked = [];
    this.checkAnchor = id;
    this.selectedId = this.selectedId === id ? null : id;
  }

  checkAll() {
    this.checked = this.inTorrents ? this.torrentsFiltered.map((d) => d.id) : this.filtered.map((d) => d.id);
  }

  clearChecks() {
    this.checked = [];
  }

  askRemove(items: Download[]) {
    if (items.length) this.removeTargets = items;
  }

  askRename(item: Download, index: number | null = null, value = item.name) {
    this.renaming = { id: item.id, index, value };
  }

  async finishRename(value: string) {
    const r = this.renaming;
    this.renaming = null;
    const name = value.trim();
    if (!r || !name || name === r.value) return;
    await this.run(() => (r.index === null ? api.renameDownload(r.id, name) : api.torrentRenameFile(r.id, r.index, name)), t('Renamed'));
  }

  async moveTo(items: Download[]) {
    if (!items.length) return;
    const picked = await openDialog({ directory: true, defaultPath: items[0].dir || undefined, title: t('Move to…') }).catch(() => null);
    if (typeof picked !== 'string' || !picked) return;
    let moved = 0;
    for (const d of items) {
      if (await this.run(() => api.moveDownload(d.id, picked))) moved++;
    }
    if (moved) this.toast('success', t('Moved to {folder}', { folder: picked }));
  }

  async init() {
    let early: (() => void)[] | null = [];
    const inOrder =
      <T>(apply: (payload: T) => void) =>
      (e: { payload: T }) =>
        early ? early.push(() => apply(e.payload)) : apply(e.payload);
    await listen<Download[]>(
      'downloads://changed',
      inOrder((list) => {
        this.trackChanges(this.downloads, list, true);
        this.downloads = list;
      })
    );
    await listen<Settings>('app://settings', (e) => {
      if (JSON.stringify(e.payload) !== JSON.stringify(this.settings)) this.settings = e.payload;
    });
    await listen<Download[]>(
      'downloads://patch',
      inOrder((items) => this.applyPatch(items))
    );
    const boot = await api.bootstrap().catch((e) => {
      early = null;
      throw e;
    });
    this.version = boot.version;
    this.platform = boot.platform;
    this.dataDir = boot.dataDir;
    this.downloads = boot.downloads;
    this.settings = boot.settings;
    for (const d of boot.downloads) this.log(d.id, 'Loaded (' + d.status + ')');
    const missed = early ?? [];
    early = null;
    for (const apply of missed) apply();
    await setLanguage(boot.settings.language);
    if (boot.settings.privacyForgetLinkgrabber) {
      try {
        localStorage.removeItem('mdm-linkgrabber');
      } catch {
        this.grabbed = [];
      }
    }
    splashDone('list', String(boot.downloads.length));
    await applyAppearance(boot.settings);
    if (boot.settings.cloudScan && !boot.settings.cloudScanAccepted) this.cloudEulaFor = 'launch';
    api
      .appearanceSupport()
      .then((s) => (this.materials = s.materials))
      .catch(() => {});

    await listen<GlobalStats>('stats://global', (e) => {
      this.stats = e.payload;
      this.speedHistory = [...this.speedHistory.slice(-119), e.payload.downloadSpeed];
      this.uploadHistory = [...this.uploadHistory.slice(-119), e.payload.uploadSpeed];
    });
    await listen('app://pending', () => this.drainPending());
    await listen('captcha://changed', () => this.refreshCaptchas());
    this.refreshCaptchas();
    await listen<string[]>('app://clipboard-links', (e) => {
      const next = [...this.grabbed];
      for (const l of e.payload) if (!next.includes(l)) next.push(l);
      this.grabbed = next.slice(-500);
      grabber.add(linkBatch(e.payload, t('Copied links')).items);
    });
    await listen<{ id: string | null; start: boolean; report?: boolean }>('app://select', (e) => {
      this.view = 'downloads';
      const d = e.payload.id ? this.downloads.find((x) => x.id === e.payload.id) : undefined;
      if (!d) return;
      this.selectedId = d.id;
      if (e.payload.report) this.showCloudReport(d);
      else if (e.payload.start) this.confirmStart(d);
    });
    await listen<CloudReport>('cloud://report', (e) => {
      const before = this.cloudReports[e.payload.id];
      this.cloudReports = { ...this.cloudReports, [e.payload.id]: e.payload };
      if (e.payload.id === 'all' && before?.running && !e.payload.running && this.settings?.scanNotices !== false) {
        const all = { id: 'all', name: t('All downloads'), url: '' } as Download;
        this.notice('scan', all, 'cloud', e.payload.state, e.payload.summary);
      }
    });
    await listen<ToolProgress>('tools://progress', (e) => {
      if (e.payload.tool.startsWith('Multron Download Manager')) this.appUpdateProgress = e.payload;
      else this.toolProgress = e.payload.done ? null : e.payload;
    });
    await listen<Omit<Toast, 'id'>>('app://toast', (e) => this.toast(e.payload.kind, e.payload.message, e.payload.page));
    await listen<AppUpdate>('app://update', (e) => {
      this.appUpdate = e.payload;
    });
    await listen<MandatoryUpdate | null>('app://mandatory-update', (e) => {
      this.mandatoryUpdate = e.payload;
    });
    api.mandatoryUpdateStatus().then((s) => (this.mandatoryUpdate = s)).catch(() => {});
    await listen<ReadyUpdate>('app://update-ready', (e) => {
      this.updateReady = e.payload;
    });
    api.appUpdateReady().then((r) => (this.updateReady = r)).catch(() => {});
    await this.drainPending();
    if (!boot.settings.extensionSetupDone && boot.settings.trustedExtensions.length === 0) {
      this.extensionSetupOpen = true;
    }
    this.refreshDisk();
    setInterval(() => this.refreshDisk(), 15000);
    this.ready = true;
  }

  private log(id: string, line: string) {
    const stamp = new Date().toLocaleTimeString();
    const list = this.logs[id] ?? [];
    this.logs[id] = [...list.slice(-199), '[' + stamp + '] ' + line];
  }

  private applyPatch(items: Download[]) {
    const byId = new Map(this.downloads.map((d) => [d.id, d]));
    this.trackChanges(
      items.map((p) => byId.get(p.id)).filter((d): d is Download => !!d),
      items
    );
    for (const p of items) {
      const d = byId.get(p.id) as Record<string, unknown> | undefined;
      if (!d) continue;
      merge(d, p as unknown as Record<string, unknown>, ['torrent']);
    }
  }

  private told = new Set<string>();
  private sayWhySlow(d: Download) {
    const advice = ADVICE[d.advice!];
    this.log(d.id, 'Slow: ' + advice.label);
    const key = `${d.id}:${d.advice}`;
    if (!advice.section || this.told.has(key)) return;
    this.told.add(key);
    this.toast('warning', `${d.name}: ${t(advice.label)}`);
  }

  private trackChanges(prev: Download[], next: Download[], whole = false) {
    const old = new Map(prev.map((d) => [d.id, d]));
    const speeds: Record<string, { down: number[]; up: number[] }> = whole ? {} : { ...this.itemSpeeds };
    if (whole) {
      const kept = new Set(next.map((d) => d.id));
      const all = Object.entries(this.logs);
      const left = all.filter(([id]) => kept.has(id));
      if (left.length < all.length) this.logs = Object.fromEntries(left);
    }
    for (const d of next) {
      const s = this.itemSpeeds[d.id] ?? { down: [], up: [] };
      speeds[d.id] = {
        down: [...s.down.slice(-119), d.speed],
        up: [...s.up.slice(-119), d.uploadSpeed]
      };
    }
    this.itemSpeeds = speeds;
    for (const d of next) {
      const o = old.get(d.id);
      if (!o) {
        if (this.settings?.downloadNotices !== false) this.notice('started', d);
        this.log(d.id, 'Added: ' + (d.url || d.name));
        continue;
      }
      if (o.status !== d.status) this.log(d.id, 'Status: ' + o.status + ' → ' + d.status);
      if (o.status !== d.status && d.status === 'completed' && this.settings?.soundOnComplete !== false) play('done');
      if (o.status !== d.status && d.status === 'failed' && this.settings?.soundOnFail) play('failed');
      if (this.settings?.downloadNotices !== false) {
        if (o.status !== d.status && d.status === 'completed') this.notice('finished', d);
        if (o.status !== d.status && d.status === 'failed') this.notice('failed', d);
      }
      if (this.settings?.scanNotices !== false) {
        const inBulk = this.cloudReports.all?.ids.includes(d.id) ?? false;
        if (!inBulk && o.cloudState !== d.cloudState && d.cloudState && d.cloudState !== 'scanning' && d.cloudState !== 'locked') {
          const report = this.cloudReports[d.id];
          const finished = report && !report.running ? report : null;
          this.notice('scan', d, 'cloud', finished?.state || d.cloudState, finished?.summary ?? d.cloudDetail);
        }
      }
      if (o.phase !== d.phase && d.phase) this.log(d.id, 'Phase: ' + d.phase);
      if (o.error !== d.error && d.error) this.log(d.id, 'Error: ' + d.error);
      if (o.hashState !== d.hashState) {
        this.log(d.id, 'SHA-256: ' + d.hashState + (d.sha256Actual ? ' (' + d.sha256Actual + ')' : ''));
      }
      if (o.threads !== d.threads) this.log(d.id, 'Connections set to ' + d.threads);
      if (o.name !== d.name) this.log(d.id, 'File: ' + d.name);
      if (d.seeding && !o.seeding) this.log(d.id, 'Seeding started');
      if (d.advice && o.advice !== d.advice) this.sayWhySlow(d);
      if (this.openAfterScan.has(d.id) && o.cloudState === 'scanning' && d.cloudState !== 'scanning') {
        this.openAfterScan.delete(d.id);
        if (d.cloudState !== 'threat' && d.cloudState !== 'suspicious' && !d.quarantined) {
          api.openFile(d.id, false, true).catch((e) => this.handleOpenError(d, String(e)));
        }
      }
      if (d.cloudState === 'locked' && o.cloudState === 'scanning' && !this.cloudPasswordFor && !this.cloudEulaFor) {
        this.cloudPasswordFor = d.id;
      }
    }
  }

  async refreshCaptchas() {
    const before = new Set(this.captchas.map((c) => c.id));
    const list = await api.captchaList().catch(() => [] as CaptchaRequest[]);
    const fresh = list.some((c) => !before.has(c.id));
    this.captchas = list;
    if (fresh) {
      this.captchaPanel = true;
      if (this.settings?.captchaSound !== false) play('captcha');
    }
    if (!list.length) this.captchaPanel = false;
    if (list.length && !this.captchaTimer) this.captchaTimer = setInterval(() => this.refreshCaptchas(), 10000);
    if (!list.length && this.captchaTimer) {
      clearInterval(this.captchaTimer);
      this.captchaTimer = undefined;
    }
  }

  async refreshDisk() {
    try {
      this.disk = await api.diskSpace(this.settings?.downloadDir);
    } catch {
      this.disk = null;
    }
  }

  async drainPending() {
    const items = await api.takePending();
    for (const p of items) {
      if (p.type === 'add') this.openAdd(p.request);
      else if (p.type === 'duplicate') {
        const request = p.request;
        this.askDuplicate(request, p.existing).then((again) => {
          if (again) this.run(() => api.add({ ...request, allowDuplicate: true }));
        });
      }
      else if (p.type === 'batch') {
        if (p.batch.items.length && p.batch.items.every((i) => i.mediaType === 'file')) {
          grabber.add(p.batch.items, p.batch);
          this.view = 'grabber';
        } else this.batch = p.batch;
      }
      else if (p.type === 'categoryLanguage') this.categoryLanguage = { from: p.from, to: p.to, folders: p.folders };
      else if (p.type === 'openTorrent') this.openAdd({ url: '', kind: 'torrent' }, p.path);
      else if (p.type === 'newLink') this.askLink(p.id, p.wanted);
      else if (p.type === 'setupExtensions') {
        this.extensionSetupAll = true;
        this.extensionSetupOpen = true;
      }
      else if (p.type === 'pair' && !this.pairOrigins.includes(p.origin)) {
        this.pairOrigins = [...this.pairOrigins, p.origin];
      }
    }
  }

  askLink(id: string, wanted = true) {
    this.newLinks = asked(this.newLinks, id, wanted, Date.now());
  }

  openAdd(prefill: AddRequest | null = null, torrentFile: string | null = null, onDone: ((id: string) => void) | null = null) {
    this.addPrefill = prefill;
    this.addTorrentFile = torrentFile;
    this.addDone = onDone;
    this.addOpen = true;
  }

  notice(kind: Notice['kind'], d: Download, engine?: Notice['engine'], result?: string, detail?: string | null) {
    if (!this.settings?.inAppNotices) return;
    const id = ++this.toastSeq;
    const same = (n: Notice) =>
      n.downloadId === d.id && (kind === 'scan' ? n.kind === 'scan' && n.engine === engine : n.kind !== 'scan');
    this.notices = [
      ...this.notices.filter((n) => !same(n)).slice(-3),
      { id, kind, downloadId: d.id, name: this.settings?.privacyHideNames && kind !== 'scan' ? t('A download') : d.name || d.url, engine, result, detail }
    ];
    const bad = result === 'threat' || result === 'suspicious';
    setTimeout(() => this.dismissNotice(id), bad ? 20000 : kind === 'started' ? 6000 : 9000);
  }

  async scanInCloud(d: Download) {
    if (!this.settings?.cloudScanAccepted) {
      this.cloudEulaFor = d.id;
      return;
    }
    const ok = await this.run(() => api.cloudScan(d.id));
    if (ok) this.cloudReportFor = d.id;
  }

  async scanAllInCloud() {
    if (!this.settings?.cloudScanAccepted) {
      this.cloudEulaFor = 'all';
      return;
    }
    if (this.cloudReports.all?.running) {
      this.cloudReportFor = 'all';
      return;
    }
    if (await this.run(() => api.cloudScanAll())) this.cloudReportFor = 'all';
  }

  async showCloudReport(d: Download) {
    if (!this.cloudReports[d.id]) {
      const r = await api.cloudScanReport(d.id).catch(() => null);
      if (r) this.cloudReports = { ...this.cloudReports, [d.id]: r };
    }
    if (this.cloudReports[d.id]) {
      this.cloudReportFor = d.id;
      return true;
    }
    return false;
  }

  async askDuplicate(request: AddRequest, existing: Duplicate): Promise<boolean> {
    if (existing.previous) {
      const when = existing.at ? date(existing.at, i18n.lang) : '';
      const ok = await message(`${existing.name}\n\n${t('You downloaded this before ({when}). Download it again?', { when })}`, {
        title: t('Downloaded before'),
        kind: 'info',
        buttons: { ok: t('Download again'), cancel: t('Cancel') }
      }).catch(() => 'Cancel');
      return ok === t('Download again') || ok === 'Ok';
    }
    const running = existing.status === 'active' || existing.status === 'queued' || existing.status === 'paused';
    const title = running
      ? t('This file is already downloading')
      : existing.status === 'completed'
        ? t('This file was already downloaded')
        : t('This file is already in the list');
    const again = t('Download again');
    const show = t('Show existing');
    const extra = await this.newTrackersOf(request, existing);
    if (extra) {
      const merge = t('Add the trackers');
      const answer = await message(`${existing.name}\n\n${t('This torrent is already in the list. Add the trackers of the new link to it?')}`, {
        title,
        kind: 'info',
        buttons: { yes: merge, no: show, cancel: t('Cancel') }
      }).catch(() => 'Cancel');
      if (answer === merge || answer === 'Yes') {
        const added = await api.torrentMergeTrackers(existing.id, request.url, request.torrentFile ?? null).catch((e) => {
          this.toast('error', errorText(e));
          return null;
        });
        if (added !== null) this.toast('success', t('{n} trackers added', { n: added }));
      } else if (answer === show || answer === 'No') this.showExisting(existing.id);
      return false;
    }
    const answer = await message(`${existing.name}\n\n${t('Do you want to download it again?')}`, {
      title,
      kind: 'warning',
      buttons: { yes: again, no: show, cancel: t('Cancel') }
    }).catch(() => 'Cancel');
    if (answer === again || answer === 'Yes') return true;
    if (answer === show || answer === 'No') this.showExisting(existing.id);
    return false;
  }

  showExisting(id: string) {
    this.view = 'downloads';
    this.selectedId = id;
  }

  async newTrackersOf(request: AddRequest, existing: Duplicate): Promise<boolean> {
    const own = this.downloads.find((d) => d.id === existing.id)?.torrent;
    if (!own || own.private || !(request.torrentFile || /^magnet:/i.test(request.url))) return false;
    const known = await api.torrentDetails(existing.id).then((d) => d.sources.filter((s) => s.kind === 'tracker').map((s) => s.details.trim()), () => null);
    if (!known) return false;
    let found = magnetTrackers(request.url);
    if (request.torrentFile) {
      const preview = await api.torrentInspect('', request.torrentFile).catch(() => null);
      if (!preview || preview.private) return false;
      found = [...found, ...preview.trackers];
    }
    return hasNewTracker(found, known);
  }

  async addChecked(request: AddRequest): Promise<string | null> {
    const existing = await api.findDuplicate(request).catch(() => null);
    if (existing && !(await this.askDuplicate(request, existing))) return null;
    try {
      return await api.add({ ...request, allowDuplicate: !!existing });
    } catch (e) {
      this.toast('error', errorText(e));
      return null;
    }
  }

  disguised(d: Download) {
    return !!d.typeMismatch || (this.settings?.warnDisguisedNames !== false && DISGUISED_NAME.test(d.name));
  }

  confirmStart(d: Download) {
    this.startTarget = d;
  }

  async startConfirmed() {
    const d = this.startTarget;
    this.startTarget = null;
    if (d) await this.run(() => api.openFile(d.id, true));
  }

  openDownload(d: Download) {
    if (this.disguised(d) || this.settings?.askBeforeOpeningFiles || (PROGRAM_FILE.test(d.name) && this.settings?.askBeforeStartingPrograms !== false)) {
      this.confirmStart(d);
      return;
    }
    api.openFile(d.id).catch((e) => this.handleOpenError(d, String(e)));
  }

  handleOpenError(d: Download, e: string) {
    if (e.includes('confirm_start') || e.includes('blocked_threat')) this.confirmStart(d);
    else if (e.includes('in_quarantine')) {
      this.toast('warning', t('This file is in quarantine. You can restore it in Settings → Multron Cloud.'));
      this.settingsSection = 'cloud';
      this.view = 'settings';
    } else if (e.includes('rescan_needed')) {
      this.openAfterScan.add(d.id);
      this.toast('info', t('Checking the file with Multron Cloud before it opens…'));
      this.scanInCloud(d);
    } else this.toast('error', errorText(e));
  }

  async virusTotal(d: Download, file: string | null = null) {
    if (this.vtBusy) return;
    if (file === null && d.kind === 'torrent' && (d.torrent?.files.length ?? 0) > 1) {
      this.vtFilesFor = d.id;
      return;
    }
    this.vtBusy = file === null ? d.id : `${d.id}/${file}`;
    try {
      if (!this.settings?.virustotalKey) {
        await api.virustotalOpen(d.id, file);
        this.toast('info', t('Opened the file’s page on VirusTotal in your browser. Only its fingerprint was sent.'));
        return;
      }
      let r = await api.virustotalCheck(d.id, file, false);
      if (r.state === 'not_found') {
        const yes = await ask(t('VirusTotal does not know this file yet. Upload it for a scan? Files uploaded to VirusTotal are shared with security companies and can be downloaded by its partners, so do not upload private or personal files.'), {
          title: 'VirusTotal',
          kind: 'warning',
          okLabel: t('Upload'),
          cancelLabel: t('Cancel')
        }).catch(() => false);
        if (!yes) return;
        this.toast('info', t('Uploading to VirusTotal…'));
        r = await api.virustotalCheck(d.id, file, true);
      }
      this.vtResult = r;
    } catch (e) {
      this.toast('error', errorText(e));
    } finally {
      this.vtBusy = null;
    }
  }

  dismissNotice(id: number) {
    this.notices = this.notices.filter((n) => n.id !== id);
  }

  async copy(text: string, said = 'Copied') {
    if (text && (await copyText(text))) this.toast('success', t(said));
  }

  toast(kind: Toast['kind'], message: string, page?: string) {
    const id = ++this.toastSeq;
    this.toasts = [...this.toasts, { id, kind, message: t(message), page }];
    setTimeout(
      () => {
        this.toasts = this.toasts.filter((t) => t.id !== id);
      },
      page ? 60000 : kind === 'error' ? 8000 : 4000
    );
  }

  async run(fn: () => Promise<unknown>, success?: string) {
    try {
      await fn();
      if (success) this.toast('success', success);
      return true;
    } catch (e) {
      this.toast('error', errorText(e));
      return false;
    }
  }

  get updateLoading() {
    return this.updateBusy || this.mandatoryUpdate?.phase === 'downloading' || (!!this.appUpdateProgress && !this.appUpdateProgress.done);
  }

  async downloadUpdate(anyKind = false) {
    if (this.updateLoading) return;
    this.updateBusy = true;
    try {
      const r = await api.downloadAppUpdate(anyKind);
      if (r) this.updateReady = r;
      else this.toast('success', 'Multron Download Manager is up to date');
    } catch (e) {
      this.toast('error', errorText(e));
    } finally {
      this.updateBusy = false;
    }
  }

  async installUpdate() {
    await this.run(() => api.installAppUpdate());
  }

  async toggleAltSpeed() {
    if (!this.settings) return;
    await this.saveSettings({ ...this.settings, altSpeedEnabled: !this.settings.altSpeedEnabled });
  }

  async setWhenDone(whenDone: Settings['whenDone']) {
    if (!this.settings) return;
    await this.saveSettings({ ...this.settings, whenDone });
  }

  async toggleSequential() {
    if (!this.settings) return;
    const on = !this.settings.sequential;
    if (await this.saveSettings({ ...this.settings, sequential: on })) {
      this.toast('info', on ? 'Downloading one at a time, in queue order' : 'Downloading in parallel again');
    }
  }

  async toggleTheme() {
    if (!this.settings) return;
    const next = resolveTheme(this.settings.theme) === 'dark' ? 'light' : 'dark';
    await this.saveSettings({ ...this.settings, theme: next });
  }

  async saveSettings(next: Settings, base: Settings | null = this.settings) {
    try {
      this.settings = base ? await api.saveSettingsChanges(base, next) : await api.saveSettings(next);
      await setLanguage(this.settings.language);
      this.refreshDisk();
      return true;
    } catch (e) {
      this.toast('error', errorText(e));
      return false;
    }
  }
}

export const app = new AppState();

if (import.meta.env.DEV || import.meta.env.VITE_TEST_HOOKS === '1') (window as unknown as { __multronApp: AppState }).__multronApp = app;
