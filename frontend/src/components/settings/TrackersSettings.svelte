<script lang="ts">
  import { unique } from '../../lib/patch';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import type { FastestTrackers } from '../../types';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('trackers', () => ({
    findingTrackers: false,
    fastest: null as FastestTrackers | null,
    ownTracker: null as { running: boolean; port: number; torrents: number; peers: number; error: string | null } | null
  }));

  async function findTrackers() {
    own.findingTrackers = true;
    try {
      const found = await api.fastestTrackers(Number(draft?.torrentTrackerParallel) || 0);
      own.fastest = found;
      const set = new Set(page.trackersText.split('\n').map((s) => s.trim()).filter(Boolean));
      found.fastest.forEach((x) => set.add(x.url));
      page.trackersText = [...set].join('\n');
      app.toast('success', t('{count} public trackers added — press Save', { count: found.fastest.length }));
    } catch (e) {
      app.toast('error', errorText(e));
    }
    own.findingTrackers = false;
  }

  $effect(() => {
    const load = () => api.trackerStatus().then((r) => (own.ownTracker = r)).catch(() => {});
    load();
    const timer = setInterval(load, 3000);
    return () => clearInterval(timer);
  });
</script>

{@render row('Extra trackers', 'Announced for every torrent, one URL per line.')}
<textarea class="field mt-1" rows="10" bind:value={page.trackersText} placeholder="udp://tracker.opentrackr.org:1337/announce"></textarea>
<button class="btn mt-2" disabled={own.findingTrackers} onclick={findTrackers} data-find-trackers><Icon name="gauge" size={12} />{own.findingTrackers ? t('Measuring…') : t('Find the fastest trackers')}</button>
{#if own.fastest && own.fastest.answered > 0}
  <p class="text-[11.5px] text-muted mt-2">{t('{answered} of {checked} public trackers answered.', { answered: own.fastest.answered, checked: own.fastest.checked })}</p>
  <div class="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-[2px] text-[11.5px] mt-1 max-h-[180px] overflow-auto">
    {#each unique(own.fastest.fastest, (f) => f.url) as f (f.url)}
      <span class={f.ms < 150 ? 'text-ok' : f.ms < 500 ? 'text-warn' : 'text-bad'}>{f.ms} ms</span><span class="mono truncate" title={f.url}>{f.url}</span>
    {/each}
  </div>
{/if}
{@render row('Trackers asked at the same time', 'Automatic asks 16 at once and then tries the silent ones again. More is not always faster: too many questions at once make trackers miss them.')}
<select aria-label={t('Trackers asked at the same time')} class="field !w-auto min-w-[160px] max-w-full mt-1" bind:value={draft.torrentTrackerParallel}>
  <option value={0}>{t('Automatic')}</option>
  {#each [4, 8, 16, 32, 64, 128] as n}<option value={n}>{n}</option>{/each}
</select>
{@render toggle('Add public trackers automatically', 'On by default. Torrents and magnet links that are not private also announce to a list of well-known public trackers (refreshed once a day), so they find more peers and download faster. Private torrents are never changed.', draft.torrentPublicTrackers, (v) => (draft!.torrentPublicTrackers = v))}
{@render toggle('Scrape trackers for seeds / leechers', 'Shown in the Sources tab of each torrent.', draft.torrentScrape, (v) => (draft!.torrentScrape = v))}
{@render toggle('Disable trackers (DHT/PEX only)', '', draft.torrentDisableTrackers, (v) => (draft!.torrentDisableTrackers = v))}
{@render row('Tracker list from a web address', 'Added to every torrent that is not private. Read again once a day.')}
<input class="field mt-1 max-w-[520px]" data-tracker-url placeholder="https://…" bind:value={draft.torrentTrackerUrl} />
{@render toggle('Add new trackers when a torrent is added twice', 'The trackers of the second copy are added to the torrent in the list. Private torrents are never changed.', draft.torrentMergeTrackers, (v) => (draft!.torrentMergeTrackers = v))}
{@render toggle('Ask trackers again when the network address changes', 'For example after switching to another network or VPN.', draft.torrentReannounceOnChange, (v) => (draft!.torrentReannounceOnChange = v))}
{@render row('IP address reported to trackers', 'Only needed with some VPNs and routers. Empty = automatic.')}
<input aria-label={t('IP address reported to trackers')} class="field mono mt-1 !w-[260px]" data-announce-ip bind:value={draft.torrentAnnounceIp} />
{@render row('Port reported to trackers', 'For a VPN or router that forwards a different port. 0 = the listening port.')}
<input aria-label={t('Port reported to trackers')} type="number" min="0" max="65535" class="field !w-[120px] mt-1" bind:value={draft.torrentAnnouncePort} />
{@render toggle('Check the certificates of HTTPS trackers', 'On by default. Turn it off only for a tracker you trust.', draft.torrentCheckTrackerCert, (v) => (draft!.torrentCheckTrackerCert = v))}
{@render toggle('Protect programs on this computer from trackers', 'On by default. A tracker address that points to this computer is only used when its path starts with /announce.', draft.torrentGuardTrackers, (v) => (draft!.torrentGuardTrackers = v))}
{@render toggle('Use the IP filter for trackers too', '', draft.torrentFilterTrackers, (v) => (draft!.torrentFilterTrackers = v))}
{@render group('Embedded tracker')}
{@render toggle('Run a tracker inside the app', 'Off by default. Other BitTorrent apps can use this computer as a tracker, for example to share files on your own network. Add the address below to a torrent you make.', draft.torrentEmbeddedTracker, (v) => (draft!.torrentEmbeddedTracker = v))}
<div class="ps-[42px] {draft.torrentEmbeddedTracker ? '' : 'opacity-45 pointer-events-none'}" data-embedded-tracker>
  {@render row('Tracker port')}
  <input aria-label={t('Tracker port')} type="number" min="1" max="65535" class="field !w-[120px] mt-1" data-tracker-port bind:value={draft.torrentTrackerPort} />
  {@render toggle('Open the tracker port on the router (UPnP)', 'Needed only for peers outside your network.', draft.torrentTrackerForward, (v) => (draft!.torrentTrackerForward = v))}
  {#if own.ownTracker}
    <p class="text-[11.5px] mt-2 {own.ownTracker.error ? 'text-bad' : 'text-muted'}" data-tracker-state>
      {#if own.ownTracker.error}{own.ownTracker.error}{:else if own.ownTracker.running}{t('Running: {torrents} torrents, {peers} peers', { torrents: own.ownTracker.torrents, peers: own.ownTracker.peers })} · <span class="mono select-all">http://&lt;{t('this computer')}&gt;:{own.ownTracker.port}/announce</span>{:else}{t('Stopped')}{/if}
    </p>
  {/if}
</div>
