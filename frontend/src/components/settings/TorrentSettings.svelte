<script lang="ts">
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';
  import TorrentFolders from './TorrentFolders.svelte';

  const draft = $derived(page.draft!);
  const own = remember('torrent', () => ({
    i2pState: null as { running: boolean; address: string | null; error: string | null } | null
  }));

  $effect(() => {
    const load = () => api.i2pStatus().then((r) => (own.i2pState = r)).catch(() => {});
    load();
    const timer = setInterval(load, 3000);
    return () => clearInterval(timer);
  });
</script>

{@render toggle('Keep torrents in their own section', 'On by default. Torrents get their own list with seeding, trackers and columns you can choose, opened from the switch at the top of the sidebar. Turn this off to show torrents in the normal download list.', draft.torrentsSeparate, (v) => (draft!.torrentsSeparate = v))}
<div class="ps-[42px] {draft.torrentsSeparate ? '' : 'opacity-45 pointer-events-none'}" data-section-toggles>
  {@render toggle('Show the Downloads section', 'Turn this off if you only use the app for torrents. Normal downloads you still add appear under a Downloads tab until they are removed.', draft.showDownloadsSection !== false, (v) => { draft!.showDownloadsSection = v; if (!v) draft!.showTorrentsSection = true; })}
  {@render toggle('Show the Torrents section', 'Turn this off if you do not use torrents. Torrents you still add appear under a Torrents tab until they are removed.', draft.showTorrentsSection !== false, (v) => { draft!.showTorrentsSection = v; if (!v) draft!.showDownloadsSection = true; })}
</div>
{@render group('Adding torrents')}
<TorrentFolders />
{@render toggle('Add torrents paused', 'New torrents wait in the list until you start them, or until the scheduler starts them.', draft.torrentStartPaused, (v) => (draft!.torrentStartPaused = v))}
{@render toggle('Leave extra files unticked', 'Samples, .nfo, .txt and similar files that come with many torrents are not selected in the new download window.', draft.torrentSkipEnabled, (v) => (draft!.torrentSkipEnabled = v))}
<div class="ps-[42px] {draft.torrentSkipEnabled ? '' : 'opacity-45 pointer-events-none'}">
  <input aria-label={t('Leave extra files unticked')} class="field mono text-[12px] max-w-[520px]" bind:value={draft.torrentSkipPatterns} />
  <p class="text-[11px] text-muted mt-1">{t('Separate with commas. A word matches anywhere in the file name, an entry starting with a dot matches the end (.nfo).')}</p>
</div>
{@render group('Watch')}
{@render toggle('Keep Watch videos in memory', 'When you watch a torrent that is not in your downloads, the video is kept in RAM instead of a temporary file, so nothing is written to the disk. When the limit is reached, the parts you have already watched are dropped first. Going back to a dropped part loads it again.', draft.watchInMemory, (v) => (draft!.watchInMemory = v))}
<div class="ps-[42px] {draft.watchInMemory ? '' : 'opacity-45 pointer-events-none'}">
  {@render row('Memory limit (MB)', 'Default 512. More memory lets you go back further without loading again.')}
  <input aria-label={t('Memory limit (MB)')} type="number" min="64" max="16384" step="64" class="field !w-[120px] mt-1" bind:value={draft.watchMemoryMb} />
</div>
{@render group('Connection')}
{@render row('Incoming TCP / UDP listen port', 'Default 22155. Pick a port between 49160 and 65534 or keep the default; avoid 6881–6889 which many ISPs throttle. If the port is busy a random one is used.')}
<input aria-label={t('Incoming TCP / UDP listen port')} type="number" min="1" max="65535" class="field !w-[140px] mt-1" bind:value={draft.torrentPort} />
{@render toggle('UPnP port forwarding', 'Opens the port on your router automatically.', draft.torrentUpnp, (v) => (draft!.torrentUpnp = v))}
{@render toggle('uTP (µTP) transport', 'UDP-based peer connections in addition to TCP.', draft.torrentUtp, (v) => (draft!.torrentUtp = v))}
{@render toggle('DHT (trackerless peers)', '', draft.torrentDht, (v) => (draft!.torrentDht = v))}
{@render row('Connection encryption', 'qBittorrent calls this the encryption mode. Encrypted connections hide torrent traffic from simple traffic shaping; requiring it leaves out peers that cannot encrypt.')}
<select aria-label={t('Connection encryption')} class="field !w-auto min-w-[260px] max-w-full mt-1" data-encryption bind:value={draft.torrentEncryption}>
  <option value="allow">{t('Allow encryption (default)')}</option>
  <option value="require">{t('Require encryption')}</option>
  <option value="off">{t('Turn encryption off')}</option>
</select>
{@render group('WebTorrent')}
{@render toggle('Connect to WebTorrent peers', 'Off by default. Torrents with wss:// trackers can also exchange data with people who use a web browser. Not used with a proxy or a chosen network connection.', draft.torrentWebtorrent, (v) => (draft!.torrentWebtorrent = v))}
<div class="ps-[42px] {draft.torrentWebtorrent ? '' : 'opacity-45 pointer-events-none'}" data-webtorrent>
  {@render row('STUN server', 'Finds your public address so that others can reach you. Leave it empty to ask no server; then fewer people can connect.')}
  <input class="field mt-1 !w-[300px]" data-stun bind:value={draft.torrentStun} placeholder="stun.l.google.com:19302" />
</div>
{@render group('I2P')}
{@render toggle('Use I2P', 'Off by default. Torrents with .i2p trackers connect through your own I2P router, which has to be running with its SAM bridge turned on. They never use the normal internet: DHT, local discovery, web seeds and other trackers stay off for them.', draft.torrentI2p, (v) => (draft!.torrentI2p = v))}
<div class="ps-[42px] {draft.torrentI2p ? '' : 'opacity-45 pointer-events-none'}" data-i2p>
  {@render row('Address and port of the SAM bridge')}
  <div class="flex gap-2 mt-1">
    <input class="field !w-[180px]" data-i2p-host bind:value={draft.torrentI2pHost} placeholder="127.0.0.1" />
    <input aria-label={t('Address and port of the SAM bridge')} type="number" min="1" max="65535" class="field !w-[110px]" data-i2p-port bind:value={draft.torrentI2pPort} />
  </div>
  {#if own.i2pState && draft.torrentI2p}
    <p class="text-[11.5px] mt-2 break-all {own.i2pState.running ? 'text-ok' : own.i2pState.error ? 'text-bad' : 'text-muted'}" data-i2p-state>{own.i2pState.running ? `${t('Connected')} · ${own.i2pState.address ?? ''}` : (own.i2pState.error ?? t('Not connected'))}</p>
  {/if}
  {@render toggle('Mixed mode', 'Off by default. I2P torrents may also use normal peers and trackers. This makes you easier to identify.', draft.torrentI2pMixed, (v) => (draft!.torrentI2pMixed = v))}
  {@render row('Tunnels (in / out)', 'More tunnels are faster and use more of your router.')}
  <div class="flex gap-2 mt-1">
    <input aria-label={t('Tunnels (in / out)')} type="number" min="1" max="16" class="field !w-[90px]" bind:value={draft.torrentI2pTunnelsIn} />
    <input aria-label={t('Tunnels (in / out)')} type="number" min="1" max="16" class="field !w-[90px]" bind:value={draft.torrentI2pTunnelsOut} />
  </div>
  {@render row('Hops per tunnel (in / out)', 'Fewer hops are faster but hide you less.')}
  <div class="flex gap-2 mt-1">
    <input aria-label={t('Hops per tunnel (in / out)')} type="number" min="0" max="7" class="field !w-[90px]" bind:value={draft.torrentI2pHopsIn} />
    <input aria-label={t('Hops per tunnel (in / out)')} type="number" min="0" max="7" class="field !w-[90px]" bind:value={draft.torrentI2pHopsOut} />
  </div>
  {@render row('Random change of the tunnel length (in / out)', '0 = always the same length. A negative number can also make it shorter.')}
  <div class="flex gap-2 mt-1">
    <input aria-label={t('Random change of the tunnel length (in / out)')} type="number" min="-7" max="7" class="field !w-[90px]" bind:value={draft.torrentI2pVarianceIn} />
    <input aria-label={t('Random change of the tunnel length (in / out)')} type="number" min="-7" max="7" class="field !w-[90px]" bind:value={draft.torrentI2pVarianceOut} />
  </div>
</div>
{@render toggle('Accept connections for SSL torrents', 'Off by default. SSL torrents only connect people who have a certificate from the publisher. They need a port of their own; without it you can still connect to others.', draft.torrentSsl, (v) => (draft!.torrentSsl = v))}
<div class="ps-[42px] {draft.torrentSsl ? '' : 'opacity-45 pointer-events-none'}" data-ssl-settings>
  {@render row('SSL port')}
  <input aria-label={t('SSL port')} type="number" min="1" max="65535" class="field !w-[140px] mt-1" data-ssl-port bind:value={draft.torrentSslPort} />
</div>
{@render toggle('Peer exchange (PeX)', 'On by default. Connected peers tell each other about more peers. Private torrents never use it.', draft.torrentPex !== false, (v) => (draft!.torrentPex = v))}
{@render toggle('Local Service Discovery', 'Finds peers on your local network.', draft.torrentLsd, (v) => (draft!.torrentLsd = v))}
{@render toggle('Say why a torrent is slow', 'When a torrent stays slow, the app looks for the cause and tells you what to change.', draft.torrentAdvice, (v) => (draft!.torrentAdvice = v))}
{@render toggle('Leave room on the line while uploading', 'Uploads that fill your internet line slow down downloads and other programs. The app notices this and uploads a little slower.', draft.torrentSpareLine, (v) => (draft!.torrentSpareLine = v))}
{@render row('Maximum peers per torrent', 'Default 500. More peers usually means faster downloads; lower it if your router struggles with many connections.')}
<input aria-label={t('Maximum peers per torrent')} type="number" min="10" max="2000" class="field !w-[120px] mt-1" bind:value={draft.torrentPeerLimit} />
{@render group('More connection settings')}
{@render toggle('TCP transport', 'When off, connections use uTP only. TCP stays on while uTP is off.', draft.torrentTcp, (v) => (draft!.torrentTcp = v))}
{@render row('New connections per second', 'How many new peers are tried each second. Higher values find peers faster but can overload a router.')}
<input aria-label={t('New connections per second')} type="number" min="1" max="500" class="field !w-[120px] mt-1" data-dials bind:value={draft.torrentDialsPerSecond} />
{@render row('Maximum connections for all torrents', '0 = no limit.')}
<input aria-label={t('Maximum connections for all torrents')} type="number" min="0" max="100000" class="field !w-[120px] mt-1" bind:value={draft.torrentMaxConnections} />
{@render row('Outgoing ports (from – to)', 'For firewalls and routers that only let certain ports out. 0 = automatic.')}
<div class="flex items-center gap-2 mt-1" data-out-ports>
  <input aria-label={t('Outgoing ports (from – to)')} type="number" min="0" max="65535" class="field !w-[110px]" bind:value={draft.torrentOutPortFrom} />
  <span class="text-muted">–</span>
  <input aria-label={t('Outgoing ports (from – to)')} type="number" min="0" max="65535" class="field !w-[110px]" bind:value={draft.torrentOutPortTo} />
</div>
{@render row('Packet priority (DSCP)', 'Lets your router tell torrent traffic apart. 0 = not set. Windows may ignore it.')}
<input aria-label={t('Packet priority (DSCP)')} type="number" min="0" max="63" class="field !w-[120px] mt-1" bind:value={draft.torrentDscp} />
{@render row('Requests waiting at one peer', '0 = automatic. Higher values can help with fast peers that are far away.')}
<input aria-label={t('Requests waiting at one peer')} type="number" min="0" max="2000" class="field !w-[120px] mt-1" bind:value={draft.torrentRequestWindow} />
{@render toggle('Do not connect to peers on ports below 1024', 'These ports usually belong to other services.', draft.torrentBlockLowPorts, (v) => (draft!.torrentBlockLowPorts = v))}
{@render toggle('Only one connection per IP address', 'People who share one internet connection then count as one peer.', draft.torrentOnePerAddress, (v) => (draft!.torrentOnePerAddress = v))}
{@render toggle('Apply speed limits on the local network too', 'When off, peers in your own network are not slowed down.', draft.torrentLimitLocal, (v) => (draft!.torrentLimitLocal = v))}
{@render row('DHT start addresses', 'host:port, separated by commas. Empty = the usual ones.')}
<input class="field mono mt-1 max-w-[520px]" data-dht-nodes placeholder="router.bittorrent.com:6881" bind:value={draft.torrentDhtNodes} />
<p class="text-[11px] text-muted mt-3">{t('Changing these restarts the torrent engine; running torrents continue where they left off.')}</p>
