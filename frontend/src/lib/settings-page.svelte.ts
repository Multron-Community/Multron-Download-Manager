import { open as openDialog } from './dialogs';
import { api, errorText } from './api';
import { i18n, t } from './i18n.svelte';
import { app } from './store.svelte';
import type { BridgeStatus, FilterStatus, HistoryEntry, Settings, ToolStatus, UpdateReport } from '../types';

export type ToolId = 'ytdlp' | 'ffmpeg' | 'deno';

export const sep = navigator.userAgent.includes('Windows') ? '\\' : '/';
export const cleanHost = (h: string) => h.trim().toLowerCase().replace(/^[a-z]+:\/\//, '').split(/[/?#]/)[0].replace(/^.*@/, '').replace(/^www\./, '');

export function clock(ms: number | undefined) {
  if (!ms) return '';
  try {
    return new Date(ms).toLocaleTimeString(i18n.lang, { hour: '2-digit', minute: '2-digit' });
  } catch {
    return new Date(ms).toLocaleTimeString();
  }
}

export function whole(value: unknown, fallback: number, min: number, max: number) {
  const n = value === null || value === '' || value === undefined ? NaN : Math.round(Number(value));
  return Math.min(max, Math.max(min, Number.isFinite(n) ? n : fallback));
}

export async function browseInto(set: (path: string) => void, current?: string) {
  const res = await openDialog({ directory: true, defaultPath: current || undefined });
  if (typeof res === 'string') set(res);
}

class SettingsPage {
  draft = $state<Settings | null>(null);
  trackersText = $state('');
  customExtensions = $state('');
  tools = $state<ToolStatus | null>(null);
  toolBusy = $state<string | null>(null);
  updates = $state<UpdateReport | null>(null);
  checking = $state(false);
  checkedTimes = $state<Record<string, number>>({});
  autoChecked = false;
  filterStatus = $state<FilterStatus | null>(null);
  bridge = $state<BridgeStatus | null>(null);
  history = $state<HistoryEntry[]>([]);
  cloudTab = $state('protection');
  content = $state<HTMLDivElement | null>(null);
  draftBase: Settings | null = null;
  kept = new Map<string, object>();
  cloudOn = $derived(!!this.draft?.cloudScanAccepted && !!app.settings?.cloudScanAccepted);
  dirty = $derived(!!this.draft && !!app.settings && JSON.stringify({ ...this.draft, extraTrackers: this.trackerLines() }) !== JSON.stringify(app.settings));

  open = () => {
    this.draft = null;
    this.draftBase = null;
    this.trackersText = '';
    this.customExtensions = '';
    this.tools = null;
    this.toolBusy = null;
    this.updates = null;
    this.checking = false;
    this.checkedTimes = {};
    this.autoChecked = false;
    this.filterStatus = null;
    this.bridge = null;
    this.history = [];
    this.cloudTab = 'protection';
    this.kept.clear();
    this.refreshTools();
    api.ipFilterStatus().then((s) => (this.filterStatus = s));
    api.bridgeStatus().then((s) => (this.bridge = s));
  };

  trackerLines() {
    return this.trackersText.split('\n').map((s) => s.trim()).filter(Boolean);
  }

  resetDraft = () => {
    if (!app.settings) return;
    this.draft = JSON.parse(JSON.stringify(app.settings));
    this.draftBase = JSON.parse(JSON.stringify(app.settings));
    this.trackersText = this.draft!.extraTrackers.join('\n');
  };

  takeNewSettings = () => {
    const fresh = app.settings;
    if (!fresh || !this.draft || !this.draftBase) return this.resetDraft();
    const edited = this.draft as unknown as Record<string, unknown>;
    const before = this.draftBase as unknown as Record<string, unknown>;
    const now = fresh as unknown as Record<string, unknown>;
    const trackersEdited = this.trackersText !== this.draftBase.extraTrackers.join('\n');
    for (const key of Object.keys(now)) {
      if (JSON.stringify(edited[key]) === JSON.stringify(before[key])) edited[key] = JSON.parse(JSON.stringify(now[key]));
    }
    if (!trackersEdited) this.trackersText = fresh.extraTrackers.join('\n');
    this.draftBase = JSON.parse(JSON.stringify(fresh));
  };

  save = async () => {
    if (!this.draft) return;
    const next: Settings = {
      ...this.draft,
      extraTrackers: this.trackerLines(),
      threads: Number(this.draft.threads),
      maxConcurrent: Number(this.draft.maxConcurrent),
      retries: Number(this.draft.retries),
      autoRetryMinutes: Number(this.draft.autoRetryMinutes) || 0,
      autoRetryMax: Number(this.draft.autoRetryMax) || 3,
      autoClearDays: Number(this.draft.autoClearDays) || 0,
      historyKeepDays: Math.max(0, Math.round(Number(this.draft.historyKeepDays) || 0)),
      cloudHistoryDays: Math.max(0, Math.round(Number(this.draft.cloudHistoryDays) || 0)),
      minFreeGb: Number(this.draft.minFreeGb) || 0,
      speedLimit: Number(this.draft.speedLimit) || 0,
      awayMinutes: Math.min(240, Math.max(1, Number(this.draft.awayMinutes) || 5)),
      fastStartMinMb: Math.min(102400, Math.max(1, Math.round(Number(this.draft.fastStartMinMb)) || 32)),
      bridgePort: Number(this.draft.bridgePort),
      browserMinSizeKb: whole(this.draft.browserMinSizeKb, 0, 0, 104857600),
      proxyPort: Number(this.draft.proxyPort) || 8080,
      remotePort: Number(this.draft.remotePort) || 6810,
      serverExceptions: this.draft.serverExceptions.map((e) => ({ ...e, connections: Number(e.connections) || 8 })),
      torrentPort: Number(this.draft.torrentPort),
      torrentPeerLimit: Number(this.draft.torrentPeerLimit),
      cloudScanLimitMb: Number(this.draft.cloudScanLimitMb) || 15,
      cloudScanManualLimitMb: Number(this.draft.cloudScanManualLimitMb) || 100,
      cloudConnections: Math.min(8, Math.max(1, Number(this.draft.cloudConnections) || 4)),
      cloudReaders: Number(this.draft.cloudReaders) || 0,
      cloudUploadLimitKb: Math.max(0, Math.round(Number(this.draft.cloudUploadLimitKb) || 0)),
      cloudScanExtensions: [...new Set([...this.draft.cloudScanExtensions, ...this.customExtensions.split(/[\s,;]+/).map((x) => x.trim().replace(/^\./, '').toLowerCase()).filter(Boolean)])],
      torrentDownloadLimit: Number(this.draft.torrentDownloadLimit) || 0,
      torrentUploadLimit: Number(this.draft.torrentUploadLimit) || 0,
      seedRatio: Number(this.draft.seedRatio) || 0,
      seedTimeLimit: Number(this.draft.seedTimeLimit) || 0,
      seedInactiveLimit: Math.max(0, Math.round(Number(this.draft.seedInactiveLimit) || 0)),
      torrentUploadSlots: Math.max(0, Math.round(Number(this.draft.torrentUploadSlots) || 0)),
      torrentI2pPort: Math.min(65535, Math.max(1, Math.round(Number(this.draft.torrentI2pPort) || 7656))),
      torrentI2pTunnelsIn: Math.min(16, Math.max(1, Math.round(Number(this.draft.torrentI2pTunnelsIn) || 3))),
      torrentI2pTunnelsOut: Math.min(16, Math.max(1, Math.round(Number(this.draft.torrentI2pTunnelsOut) || 3))),
      torrentI2pHopsIn: Math.min(7, Math.max(0, Math.round(Number(this.draft.torrentI2pHopsIn) || 0))),
      torrentI2pHopsOut: Math.min(7, Math.max(0, Math.round(Number(this.draft.torrentI2pHopsOut) || 0))),
      torrentSslPort: Math.min(65535, Math.max(1, Math.round(Number(this.draft.torrentSslPort) || 22156))),
      torrentTrackerPort: Math.min(65535, Math.max(1, Math.round(Number(this.draft.torrentTrackerPort) || 9000))),
      torrentMaxActiveDownloads: Number(this.draft.torrentMaxActiveDownloads) || 0,
      torrentMaxActiveSeeds: Number(this.draft.torrentMaxActiveSeeds) || 0,
      torrentMaxActive: whole(this.draft.torrentMaxActive, 0, 0, 1000),
      torrentSlowDown: whole(this.draft.torrentSlowDown, 2, 0, 1000000),
      torrentSlowUp: whole(this.draft.torrentSlowUp, 2, 0, 1000000),
      torrentSlowSecs: whole(this.draft.torrentSlowSecs, 60, 10, 86400),
      torrentMaxChecking: whole(this.draft.torrentMaxChecking, 3, 1, 50),
      torrentDialsPerSecond: whole(this.draft.torrentDialsPerSecond, 3, 1, 500),
      torrentMaxConnections: whole(this.draft.torrentMaxConnections, 0, 0, 100000),
      torrentOutPortFrom: whole(this.draft.torrentOutPortFrom, 0, 0, 65535),
      torrentOutPortTo: whole(this.draft.torrentOutPortTo, 0, 0, 65535),
      torrentDscp: whole(this.draft.torrentDscp, 0, 0, 63),
      torrentRequestWindow: whole(this.draft.torrentRequestWindow, 0, 0, 2000),
      torrentI2pVarianceIn: whole(this.draft.torrentI2pVarianceIn, 0, -7, 7),
      torrentI2pVarianceOut: whole(this.draft.torrentI2pVarianceOut, 0, -7, 7),
      torrentAnnouncePort: whole(this.draft.torrentAnnouncePort, 0, 0, 65535),
      altDownloadLimit: Number(this.draft.altDownloadLimit) || 0,
      altUploadLimit: Number(this.draft.altUploadLimit) || 0,
      rssInterval: Number(this.draft.rssInterval) || 30,
      ipFilterReloadDays: Number(this.draft.ipFilterReloadDays) || 7
    };
    if (await app.saveSettings(next, this.draftBase)) {
      this.resetDraft();
      app.toast('success', 'Settings saved');
      setTimeout(() => api.bridgeStatus().then((s) => (this.bridge = s)), 600);
    }
  };

  refreshTools = async () => {
    try {
      this.tools = await api.toolsStatus();
    } catch {
      this.tools = null;
    }
  };

  loadFilterNow = async () => {
    if (this.dirty) await this.save();
    this.filterStatus = await api.reloadIpFilter();
    if (this.filterStatus.error) app.toast('error', this.filterStatus.error);
    else app.toast('success', t('{count} IP ranges loaded', { count: this.filterStatus.rules }));
  };

  checkUpdates = async () => {
    this.checking = true;
    try {
      this.updates = await api.checkUpdates();
      this.checkedTimes = Object.fromEntries(['app', 'ytdlp', 'ffmpeg', 'deno'].map((k) => [k, this.updates!.checkedAt]));
    } catch (e) {
      app.toast('error', errorText(e));
    } finally {
      this.checking = false;
    }
  };

  runTool = async (name: ToolId) => {
    this.toolBusy = name;
    const ok = await app.run(
      () => (name === 'ytdlp' ? api.updateYtdlp() : name === 'deno' ? api.installDeno() : api.installFfmpeg()),
      name === 'ytdlp' ? 'yt-dlp is up to date' : name === 'deno' ? 'Deno installed' : 'FFmpeg installed'
    );
    this.toolBusy = null;
    if (ok) {
      await this.refreshTools();
      if (this.updates) await this.checkUpdates();
    }
  };
}

export const page = new SettingsPage();

export function remember<T extends object>(section: string, first: () => T): T {
  const known = page.kept.get(section);
  if (known) return known as T;
  const state = $state(first());
  page.kept.set(section, state);
  return state;
}
