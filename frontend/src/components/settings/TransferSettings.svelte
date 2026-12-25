<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render row('Global download speed limit (KB/s)', '0 = unlimited (use the full line). Applies to direct and media downloads; torrents have their own limits.')}
<input aria-label={t('Global download speed limit (KB/s)')} type="number" min="0" class="field !w-[160px] mt-1" bind:value={draft.speedLimit} />
<p class="text-[11px] text-muted mt-3">{t('Slower limits for certain hours are in Speed Scheduler.')}</p>
{@render toggle('Full speed while you are away', 'When nobody has used the keyboard or mouse for a while, the global and the alternative download limits are lifted, and they come back as soon as you return. Limits set on a single download or a site stay.', draft.fullSpeedWhenAway, (v) => (draft!.fullSpeedWhenAway = v))}
{#if draft.fullSpeedWhenAway}
  {@render row('Away after (minutes)')}
  <input aria-label={t('Away after (minutes)')} type="number" min="1" max="240" class="field !w-[120px] mt-1" bind:value={draft.awayMinutes} />
{/if}
{@render toggle('Pause downloads on battery', 'When a laptop is unplugged, running and queued downloads pause, and they continue by themselves when it is plugged in again.', draft.pauseOnBattery, (v) => (draft!.pauseOnBattery = v))}
