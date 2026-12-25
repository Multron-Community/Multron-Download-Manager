export interface Section {
  id: string;
  label: string;
  icon: string;
  parent?: string;
  keywords: string;
}

export const sections: Section[] = [
  { id: 'appearance', label: 'Appearance', icon: 'palette', keywords: 'theme dark light system windows mode color accent transparency transparent mica acrylic blur vibrancy sidebar right-click context menu' },
  { id: 'display', label: 'Display', icon: 'monitor', parent: 'appearance', keywords: 'display screen gpu graphics card renderer drawing engine webkit webkitgtk dmabuf compositing wayland x11 nvidia webview2 hardware acceleration rasterization smooth scrolling lag slow stutter fps frames performance blur glass shadow quality test' },
  { id: 'general', label: 'Startup & Shutdown', icon: 'bolt', keywords: 'start minimized tray close notifications resume' },
  { id: 'shortcuts', label: 'Keyboard shortcuts', icon: 'keyboard', parent: 'general', keywords: 'keyboard shortcut hotkey key keys command palette ctrl alt shift enter space delete' },
  { id: 'language', label: 'Language', icon: 'lips', keywords: 'language translation locale dil sprache idioma langue lingua extension' },
  { id: 'files', label: 'Files', icon: 'folder', keywords: 'download folder directory organize category' },
  { id: 'connection', label: 'Connection', icon: 'link', keywords: 'threads connections parallel concurrent retries user agent big large files fast start 16' },
  { id: 'network', label: 'Proxy & DNS', icon: 'route', parent: 'connection', keywords: 'proxy socks http https dns resolver name server cloudflare google quad9 adguard speed test bypass adapter interface vpn network card bind kill switch' },
  { id: 'transfer', label: 'Transfer', icon: 'van', keywords: 'speed limit bandwidth queue away idle full speed battery laptop power unplugged' },
  { id: 'integrity', label: 'Integrity (SHA-256)', icon: 'hash', keywords: 'sha256 hash checksum verify' },
  { id: 'browser', label: 'Browser Integration', icon: 'seed', keywords: 'extension bridge port chrome firefox edge download window remember folder save to open file open folder close window finished' },
  { id: 'remote', label: 'Remote control', icon: 'couchRemote', keywords: 'remote control web phone mobile tablet browser lan wifi network access password qr code camera scan' },
  { id: 'media', label: 'Media (yt-dlp)', icon: 'film', keywords: 'youtube reddit instagram yt-dlp ffmpeg quality cookies' },
  { id: 'torrent', label: 'Torrent', icon: 'magnet', keywords: 'port listen tcp udp utp upnp dht lsd peers watch memory ram cache' },
  { id: 'trackers', label: 'Trackers', icon: 'list', parent: 'torrent', keywords: 'tracker announce scrape public' },
  { id: 'seeding', label: 'Seeding & Limits', icon: 'up', parent: 'torrent', keywords: 'seed ratio upload download limit' },
  { id: 'privacy', label: 'Privacy', icon: 'eyeOff', parent: 'torrent', keywords: 'proxy socks5 vpn interface ipv4 client identity anonymous' },
  { id: 'ipfilters', label: 'IP Filters', icon: 'filter', parent: 'torrent', keywords: 'ip filter blocklist allow deny dat p2p peerguardian emule' },
  { id: 'queue', label: 'Queueing', icon: 'queue', parent: 'torrent', keywords: 'queue active downloads seeds limit order' },
  { id: 'watch', label: 'Watch Folder', icon: 'folderOpen', parent: 'torrent', keywords: 'watch folder auto add torrent files' },
  { id: 'rss', label: 'RSS Feeds', icon: 'rss', keywords: 'rss feed atom auto download rules filter subscribe' },
  { id: 'scheduler', label: 'Scheduler', icon: 'hourglass', keywords: 'scheduler queue start stop later time days night alternative speed limit turtle schedule week weekly plan hours calendar' },
  { id: 'sitelimits', label: 'Per-site limits', icon: 'gauge', keywords: 'site host speed limit connections bandwidth priority' },
  { id: 'siterules', label: 'Site rules', icon: 'code', keywords: 'site rules plugins parser custom website link pattern regex hoster extract linkgrabber' },
  { id: 'rules', label: 'Rename & move rules', icon: 'edit', keywords: 'rules rename move sort organize pattern finished files automatic' },
  { id: 'logins', label: 'Site logins', icon: 'users', keywords: 'login password authorization user account basic token site credentials' },
  { id: 'automation', label: 'When Downloads Finish', icon: 'power', keywords: 'shutdown sleep quit command run program finish complete' },
  { id: 'components', label: 'Components', icon: 'puzzle', keywords: 'plugins components engine modules load startup' },
  { id: 'cloud', label: 'Multron Cloud', icon: 'cloud', keywords: 'cloud scan malware virus real-time realtime quarantine history threat restore block rescan virustotal' },
  { id: 'anonymity', label: 'Privacy', icon: 'eyeOff', keywords: 'privacy tor onion anonymous proxy socks ip referrer cookies clear history forget tracking utm fbclid blur names screen share traces delete level' },
  { id: 'virustotal', label: 'VirusTotal', icon: 'virus', keywords: 'virustotal virus total api key antivirus engines hash upload' },
  { id: 'captcha', label: 'CAPTCHAs', icon: 'robot', keywords: 'captcha recaptcha hcaptcha turnstile solve human check browser sound retry' },
  { id: 'security', label: 'Security', icon: 'lock', keywords: 'tls certificate ssl pairing trusted extensions cookies password lock block site list file type' },
  { id: 'backup', label: 'Backup & restore', icon: 'archive', keywords: 'backup restore export import transfer move computer settings' },
  { id: 'about', label: 'Updates & About', icon: 'info', keywords: 'version update check about license big small major minor patch skip wait release notes' }
];
