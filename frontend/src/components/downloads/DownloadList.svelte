<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import type { CategoryFilter } from '../../types';
  import { api } from '../../lib/api';
  import { t, tc } from '../../lib/i18n.svelte';
  import { bytes } from '../../lib/format';
  import type { Group } from '../../lib/downloads';
  import DownloadItem from './DownloadItem.svelte';
  import DownloadMenu from './DownloadMenu.svelte';
  import Icon from '../Icon.svelte';
  import { VirtualList } from '../../lib/virtual.svelte';

  const virtual = new VirtualList(74, 6, 8);
  let rows = $derived(app.rows);
  let slice = $derived(virtual.slice(rows.map((r) => r.id)));
  let shown = $derived(rows.slice(slice.start, slice.end));
  let checkedSize = $derived(app.checkedItems.reduce((sum, d) => sum + (d.total ?? d.downloaded), 0));

  $effect(() => {
    virtual.forget(rows.map((r) => r.id));
    app.visibleOrder = rows.filter((r) => r.item).map((r) => r.id);
  });

  $effect(() => {
    const show = (id: string) => virtual.reveal(id);
    app.reveal = show;
    return () => {
      if (app.reveal === show) app.reveal = null;
    };
  });

  const statusLabels: Record<string, string> = { active: 'Active', queued: 'Queued', paused: 'Paused', failed: 'Failed', completed: 'Completed' };

  function groupLabel(g: Group) {
    if (g.kind === 'status') return tc('status', statusLabels[g.label] ?? g.label);
    if (g.kind === 'date') return t(g.label);
    if (g.kind === 'category') return app.categoryLabel(g.label as CategoryFilter);
    return g.label || t('Other');
  }

  async function each(fn: (id: string) => Promise<void>) {
    const ids = [...app.checked];
    await app.run(async () => {
      for (const id of ids) await fn(id).catch(() => {});
    });
  }
</script>

<main use:virtual.scroll class="[contain:size_layout] relative flex-1 p-4 overflow-y-auto flex flex-col gap-[6px] bg-bg min-h-0" data-download-list>
  {#if app.checked.length}
    <div class="sticky top-0 z-10 -mt-1 mb-1 flex flex-wrap items-center gap-2 px-3 py-2 rounded-[10px] border border-accent/40 bg-menu shadow-lg text-[12.5px]">
      <span class="font-medium">{t('{count} selected', { count: app.checked.length })}{#if checkedSize}<span class="ms-1 text-muted font-normal">· {bytes(checkedSize)}</span>{/if}</span>
      <button class="btn !h-[26px]" onclick={() => app.checkAll()}>{t('Select all')}</button>
      <div class="flex-1"></div>
      <select class="field !h-[26px] !w-auto !py-0 text-[12px]" title={t('Show the selected downloads in another category, regardless of their file type')} onchange={(e) => { const v = e.currentTarget.value; e.currentTarget.value = '#'; if (v !== '#') app.setCategory([...app.checked], v === 'auto' ? null : v); }}>
        <option value="#">{t('Category…')}</option>
        {#each app.categoryChoices() as c (c.id)}
          <option value={c.id}>{c.label}</option>
        {/each}
        <option value="auto">{t('Back to automatic')}</option>
      </select>
      <button class="btn !h-[26px]" onclick={() => each((id) => api.pause(id))}><Icon name="pause" size={12} />{t('Pause')}</button>
      <button class="btn !h-[26px]" onclick={() => each((id) => api.resume(id))}><Icon name="play" size={12} />{t('Resume')}</button>
      <button class="btn !h-[26px]" data-more-actions onclick={(e) => { const r = e.currentTarget.getBoundingClientRect(); app.openDownloadMenu(null, r.left, r.bottom + 4); }}><Icon name="list" size={12} />{t('More…')}</button>
      <button class="btn btn-danger !h-[26px]" onclick={() => app.askRemove(app.checkedItems)}><Icon name="trash" size={12} />{t('Remove')}</button>
      <button class="icon-btn !w-7 !h-7" title={t('Clear selection')} onclick={() => app.clearChecks()}><Icon name="x" size={13} /></button>
    </div>
  {/if}
  {#if app.filtered.length > 0}
    <div use:virtual.body class="flex flex-col gap-[6px] flex-shrink-0" style="padding-top: {slice.top}px; padding-bottom: {slice.bottom}px" data-shown={shown.length} data-total={rows.length}>
      {#each shown as row (row.id)}
        <div use:virtual.measure={row.id} class="flex-shrink-0" data-row={row.id}>
          {#if row.item}
            <DownloadItem item={row.item} />
          {:else if row.group}
            {@const closed = app.closedGroups.includes(row.group.id)}
            <button type="button" data-group={row.group.id} aria-expanded={!closed} class="w-full h-[28px] px-1 flex items-center gap-2 text-start text-[12px] cursor-pointer text-muted hover:text-white" onclick={() => app.toggleGroup(row.group!.id)}>
              <Icon name={closed ? 'chevron' : 'chevronDown'} size={12} />
              <span class="font-semibold truncate">{groupLabel(row.group)}</span>
              <span class="text-dim whitespace-nowrap">{row.group.count}{#if row.group.size} · {bytes(row.group.size)}{/if}</span>
              <span class="flex-1 h-px bg-line"></span>
            </button>
          {/if}
        </div>
      {/each}
    </div>
  {:else if app.search && app.downloads.length}
    <div class="flex-1 flex flex-col items-center justify-center min-h-[200px] text-center text-[12.5px] text-muted" data-nothing-found>
      <Icon name="search" size={24} class="mb-3 opacity-60" />
      {t('Nothing matches “{text}”.', { text: app.search.trim() })}
      <button type="button" class="btn mt-3" onclick={() => (app.search = '')}>{t('Clear')}</button>
    </div>
  {:else}
    <div class="flex-1 flex flex-col items-center justify-center min-h-[300px] text-center p-8 border border-dashed border-line/70 rounded-[12px] bg-subtle/20">
      <div class="float-soft w-14 h-14 rounded-full flex items-center justify-center mb-4">
        <Icon name="down" size={26} stroke={1.6} />
      </div>
      <h3 class="text-[15px] font-semibold mb-1.5">{t('No downloads yet')}</h3>
      <p class="text-[12.5px] text-muted max-w-sm mb-5 leading-relaxed">
        {t('Paste a link, drop a .torrent file or send downloads from your browser with the Multron Download Manager extension.')}
      </p>
      <button type="button" onclick={() => app.openAdd()} class="btn btn-primary">{t('Add download')}</button>
    </div>
  {/if}
</main>
<DownloadMenu />
