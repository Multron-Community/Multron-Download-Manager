export interface HistoryEntry {
  id: number;
  download: string;
  name: string;
  state: string;
  detail: string;
  files: number;
  threats: number;
  at: number;
  quarantined: boolean;
}

export interface QuarantineItem {
  id: number;
  download: string;
  name: string;
  original: string;
  stored: string;
  detail: string;
  sha256: string;
  size: number;
  at: number;
}

export interface VtResult {
  state: 'found' | 'not_found' | 'queued';
  name: string;
  sha256: string;
  link: string;
  malicious: number;
  suspicious: number;
  harmless: number;
  undetected: number;
  engines: number;
  label: string | null;
}

export interface CloudFinding {
  download: string;
  path: string;
  name: string;
  verdict: string;
  detail: string;
  route: string;
  size: number;
  sha256: string;
}

export interface CloudStatus {
  online: boolean;
  engine: string;
  ms: number;
  message: string;
  reports: boolean;
}

export interface CloudReport {
  id: string;
  name: string;
  running: boolean;
  stopped: boolean;
  total: number;
  done: number;
  current: string | null;
  clean: number;
  threats: number;
  suspicious: number;
  unknown: number;
  notChecked: number;
  findings: CloudFinding[];
  summary: string | null;
  state: string;
  ids: string[];
  stage: string;
  stageSent: number;
  stageTotal: number;
  startedMs: number;
  finishedMs: number;
  known: number;
  uploaded: number;
  uploadedBytes: number;
  recent: CloudFinding[];
}
