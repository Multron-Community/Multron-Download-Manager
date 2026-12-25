export interface TorrentFile {
  name: string;
  length: number;
  included: boolean;
}

export interface FastestTrackers {
  checked: number;
  answered: number;
  fastest: { url: string; ms: number }[];
}

export interface PlaybackRequest {
  source?: string;
  downloadId?: string | null;
  torrentFile?: string | null;
  file?: number | null;
  mode: 'system' | 'browser' | 'none';
  title?: string | null;
}

export interface PlaybackView {
  id: string;
  state: 'resolving' | 'choose' | 'adding' | 'ready' | 'ended' | 'failed' | 'cancelled';
  mode: string;
  title: string;
  files: { index: number; name: string; size: number }[];
  file: number | null;
  url: string | null;
  downloadId: string | null;
  reused: boolean;
  temporary: boolean;
  opened: boolean;
  error: string | null;
}

export interface TorrentPreview {
  infoHash: string;
  name: string;
  total: number;
  files: TorrentFile[];
  trackers: string[];
  private: boolean;
  pieceLength: number | null;
  comment: string | null;
}

export interface SourceRow {
  kind: string;
  details: string;
  status: string;
  peers: number | null;
  seeds: number | null;
  leechers: number | null;
  completed: number | null;
  next: number | null;
  interval: number | null;
  error?: string | null;
  ip?: string | null;
  country?: string | null;
  ms?: number | null;
}

export interface PeerRow {
  addr: string;
  country?: string | null;
  name: string | null;
  client: string | null;
  state: string;
  connection: string | null;
  downloaded: number;
  uploaded: number;
  errors: number;
}

export interface TorrentDetails {
  ssl: boolean | null;
  webSeeds: string[];
  info: {
    infoHash: string;
    name: string;
    total: number;
    pieceLength: number | null;
    pieces: number;
    private: boolean;
    comment: string | null;
    createdBy: string | null;
    creationDate: number | null;
    savePath: string;
    magnet: string;
    trackers: string[];
  };
  files: { index: number; name: string; length: number; included: boolean; progress: number }[];
  peers: PeerRow[];
  pieces: { count: number; have: string } | null;
  sources: SourceRow[];
  state: string;
  error: string | null;
  downloadSpeed: number;
  uploadSpeed: number;
  uploaded: number;
  progress: number;
}

export interface SessionStatus {
  running: boolean;
  downloadSpeed: number;
  uploadSpeed: number;
  peers: number;
  dhtEnabled: boolean;
  dhtNodes: number | null;
  listenPort: number | null;
  warning: string | null;
}

export interface TrackerAccess {
  site: string;
  state: 'ready' | 'signin' | 'challenge' | 'unavailable' | 'limited' | 'network' | 'unknown';
  message: string;
  checkedAt: number | null;
  confirmedAt: number | null;
  browser: string | null;
}
