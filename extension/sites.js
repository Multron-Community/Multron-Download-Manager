(() => {
  const MEDIA_HOSTS = [
    'youtube.com', 'youtu.be', 'reddit.com', 'redd.it', 'instagram.com', 'tiktok.com', 'twitter.com', 'x.com', 'facebook.com', 'fb.watch',
    'vimeo.com', 'dailymotion.com', 'twitch.tv', 'soundcloud.com', 'bilibili.com', 'streamable.com', 'threads.net', 'kick.com', 'pinterest.com', 'bandcamp.com'
  ];
  const FILE_HOSTS = ['drive.google.com', 'docs.google.com', 'mega.nz', 'mega.io', 'mediafire.com', 'dropbox.com', 'pixeldrain.com'];

  function look(address) {
    let u;
    try {
      u = new URL(address);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(u.protocol)) return null;
    const host = u.hostname.replace(/^www\./, '').replace(/^m\./, '');
    const on = (...domains) => domains.some((d) => host === d || host.endsWith('.' + d));
    return { path: u.pathname, search: u.search, hash: u.hash, on };
  }

  function mediaPage(address) {
    const at = look(address);
    if (!at) return false;
    const { path: p, search, on } = at;
    if (on('youtube.com')) return p === '/watch' || p.startsWith('/shorts/') || p.startsWith('/live/');
    if (on('youtu.be', 'fb.watch')) return p.length > 1;
    if (on('reddit.com')) return /\/comments\//.test(p);
    if (on('instagram.com')) return /^\/(p|reel|reels|tv)\//.test(p) || /^\/[^/]+\/(p|reel)\//.test(p) || /^\/stories\/(highlights\/)?[^/]+\/?(\d+\/?)?$/.test(p);
    if (on('x.com', 'twitter.com')) return /\/status\/\d+/.test(p);
    if (on('tiktok.com')) return /\/video\/\d+/.test(p) || p.startsWith('/t/');
    if (on('vimeo.com')) return /^\/\d+/.test(p);
    if (on('facebook.com')) return /\/(videos|watch|reel)\b/.test(p) || /[?&]v=/.test(search);
    if (on('twitch.tv')) return /\/(videos|clip)\//.test(p) || (on('clips.twitch.tv') && p.length > 1);
    if (on('dailymotion.com', 'bilibili.com')) return p.startsWith('/video/');
    if (on('soundcloud.com')) return p.split('/').filter(Boolean).length >= 2;
    if (on('streamable.com', 'kick.com', 'threads.net', 'bandcamp.com')) return p.length > 1;
    return false;
  }

  function filePage(address) {
    const at = look(address);
    if (!at) return false;
    const { path: p, search, hash, on } = at;
    if (on('drive.google.com')) return /\/file\/d\//.test(p) || /[?&]id=/.test(search);
    if (on('docs.google.com')) return /\/(document|spreadsheets|presentation)\/d\//.test(p);
    if (on('mega.nz', 'mega.io')) return p.startsWith('/file/') || hash.startsWith('#!');
    if (on('mediafire.com')) return p.startsWith('/file/');
    if (on('dropbox.com')) return /^\/(s|scl)\//.test(p);
    if (on('pixeldrain.com')) return p.startsWith('/u/');
    return false;
  }

  const words = (text) =>
    String(text || '')
      .toLowerCase()
      .split(/[\s,;]+/)
      .filter(Boolean);
  const siteOf = (word) => word.replace(/^[a-z][a-z0-9+.-]*:\/\//, '').replace(/[/?#:].*$/, '').replace(/^(\*?\.|www\.|m\.)+/, '');
  const typeOf = (word) => word.replace(/^\*?\./, '');

  const VIDEO_EXT = /\.(mp4|mkv|avi|mov|wmv|webm|m4v|flv|ogv|ts|m3u8)$/i;
  const AUDIO_EXT = /\.(mp3|flac|wav|m4a|aac|ogg|opus|wma)$/i;
  const IMAGE_EXT = /\.(jpe?g|png|gif|webp|avif|bmp|tiff?|heic)$/i;
  const FILE_EXT =
    /\.(zip|rar|7z|tar|gz|tgz|bz2|xz|zst|iso|img|exe|msi|msix|appx|dmg|pkg|deb|rpm|apk|appimage|flatpak|bin|jar|torrent|mp4|mkv|avi|mov|wmv|webm|m4v|flv|mp3|flac|wav|m4a|aac|ogg|opus|wma|cab|vhd|vhdx|ova|epub|mobi|pdf)$/i;

  function absolute(href) {
    try {
      const u = new URL(href, globalThis.document?.baseURI || location.href);
      return u.protocol === 'http:' || u.protocol === 'https:' ? u : null;
    } catch {
      return null;
    }
  }

  const pathOf = (u) => {
    try {
      return decodeURIComponent(u.pathname);
    } catch {
      return u.pathname;
    }
  };

  function sizeText(s) {
    if (!s?.size) return '';
    const gb = s.size / 1073741824;
    const text = gb >= 1 ? `${gb.toFixed(gb >= 10 ? 0 : 1)} GB` : `${Math.max(0.1, s.size / 1048576).toFixed(1)} MB`;
    return (s.exact ? '' : '~') + text;
  }

  const everywhere = (format, appFormat) => (!format || format === 'default' ? appFormat : format) === 'mp4-h264';
  const sizeOf = (sizes, quality, h264) => (quality === 'best' && h264 && sizes?.['best-h264']) || sizes?.[quality];

  globalThis.MultronSites = {
    sizeText,
    sizeOf,
    everywhere,
    VIDEO_EXT,
    AUDIO_EXT,
    IMAGE_EXT,
    FILE_EXT,
    absolute,
    pathOf,
    mediaPage,
    filePage,
    mediaSite: (address) => !!look(address)?.on(...MEDIA_HOSTS),
    fileSite: (address) => !!look(address)?.on(...FILE_HOSTS),
    skippedSite: (list, address) => !!look(address)?.on(...words(list).map(siteOf).filter(Boolean)),
    skippedType: (list, type) => !!type && words(list).map(typeOf).includes(String(type).toLowerCase())
  };
})();
