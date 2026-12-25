import type { BrowserCookie } from './download';

export interface FoundLink {
  url: string;
  tag: string;
  text: string | null;
}

export interface PageScan {
  url: string;
  title: string | null;
  isFile: boolean;
  contentType: string | null;
  links: FoundLink[];
}

export interface BatchItem {
  url: string;
  kind: 'media' | 'auto' | 'torrent' | string;
  mediaType: 'video' | 'image' | 'audio' | 'file' | 'post' | string;
  name?: string | null;
  filename?: string | null;
  thumbnail?: string | null;
  referrer?: string | null;
}

export interface PageBatch {
  pageUrl: string;
  pageTitle?: string | null;
  items: BatchItem[];
  userAgent?: string | null;
  cookies?: BrowserCookie[];
}

export interface SearchSite {
  name: string;
  url: string;
  enabled: boolean;
}

export interface SearchSiteView {
  id: string;
  name: string;
  url: string;
  builtin: boolean;
  enabled: boolean;
  protected: boolean;
  matchTitles: boolean;
}

export interface SearchResult {
  site: string;
  title: string;
  download: string;
  page?: string | null;
  size?: number | null;
  seeders?: number | null;
  leechers?: number | null;
  published?: string | null;
}

export interface SearchOutcome {
  results: SearchResult[];
  errors: { site: string; error: string }[];
}
