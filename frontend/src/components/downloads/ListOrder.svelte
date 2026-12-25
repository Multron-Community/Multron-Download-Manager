<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { DEFAULT_ORDER, GROUPS, SORTS } from '../../lib/downloads';
  import Icon from '../Icon.svelte';

  let open = $state(false);
  let changed = $derived(app.order.sort !== DEFAULT_ORDER.sort || app.order.reverse || app.order.group !== 'none');
</script>

<svelte:window
  onpointerdown={(e) => open && !(e.target as HTMLElement).closest('[data-list-order]') && (open = false)}
  onkeydown={(e) => e.key === 'Escape' && (open = false)}
  onblur={() => (open = false)}
/>

{#snippet choice(label: string, on: boolean, id: string, fn: () => void)}
  <button type="button" role="menuitemradio" aria-checked={on} data-order={id} class="w-full h-[28px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer hover:bg-hover {on ? 'text-accent' : ''}" onclick={fn}>
    <span class="truncate flex-1">{label}</span>{#if on}<Icon name="check" size={12} />{/if}
  </button>
{/snippet}

<div class="relative" data-list-order>
  <button class="icon-btn {changed ? '!text-accent' : ''}" title={t('Sort and group')} aria-label={t('Sort and group')} aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}><Icon name="sort" size={14} /></button>
  {#if open}
    <div role="menu" class="absolute end-0 top-[34px] z-40 w-[210px] max-h-[76vh] overflow-y-auto p-1 rounded-[10px] bg-menu border border-line shadow-2xl text-[12px]">
      <div class="px-2.5 pt-1.5 pb-1 text-[10.5px] text-dim uppercase tracking-wider">{t('Sort by')}</div>
      {#each SORTS as s (s.id)}
        {@render choice(t(s.label), app.order.sort === s.id, `sort-${s.id}`, () => app.setOrder({ sort: s.id }))}
      {/each}
      {@render choice(t('Reverse order'), app.order.reverse, 'reverse', () => app.setOrder({ reverse: !app.order.reverse }))}
      <div class="h-px bg-line my-1"></div>
      <div class="px-2.5 pt-1.5 pb-1 text-[10.5px] text-dim uppercase tracking-wider">{t('Group by')}</div>
      {#each GROUPS as g (g.id)}
        {@render choice(t(g.label), app.order.group === g.id, `group-${g.id}`, () => app.setOrder({ group: g.id }))}
      {/each}
    </div>
  {/if}
</div>
