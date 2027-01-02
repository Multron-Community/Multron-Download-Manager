import type { AddRequest, Download, Duplicate } from './download';
import type { PageBatch } from './search';
import type { CategoryLanguage, Settings } from './settings';
import type { SessionStatus } from './torrent';

export interface GlobalStats {
  downloadSpeed: number;
  uploadSpeed: number;
  active: number;
  queued: number;
  torrent: SessionStatus | null;
  altSpeed: boolean;
  away?: boolean;
  plan?: 'full' | 'slow' | 'stop';
  planUntil?: number | null;
}

export interface ToolStatus {
  ytdlpInstalled: boolean;
  ytdlpVersion: string | null;
  ytdlpPath: string;
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  ffmpegManaged: boolean;
  ffmpegAutoInstall: boolean;
  denoAvailable: boolean;
  denoManaged: boolean;
  denoVersion: string | null;
  denoAutoInstall: boolean;
  systemTools: boolean;
}

export interface ToolProgress {
  tool: string;
  downloaded: number;
  total: number | null;
  speed: number;
  done: boolean;
}

export interface AppUpdate {
  current: string;
  latest: string | null;
  hasUpdate: boolean;
  url: string;
  notes: string | null;
  publishedAt: string | null;
  error: string | null;
  kind?: 'big' | 'small' | null;
  held?: { version: string; kind: 'big' | 'small'; why: 'kind' | 'skipped' | 'new'; until: number | null; url: string } | null;
  asset?: { name: string; size: number } | null;
}

export interface ComponentUpdate {
  id: 'ytdlp' | 'ffmpeg' | 'deno';
  installed: string | null;
  latest: string | null;
  updateAvailable: boolean;
  managed: boolean;
  path: string | null;
  error: string | null;
}

export interface UpdateReport {
  app: AppUpdate;
  appManagedBy: 'flatpak' | 'snap' | 'aur' | 'msstore' | 'distro' | null;
  components: ComponentUpdate[];
  checkedAt: number;
}

export interface FilterStatus {
  rules: number;
  loadedAt: number | null;
  error: string | null;
}

export interface BridgeStatus {
  running: boolean;
  port: number;
  error: string | null;
}

export type Pending =
  | ({ type: 'categoryLanguage' } & CategoryLanguage)
  | { type: 'add'; request: AddRequest }
  | { type: 'duplicate'; request: AddRequest; existing: Duplicate }
  | { type: 'pair'; origin: string }
  | { type: 'openTorrent'; path: string }
  | { type: 'newLink'; id: string; wanted: boolean }
  | { type: 'setupExtensions' }
  | { type: 'batch'; batch: PageBatch };

export interface Bootstrap {
  settings: Settings;
  downloads: Download[];
  version: string;
  platform: string;
  arch: string;
  dataDir: string;
  toolsDir: string;
}

export interface Browser {
  id: string;
  name: string;
  engine: 'chromium' | 'firefox';
  path: string;
  extensionsPage: string;
  flatpak?: string | null;
  flatpakAutostart?: boolean;
  flatpakGrant?: string | null;
  extension?: 'ok' | 'attention' | 'missing' | null;
}

export interface ReadyUpdate {
  version: string;
  path: string;
}

export interface MandatoryUpdate {
  version: string;
  phase: 'downloading' | 'installing' | 'failed';
  error: string | null;
  asksPassword?: boolean;
  page?: string;
}
