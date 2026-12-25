<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';

  const draft = $derived(page.draft!);
  const own = remember('sitelimits', () => ({
    newLimit: { host: '', speedKb: 0, maxConnections: 0 }
  }));

  function addLimit() {
    if (!draft || !own.newLimit.host.trim()) return;
    draft.siteLimits = [...draft.siteLimits, { host: own.newLimit.host.trim(), speedKb: Number(own.newLimit.speedKb) || 0, maxConnections: Number(own.newLimit.maxConnections) || 0, enabled: true }];
    own.newLimit = { host: '', speedKb: 0, maxConnections: 0 };
  }
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-2">{t('Give a site its own speed limit or a maximum number of connections, for example to keep a slow host from being overloaded or to leave room for other downloads. A speed set on the download itself always wins. Subdomains are included.')}</p>
{#each draft.siteLimits as l, i (i)}
  <div class="flex flex-wrap gap-2 items-center py-1.5 border-b border-line/40">
    <input aria-label={t('Enabled')} type="checkbox" bind:checked={l.enabled} />
    <input aria-label={t('Site')} class="field !h-[30px] mono text-[12px] flex-1 min-w-[180px]" bind:value={l.host} />
    <label class="flex items-center gap-1.5 text-[11px] text-muted"><input aria-label={t('Speed limit')} type="number" min="0" class="field !h-[30px] !w-[116px] text-[12px]" bind:value={l.speedKb} />KB/s</label>
    <label class="flex items-center gap-1.5 text-[11px] text-muted"><input type="number" min="0" max="100" class="field !h-[30px] !w-[76px] text-[12px]" bind:value={l.maxConnections} />{t('conn.')}</label>
    <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => (draft!.siteLimits = draft!.siteLimits.filter((_, j) => j !== i))}><Icon name="trash" size={12} /></button>
  </div>
{:else}
  <p class="py-3 text-[12px] text-muted">{t('No site limits yet.')}</p>
{/each}
<div class="flex flex-wrap gap-2 items-center mt-3">
  <input class="field !h-[30px] {own.newLimit.host ? 'mono' : ''} text-[12px] flex-1 min-w-[min(280px,100%)]" placeholder={t('Site, for example files.example.com')} bind:value={own.newLimit.host} onkeydown={(e) => e.key === 'Enter' && addLimit()} />
  <label class="flex items-center gap-1.5 text-[11px] text-muted"><input aria-label={t('Speed limit')} type="number" min="0" class="field !h-[30px] !w-[116px] text-[12px]" bind:value={own.newLimit.speedKb} />KB/s</label>
  <label class="flex items-center gap-1.5 text-[11px] text-muted"><input type="number" min="0" max="100" class="field !h-[30px] !w-[76px] text-[12px]" bind:value={own.newLimit.maxConnections} />{t('conn.')}</label>
  <button class="btn !h-[30px]" disabled={!own.newLimit.host.trim()} onclick={addLimit}><Icon name="plus" size={12} />{t('Add site')}</button>
</div>
<p class="text-[11px] text-muted mt-2">{t('0 = no limit. The limits apply to direct downloads.')}</p>
