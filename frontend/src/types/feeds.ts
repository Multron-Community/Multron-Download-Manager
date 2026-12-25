export interface Podcast {
  name: string;
  author: string;
  feedUrl: string;
  artwork: string | null;
  episodes: number | null;
}

export interface RssFeed {
  url: string;
  name: string;
  enabled: boolean;
}

export interface RssRule {
  name: string;
  enabled: boolean;
  mustContain: string;
  mustNotContain: string;
  useRegex: boolean;
  feeds: string[];
  saveDir: string;
  startPaused: boolean;
}

export interface RssItem {
  id: string;
  title: string;
  download: string;
  page?: string | null;
  published?: string | null;
  size?: number | null;
}

export interface FeedView {
  url: string;
  name: string;
  enabled: boolean;
  state: { title?: string | null; items: RssItem[]; error?: string | null; updated?: number | null };
  downloaded: string[];
}
