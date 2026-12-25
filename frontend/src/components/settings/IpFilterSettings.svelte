<script lang="ts">
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { t, i18n } from '../../lib/i18n.svelte';
  import { date } from '../../lib/format';
  import Icon from '../Icon.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);

  async function browseFilter(v6: boolean) {
    const res = await openDialog({ filters: [{ name: 'IP filter', extensions: ['dat', 'p2p', 'txt', 'gz', 'zip'] }] });
    if (typeof res === 'string' && draft) {
      if (v6) draft.ipFilterSourceV6 = res;
      else draft.ipFilterSource = res;
    }
  }

  const IP_LISTS = [
    { url: 'https://github.com/Naunter/BT_BlockLists/raw/master/bt_blocklists.gz', name: 'BT BlockLists', desc: 'A combined list for BitTorrent: anti-P2P companies, bad peers and known spies. The most complete one, about 8 MB.' },
    { url: 'https://list.iblocklist.com/?list=ydxerpxkpcfqjaybcssw&fileformat=p2p&archiveformat=gz', name: 'iBlocklist Level 1', desc: 'Companies that watch file sharing (anti-P2P), from iBlocklist. About 4 MB.' },
    { url: 'https://list.iblocklist.com/?list=gyisgnzbhppbvsphucsw&fileformat=p2p&archiveformat=gz', name: 'iBlocklist Level 2', desc: 'General corporate and government ranges, from iBlocklist. Stricter: it can block some normal peers. About 1 MB.' },
    { url: 'https://www.spamhaus.org/drop/drop.txt', name: 'Spamhaus DROP', desc: 'Networks taken over by spammers and criminals. Small and safe to use.' }
  ];

  async function useIpList(url: string) {
    if (!draft) return;
    draft.ipFilterSource = url;
    draft.ipFilterEnabled = true;
    draft.ipFilterAllowMode = false;
    await page.loadFilterNow();
  }
</script>

{@render toggle(t('Enable'), '', draft.ipFilterEnabled, (v) => (draft!.ipFilterEnabled = v))}
{@render toggle('ALLOW these ranges (default is DENY)', 'When on, only peers inside the listed ranges are allowed.', draft.ipFilterAllowMode, (v) => (draft!.ipFilterAllowMode = v))}
{@render group('Auto Loading')}
{@render row('IP filter file to autoload')}
<div class="flex flex-wrap gap-2 mt-1">
  <input class="field flex-1 min-w-[260px]" placeholder="C:\\lists\\ipfilter.dat · https://…" bind:value={draft.ipFilterSource} />
  <button aria-label={t('Browse')} class="btn" onclick={() => browseFilter(false)}><Icon name="folder" size={13} /></button>
  <button class="btn" onclick={page.loadFilterNow}>{t('Load Now')}</button>
</div>
{@render row('IPv6 filter file to autoload')}
<div class="flex gap-2 mt-1">
  <input aria-label={t('IPv6 filter file to autoload')} class="field" bind:value={draft.ipFilterSourceV6} />
  <button aria-label={t('Browse')} class="btn" onclick={() => browseFilter(true)}><Icon name="folder" size={13} /></button>
  <button class="btn" onclick={page.loadFilterNow}>{t('Load Now')}</button>
</div>
{@render group('Ready-made lists')}
<p class="text-[11.5px] text-muted mb-2">{t('Well-known public blocklists. Use one to put it in the field above and load it now; it is refreshed after the reload period.')}</p>
<div class="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-2 max-w-[760px]">
  {#each IP_LISTS as l (l.url)}
    {@const inUse = draft.ipFilterSource.trim() === l.url}
    <div class="rounded-[10px] border p-3 flex flex-col gap-1.5 {inUse ? 'border-accent/60 bg-accent/5' : 'border-line'}">
      <div class="text-[12.5px] font-semibold flex items-center gap-1.5"><Icon name="filter" size={12} class="text-accent" />{l.name}</div>
      <p class="text-[11.5px] text-muted leading-snug flex-1">{t(l.desc)}</p>
      {#if inUse}
        <span class="text-[11.5px] text-ok flex items-center gap-1"><Icon name="check" size={11} />{t('In use')}{page.filterStatus?.rules ? ` · ${t('{count} ranges loaded', { count: page.filterStatus.rules })}` : ''}</span>
      {:else}
        <button class="btn !h-[28px] self-start" onclick={() => useIpList(l.url)}><Icon name="down" size={12} />{t('Use this list')}</button>
      {/if}
    </div>
  {/each}
</div>
{@render row('Auto reload period [days]')}
<input aria-label={t('Auto reload period [days]')} type="number" min="1" max="365" class="field !w-[100px] mt-1" bind:value={draft.ipFilterReloadDays} />
<p class="text-[11px] text-muted mt-2 leading-relaxed">
  {t('Supports DAT (eMule), P2P (PeerGuardian) and CIDR lists. Files can be local or URLs, plain, gzipped or zipped. URLs are downloaded again after the reload period.')}
</p>
{@render group('Manual ranges')}
<p class="text-[11.5px] text-muted mb-1.5">{t('Your own ranges, one per line, added to the list above. Empty by default. Formats: a single address (203.0.113.7), a range with an optional name (Bad peers:10.0.0.0-10.0.0.255) or CIDR (192.168.5.0/24).')}</p>
<textarea class="field mono text-[12px]" rows="5" placeholder={t('One range per line…')} bind:value={draft.ipFilterManual}></textarea>
<div class="text-[11.5px] mt-2 {page.filterStatus?.error ? 'text-bad' : 'text-muted'}">
  {#if page.filterStatus?.error}{page.filterStatus.error}{:else if page.filterStatus}{t('{count} ranges loaded', { count: page.filterStatus.rules })}{page.filterStatus.loadedAt ? ` · ${date(page.filterStatus.loadedAt, i18n.lang)}` : ''}{/if}
</div>
{@render group('Banned peers')}
<p class="text-[11.5px] text-muted mb-1.5">{t('Peers you banned from a torrent’s Peers tab, one address per line. They are always blocked, even when the IP filter is off. Delete a line to let that peer back in.')}</p>
<textarea aria-label={t('Banned peers')} class="field mono text-[12px]" rows="4" data-banned-peers value={(draft.torrentBannedPeers ?? []).join('\n')} oninput={(e) => (draft!.torrentBannedPeers = e.currentTarget.value.split(/[\s,;]+/).filter(Boolean))}></textarea>
