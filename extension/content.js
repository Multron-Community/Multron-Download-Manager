(() => {
  if (window.top !== window || window.__multronLoaded) return;
  window.__multronLoaded = true;

  const TRACKER_ORIGINS = ['https://rutracker.org', 'https://nnmclub.to'];
  if (TRACKER_ORIGINS.includes(location.origin)) {
    const toBase64 = (buf) => {
      const bytes = new Uint8Array(buf);
      let s = '';
      for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
      return btoa(s);
    };
    chrome.runtime.onMessage.addListener((msg, sender, respond) => {
      if (msg?.type !== 'multron-fetch' || sender.id !== chrome.runtime.id) return;
      let target;
      try {
        target = new URL(msg.url);
      } catch {
        respond({ error: 'not_allowed' });
        return;
      }
      if (target.origin !== location.origin) {
        respond({ error: 'not_allowed' });
        return;
      }
      fetch(target.href, { credentials: 'include', redirect: 'follow' })
        .then(async (res) => {
          const buf = await res.arrayBuffer();
          if (buf.byteLength > 12 * 1024 * 1024) return respond({ error: 'the answer from the site is too large' });
          respond({
            status: res.status,
            finalUrl: res.url,
            contentType: res.headers.get('content-type'),
            cfMitigated: res.headers.get('cf-mitigated'),
            retryAfter: res.headers.get('retry-after'),
            body: toBase64(buf)
          });
        })
        .catch(() => respond({ error: 'network error' }));
      return true;
    });
  }

  const host = location.hostname.replace(/^www\./, '').replace(/^m\./, '');
  const on = (...domains) => domains.some((d) => host === d || host.endsWith('.' + d));

  const mediaPage = () => MultronSites.mediaPage(location.href);
  const filePage = () => MultronSites.filePage(location.href);

  const { VIDEO_EXT, AUDIO_EXT, IMAGE_EXT, FILE_EXT, absolute, pathOf, sizeText } = MultronSites;

  const linkAt = (e, fits) => e.composedPath().find((n) => n instanceof Element && n.matches('a[*|href], area[href]') && fits(n));
  const addressOf = (a) => (typeof a.href === 'string' ? a.href : absolute(a.href?.baseVal)?.href || '');

  function isFileLink(a) {
    const u = absolute(addressOf(a));
    if (!u) return false;
    if (a.hasAttribute('download')) return true;
    return FILE_EXT.test(pathOf(u)) && !/\.pdf$/i.test(pathOf(u));
  }

  let uiMessages = null;

  function fill(text, subs) {
    return subs.reduce((s, v, i) => s.split('$' + (i + 1)).join(String(v)), text);
  }

  function tr(text, ...subs) {
    const id = text.replace(/[^A-Za-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 120);
    if (uiMessages) return fill(uiMessages[id] || text, subs);
    let out = '';
    try {
      out = chrome.i18n.getMessage(id, subs.map(String));
    } catch {
      out = '';
    }
    return out || fill(text, subs);
  }

  globalThis.MultronAppearance?.watch((a) => {
    const root = document.documentElement;
    if (!root) return;
    root.setAttribute('data-multron-theme', a.theme);
    root.setAttribute('data-multron-glass', a.glass ? 'on' : 'off');
    root.style.setProperty('--multron-accent', a.accent);
    root.style.setProperty('--multron-accent-strong', a.accentStrong);
    root.style.setProperty('--multron-on-accent', a.onAccent);
  });

  chrome.storage.local.get({ uiMessages: null }).then(({ uiMessages: m }) => {
    if (m && typeof m === 'object') {
      uiMessages = m;
      relabelQualities();
    }
  }).catch(() => {});
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.uiMessages?.newValue) {
      uiMessages = changes.uiMessages.newValue;
      relabelQualities();
    }
  });

  function relabelQualities() {
    QUALITIES[0][1] = tr('Best quality');
    for (const q of QUALITIES) {
      const m = q[0].match(/^audio-(.+)$/);
      if (m) q[1] = tr('Audio ($1)', AUDIO_NAMES[m[1]] || m[1].toUpperCase());
    }
  }

  const AUDIO_NAMES = { mp3: 'MP3', m4a: 'M4A', aac: 'AAC', opus: 'Opus', vorbis: 'OGG Vorbis', flac: 'FLAC', wav: 'WAV', alac: 'ALAC' };

  const QUALITIES = [
    ['best', tr('Best quality')],
    ['6480', '12K'],
    ['4320', '8K'],
    ['2880', '5K'],
    ['2160', '4K'],
    ['1440', '1440p'],
    ['1080', '1080p'],
    ['720', '720p'],
    ['480', '480p'],
    ['360', '360p'],
    ['240', '240p'],
    ['144', '144p'],
    ['audio-mp3', tr('Audio ($1)', 'MP3')],
    ['audio-m4a', tr('Audio ($1)', 'M4A')],
    ['audio-aac', tr('Audio ($1)', 'AAC')],
    ['audio-opus', tr('Audio ($1)', 'Opus')],
    ['audio-vorbis', tr('Audio ($1)', 'OGG Vorbis')],
    ['audio-flac', tr('Audio ($1)', 'FLAC')],
    ['audio-wav', tr('Audio ($1)', 'WAV')],
    ['audio-alac', tr('Audio ($1)', 'ALAC')]
  ];

  function meta(name) {
    const el = document.querySelector(`meta[property="${name}"], meta[name="${name}"]`);
    return el?.getAttribute('content') || null;
  }

  const text = (el) => (el?.textContent || '').replace(/\s+/g, ' ').trim();

  let said = null;
  function toast(message, ok = true) {
    said?.remove();
    const el = document.createElement('div');
    el.className = 'multron-toast' + (ok ? '' : ' multron-toast-bad');
    el.dir = 'auto';
    el.setAttribute('role', 'status');
    el.textContent = message;
    (fullscreenHost() ?? document.documentElement).appendChild(el);
    said = el;
    setTimeout(() => el.remove(), 3500);
  }

  chrome.runtime.onMessage.addListener((msg, sender) => {
    if (msg?.type !== 'multron-toast' || sender.id !== chrome.runtime.id) return;
    toast(msg.ok ? tr('Sent to Multron Download Manager') : tr('Multron Download Manager did not accept the download'), !!msg.ok);
  });

  async function tell(message, tries = 3) {
    try {
      return await chrome.runtime.sendMessage(message);
    } catch (e) {
      if (tries <= 1 || !/receiving end does not exist/i.test(String(e?.message))) throw e;
      await sleep(150);
      return tell(message, tries - 1);
    }
  }

  async function send(payload) {
    const ok = await tell({ type: 'download', payload }).catch(() => false);
    toast(ok ? tr('Sent to Multron Download Manager') : tr('Multron Download Manager did not accept the download'), !!ok);
  }

  const REDDIT_PLAYER = 'shreddit-player, shreddit-player-2';

  function redditPlayerItem(player) {
    if (!player || player.hasAttribute('post-promoted')) return null;
    const src = player.getAttribute('src');
    if (!src || !/^https?:/i.test(src)) return null;
    const comment = player.closest('shreddit-comment');
    const title =
      player.getAttribute('post-title') ||
      player.closest('shreddit-post')?.getAttribute('post-title') ||
      (comment ? redditCommentName(comment) : null) ||
      document.title;
    return {
      url: src,
      kind: 'media',
      mediaType: 'video',
      name: title,
      filename: title,
      thumbnail: player.getAttribute('poster') || null
    };
  }

  const MEDIA_LINK = /^(?:[\w-]+\.)?(v\.redd\.it|youtube\.com|youtu\.be|streamable\.com|vimeo\.com|gfycat\.com|redgifs\.com|imgur\.com|i\.imgur\.com|x\.com|twitter\.com|tiktok\.com|instagram\.com|twitch\.tv|clips\.twitch\.tv|kick\.com|dailymotion\.com|giphy\.com|media\.giphy\.com)$/i;

  function redditVideo(href) {
    const m = href.match(/^https?:\/\/v\.redd\.it\/([a-z0-9]+)\/?(?:[?#].*)?$/i);
    return m ? `https://v.redd.it/${m[1]}/HLSPlaylist.m3u8` : href;
  }

  function redditCommentName(comment) {
    const author = comment.getAttribute('author');
    const body = text(comment.querySelector('[slot="comment"], .md')).slice(0, 60);
    const who = author ? `u/${author}` : 'comment';
    return body ? `${who}: ${body}` : `Reddit ${who}`;
  }

  function redditCommentItems(add) {
    const post = document.querySelector('shreddit-post')?.getAttribute('post-title') || meta('og:title') || document.title;
    const comments = document.querySelectorAll('shreddit-comment, .thing.comment');
    for (const comment of comments) {
      const own = (el) => el.closest('shreddit-comment, .thing.comment') === comment;
      const isOld = comment.classList.contains('comment');
      const name = isOld
        ? (() => {
            const author = comment.getAttribute('data-author');
            const body = text(comment.querySelector('.usertext-body .md')).slice(0, 60);
            return (author ? `u/${author}` : 'comment') + (body ? `: ${body}` : '');
          })()
        : redditCommentName(comment);
      const label = `${post} — ${name}`;
      for (const player of comment.querySelectorAll(REDDIT_PLAYER)) {
        if (!own(player)) continue;
        const item = redditPlayerItem(player);
        if (item) add({ ...item, name: label, filename: label });
      }
      for (const v of comment.querySelectorAll('video')) {
        if (!own(v)) continue;
        const src = [v.currentSrc, v.src, ...[...v.querySelectorAll('source[src]')].map((x) => x.src)].find((x) => x && /^https?:/i.test(x));
        if (src && !/\.m3u8|\.mpd/i.test(src)) add({ url: src, kind: 'auto', mediaType: 'video', name: label, thumbnail: v.poster || null });
      }
      for (const img of comment.querySelectorAll('img')) {
        if (!own(img)) continue;
        const src = bestImage(img);
        if (!src) continue;
        const u = absolute(src);
        if (!u || !/(^|\.)(preview\.redd\.it|i\.redd\.it|external-preview\.redd\.it|giphy\.com)$/i.test(u.hostname)) continue;
        if (/emoji|avatar|snoo|award/i.test(u.pathname + (img.className || ''))) continue;
        const link = img.closest('a[href]');
        const full = link && /preview\.redd\.it|i\.redd\.it/.test(link.href) ? link.href : u.hostname === 'i.redd.it' ? fullSize(src) : src;
        const gif = /\.gif|format=mp4/i.test(full);
        add({ url: full, kind: 'auto', mediaType: gif ? 'video' : 'image', name: label, thumbnail: src });
      }
      for (const a of comment.querySelectorAll('a[href]')) {
        if (!own(a)) continue;
        const u = absolute(a.getAttribute('href'));
        if (!u) continue;
        const host = u.hostname.replace(/^www\./, '').replace(/^m\./, '').replace(/^old\./, '');
        const p = pathOf(u);
        if (/^(i\.redd\.it|preview\.redd\.it)$/i.test(host)) {
          add({ url: host === 'i.redd.it' ? fullSize(u.href) : u.href, kind: 'auto', mediaType: /\.(gif|mp4)$/i.test(p) ? 'video' : 'image', name: label });
        } else if (MEDIA_LINK.test(host)) {
          if (/^(x|twitter)\.com$/i.test(host) && !/\/status\/\d+/.test(p)) continue;
          if (/^instagram\.com$/i.test(host) && !/\/(p|reel|tv)\//.test(p)) continue;
          if (/^(youtube\.com)$/i.test(host) && !u.searchParams.get('v') && !/^\/(shorts|live)\//.test(p)) continue;
          add({ url: redditVideo(u.href), kind: 'media', mediaType: 'video', name: label, filename: /v\.redd\.it/i.test(host) ? label : undefined });
        } else if (VIDEO_EXT.test(p)) {
          add({ url: u.href, kind: 'auto', mediaType: 'video', name: label });
        }
      }
    }
  }

  function postUrlFor(el) {
    const pick = (root, selector) => {
      const a = root?.querySelector(selector);
      return a ? absolute(a.getAttribute('href'))?.href ?? null : null;
    };
    if (on('instagram.com')) {
      const post = el.closest('article') || el.closest('[role="presentation"]');
      return pick(post, 'a[href*="/p/"], a[href*="/reel/"], a[href*="/tv/"]') || (mediaPage() ? location.href : null);
    }
    if (on('x.com', 'twitter.com')) {
      return pick(el.closest('article'), 'a[href*="/status/"]:has(time)') || pick(el.closest('article'), 'a[href*="/status/"]') || (mediaPage() ? location.href : null);
    }
    if (on('youtube.com')) {
      const card = el.closest('ytd-rich-item-renderer, ytd-video-renderer, ytd-compact-video-renderer, ytd-reel-item-renderer, ytd-grid-video-renderer');
      return pick(card, 'a[href*="/watch?v="], a[href*="/shorts/"]') || (mediaPage() ? location.href : null);
    }
    if (on('tiktok.com')) {
      const card = el.closest('[data-e2e="recommend-list-item-container"], article, [class*="DivItemContainer"]');
      return pick(card, 'a[href*="/video/"]') || (mediaPage() ? location.href : null);
    }
    if (on('facebook.com')) {
      const card = el.closest('[role="article"], [data-pagelet]');
      return pick(card, 'a[href*="/videos/"], a[href*="/reel/"], a[href*="/watch/?v="]') || (mediaPage() ? location.href : null);
    }
    return null;
  }

  const YT_CARDS = 'ytd-rich-item-renderer, ytd-video-renderer, ytd-compact-video-renderer, ytd-reel-item-renderer, ytd-grid-video-renderer, ytd-playlist-video-renderer, yt-lockup-view-model';

  function youtubeId(href) {
    try {
      const u = new URL(href, location.href);
      if (u.hostname.endsWith('youtu.be')) return u.pathname.slice(1).split('/')[0] || null;
      return u.searchParams.get('v') || u.pathname.match(/^\/(shorts|live)\/([\w-]{6,})/)?.[2] || null;
    } catch {
      return null;
    }
  }

  const youtubeTitle = (t) => (t || '').replace(/^\(\d+\+?\)\s*/, '').replace(/\s+-\s+YouTube$/, '').trim();


  const SITE_WORDS = /^(youtube|youtube music|youtube shorts|instagram|tiktok|x|twitter|facebook|reddit|vimeo|twitch|dailymotion|soundcloud|bilibili|google drive|drive|mega|mediafire|dropbox|pixeldrain|kick|threads|bandcamp|streamable|pinterest|spotify|watch|video|videos|home|shorts)$/i;
  const siteLabel = () => {
    const parts = host.split('.');
    return (parts.length > 1 ? parts[parts.length - 2] : host).toLowerCase();
  };

  function cleanName(raw) {
    let s = String(raw || '').replace(/\s+/g, ' ').trim();
    s = s.replace(/^\(\d+\+?\)\s*/, '').replace(/\s*#shorts\b/gi, '').trim();
    for (let i = 0; i < 2; i++) {
      for (const sep of [' - ', ' | ', ' • ', ' · ', ' – ', ' — ']) {
        const at = s.lastIndexOf(sep);
        if (at > 0) {
          const tail = s.slice(at + sep.length).trim().toLowerCase();
          if (SITE_WORDS.test(tail) || tail.replace(/[^a-z0-9]/g, '').includes(siteLabel())) s = s.slice(0, at).trim();
        }
      }
    }
    if (!s || SITE_WORDS.test(s) || s.toLowerCase() === siteLabel() || s.toLowerCase() === host) return '';
    return s.slice(0, 200);
  }

  const SITE_TITLES = [
    'ytd-reel-video-renderer[is-active] yt-shorts-video-title-view-model',
    'ytd-reel-video-renderer[is-active] .ytShortsVideoTitleViewModelShortsVideoTitle',
    'ytd-reel-video-renderer[is-active] h2',
    'ytd-watch-metadata h1',
    '#above-the-fold #title h1',
    'shreddit-post[post-title]',
    'article [data-testid="tweetText"]',
    '[data-e2e="browse-video-desc"]',
    '[data-e2e="video-desc"]',
    'h1'
  ];

  function pageName() {
    for (const sel of SITE_TITLES) {
      const el = document.querySelector(sel);
      const value = el?.getAttribute?.('post-title') || text(el);
      const name = cleanName(value);
      if (name) return name;
    }
    return cleanName(document.title) || cleanName(meta('og:title')) || cleanName(meta('twitter:title')) || cleanName(meta('title'));
  }

  function nameFromUrl(url) {
    const u = absolute(url);
    if (!u) return '';
    const last = pathOf(u).split('/').filter(Boolean).pop() || '';
    return /\.[a-z0-9]{2,5}$/i.test(last) ? cleanName(last) : '';
  }

  const remoteTitles = new Map();
  function remoteTitle(url) {
    if (!url) return '';
    if (remoteTitles.has(url)) return remoteTitles.get(url) || '';
    if (remoteTitles.size > 200) remoteTitles.clear();
    remoteTitles.set(url, '');
    chrome.runtime
      .sendMessage({ type: 'title', url })
      .then((t) => {
        const name = cleanName(t);
        if (name) remoteTitles.set(url, name);
      })
      .catch(() => {});
    return '';
  }

  function resolveName(item, fallbackKind = 'video') {
    const own = cleanName(item?.name);
    if (own) return own;
    const remote = remoteTitle(item?.url);
    if (remote) return remote;
    const here = mediaPage() || filePage() || item?.url === location.href;
    const page = here ? pageName() : '';
    if (page) return page;
    const file = nameFromUrl(item?.url) || nameFromUrl(location.href);
    if (file) return file;
    return pageName() || host + ' ' + fallbackKind;
  }

  function youtubeItem(el) {
    let id = null;
    let name = '';
    const box = el.closest?.('ytd-video-preview, #video-preview') || el.closest?.(YT_CARDS);
    if (box) {
      const link = box.querySelector('a[href*="/watch?v="], a[href*="/shorts/"]');
      id = link ? youtubeId(link.getAttribute('href')) : null;
      name = link?.getAttribute('title') || text(box.querySelector('#video-title, #video-title-link, h3, .yt-lockup-metadata-view-model-wiz__title'));
    }
    if (!id && mediaPage()) {
      id = youtubeId(location.href);
      const shorts = location.pathname.startsWith('/shorts/');
      if (shorts) {
        name = text(document.querySelector('ytd-reel-video-renderer[is-active] yt-shorts-video-title-view-model, ytd-reel-video-renderer[is-active] .ytShortsVideoTitleViewModelShortsVideoTitle, ytd-reel-video-renderer[is-active] h2'));
      } else {
        const flexy = document.querySelector('ytd-watch-flexy');
        const fresh = !flexy?.getAttribute('video-id') || flexy.getAttribute('video-id') === id;
        name = fresh ? text(document.querySelector('ytd-watch-metadata h1, #above-the-fold #title h1, h1.title')) : '';
        if (!name && fresh) name = youtubeTitle(document.title);
      }
      if (/^youtube$/i.test(name)) name = '';
    }
    if (!id) return null;
    return {
      url: location.pathname.startsWith('/shorts/') && !box ? `https://www.youtube.com/shorts/${id}` : `https://www.youtube.com/watch?v=${id}`,
      kind: 'media',
      mediaType: 'video',
      name,
      thumbnail: `https://i.ytimg.com/vi/${id}/hqdefault.jpg`
    };
  }

  function storyStreams(duration) {
    const tracks = [];
    for (const e of performance.getEntriesByType('resource')) {
      let u;
      try {
        u = new URL(e.name);
      } catch {
        continue;
      }
      const efg = u.searchParams.get('efg');
      if (!efg) continue;
      let info;
      try {
        info = JSON.parse(atob(efg.replace(/-/g, '+').replace(/_/g, '/')));
      } catch {
        continue;
      }
      const tag = String(info.vencode_tag || '');
      if (!tag.includes('story')) continue;
      u.searchParams.delete('bytestart');
      u.searchParams.delete('byteend');
      tracks.push({
        url: u.href,
        audio: /audio/i.test(tag),
        asset: String(info.xpv_asset_id ?? ''),
        duration: Number(info.duration_s),
        bitrate: Number(info.bitrate) || 0,
        at: e.startTime
      });
    }
    const exact = (t) => t.duration === Math.floor(duration);
    const near = (t) => Number.isFinite(t.duration) && Math.abs(t.duration - duration) < 1;
    const fits = tracks.some((t) => !t.audio && exact(t)) ? exact : near;
    const video = tracks
      .filter((t) => !t.audio && fits(t))
      .sort((a, b) => b.at - a.at || b.bitrate - a.bitrate)[0];
    if (!video) return null;
    const sameAsset = (t) => video.asset && t.asset === video.asset;
    const audios = tracks.filter((t) => t.audio && fits(t));
    const audio =
      audios.find(sameAsset) ||
      audios.sort((a, b) => Math.abs(a.at - video.at) - Math.abs(b.at - video.at))[0];
    const best = tracks
      .filter((t) => !t.audio && (sameAsset(t) || t.url === video.url))
      .sort((a, b) => b.bitrate - a.bitrate)[0];
    return { video: best.url, audio: audio?.url || null };
  }

  function storyItem(el) {
    if (!on('instagram.com') || !location.pathname.startsWith('/stories/')) return null;
    const videos = [...document.querySelectorAll('video')];
    const video = el?.tagName === 'VIDEO' ? el : videos.find((v) => !v.paused) || videos[0];
    if (!video) return null;
    const parts = location.pathname.split('/').filter(Boolean);
    const owner = parts[1] === 'highlights' ? 'highlight' : parts[1] || 'instagram';
    const id = parts[2] || String(Date.now());
    const name = `${owner}_story_${id}.mp4`;
    const src = [video.currentSrc, video.src].find((x) => x && /^https?:/i.test(x));
    if (src) return { url: src, kind: 'auto', mediaType: 'video', name };
    const streams = storyStreams(video.duration);
    if (!streams) return null;
    return { url: streams.video, audioUrl: streams.audio, kind: 'media', mediaType: 'video', name, filename: name };
  }

  let caughtStreams = [];
  const streamMenus = new Set();
  let streamsAsked = false;
  function askStreams() {
    if (streamsAsked) return;
    streamsAsked = true;
    chrome.runtime
      .sendMessage({ type: 'streams' })
      .then((list) => setStreams(list))
      .catch(() => (streamsAsked = false));
  }
  chrome.runtime.onMessage.addListener((msg) => {
    if (msg?.type === 'streams') setStreams(msg.list);
  });

  function setStreams(list) {
    caughtStreams = Array.isArray(list) ? list : [];
    for (const render of streamMenus) render();
  }

  function bestStream() {
    const manifest = caughtStreams.find((s) => s.kind === 'hls') || caughtStreams.find((s) => s.kind === 'dash');
    if (manifest) return manifest;
    return caughtStreams.filter((s) => s.kind === 'file').sort((a, b) => (b.size || 0) - (a.size || 0))[0] || null;
  }

  function streamItem(stream) {
    const title = meta('og:title') || document.title;
    if (stream.kind === 'file') return { url: stream.url, kind: 'auto', mediaType: 'video', name: title || stream.name, thumbnail: meta('og:image') };
    return { url: stream.url, kind: 'media', mediaType: 'video', name: title, thumbnail: meta('og:image'), stream: true };
  }

  function videoItem(el) {
    const story = storyItem(el);
    if (story) return story;
    if (on('youtube.com', 'youtu.be')) {
      const yt = youtubeItem(el);
      if (yt) return yt;
    }
    const reddit = el.matches?.(REDDIT_PLAYER) ? el : el.closest?.(REDDIT_PLAYER);
    if (reddit || on('reddit.com')) {
      const item = redditPlayerItem(reddit || el.closest('shreddit-post')?.querySelector(REDDIT_PLAYER));
      if (item) return item;
    }
    const post = postUrlFor(el);
    if (post) return { url: post, kind: 'media', mediaType: 'video', name: meta('og:title') || document.title };

    const src = el.currentSrc || el.src || el.querySelector?.('source[src]')?.src || '';
    if (/^https?:/i.test(src) && !mediaPage()) {
      const u = absolute(src);
      return { url: src, kind: 'auto', mediaType: 'video', name: u ? pathOf(u).split('/').pop() : document.title };
    }
    const caught = !mediaPage() ? bestStream() : null;
    if (caught) return streamItem(caught);
    return { url: location.href, kind: 'media', mediaType: 'video', name: meta('og:title') || document.title, thumbnail: meta('og:image') };
  }

  const SVG_NS = 'http://www.w3.org/2000/svg';
  function setButtonContent(button, label) {
    const svg = document.createElementNS(SVG_NS, 'svg');
    for (const [k, v] of Object.entries({ width: '15', height: '15', viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2.4', 'stroke-linecap': 'round', 'stroke-linejoin': 'round' })) {
      svg.setAttribute(k, v);
    }
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', 'M12 4v12m0 0l-5-5m5 5l5-5M5 20h14');
    svg.appendChild(path);
    const span = document.createElement('span');
    span.textContent = label;
    button.replaceChildren(svg, span);
  }

  const FORMATS = [
    ['default', tr('Default')],
    ['mp4', 'MP4'],
    ['mp4-h264', 'MP4 H.264'],
    ['mkv', 'MKV'],
    ['webm', 'WebM'],
    ['mov', 'MOV'],
    ['avi', 'AVI'],
    ['flv', 'FLV']
  ];
  let videoFormat = 'default';
  const formatPickers = new Set();
  const qualityShapers = new Set();
  const buttonCleanups = new Map();
  function closeMenus() {
    for (const wrap of buttonCleanups.keys()) {
      wrap.querySelector('.multron-menu.open')?.classList.remove('open');
      wrap.querySelector('.multron-btn')?.setAttribute('aria-expanded', 'false');
    }
  }
  document.addEventListener('click', closeMenus);
  document.addEventListener('keydown', (e) => e.key === 'Escape' && closeMenus(), true);
  chrome.storage.local
    .get('videoFormat')
    .then((v) => {
      videoFormat = v?.videoFormat || 'default';
      formatPickers.forEach((paint) => paint());
      qualityShapers.forEach((f) => f());
    })
    .catch(() => {});

  function formatRow() {
    const row = document.createElement('div');
    row.className = 'multron-formats';
    const chips = FORMATS.map(([id, label]) => {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'multron-chip';
      chip.textContent = label;
      chip.title =
        id === 'default'
          ? tr('Use the video format set in Multron Download Manager')
          : id === 'mp4-h264'
            ? tr('MP4 with H.264 and AAC: plays everywhere, also in WhatsApp and on older phones and TVs (up to 1080p on YouTube)')
            : tr('Save videos as $1', label);
      chip.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        videoFormat = id;
        chrome.storage.local.set({ videoFormat: id }).catch(() => {});
        formatPickers.forEach((paint) => paint());
        qualityShapers.forEach((f) => f());
      });
      row.appendChild(chip);
      return [id, chip];
    });
    const paint = () =>
      chips.forEach(([id, chip]) => {
        chip.classList.toggle('on', id === videoFormat);
        chip.setAttribute('aria-pressed', String(id === videoFormat));
      });
    formatPickers.add(paint);
    paint();
    return { row, forget: () => formatPickers.delete(paint) };
  }

  function sendItem(item, quality) {
    const audio = String(quality || '').startsWith('audio');
    send({
      url: item.url,
      kind: item.kind,
      quality: item.kind === 'media' ? quality : undefined,
      container: item.kind === 'media' && !audio && videoFormat !== 'default' ? videoFormat : undefined,
      filename: item.filename || null,
      audioUrl: item.audioUrl || undefined,
      pageTitle: resolveName(item),
      thumbnail: item.thumbnail || meta('og:image'),
      referrer: location.href,
      stream: item.stream || undefined
    });
  }

  const hasSizes = (info) => Object.keys(info?.sizes || {}).length > 0;

  let appFormat = '';
  const everywhere = () => MultronSites.everywhere(videoFormat, appFormat);
  const sizeOf = (sizes, id) => MultronSites.sizeOf(sizes, id, everywhere());

  let onlyAvailable = true;
  let siteOptions = true;
  let preloadSizes = true;
  const AUDIO_SITES = ['soundcloud.com', 'bandcamp.com', 'mixcloud.com', 'audiomack.com'];
  const audioSite = () => AUDIO_SITES.some((d) => location.hostname === d || location.hostname.endsWith('.' + d));

  function qualityButton(label, onPick, itemOf) {
    askStreams();
    for (const [old, cleanup] of buttonCleanups) {
      if (old.isConnected) continue;
      cleanup();
      buttonCleanups.delete(old);
    }
    const wrap = document.createElement('div');
    const main = document.createElement('button');
    main.type = 'button';
    main.className = 'multron-btn';
    main.setAttribute('aria-expanded', 'false');
    setButtonContent(main, label);
    const menu = document.createElement('div');
    menu.className = 'multron-menu';
    menu.dir = 'auto';
    const status = document.createElement('div');
    status.className = 'multron-menu-status';
    status.hidden = true;
    menu.appendChild(status);
    const { row: formats, forget: forgetFormats } = formatRow();
    menu.appendChild(formats);
    const sizeCells = new Map();
    const rows = new Map();
    let sizesFor = null;
    let hurry = null;
    let lastInfo = null;
    const shape = (info) => {
      lastInfo = info;
      const audio = siteOptions && (info?.audioOnly === true || audioSite());
      const heights = onlyAvailable && Array.isArray(info?.heights) ? info.heights.filter((h) => h > 0) : [];
      const tallest = heights.length ? Math.max(...heights) : 0;
      const top = tallest && ((everywhere() && info.h264Height) || tallest);
      formats.hidden = audio;
      for (const [id, row] of rows) {
        const height = /^\d+$/.test(id) ? Number(id) : 0;
        const video = id === 'best' || height > 0;
        row.hidden = (audio && video) || (tallest > 0 && height > tallest);
        if (id === 'best') row.firstChild.textContent = top && !audio ? `${tr('Best quality')} (${top}p)` : tr('Best quality');
      }
      if (hasSizes(info)) sizeCells.get('best').textContent = sizeText(sizeOf(info.sizes, 'best')) || '?';
    };
    const reshape = () => shape(lastInfo);
    qualityShapers.add(reshape);
    const showStatus = (text, busy) => {
      status.hidden = !text;
      status.classList.toggle('busy', !!busy);
      status.textContent = text || '';
    };
    const fill = (sizes) => {
      for (const [id, cell] of sizeCells) {
        cell.classList.remove('loading');
        cell.textContent = sizeText(sizeOf(sizes, id)) || '?';
      }
    };
    const loadSizes = () => {
      const item = itemOf?.();
      const url = item?.kind === 'media' ? item.url : null;
      if (!url || sizesFor === url) return;
      sizesFor = url;
      showStatus(preloadSizes ? '' : tr('Checking sizes…'), true);
      for (const cell of sizeCells.values()) {
        cell.textContent = '';
        cell.classList.add('loading');
      }
      let shown = false;
      const show = (info) => {
        if (sizesFor !== url || !hasSizes(info)) return;
        shown = true;
        shape(info);
        fill(info.sizes);
        showStatus('', false);
      };
      const ask = (type) => chrome.runtime.sendMessage({ type, url }).catch(() => null);
      let page = null;
      hurry = async () => {
        if (shown) return;
        page ??= ask('page-sizes');
        const info = await page;
        if (!shown) show(info);
      };
      ask('sizes').then(async (info) => {
        show(info);
        await hurry();
        if (shown || sizesFor !== url) return;
        shape(null);
        fill(null);
        showStatus([tr('Sizes are not available for this video'), info?.error].filter(Boolean).join(': '), false);
        sizesFor = null;
      });
    };
    for (const [id, label] of QUALITIES) {
      const item = document.createElement('button');
      item.type = 'button';
      const name = document.createElement('span');
      name.textContent = label;
      const size = document.createElement('span');
      size.className = 'multron-size';
      sizeCells.set(id, size);
      rows.set(id, item);
      item.append(name, size);
      item.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        closeMenus();
        onPick(id);
      });
      menu.appendChild(item);
    }
    const caught = document.createElement('div');
    caught.className = 'multron-caught';
    menu.appendChild(caught);
    const KINDS = { hls: tr('HLS stream'), dash: tr('DASH stream'), file: tr('Media file') };
    let shown = false;
    const renderStreams = () => {
      if (wrap.isConnected) shown = true;
      else if (shown) {
        streamMenus.delete(renderStreams);
        return;
      }
      caught.replaceChildren();
      caught.hidden = !caughtStreams.length;
      if (!caughtStreams.length) return;
      const title = document.createElement('div');
      title.className = 'multron-caught-title';
      title.textContent = tr('Caught on this page');
      caught.appendChild(title);
      for (const stream of [...caughtStreams].reverse()) {
        const row = document.createElement('button');
        row.type = 'button';
        const name = document.createElement('span');
        name.className = 'multron-caught-name';
        name.textContent = `${KINDS[stream.kind] || stream.kind} · ${stream.name}`;
        const size = document.createElement('span');
        size.className = 'multron-size';
        size.textContent = sizeText(stream.size ? { size: stream.size, exact: true } : null);
        row.title = stream.url;
        row.append(name, size);
        row.addEventListener('click', (e) => {
          e.preventDefault();
          e.stopPropagation();
          closeMenus();
          sendItem(streamItem(stream));
        });
        caught.appendChild(row);
      }
    };
    streamMenus.add(renderStreams);
    renderStreams();
    shape(null);
    const preload = () => {
      if (!wrap.isConnected) return;
      if (document.hidden) document.addEventListener('visibilitychange', preload, { once: true });
      else loadSizes();
    };
    if (preloadSizes) setTimeout(preload, 300);
    main.addEventListener('click', (e) => {
      e.preventDefault();
      e.stopPropagation();
      const open = !menu.classList.contains('open');
      closeMenus();
      if (!open) return;
      menu.classList.add('open');
      main.setAttribute('aria-expanded', 'true');
      loadSizes();
      hurry?.();
    });
    buttonCleanups.set(wrap, () => {
      qualityShapers.delete(reshape);
      streamMenus.delete(renderStreams);
      forgetFormats();
    });
    wrap.append(main, menu);
    return wrap;
  }

  let dismissed = null;

  function closeButton() {
    const close = document.createElement('button');
    close.className = 'multron-close';
    close.type = 'button';
    close.title = tr('Hide on this page');
    close.setAttribute('aria-label', tr('Hide on this page'));
    close.textContent = '×';
    close.addEventListener('click', (e) => {
      e.preventDefault();
      e.stopPropagation();
      dismissed = location.href;
      refresh();
    });
    return close;
  }

  let fab = null;
  let fabKind = null;

  function showFab(kind) {
    if (fab && fabKind === kind) return;
    hideFab();
    fabKind = kind;
    fab = document.createElement('div');
    fab.className = 'multron-fab';
    if (kind === 'media') {
      fab.appendChild(qualityButton('Multron Download Manager', (q) => sendItem(videoItem(document.body), q), () => videoItem(document.body)));
    } else {
      const main = document.createElement('button');
      main.className = 'multron-btn';
      setButtonContent(main, 'Multron Download Manager');
      main.addEventListener('click', () => send({ url: location.href, kind: 'http', pageTitle: resolveName({ url: location.href }, 'file') }));
      fab.appendChild(main);
    }
    fab.appendChild(closeButton());
    document.documentElement.appendChild(fab);
    updateFabLabel();
  }

  function updateFabLabel() {
    if (!fab) return;
    const name = fabKind === 'media' ? resolveName(videoItem(document.body)) : resolveName({ url: location.href }, 'file');
    const label = fab.querySelector('.multron-btn span');
    const wanted = tr('Download: $1', name);
    if (label && label.textContent !== wanted) {
      label.textContent = wanted;
      label.parentElement.title = name;
    }
  }

  function hideFab() {
    fab?.remove();
    fab = null;
    fabKind = null;
  }

  let overlay = null;
  let overlayTarget = null;
  const overlayResize = typeof ResizeObserver === 'function' ? new ResizeObserver(() => placeSoon()) : null;
  const menuResize = typeof ResizeObserver === 'function' ? new ResizeObserver(() => placeMenu()) : null;

  const pageVideos = document.getElementsByTagName('video');

  const PLAYERS = '#movie_player, .html5-video-player, .video-js, .jwplayer, .plyr, .vjs-player, .fp-player, [data-testid="videoPlayer"]';

  function playerOf(video) {
    const player = video.parentElement?.closest(PLAYERS);
    if (!player) return null;
    const r = player.getBoundingClientRect();
    return r.width >= 240 && r.height >= 135 ? player : null;
  }

  const frameOf = (video) => (playerOf(video) || video).getBoundingClientRect();

  function visibleRect(el) {
    const r = frameOf(el);
    if (r.width < 240 || r.height < 135 || r.bottom < 0 || r.top > innerHeight) return null;
    const style = getComputedStyle(el);
    if (style.visibility === 'hidden' || style.display === 'none' || Number(style.opacity) === 0) return null;
    return r;
  }

  function mainVideo() {
    let best = null;
    let bestArea = 0;
    const candidates = on('reddit.com') ? [...pageVideos, ...document.querySelectorAll(REDDIT_PLAYER)] : pageVideos;
    for (const el of candidates) {
      if (el.matches(REDDIT_PLAYER) && el.hasAttribute('post-promoted')) continue;
      const r = visibleRect(el);
      if (!r) continue;
      const area = r.width * r.height;
      if (area > bestArea) {
        best = el;
        bestArea = area;
      }
    }
    return best;
  }

  const PLACE_KEY = 'overlaySpot';
  let overlayPlace = null;
  chrome.storage.local
    .get(PLACE_KEY)
    .then((v) => {
      overlayPlace = v?.[PLACE_KEY]?.[location.hostname] || null;
      placeOverlay();
    })
    .catch(() => {});

  function savePlace() {
    chrome.storage.local
      .get(PLACE_KEY)
      .then((v) => {
        const all = { ...(v?.[PLACE_KEY] || {}) };
        if (overlayPlace) all[location.hostname] = overlayPlace;
        else delete all[location.hostname];
        return chrome.storage.local.set({ [PLACE_KEY]: all });
      })
      .catch(() => {});
  }

  let placeQueued = false;
  function placeSoon() {
    if (placeQueued || !overlay) return;
    placeQueued = true;
    requestAnimationFrame(() => {
      placeQueued = false;
      placeOverlay();
    });
  }

  const EDGE = 8;
  const clamp = (v, low, high) => Math.max(low, Math.min(high, v));
  const overlap = (a, b) => Math.max(0, Math.min(a.x + a.w, b.right) - Math.max(a.x, b.left)) * Math.max(0, Math.min(a.y + a.h, b.bottom) - Math.max(a.y, b.top));
  const inView = (b) => b.x >= EDGE - 1 && b.y >= EDGE - 1 && b.x + b.w <= innerWidth - EDGE + 1 && b.y + b.h <= innerHeight - EDGE + 1;

  function beside(video, want, w, h) {
    const x = clamp(want.x, EDGE, innerWidth - w - EDGE);
    const y = clamp(want.y, EDGE, innerHeight - h - EDGE);
    const spots = [
      { x, y },
      { x, y: video.top - h - EDGE },
      { x: video.right + EDGE, y },
      { x: video.left - w - EDGE, y },
      { x, y: video.bottom + EDGE }
    ];
    const far = (p) => Math.hypot(p.x - want.x, p.y - want.y);
    return spots
      .map((p) => ({ ...p, w, h }))
      .filter((b) => inView(b) && !overlap(b, video))
      .sort((a, b) => far(a) - far(b))[0];
  }

  let wideWidth = 0;
  let wideLabel = null;
  function placeOverlay() {
    if (!overlay || !overlayTarget) return;
    const r = frameOf(overlayTarget);
    const label = overlay.querySelector('.multron-btn span')?.textContent;
    if (!wideWidth || wideLabel !== label) {
      overlay.classList.remove('multron-tiny');
      wideWidth = overlay.offsetWidth || 0;
      wideLabel = label;
    }
    const h = overlay.offsetHeight || 32;
    const spot = (w) =>
      overlayPlace
        ? { x: clamp(overlayPlace.x * innerWidth - w, EDGE, innerWidth - w - EDGE), y: clamp(overlayPlace.y * innerHeight, EDGE, innerHeight - h - EDGE), w }
        : beside(r, { x: r.right - w, y: r.top - h - EDGE }, w, h);
    let tiny = false;
    let at = spot(wideWidth);
    if (!at) {
      tiny = true;
      at = spot(h) || { x: clamp(r.right - h - 12, EDGE, innerWidth - h - EDGE), y: clamp(r.top + 12, EDGE, innerHeight - h - EDGE), w: h };
    }
    overlay.classList.toggle('multron-tiny', tiny);
    overlay.classList.toggle('multron-free', !!overlayPlace);
    overlay.style.top = `${at.y}px`;
    overlay.style.left = `${at.x + at.w}px`;
    placeMenu(r);
  }

  function menuSpots(b, video, w, full) {
    const x = clamp(b.right - w, EDGE, innerWidth - w - EDGE);
    const beneath = (left, top) => ({ x: left, y: top, w, h: Math.min(full, innerHeight - top - EDGE) });
    const tall = Math.min(full, innerHeight - 2 * EDGE);
    const next = (left) => ({ x: left, y: clamp(b.top, EDGE, innerHeight - tall - EDGE), w, h: tall });
    const above = Math.min(full, b.top - 2 * EDGE);
    return [
      beneath(x, b.bottom + EDGE),
      beneath(video.right + EDGE, b.bottom + EDGE),
      beneath(video.left - w - EDGE, b.bottom + EDGE),
      next(Math.max(b.right, video.right) + EDGE),
      next(Math.min(b.left, video.left) - w - EDGE),
      { x, y: b.top - EDGE - above, w, h: above },
      beneath(x, Math.max(b.bottom, video.bottom) + EDGE),
      next(b.right + EDGE),
      next(b.left - w - EDGE)
    ].filter((p) => inView(p) && p.h >= Math.min(full, 150));
  }

  const NARROW = 190;
  function placeMenu(video = overlayTarget && frameOf(overlayTarget)) {
    const menu = overlay?.querySelector('.multron-menu.open');
    if (!menu || !video) return;
    const b = overlay.getBoundingClientRect();
    const side = Math.floor(Math.max(innerWidth - video.right, video.left) - 2 * EDGE);
    let best = null;
    for (const limit of side >= NARROW ? [0, side] : [0]) {
      menu.style.maxHeight = '';
      menu.style.maxWidth = limit ? `${limit}px` : '';
      const w = menu.offsetWidth;
      const full = menu.offsetHeight;
      for (const p of menuSpots(b, video, w, full)) {
        const covered = overlap(p, video);
        if (!best || covered < best.covered) best = { ...p, covered, limit, full };
      }
      if (best && !best.covered) break;
    }
    if (!best) return;
    menu.style.maxWidth = best.limit ? `${best.limit}px` : '';
    menu.style.maxHeight = best.h < best.full ? `${Math.floor(best.h)}px` : '';
    menu.style.left = `${best.x - b.left}px`;
    menu.style.top = `${best.y - b.top}px`;
  }

  function makeDraggable(handle) {
    let start = null;
    let moved = false;
    handle.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || !overlay) return;
      const box = overlay.getBoundingClientRect();
      start = { x: e.clientX, y: e.clientY, right: box.right, top: box.top };
      moved = false;
      try {
        handle.setPointerCapture?.(e.pointerId);
      } catch {}
    });
    handle.addEventListener('pointermove', (e) => {
      if (!start || !overlay || !overlayTarget) return;
      const dx = e.clientX - start.x;
      const dy = e.clientY - start.y;
      if (!moved && Math.hypot(dx, dy) < 5) return;
      if (!moved) {
        moved = true;
        overlay.classList.add('multron-dragging');
        closeMenus();
      }
      const x = Math.min(innerWidth - 8, Math.max(8 + overlay.offsetWidth, start.right + dx));
      const y = Math.min(innerHeight - overlay.offsetHeight - 8, Math.max(8, start.top + dy));
      overlayPlace = { x: x / Math.max(1, innerWidth), y: y / Math.max(1, innerHeight) };
      placeOverlay();
    });
    const end = () => {
      if (!start) return;
      start = null;
      overlay?.classList.remove('multron-dragging');
      if (moved) {
        savePlace();
        placeOverlay();
      }
    };
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
    handle.addEventListener(
      'click',
      (e) => {
        if (!moved) return;
        moved = false;
        e.preventDefault();
        e.stopImmediatePropagation();
      },
      true
    );
    handle.addEventListener('dblclick', (e) => {
      e.preventDefault();
      e.stopPropagation();
      overlayPlace = null;
      closeMenus();
      savePlace();
      placeOverlay();
    });
  }

  function updateOverlay() {
    const target = enabled && dismissed !== location.href ? mainVideo() : null;
    if (!target || document.fullscreenElement) {
      overlay?.remove();
      overlay = null;
      overlayTarget = null;
      overlayResize?.disconnect();
      menuResize?.disconnect();
      return;
    }
    if (!overlay) {
      overlay = document.createElement('div');
      overlay.className = 'multron-video';
      overlay.appendChild(qualityButton(tr('Download video'), (q) => overlayTarget && sendItem(videoItem(overlayTarget), q), () => overlayTarget && videoItem(overlayTarget)));
      overlay.appendChild(closeButton());
      for (const type of ['click', 'dblclick', 'auxclick', 'mousedown', 'mouseup', 'mousemove', 'mouseover', 'mouseout', 'pointerdown', 'pointerup', 'pointermove', 'pointerover', 'pointerout', 'touchstart', 'touchmove', 'touchend', 'contextmenu', 'dragstart']) {
        overlay.addEventListener(type, (e) => e.stopPropagation());
      }
      const handle = overlay.querySelector('.multron-btn');
      handle.title = tr('Drag to move · double-click to put it back');
      makeDraggable(handle);
      wideWidth = 0;
      menuResize?.disconnect();
      menuResize?.observe(overlay.querySelector('.multron-menu'));
    }
    if (overlayTarget !== target) {
      overlayResize?.disconnect();
      overlayResize?.observe(target);
      const player = playerOf(target);
      if (player) overlayResize?.observe(player);
    }
    overlayTarget = target;
    if (overlay.parentElement !== document.documentElement) document.documentElement.appendChild(overlay);
    const label = overlay.querySelector('.multron-btn span');
    const name = resolveName(videoItem(target));
    const wanted = tr('Download: $1', name);
    if (label && label.textContent !== wanted) {
      label.textContent = wanted;
      label.parentElement.title = `${name}\n${tr('Drag to move · double-click to put it back')}`;
    }
    placeOverlay();
  }

  const IDLE_MS = 2500;
  let mini = null;
  let miniTarget = null;
  let miniTimer = 0;

  function fullscreenHost() {
    const host = document.fullscreenElement;
    return host && host.tagName !== 'VIDEO' ? host : null;
  }

  function fullscreenVideo(host) {
    if (host.matches?.(REDDIT_PLAYER)) return host;
    const videos = [...host.querySelectorAll('video')];
    return videos.find((v) => !v.paused) || videos[0] || null;
  }

  function wakeMini() {
    if (!mini) return;
    mini.classList.remove('multron-idle');
    clearTimeout(miniTimer);
    miniTimer = setTimeout(() => {
      if (mini && !mini.matches(':hover') && !mini.querySelector('.multron-menu.open')) mini.classList.add('multron-idle');
    }, IDLE_MS);
  }

  function updateMini() {
    const host = enabled && fullscreenEnabled && dismissed !== location.href && miniDismissed !== location.href ? fullscreenHost() : null;
    miniTarget = host ? fullscreenVideo(host) : null;
    if (!host || !miniTarget) {
      clearTimeout(miniTimer);
      mini?.remove();
      mini = null;
      return;
    }
    if (!mini) {
      mini = document.createElement('div');
      mini.className = 'multron-mini';
      mini.appendChild(qualityButton('', (q) => miniTarget && sendItem(videoItem(miniTarget), q), () => miniTarget && videoItem(miniTarget)));
      const button = mini.querySelector('.multron-btn');
      button.title = tr('Download with Multron Download Manager');
      button.setAttribute('aria-label', tr('Download with Multron Download Manager'));
      const close = document.createElement('button');
      close.className = 'multron-mini-close';
      close.type = 'button';
      close.title = tr('Hide in fullscreen on this page (turn it off everywhere in Multron Download Manager: Settings → Browser Integration)');
      close.setAttribute('aria-label', tr('Hide in fullscreen on this page'));
      close.textContent = '×';
      close.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        miniDismissed = location.href;
        refresh();
      });
      mini.appendChild(close);
      mini.addEventListener('mouseleave', wakeMini);
    }
    if (mini.parentElement !== host) {
      host.appendChild(mini);
      wakeMini();
    }
  }

  for (const type of ['mousemove', 'pointerdown', 'keydown', 'touchstart']) {
    addEventListener(type, wakeMini, { passive: true, capture: true });
  }
  document.addEventListener('fullscreenchange', () => refresh());

  let ticker = 0;
  const alive = () => !!chrome.runtime?.id;
  function retire() {
    clearInterval(ticker);
    enabled = false;
    refresh();
  }
  const askedFor = (e) => alive() && (e.isTrusted || navigator.userActivation?.isActive !== false);

  let enabled = true;
  let fullscreenEnabled = true;
  let miniDismissed = null;
  function refresh() {
    updateMini();
    updateOverlay();
    const kind = !enabled || dismissed === location.href || document.fullscreenElement ? null : filePage() ? 'file' : mediaPage() && !overlay ? 'media' : null;
    if (kind) {
      showFab(kind);
      updateFabLabel();
    } else hideFab();
  }

  addEventListener('scroll', placeSoon, { passive: true, capture: true });
  addEventListener('resize', placeSoon, { passive: true });

  function bestImage(img) {
    const set = img.getAttribute('srcset');
    if (set) {
      let best = null;
      let bestW = 0;
      for (const part of set.split(',')) {
        const [url, size] = part.trim().split(/\s+/);
        const w = parseFloat(size) || 1;
        if (w >= bestW) {
          best = url;
          bestW = w;
        }
      }
      if (best) return absolute(best)?.href ?? null;
    }
    return absolute(img.currentSrc || img.src)?.href ?? null;
  }

  function fullSize(url) {
    try {
      const u = new URL(url);
      if (u.hostname === 'preview.redd.it' || u.hostname === 'i.redd.it') {
        const file = u.pathname.split('/').pop().replace(/^.*-v0-/, '');
        return `https://i.redd.it/${file}`;
      }
      if (u.hostname === 'pbs.twimg.com' && u.pathname.startsWith('/media/')) {
        u.searchParams.set('name', 'orig');
        return u.href;
      }
      return url;
    } catch {
      return url;
    }
  }

  const fileName = (url) => {
    const u = absolute(url);
    return u ? pathOf(u).split('/').filter(Boolean).pop() || u.hostname : url;
  };

  function siteItems(add) {
    if (on('reddit.com')) {
      for (const post of document.querySelectorAll('shreddit-post')) {
        if (post.hasAttribute('promoted') || post.closest('shreddit-ad-post')) continue;
        const title = post.getAttribute('post-title') || tr('Reddit post');
        const type = post.getAttribute('post-type');
        const player = redditPlayerItem(post.querySelector(REDDIT_PLAYER));
        if (player) add(player);
        else if (type === 'image') {
          const href = post.getAttribute('content-href');
          if (href) add({ url: fullSize(href), kind: 'auto', mediaType: 'image', name: title });
        } else if (type === 'gallery') {
          const urls = new Set();
          for (const img of post.querySelectorAll('gallery-carousel img, ul img, img[src*="preview.redd.it"]')) {
            const src = bestImage(img);
            if (src && /redd\.it/.test(src)) urls.add(fullSize(src));
          }
          [...urls].forEach((url, i) => add({ url, kind: 'auto', mediaType: 'image', name: `${title} (${i + 1})` }));
        } else if (type === 'link') {
          const href = post.getAttribute('content-href');
          if (href && /youtube\.com|youtu\.be|streamable|vimeo|gfycat|redgifs|imgur|v\.redd\.it/.test(href)) {
            add({ url: redditVideo(href), kind: 'media', mediaType: 'video', name: title, filename: /v\.redd\.it/.test(href) ? title : undefined });
          }
        }
      }
      redditCommentItems(add);
      return;
    }
    if (on('instagram.com')) {
      for (const a of document.querySelectorAll('a[href*="/p/"], a[href*="/reel/"], a[href*="/tv/"]')) {
        const u = absolute(a.getAttribute('href'));
        const m = u && u.pathname.match(/\/(p|reel|tv)\/([\w-]+)/);
        if (!m) continue;
        const img = a.querySelector('img');
        add({
          url: `https://www.instagram.com/${m[1]}/${m[2]}/`,
          kind: 'media',
          mediaType: m[1] === 'p' ? 'post' : 'video',
          name: img?.alt?.slice(0, 120) || `Instagram ${m[2]}`,
          thumbnail: img ? bestImage(img) : null
        });
      }
      return;
    }
    if (on('x.com', 'twitter.com')) {
      for (const article of document.querySelectorAll('article')) {
        const link = article.querySelector('a[href*="/status/"]:has(time)') || article.querySelector('a[href*="/status/"]');
        const url = link && absolute(link.getAttribute('href'))?.href;
        const name = text(article.querySelector('[data-testid="tweetText"]')).slice(0, 120) || 'Post';
        if (url && article.querySelector('[data-testid="videoPlayer"], video')) add({ url, kind: 'media', mediaType: 'video', name });
        for (const img of article.querySelectorAll('img[src*="pbs.twimg.com/media"]')) {
          add({ url: fullSize(img.src), kind: 'auto', mediaType: 'image', name, thumbnail: img.src });
        }
      }
      return;
    }
    if (on('youtube.com')) {
      for (const a of document.querySelectorAll('a[href*="/watch?v="], a[href^="/shorts/"]')) {
        const u = absolute(a.getAttribute('href'));
        if (!u) continue;
        const id = u.searchParams.get('v') || u.pathname.split('/shorts/')[1]?.split(/[/?]/)[0];
        if (!id) continue;
        const card = a.closest('ytd-rich-item-renderer, ytd-video-renderer, ytd-compact-video-renderer, ytd-reel-item-renderer, ytd-grid-video-renderer, ytd-playlist-video-renderer');
        const name = a.getAttribute('title') || text(card?.querySelector('#video-title')) || text(a);
        if (!name) continue;
        add({
          url: `https://www.youtube.com/watch?v=${id}`,
          kind: 'media',
          mediaType: 'video',
          name,
          thumbnail: `https://i.ytimg.com/vi/${id}/mqdefault.jpg`
        });
      }
      return;
    }
    if (on('tiktok.com')) {
      for (const a of document.querySelectorAll('a[href*="/video/"]')) {
        const u = absolute(a.getAttribute('href'));
        if (u && /\/video\/\d+/.test(u.pathname)) {
          add({ url: u.origin + u.pathname, kind: 'media', mediaType: 'video', name: a.querySelector('img')?.alt || `TikTok ${u.pathname.split('/').pop()}` });
        }
      }
      return;
    }
    if (on('facebook.com')) {
      for (const a of document.querySelectorAll('a[href*="/videos/"], a[href*="/reel/"], a[href*="/watch/?v="]')) {
        const u = absolute(a.getAttribute('href'));
        if (u) add({ url: u.href.split('&')[0], kind: 'media', mediaType: 'video', name: text(a) || tr('Facebook video') });
      }
    }
  }

  const MAGNET_TEXT = /magnet:\?[^\s"'<>]+/gi;
  const isMagnet = (u) => /^magnet:\?/i.test(u || '') && /[?&]xt=urn:bt(ih|mh):[a-z0-9]{32,}/i.test(u);
  function magnetName(u) {
    try {
      return new URLSearchParams(u.slice(u.indexOf('?') + 1)).get('dn') || null;
    } catch {
      return null;
    }
  }
  function fullMagnet(a) {
    const href = (a.getAttribute('href') || '').trim();
    if (isMagnet(href)) return href;
    let s = a.textContent || '';
    for (let n = a.nextSibling; n && s.length < 16000; n = n.nextSibling) {
      const t = n.textContent || '';
      const cut = t.search(/[\s"'<>]/);
      s += cut === -1 ? t : t.slice(0, cut);
      if (cut !== -1) break;
    }
    const m = s.match(/^magnet:\?[^\s"'<>]+/i);
    return m && isMagnet(m[0]) ? m[0] : null;
  }
  function textMagnets() {
    const text = (document.body?.innerText || '').slice(0, 4000000);
    return [...new Set((text.match(MAGNET_TEXT) || []).filter(isMagnet))];
  }

  function genericItems(add) {
    if (mediaPage() && !on('reddit.com')) add({ url: location.href, kind: 'media', mediaType: 'video', name: meta('og:title') || document.title, thumbnail: meta('og:image') });

    for (const v of document.querySelectorAll('video, audio')) {
      const srcs = [v.currentSrc, v.src, ...[...v.querySelectorAll('source[src]')].map((s) => s.src)];
      for (const src of srcs) {
        if (src && /^https?:/i.test(src) && !/\.m3u8|\.mpd/i.test(src)) {
          add({ url: src, kind: 'auto', mediaType: v.tagName === 'AUDIO' ? 'audio' : 'video', name: fileName(src), thumbnail: v.poster || null });
        }
      }
    }
    for (const a of document.querySelectorAll('a[href]')) {
      const u = absolute(a.getAttribute('href'));
      if (!u) continue;
      const p = pathOf(u);
      if (/^magnet:/i.test(a.getAttribute('href') || '')) continue;
      if (IMAGE_EXT.test(p)) add({ url: u.href, kind: 'auto', mediaType: 'image', name: fileName(u.href), thumbnail: a.querySelector('img') ? bestImage(a.querySelector('img')) : u.href });
      else if (VIDEO_EXT.test(p)) add({ url: u.href, kind: 'auto', mediaType: 'video', name: fileName(u.href) });
      else if (AUDIO_EXT.test(p)) add({ url: u.href, kind: 'auto', mediaType: 'audio', name: fileName(u.href) });
      else if (FILE_EXT.test(p) || a.hasAttribute('download')) add({ url: u.href, kind: /\.torrent$/i.test(p) ? 'torrent' : 'auto', mediaType: 'file', name: a.getAttribute('download') || fileName(u.href) });
    }
    for (const a of document.querySelectorAll('a[href^="magnet:" i]')) {
      const u = fullMagnet(a);
      if (u) add({ url: u, kind: 'torrent', mediaType: 'file', name: magnetName(u) || text(a) || 'Magnet link' });
    }
    for (const u of textMagnets()) add({ url: u, kind: 'torrent', mediaType: 'file', name: magnetName(u) || 'Magnet link' });
    if (on('reddit.com', 'instagram.com', 'x.com', 'twitter.com', 'youtube.com', 'tiktok.com')) return;
    for (const img of document.querySelectorAll('img')) {
      if ((img.naturalWidth || img.width) < 300 || (img.naturalHeight || img.height) < 200) continue;
      const src = bestImage(img);
      if (!src || src.startsWith('data:') || /\.svg(\?|$)/i.test(src)) continue;
      add({ url: fullSize(src), kind: 'auto', mediaType: 'image', name: img.alt?.slice(0, 120) || fileName(src), thumbnail: src });
    }
  }

  function collect(found) {
    const add = (item) => {
      if (!item?.url || found.has(item.url) || found.size >= 2000) return;
      found.set(item.url, { referrer: location.href, ...item });
    };
    siteItems(add);
    genericItems(add);
  }

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  async function grab(pages) {
    const found = new Map();
    collect(found);
    if (pages > 0) {
      const start = scrollY;
      let still = 0;
      for (let i = 0; i < pages && still < 3; i++) {
        const before = document.documentElement.scrollHeight;
        scrollBy({ top: innerHeight * 0.9 });
        await sleep(1200);
        collect(found);
        still = document.documentElement.scrollHeight === before && innerHeight + scrollY >= before - 4 ? still + 1 : 0;
      }
      scrollTo({ top: start });
    }
    return {
      pageUrl: location.href,
      pageTitle: meta('og:title') || document.title,
      items: [...found.values()]
    };
  }

  chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
    if (msg?.type !== 'grab') return;
    grab(Number(msg.pages) || 0).then(reply);
    return true;
  });

  const rules = { links: false, magnets: false, types: '' };
  function readRules(s) {
    rules.links = s?.intercept !== false && !MultronSites.skippedSite(s?.skipDomains, location.href);
    rules.magnets = s?.interceptMagnets !== false;
    rules.types = s?.skipExtensions;
  }

  const PAGE_SETTINGS = ['mediaButton', 'fullscreenButton', 'availableQualities', 'preloadSizes', 'siteOptions', 'skipDomains', 'skipExtensions', 'intercept', 'interceptMagnets', 'videoContainer'];
  chrome.storage.local.get(PAGE_SETTINGS).catch(() => ({})).then((s) => {
    enabled = s?.mediaButton !== false;
    fullscreenEnabled = s?.fullscreenButton !== false;
    onlyAvailable = s?.availableQualities !== false;
    preloadSizes = s?.preloadSizes !== false;
    siteOptions = s?.siteOptions !== false;
    appFormat = s?.videoContainer || '';
    const current = { ...s };
    readRules(current);
    qualityShapers.forEach((f) => f());
    refresh();
    chrome.storage.onChanged.addListener((changes, area) => {
      if (area !== 'local') return;
      for (const key of PAGE_SETTINGS) if (changes[key]) current[key] = changes[key].newValue;
      readRules(current);
      if (changes.mediaButton) enabled = changes.mediaButton.newValue !== false;
      if (changes.fullscreenButton) fullscreenEnabled = changes.fullscreenButton.newValue !== false;
      if (changes.availableQualities) onlyAvailable = changes.availableQualities.newValue !== false;
      if (changes.preloadSizes) preloadSizes = changes.preloadSizes.newValue !== false;
      if (changes.siteOptions) siteOptions = changes.siteOptions.newValue !== false;
      if (changes.videoContainer) appFormat = changes.videoContainer.newValue || '';
      if (changes.availableQualities || changes.siteOptions || changes.videoContainer) qualityShapers.forEach((f) => f());
      if (changes.mediaButton || changes.fullscreenButton) refresh();
    });
    ticker = setInterval(() => {
      if (!alive()) retire();
      else if (!document.hidden) refresh();
    }, 1000);
    document.addEventListener('visibilitychange', () => document.hidden || !alive() || refresh());

    document.addEventListener(
      'click',
      (e) => {
        if (!rules.links || !askedFor(e) || e.button !== 0 || e.defaultPrevented || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
        const a = linkAt(e, () => true);
        if (!a || !isFileLink(a)) return;
        const url = addressOf(a);
        const name = a.getAttribute('download') || pathOf(absolute(url));
        const dot = String(name).lastIndexOf('.');
        const type = dot > 0 ? String(name).slice(dot + 1).toLowerCase() : '';
        if (MultronSites.skippedType(rules.types, type)) return;
        e.preventDefault();
        e.stopPropagation();
        tell({
          type: 'link-download',
          payload: { url, kind: /\.torrent$/i.test(name) ? 'torrent' : 'auto', filename: a.getAttribute('download') || null, pageTitle: document.title }
        })
          .catch(() => 'navigate')
          .then((r) => {
            if (r === 'navigate') {
              if (a.hasAttribute('download')) {
                const own = document.createElement('a');
                own.href = url;
                own.download = a.getAttribute('download');
                own.click();
                return;
              }
              if (a.getAttribute('target') === '_blank' && window.open(url, '_blank', 'noopener')) return;
              location.assign(url);
              return;
            }
            toast(r === 'browser' ? tr('Multron Download Manager is not running: downloading in the browser') : r ? tr('Sent to Multron Download Manager') : tr('Multron Download Manager did not accept the download'), !!r);
          });
      },
      true
    );

    const magnetClick = (e) => {
      if (!rules.magnets || !askedFor(e) || (e.type === 'click' && e.button !== 0) || (e.type === 'auxclick' && e.button !== 1)) return;
      const a = linkAt(e, (n) => /^\s*magnet:/i.test(n.getAttribute('href')));
      const u = a ? fullMagnet(a) : null;
      if (!u) return;
      e.preventDefault();
      e.stopPropagation();
      send({ url: u, kind: 'torrent', pageTitle: magnetName(u) || a.textContent?.trim() || null });
    };
    document.addEventListener('click', magnetClick, true);
    document.addEventListener('auxclick', magnetClick, true);
  });
})();
