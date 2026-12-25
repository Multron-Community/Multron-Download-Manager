<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render toggle('Keep seeding after a torrent completes', '', draft.seedAfterComplete, (v) => (draft!.seedAfterComplete = v))}
{@render row('Stop seeding at share ratio', '0 = seed until removed.')}
<input aria-label={t('Stop seeding at share ratio')} type="number" min="0" step="0.1" class="field !w-[120px] mt-1" bind:value={draft.seedRatio} />
{@render row('Stop seeding after (minutes)', '0 = no time limit.')}
<input aria-label={t('Stop seeding after (minutes)')} type="number" min="0" class="field !w-[120px] mt-1" bind:value={draft.seedTimeLimit} />
{@render row('Stop seeding after this many idle minutes', 'Counts the time since anything was last sent to a peer. 0 = no limit.')}
<input aria-label={t('Stop seeding after this many idle minutes')} type="number" min="0" class="field !w-[120px] mt-1" data-seed-inactive bind:value={draft.seedInactiveLimit} />
{@render row('Upload slots per torrent', 'How many peers each torrent uploads to at once; the fastest ones and one more in turns. 0 = unlimited.')}
<input aria-label={t('Upload slots per torrent')} type="number" min="0" class="field !w-[120px] mt-1" data-upload-slots bind:value={draft.torrentUploadSlots} />
{@render toggle('Stop only when all limits are reached', 'When off, the first limit that is reached stops seeding.', draft.seedLimitsAll, (v) => (draft!.seedLimitsAll = v))}
{@render row('When a limit is reached')}
<select aria-label={t('When a limit is reached')} class="field !w-auto min-w-[260px] max-w-full mt-1" bind:value={draft.seedLimitAction}>
  <option value="pause">{t('Pause the torrent')}</option>
  <option value="remove">{t('Remove the torrent, keep the files')}</option>
  <option value="delete">{t('Remove the torrent and its files')}</option>
</select>
{@render row('Torrent download limit (KB/s)', '0 = unlimited.')}
<input aria-label={t('Torrent download limit (KB/s)')} type="number" min="0" class="field !w-[160px] mt-1" bind:value={draft.torrentDownloadLimit} />
{@render row('Torrent upload limit (KB/s)', '0 = unlimited.')}
<input aria-label={t('Torrent upload limit (KB/s)')} type="number" min="0" class="field !w-[160px] mt-1" bind:value={draft.torrentUploadLimit} />
