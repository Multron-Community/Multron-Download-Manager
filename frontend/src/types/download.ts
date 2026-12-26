import type { ShareLimit } from './settings';
import type { TorrentFile } from './torrent';

export type Status = 'queued' | 'active' | 'paused' | 'completed' | 'failed';
export type Kind = 'http' | 'media' | 'torrent';
export type Category = 'video' | 'music' | 'documents' | 'archives' | 'programs' | 'images' | 'other';
export type HashState = 'none' | 'pending' | 'verifying' | 'ok' | 'mismatch' | 'computed';
export type StatusFilter = 'all' | Status;
export type KindFilter = 'all' | Kind;
export type CategoryFilter = 'all' | Category | `custom:${string}`;

export interface Segment {
  start: number;
  end: number;
  pos: number;
}

export type SlowReason = 'certificate' | 'i2p' | 'limit' | 'uploadLimit' | 'peerLimit' | 'trackersOff' | 'trackers' | 'dhtOff' | 'noSeeds' | 'few';

export interface Download {
  id: string;
  kind: Kind;
  url: string;
  name: string;
  dir: string;
  category: Category;
  status: Status;
  total: number | null;
  downloaded: number;
  threads: number;
  resumable: boolean;
  segments: Segment[];
  createdAt: number;
  completedAt: number | null;
  error: string | null;
  referrer: string | null;
  speedLimit: number;
  queueOrder: number;
  queuePos: number | null;
  priority?: number;
  startAt?: number | null;
  media: {
    quality: string;
    playlist: boolean;
    thumbnail: string | null;
    files: string[];
    audioUrl?: string | null;
  } | null;
  torrent: {
    infoHash: string | null;
    source: string;
    torrentFile: string | null;
    onlyFiles: number[] | null;
    files: TorrentFile[];
    uploaded: number;
    trackers: string[];
    userPaused: boolean;
    forced?: boolean;
    uploadLimit?: number;
    sequential?: boolean;
    firstLast?: boolean;
    priorities?: Record<string, number>;
    ownFolder?: boolean | null;
    moveWhenDone?: string | null;
    uploadSlots?: number | null;
    superSeed?: boolean;
    noDht?: boolean;
    noPex?: boolean;
    noLsd?: boolean;
    share?: ShareLimit | null;
    stopWhen?: string | null;
    lastActive?: number | null;
    activeMs?: number;
    seedMs?: number;
    seenComplete?: number | null;
    private?: boolean;
    createdOn?: number | null;
    autoManage?: boolean | null;
    infoHashV2?: string | null;
  } | null;
  sha256Expected: string | null;
  sha256Actual: string | null;
  hashState: HashState;
  archive?: ArchivePick | null;
  scanState: '' | 'scanning' | 'clean' | 'threat' | 'skipped' | 'marked';
  scanDetail?: string | null;
  cloudScannedAt?: number | null;
  quarantined?: boolean;
  typeMismatch?: boolean;
  later?: boolean;
  loginUser?: string;
  tags?: string[];
  note?: string;
  categoryOverride?: string | null;
  mirrors?: string[];
  signature?: string;
  extractState?: '' | 'waiting' | 'interrupted' | 'extracting' | 'done' | 'password' | 'choose' | 'failed';
  extractDetail?: string | null;
  cloudState: '' | 'scanning' | 'clean' | 'threat' | 'suspicious' | 'skipped' | 'error' | 'locked' | 'unknown' | 'partial';
  cloudDetail?: string | null;
  linkCheck?: string;
  linkGone?: boolean;
  speed: number;
  eta: number | null;
  connections: number;
  uploadSpeed: number;
  peers: number;
  seeds?: number;
  knownPeers?: number;
  serverIp?: string | null;
  serverCountry?: string | null;
  serverMs?: number | null;
  availability?: number | null;
  reannounceAt?: number | null;
  sessionDown?: number;
  sessionUp?: number;
  advice?: SlowReason | null;
  seeding: boolean;
  phase: string | null;
  itemIndex: number | null;
  itemCount: number | null;
  toolName: string | null;
  toolDownloaded: number;
  toolTotal: number | null;
  extractDone?: number;
  extractTotal?: number;
  extractFiles?: number;
  extractFilesTotal?: number;
  extractFile?: string | null;
  extractSpeed?: number;
  extractEta?: number | null;
  extractIndex?: number;
  extractCount?: number;
}

export interface BrowserCookie {
  name: string;
  value: string;
  domain: string;
  path?: string;
  secure?: boolean;
  httpOnly?: boolean;
  expirationDate?: number | null;
}

export interface CaptchaRequest {
  id: number;
  url: string;
  site: string;
  kind: string;
  download: string | null;
  createdAt: number;
}

export interface HistoryItem {
  id: string;
  name: string;
  url: string;
  size: number | null;
  kind: string;
  host: string;
  dir: string;
  at: number;
}

export interface AddRequest {
  allowDuplicate?: boolean;
  later?: boolean;
  mirrors?: string[];
  tags?: string[];
  loginUser?: string | null;
  loginPassword?: string | null;
  rememberLogin?: boolean;
  url: string;
  kind?: string | null;
  dir?: string | null;
  filename?: string | null;
  threads?: number | null;
  quality?: string | null;
  container?: string | null;
  playlist?: boolean;
  stream?: boolean;
  referrer?: string | null;
  userAgent?: string | null;
  cookies?: BrowserCookie[];
  startPaused?: boolean;
  speedLimit?: number | null;
  sha256?: string | null;
  torrentFile?: string | null;
  onlyFiles?: number[] | null;
  pageTitle?: string | null;
  thumbnail?: string | null;
  total?: number | null;
  infoHash?: string | null;
  trackers?: string[];
  note?: string;
  autoExtract?: boolean | null;
  extractPassword?: string | null;
  archive?: ArchivePick | null;
  archiveFolders?: boolean;
}

export type ArchiveFormat = 'zip' | 'iso' | 'udf' | 'tar' | 'rar' | 'sevenzip';

export interface ArchiveEntry {
  path: string;
  dir: boolean;
  size: number;
  modified: number | null;
  method: 'stored' | 'deflate' | 'deflate64' | 'sevenzip' | 'unsupported';
  offset: number;
  fetch: number;
  crc: number | null;
  localHeader: boolean;
  block: number | null;
  index: number | null;
  shared: number;
  problem: 'encrypted' | 'solid' | 'method' | 'fragmented' | 'link' | null;
}

export interface ArchiveListing {
  format: ArchiveFormat;
  url: string;
  size: number;
  entries: ArchiveEntry[];
  truncated: boolean;
  solid: boolean;
}

export interface ArchivePick {
  format: ArchiveFormat;
  archiveSize: number;
  entry: ArchiveEntry;
}

export interface ProbeInfo {
  kind: Kind;
  url: string;
  filename: string | null;
  total: number | null;
  resumable: boolean;
  service: string | null;
  contentType: string | null;
  sha256: string | null;
  sha256Source: string | null;
  error: string | null;
}

export interface MediaInfo {
  title: string;
  thumbnail: string | null;
  duration: number | null;
  uploader: string | null;
  site: string | null;
  heights: number[];
  h264Height?: number | null;
  audioOnly?: boolean;
  isPlaylist: boolean;
  entries: number | null;
  filesize: number | null;
  sizes: Record<string, { size: number; exact: boolean }>;
}

export interface Duplicate {
  id: string;
  name: string;
  status: Status;
  previous?: boolean;
  at?: number | null;
}
