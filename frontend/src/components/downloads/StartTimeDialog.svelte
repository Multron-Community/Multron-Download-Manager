<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import Icon from '../Icon.svelte';

  const two = (n: number) => String(n).padStart(2, '0');
  const local = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
  const at = (days: number, hour: number) => {
    const n = new Date();
    return new Date(n.getFullYear(), n.getMonth(), n.getDate() + days, hour);
  };

  let value = $state('');
  let ids = $derived(app.startTimeFor);
  let had = $derived(app.downloads.some((d) => ids?.includes(d.id) && d.startAt));
  let good = $derived(!!value && new Date(value).getTime() > Date.now());

  $effect(() => {
    if (!ids) return;
    const first = app.downloads.find((d) => ids!.includes(d.id));
    value = local(first?.startAt ? new Date(first.startAt) : new Date(Date.now() + 3600_000));
  });

  function save(when: number | null) {
    const chosen = ids;
    app.startTimeFor = null;
    if (chosen) app.run(() => api.setStartTime(chosen, when));
  }
</script>

{#if ids}
  <div use:dialog={() => (app.startTimeFor = null)} class="fixed inset-0 z-[80] bg-black/50 flex items-center justify-center p-6" role="presentation" onclick={(e) => e.target === e.currentTarget && (app.startTimeFor = null)}>
    <div class="w-full max-w-[400px] bg-menu border border-line rounded-[14px] shadow-2xl p-5" role="dialog" aria-modal="true" aria-label={t('Start at a set time')} data-start-time>
    <form class="space-y-4" onsubmit={(e) => { e.preventDefault(); if (good) save(new Date(value).getTime()); }}>
      <h3 class="text-[14px] font-semibold flex items-center gap-2"><Icon name="clock" size={15} class="text-accent" />{t('Start at a set time')}</h3>
      <p class="text-[12px] text-muted leading-snug">{t('The download waits until then and starts by itself. The app must be running.')}</p>
      <div class="flex gap-1.5 flex-wrap">
        <button type="button" class="btn !h-[28px] !text-[11.5px]" data-quick="hour" onclick={() => (value = local(new Date(Date.now() + 3600_000)))}>{t('In one hour')}</button>
        <button type="button" class="btn !h-[28px] !text-[11.5px]" data-quick="night" onclick={() => (value = local(at(new Date().getHours() < 2 ? 0 : 1, 2)))}>{t('Tonight at 02:00')}</button>
        <button type="button" class="btn !h-[28px] !text-[11.5px]" data-quick="morning" onclick={() => (value = local(at(1, 8)))}>{t('Tomorrow at 08:00')}</button>
      </div>
      <input type="datetime-local" class="field" min={local(new Date())} bind:value aria-label={t('Start at')} data-start-at />
      <div class="flex justify-end gap-2 flex-wrap">
        {#if had}<button type="button" class="btn me-auto" data-clear-start onclick={() => save(null)}>{t('Remove the start time')}</button>{/if}
        <button type="button" class="btn" onclick={() => (app.startTimeFor = null)}>{t('Cancel')}</button>
        <button class="btn btn-primary" disabled={!good}>{t('Save')}</button>
      </div>
    </form>
    </div>
  </div>
{/if}
