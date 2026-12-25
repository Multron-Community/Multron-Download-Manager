<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render row('SOCKS5 proxy for peer connections', 'socks5://[user:pass@]host:port — e.g. a VPN provider or Tor. All outgoing peer connections go through it.')}
<input class="field mono mt-1" placeholder="socks5://127.0.0.1:9050" bind:value={draft.torrentProxy} />
{#if draft.torrentProxy.trim()}
  {@render toggle('Nothing goes around the proxy', 'On by default. UDP trackers, DHT, local discovery and UPnP would show your own address, so they stay off while a SOCKS5 proxy is set.', draft.torrentProxyOnly, (v) => (draft!.torrentProxyOnly = v))}
{/if}
{@render row('Bind to network interface', 'Only use this adapter (e.g. "tun0", "wg0", "utun3") so traffic stops if the VPN drops. Linux and macOS.')}
<input class="field mono mt-1 !w-[260px]" placeholder="wg0" bind:value={draft.torrentBindInterface} />
{@render toggle('IPv4 only', '', draft.torrentIpv4Only, (v) => (draft!.torrentIpv4Only = v))}
{@render toggle('Hide client name and version', 'Peers see a generic client name instead of "Multron Download Manager x.y".', draft.torrentHideClient, (v) => (draft!.torrentHideClient = v))}
{@render toggle('Local Service Discovery', 'Turn off to stop announcing torrents on your LAN.', draft.torrentLsd, (v) => (draft!.torrentLsd = v))}
{@render toggle('DHT', 'Turn off to only get peers from trackers.', draft.torrentDht, (v) => (draft!.torrentDht = v))}
{@render toggle('UPnP port forwarding', '', draft.torrentUpnp, (v) => (draft!.torrentUpnp = v))}
<p class="text-[11px] text-muted mt-3">{t('Private torrents never use DHT or LSD. Combine with IP Filters to block known bad ranges.')}</p>
