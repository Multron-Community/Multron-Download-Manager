<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';

  const draft = $derived(page.draft!);
</script>

<p class="text-[12px] text-muted mb-3">{t('Built-in components and external tools. Unchecked components are not loaded at startup.')}</p>
<table class="grid-table border border-line rounded [&_td]:whitespace-normal [&_th]:whitespace-normal">
  <thead><tr><th>{t('Load at startup')}</th><th>{t('Type')}</th><th>{t('Name')}</th><th>{t('Version')}</th><th>{t('Status')}</th></tr></thead>
  <tbody>
    <tr><td><input aria-label={t('BitTorrent engine (librqbit)')} type="checkbox" bind:checked={draft.torrentEnabled} /></td><td>{t('Built in')}</td><td>{t('BitTorrent engine (librqbit)')}</td><td>9</td><td>{app.stats.torrent ? `● ${t('Ready')}` : t('Idle')}</td></tr>
    <tr><td><input aria-label={t('Media downloader (yt-dlp)')} type="checkbox" bind:checked={draft.mediaEnabled} /></td><td>{t('External')}</td><td>{t('Media downloader (yt-dlp)')}</td><td>{page.tools?.ytdlpVersion ?? '—'}</td><td>{page.tools?.ytdlpInstalled ? t('Installed') : page.tools?.systemTools ? t('not installed') : t('On demand')}</td></tr>
    <tr><td><input aria-label={t('FFmpeg (merging / audio)')} type="checkbox" checked={page.tools?.ffmpegAvailable ?? false} disabled /></td><td>{t('External')}</td><td>{t('FFmpeg (merging / audio)')}</td><td>—</td><td>{page.tools?.ffmpegAvailable ? t('Installed') : t('Missing')}</td></tr>
    <tr><td><input aria-label={t('Deno (YouTube challenges)')} type="checkbox" checked={page.tools?.denoAvailable ?? false} disabled /></td><td>{t('External')}</td><td>{t('Deno (YouTube challenges)')}</td><td>{page.tools?.denoVersion ?? '—'}</td><td>{page.tools?.denoAvailable ? t('Installed') : page.tools?.systemTools ? t('not installed') : t('On demand')}</td></tr>
    <tr><td><input aria-label={t('Browser extension bridge')} type="checkbox" bind:checked={draft.bridgeEnabled} /></td><td>{t('Built in')}</td><td>{t('Browser extension bridge')}</td><td>{app.version}</td><td>{page.bridge?.running ? `● ${t('Ready')}` : t('Off')}</td></tr>
    <tr><td><input aria-label={t('Tracker scraper')} type="checkbox" bind:checked={draft.torrentScrape} /></td><td>{t('Built in')}</td><td>{t('Tracker scraper')}</td><td>{app.version}</td><td>{draft.torrentScrape ? t('On') : t('Off')}</td></tr>
    <tr><td><input aria-label={t('Universal Plug and Play (UPnP)')} type="checkbox" bind:checked={draft.torrentUpnp} /></td><td>{t('Built in')}</td><td>{t('Universal Plug and Play (UPnP)')}</td><td>—</td><td>{draft.torrentUpnp ? t('On') : t('Off')}</td></tr>
    <tr><td><input aria-label={t('uTP transport')} type="checkbox" bind:checked={draft.torrentUtp} /></td><td>{t('Built in')}</td><td>{t('uTP transport')}</td><td>—</td><td>{draft.torrentUtp ? t('On') : t('Off')}</td></tr>
    <tr><td><input aria-label={t('Mainline DHT')} type="checkbox" bind:checked={draft.torrentDht} /></td><td>{t('Built in')}</td><td>{t('Mainline DHT')}</td><td>—</td><td>{app.stats.torrent?.dhtNodes != null ? t('DHT {count} nodes', { count: app.stats.torrent.dhtNodes }) : draft.torrentDht ? t('On') : t('Off')}</td></tr>
    <tr><td><input aria-label={t('Local Service Discovery')} type="checkbox" bind:checked={draft.torrentLsd} /></td><td>{t('Built in')}</td><td>{t('Local Service Discovery')}</td><td>—</td><td>{draft.torrentLsd ? t('On') : t('Off')}</td></tr>
    <tr><td><input aria-label={t('IP filter')} type="checkbox" bind:checked={draft.ipFilterEnabled} /></td><td>{t('Built in')}</td><td>{t('IP filter')}</td><td>—</td><td>{page.filterStatus?.rules ? t('{count} ranges loaded', { count: page.filterStatus.rules }) : t('Off')}</td></tr>
  </tbody>
</table>
