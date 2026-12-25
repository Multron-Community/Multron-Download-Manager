<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render row('Maximum active downloading torrents', 'The rest wait in the queue and start in order. 0 = no limit.')}
<div class="flex items-center gap-2 mt-1">
  <input aria-label={t('Maximum active downloading torrents')} type="number" min="0" max="200" class="field !w-[120px]" bind:value={draft.torrentMaxActiveDownloads} />
  <button type="button" class="btn !h-[30px] {Number(draft.torrentMaxActiveDownloads) === 1 ? 'text-accent border-accent/50' : ''}" onclick={() => (draft!.torrentMaxActiveDownloads = 1)}>{t('One at a time')}</button>
</div>
<p class="text-[11px] text-muted mt-1">{t('With one at a time, torrents download one after another in the order of the list.')}</p>
{@render row('Maximum active seeding torrents', '0 = no limit.')}
<input aria-label={t('Maximum active seeding torrents')} type="number" min="0" max="500" class="field !w-[120px] mt-1" bind:value={draft.torrentMaxActiveSeeds} />
{@render row('Maximum active torrents in total', '0 = no limit.')}
<input aria-label={t('Maximum active torrents in total')} type="number" min="0" max="1000" class="field !w-[120px] mt-1" data-max-active bind:value={draft.torrentMaxActive} />
{@render toggle('Do not count slow torrents', 'A torrent that stays below both speeds for this long no longer takes a place in the queue, so another one can start.', draft.torrentIgnoreSlow, (v) => (draft!.torrentIgnoreSlow = v))}
<div class="ps-[42px] flex flex-wrap gap-x-4 gap-y-2 {draft.torrentIgnoreSlow ? '' : 'opacity-45 pointer-events-none'}" data-slow>
  <label class="flex flex-col gap-1 text-[11.5px] text-muted">{t('Download below (KB/s)')}<input type="number" min="0" class="field !w-[120px]" bind:value={draft.torrentSlowDown} /></label>
  <label class="flex flex-col gap-1 text-[11.5px] text-muted">{t('Upload below (KB/s)')}<input type="number" min="0" class="field !w-[120px]" bind:value={draft.torrentSlowUp} /></label>
  <label class="flex flex-col gap-1 text-[11.5px] text-muted">{t('For at least (seconds)')}<input type="number" min="10" class="field !w-[120px]" bind:value={draft.torrentSlowSecs} /></label>
</div>
{@render row('Torrents checked at the same time', 'More at once is only faster on SSDs.')}
<input aria-label={t('Torrents checked at the same time')} type="number" min="1" max="50" class="field !w-[120px] mt-1" bind:value={draft.torrentMaxChecking} />
<p class="text-[11px] text-muted mt-3">{t('Reorder queued torrents with the arrows on each download. Paused torrents do not count.')}</p>
