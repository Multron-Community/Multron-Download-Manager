<script lang="ts">
  import { unique } from '../../lib/patch';
  import { edges } from '../../lib/edges';
  import { VirtualList } from '../../lib/virtual.svelte';
  import { failureText } from '../../lib/failure-text';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t, i18n } from '../../lib/i18n.svelte';
  import { bytes, date, duration, speed } from '../../lib/format';
  import { tagStyle } from '../../lib/tags';
  import { place } from '../../lib/place';
  import { stateText } from '../../lib/state-text';
  import {
    COLUMNS,
    fitColumns,
    parseSort,
    progressOf,
    ratioText,
    shownColumns,
    sortTorrents,
    torrentState,
    trackerHosts,
    totalSizeOf,
    popularity,
    ratioLimitOf,
    downloadPathOf,
    autoManaged,
    type TorrentContext,
    type ColumnId,
    type TorrentState
  } from '../../lib/torrents';
  import type { CategoryFilter, Download } from '../../types';
  import Icon from '../Icon.svelte';
  import MagnetCatch from './MagnetCatch.svelte';
  import RowMarks from './RowMarks.svelte';

  const byId = new Map(COLUMNS.map((c) => [c.id, c]));
  const MIN_WIDTH = 36;
  const ARROW = 14;

  let saved = $derived(app.settings?.torrentColumns ?? []);
  let widths = $state<Record<string, number>>({});
  $effect(() => {
    if (sent.has(JSON.stringify(saved))) return;
    const next: Record<string, number> = {};
    for (const entry of saved) {
      const [id, w] = entry.split(':');
      const n = Number(w);
      if (byId.has(id as ColumnId) && n >= MIN_WIDTH) next[id] = Math.min(1200, Math.round(n));
    }
    widths = next;
  });
  let localColumns = $state<ColumnId[] | null>(null);
  const sent = new Set<string>();
  $effect(() => {
    const now = JSON.stringify(saved);
    if (!sent.has(now)) localColumns = null;
    else if (now === [...sent].pop()) sent.clear();
  });
  let columns = $derived(localColumns ?? shownColumns(saved.map((s) => s.split(':')[0])));
  const pen = document.createElement('canvas').getContext('2d');
  let titleRoom = $derived.by(() => {
    if (pen) pen.font = `500 11.5px ${getComputedStyle(document.body).fontFamily}`;
    return new Map(COLUMNS.map((c) => [c.id, pen ? Math.min(200, Math.ceil(pen.measureText(t(c.label)).width) + 18) : 0]));
  });
  let room = $state(0);
  let sort = $derived(parseSort(app.settings?.torrentSort));
  let fitted = $derived.by(() => {
    const wanted = columns.map((id) => {
      const { width, least = width } = byId.get(id)!;
      const title = (titleRoom.get(id) ?? 0) + (sort.col === id ? ARROW : 0);
      return { width: widths[id] ?? Math.max(width, title), least: Math.max(least, title), fixed: id in widths, last: id === 'name' };
    });
    const sizes = fitColumns(wanted, room);
    return new Map(columns.map((id, i) => [id, sizes[i]]));
  });
  const widthOf = (id: ColumnId) => fitted.get(id) ?? byId.get(id)!.width;
  let ctx = $derived<TorrentContext>({ seedRatio: app.settings?.seedRatio ?? 0, incompleteDir: app.settings?.torrentIncompleteDir ?? '', autoManage: app.settings?.torrentAutoManage ?? false });
  let rows = $derived(sortTorrents(app.torrentsFiltered, sort.col, sort.desc, (d) => app.categoryLabel(app.categoryOf(d)), ctx));
  let head = $state<HTMLElement>();
  const virtual = new VirtualList(27, 0, 12, () => head?.offsetHeight ?? 0);
  let ids = $derived(rows.map((d) => d.id));
  let slice = $derived(virtual.slice(ids));
  let shown = $derived(rows.slice(slice.start, slice.end));

  $effect(() => {
    virtual.forget(app.downloads.map((d) => d.id));
  });
  $effect(() => {
    app.visibleOrder = ids;
  });
  $effect(() => {
    const show = (id: string) => virtual.reveal(id);
    app.reveal = show;
    return () => {
      if (app.reveal === show) app.reveal = null;
    };
  });

  function saveColumns(list: ColumnId[], w: Record<string, number> = widths) {
    if (!app.settings) return;
    const value = list.map((id) => (w[id] ? `${id}:${w[id]}` : id));
    sent.add(JSON.stringify(value));
    localColumns = list;
    app.saveSettings({ ...app.settings, torrentColumns: value });
  }

  function sortBy(col: ColumnId) {
    if (!app.settings || resizing) return;
    const desc = sort.col === col ? !sort.desc : col !== 'name' && col !== 'queue' && col !== 'category' && col !== 'path' && col !== 'tracker';
    app.saveSettings({ ...app.settings, torrentSort: `${col}:${desc ? 'desc' : 'asc'}` });
  }

  function toggleColumn(id: ColumnId) {
    if (id === 'name') return;
    const list = columns.includes(id) ? columns.filter((c) => c !== id) : [...columns, id].sort((a, b) => COLUMNS.findIndex((c) => c.id === a) - COLUMNS.findIndex((c) => c.id === b));
    saveColumns(list);
  }

  let resizing: { id: ColumnId; x: number; w: number } | null = null;
  function startResize(e: PointerEvent, id: ColumnId) {
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    resizing = { id, x: e.clientX, w: widthOf(id) };
    widths = Object.fromEntries(fitted);
  }
  function moveResize(e: PointerEvent) {
    if (!resizing) return;
    const dir = document.documentElement.dir === 'rtl' ? -1 : 1;
    widths = { ...widths, [resizing.id]: Math.max(MIN_WIDTH, Math.min(1200, Math.round(resizing.w + (e.clientX - resizing.x) * dir))) };
  }
  function endResize() {
    if (!resizing) return;
    const changed = widths[resizing.id] !== resizing.w;
    setTimeout(() => (resizing = null), 0);
    if (changed) saveColumns(columns);
  }

  let targets = $derived(app.checkedItems.length ? app.checkedItems : app.selected?.kind === 'torrent' ? [app.selected] : []);

  async function each(items: Download[], fn: (d: Download) => Promise<unknown>) {
    await app.run(async () => {
      for (const d of items) await fn(d).catch(() => {});
    });
  }

  const running = (d: Download) => d.status === 'active' || d.status === 'queued' || (d.status === 'completed' && d.seeding);
  const resumeAll = (items: Download[]) => each(items.filter((d) => !running(d)), (d) => api.resume(d.id));
  const pauseAll = (items: Download[]) => each(items.filter(running), (d) => api.pause(d.id));

  function magnetOf(d: Download) {
    const hash = d.torrent?.infoHash;
    if (!hash) return d.torrent?.source.startsWith('magnet:') ? d.torrent.source : '';
    const tr = (d.torrent?.trackers ?? []).map((x) => '&tr=' + encodeURIComponent(x)).join('');
    return `magnet:?xt=urn:btih:${hash}&dn=${encodeURIComponent(d.name)}${tr}`;
  }

  const copy = (text: string) => app.copy(text);

  async function exportTorrent(d: Download) {
    const dest = await saveDialog({ defaultPath: `${d.name}.torrent`, filters: [{ name: 'Torrent', extensions: ['torrent'] }] });
    if (dest) await app.run(() => api.torrentExport(d.id, dest), 'Torrent file saved');
  }

  function openTab(d: Download, tab: string) {
    app.checked = [];
    app.selectedId = d.id;
    app.torrentTab = tab;
  }

  let hovered = $state<string | null>(null);
  const canScan = (d: Download) => d.status === 'completed' && app.settings?.cloudScanButton !== false && d.cloudState !== 'scanning';
  const canCheck = (d: Download) => d.status === 'completed' && !d.quarantined && app.settings?.virustotalButton !== false;
  const scanAll = (items: Download[]) => {
    if (items.length === 1 || !app.settings?.cloudScanAccepted) return app.scanInCloud(items[0]);
    return each(items.filter(canScan), (d) => api.cloudScan(d.id));
  };

  let menu = $state<{ x: number; y: number; sub: string | null } | null>(null);
  let headerMenu = $state<{ x: number; y: number } | null>(null);

  function rowMenu(e: MouseEvent, d: Download) {
    e.preventDefault();
    if (!app.checked.includes(d.id)) {
      app.checked = [];
      app.selectedId = d.id;
    }
    menu = { x: e.clientX, y: e.clientY, sub: null };
  }

  function columnsMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    headerMenu = { x: e.clientX, y: e.clientY };
  }

  function run(fn: () => unknown) {
    menu = null;
    fn();
  }

  function click(e: MouseEvent, d: Download) {
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      app.pick(d.id, e);
      return;
    }
    app.checked = [];
    app.checkAnchor = d.id;
    app.selectedId = d.id;
  }

  function dblclick(d: Download) {
    if (running(d)) app.run(() => api.pause(d.id));
    else app.run(() => api.resume(d.id));
  }

  let body = $state<HTMLElement>();
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      menu = null;
      headerMenu = null;
    }
  }

  const STATE_TONE: Record<TorrentState, string> = {
    metadata: 'text-muted',
    checking: 'text-warn',
    downloading: 'text-accent',
    stalledDown: 'text-muted',
    seeding: 'text-seed',
    stalledUp: 'text-muted',
    queued: 'text-muted',
    stopped: 'text-muted',
    finished: 'text-ok',
    missing: 'text-warn',
    errored: 'text-bad'
  };
  const STATE_ICON: Record<TorrentState, string> = {
    metadata: 'magnet',
    checking: 'refresh',
    downloading: 'down',
    stalledDown: 'hourglass',
    seeding: 'seed',
    stalledUp: 'hourglass',
    queued: 'clock',
    stopped: 'pause',
    finished: 'check',
    missing: 'alert',
    errored: 'brokenArrow'
  };

  let tableWidth = $derived(columns.reduce((a, id) => a + widthOf(id), 0));
  let totals = $derived.by(() => {
    let down = 0;
    let up = 0;
    let size = 0;
    for (const d of rows) {
      down += d.speed;
      up += d.uploadSpeed;
      size += d.total ?? 0;
    }
    return { down, up, size };
  });
</script>

<svelte:window
  onkeydown={onKey}
  onpointerdown={(e) => {
    const el = e.target as HTMLElement;
    if (menu && !el.closest('.torrent-menu')) menu = null;
    if (headerMenu && !el.closest('.columns-menu')) headerMenu = null;
  }}
  onblur={() => {
    menu = null;
    headerMenu = null;
  }}
/>

{#snippet menuItem(icon: string, label: string, fn: () => unknown, danger: boolean = false, disabled: boolean = false)}
  <button type="button" role="menuitem" {disabled} class="w-full h-[30px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer disabled:opacity-40 disabled:cursor-default {danger ? 'hover:bg-bad/15 hover:text-bad' : 'hover:bg-hover'}" onclick={() => run(fn)}><Icon name={icon} size={13} /><span class="truncate">{label}</span></button>
{/snippet}

{#snippet subItem(icon: string, label: string, id: string)}
  <button type="button" role="menuitem" aria-expanded={menu?.sub === id} class="w-full h-[30px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer hover:bg-hover {menu?.sub === id ? 'bg-hover' : ''}" onclick={() => menu && (menu.sub = menu.sub === id ? null : id)}><Icon name={icon} size={13} /><span class="truncate flex-1">{label}</span><Icon name={menu?.sub === id ? 'chevronDown' : 'chevron'} size={11} /></button>
{/snippet}

{#snippet cell(d: Download, id: ColumnId)}
  {@const st = torrentState(d)}
  {#if id === 'queue'}
    <span class="text-dim">{d.queuePos ?? '*'}</span>
  {:else if id === 'name'}
    <span class="flex items-center gap-2 min-w-0" title={d.name}><MagnetCatch item={d} compact tone={STATE_TONE[st]} /><span class="truncate" data-private>{d.name}</span><RowMarks item={d} /></span>
  {:else if id === 'size'}
    {bytes(d.total)}
  {:else if id === 'progress'}
    {@const p = progressOf(d)}
    <div class="relative h-[16px] rounded-[4px] bg-line overflow-hidden">
      <div class="absolute inset-y-0 start-0 {st === 'errored' ? 'bg-bad/70' : st === 'seeding' || st === 'stalledUp' || st === 'finished' ? 'bg-seed/80' : 'bg-accent/85'}" style="width: {(p * 100).toFixed(2)}%"></div>
      <span class="relative z-[1] block text-center text-[10.5px] leading-[16px] font-medium tabular-nums text-white mix-blend-normal">{(p * 100).toFixed(1)}%</span>
    </div>
  {:else if id === 'status'}
    <span class="flex items-center gap-1.5 {STATE_TONE[st]}" title={d.error ? failureText(d.error) : ''}><Icon name={STATE_ICON[st]} size={12} />{d.torrent?.forced ? '[F] ' : ''}{stateText(st)}</span>
  {:else if id === 'seeds'}
    <span class="tabular-nums">{d.seeds ?? 0}</span>
  {:else if id === 'peers'}
    <span class="tabular-nums" title={t('Peers')}>{Math.max(0, d.peers - (d.seeds ?? 0))}{d.knownPeers ? ` (${d.knownPeers})` : ''}</span>
  {:else if id === 'down'}
    <span class="tabular-nums {d.speed > 0 ? 'text-accent' : 'text-dim'}">{d.speed > 0 ? speed(d.speed) : ''}</span>
  {:else if id === 'up'}
    <span class="tabular-nums {d.uploadSpeed > 0 ? 'text-seed' : 'text-dim'}">{d.uploadSpeed > 0 ? speed(d.uploadSpeed) : ''}</span>
  {:else if id === 'eta'}
    <span class="tabular-nums">{d.eta !== null && d.speed > 0 ? duration(d.eta) : '∞'}</span>
  {:else if id === 'ratio'}
    <span class="tabular-nums">{ratioText(d)}</span>
  {:else if id === 'category'}
    <span title={app.categoryLabel(app.categoryOf(d))}>{app.categoryLabel(app.categoryOf(d))}</span>
  {:else if id === 'tags'}
    <span class="flex items-center gap-1 min-w-0">
      {#each unique(d.tags ?? []) as tag (tag)}<span class="px-1.5 rounded-full border text-[10.5px] truncate" title={tag} style={tagStyle(tag)}>{tag}</span>{/each}
    </span>
  {:else if id === 'added'}
    {date(d.createdAt, i18n.lang)}
  {:else if id === 'completed'}
    {d.completedAt ? date(d.completedAt, i18n.lang) : ''}
  {:else if id === 'tracker'}
    <span title={trackerHosts(d).join('\n')}>{trackerHosts(d)[0] ?? ''}</span>
  {:else if id === 'downloaded'}
    <span class="tabular-nums">{bytes(d.downloaded)}</span>
  {:else if id === 'uploaded'}
    <span class="tabular-nums">{bytes(d.torrent?.uploaded ?? 0)}</span>
  {:else if id === 'remaining'}
    <span class="tabular-nums">{d.total === null ? '' : bytes(Math.max(0, d.total - d.downloaded))}</span>
  {:else if id === 'limit'}
    <span class="tabular-nums text-dim">{d.speedLimit > 0 ? speed(d.speedLimit * 1024) : '∞'} / {d.torrent?.uploadLimit ? speed(d.torrent.uploadLimit * 1024) : '∞'}</span>
  {:else if id === 'path'}
    <span title={d.dir}>{d.dir}</span>
  {:else if id === 'hash'}
    <span class="mono text-[11px]" title={d.torrent?.infoHash ?? ''}>{d.torrent?.infoHash ?? ''}</span>
  {:else if id === 'totalSize'}
    <span class="tabular-nums">{bytes(totalSizeOf(d))}</span>
  {:else if id === 'popularity'}
    {@const pop = popularity(d)}
    <span class="tabular-nums">{Number.isFinite(pop) ? pop.toFixed(2) : '∞'}</span>
  {:else if id === 'sessionDown'}
    <span class="tabular-nums">{bytes(d.sessionDown ?? 0)}</span>
  {:else if id === 'sessionUp'}
    <span class="tabular-nums">{bytes(d.sessionUp ?? 0)}</span>
  {:else if id === 'timeActive'}
    {@const active = Math.floor((d.torrent?.activeMs ?? 0) / 1000)}
    {@const seeding = Math.floor((d.torrent?.seedMs ?? 0) / 1000)}
    <span class="tabular-nums" title={seeding > 0 ? t('Seeded for {time}', { time: duration(seeding) }) : ''}>{active > 0 ? duration(active) : ''}{seeding > 0 ? ` (${duration(seeding)})` : ''}</span>
  {:else if id === 'ratioLimit'}
    {@const lim = ratioLimitOf(d, ctx)}
    <span class="tabular-nums">{lim > 0 ? lim.toFixed(2) : '∞'}</span>
  {:else if id === 'seenComplete'}
    {d.torrent?.seenComplete ? date(d.torrent.seenComplete, i18n.lang) : ''}
  {:else if id === 'lastActivity'}
    {d.torrent?.lastActive ? date(d.torrent.lastActive, i18n.lang) : ''}
  {:else if id === 'availability'}
    <span class="tabular-nums">{d.availability !== null && d.availability !== undefined ? d.availability.toFixed(3) : ''}</span>
  {:else if id === 'downloadPath'}
    {@const dp = downloadPathOf(d, ctx)}
    <span title={dp}>{dp}</span>
  {:else if id === 'private'}
    {d.torrent?.private ? t('Yes') : t('No')}
  {:else if id === 'createdOn'}
    {d.torrent?.createdOn ? date(d.torrent.createdOn * 1000, i18n.lang) : ''}
  {:else if id === 'superSeed'}
    {d.torrent?.superSeed ? t('Yes') : t('No')}
  {:else if id === 'management'}
    {autoManaged(d, ctx) ? t('Automatic') : t('Manual')}
  {:else if id === 'reannounce'}
    <span class="tabular-nums">{d.reannounceAt ? duration(Math.max(0, Math.round((d.reannounceAt - Date.now()) / 1000))) : ''}</span>
  {:else if id === 'hashV2'}
    <span class="mono text-[11px]">{d.torrent?.infoHashV2 ?? ''}</span>
  {/if}
{/snippet}

{#snippet tool(icon: string, label: string, name: string, fn: () => unknown, danger: boolean = false, disabled: boolean = false)}
  <button type="button" class="icon-btn {danger ? 'hover:!text-bad' : ''}" data-tool={name} title={label} aria-label={label} {disabled} onclick={(e) => { e.stopPropagation(); fn(); }} ondblclick={(e) => e.stopPropagation()}><Icon name={icon} size={13} class={icon === 'refresh' ? 'animate-spin' : ''} /></button>
{/snippet}

<div class="torrent-view flex-1 flex flex-col min-h-0 min-w-0 bg-bg" data-torrent-view>
  <div class="flex items-center gap-1 px-3 h-[42px] border-b border-line flex-shrink-0">
    <button class="btn !h-[28px]" onclick={() => app.openAdd({ url: '', kind: 'torrent' })}><Icon name="plus" size={12} />{t('Add')}</button>
    <div class="w-px h-5 bg-line mx-1"></div>
    <button class="icon-btn" title={t('Resume')} aria-label={t('Resume')} disabled={!targets.length} onclick={() => resumeAll(targets)}><Icon name="play" size={14} /></button>
    <button class="icon-btn" title={t('Pause')} aria-label={t('Pause')} disabled={!targets.length} onclick={() => pauseAll(targets)}><Icon name="pause" size={14} /></button>
    <button class="icon-btn hover:!text-bad" title={t('Remove')} aria-label={t('Remove')} disabled={!targets.length} onclick={() => app.askRemove(targets)}><Icon name="trash" size={14} /></button>
    <div class="w-px h-5 bg-line mx-1"></div>
    <button class="icon-btn" title={t('Move up in the queue')} aria-label={t('Move up in the queue')} disabled={targets.length !== 1} onclick={() => app.run(() => api.moveInQueue(targets[0].id, 'up'))}><Icon name="chevronUp" size={14} /></button>
    <button class="icon-btn" title={t('Move down in the queue')} aria-label={t('Move down in the queue')} disabled={targets.length !== 1} onclick={() => app.run(() => api.moveInQueue(targets[0].id, 'down'))}><Icon name="chevronDown" size={14} /></button>
    <div class="w-px h-5 bg-line mx-1"></div>
    <button class="icon-btn" title={t('Force recheck')} aria-label={t('Force recheck')} disabled={!targets.length} onclick={() => each(targets, (d) => api.torrentRecheck(d.id))}><Icon name="refresh" size={14} /></button>
    <button class="icon-btn" title={t('Ask the trackers again')} aria-label={t('Ask the trackers again')} disabled={!targets.length} onclick={() => each(targets, (d) => api.torrentAskAgain(d.id))}><Icon name="globe" size={14} /></button>
    <button class="icon-btn" title={t('Show in folder')} aria-label={t('Show in folder')} disabled={targets.length !== 1} onclick={() => app.run(() => api.showInFolder(targets[0].id))}><Icon name="folderOpen" size={14} /></button>
    {#if app.settings?.cloudScanButton !== false}
      <button class="icon-btn" title={t('Scan for malware with Multron Cloud')} aria-label={t('Scan for malware with Multron Cloud')} data-scan-selected disabled={!targets.some(canScan)} onclick={() => scanAll(targets)}><Icon name="scan" size={14} /></button>
    {/if}
    {#if app.settings?.virustotalButton !== false}
      <button class="icon-btn" title={t('Check this file on VirusTotal')} aria-label={t('Check this file on VirusTotal')} disabled={targets.length !== 1 || !canCheck(targets[0]) || app.vtBusy !== null} onclick={() => app.virusTotal(targets[0])}><Icon name="virus" size={14} /></button>
    {/if}
    <div class="flex-1"></div>
    <span class="text-[11px] text-dim tabular-nums me-2 hidden lg:inline">{rows.length} · {bytes(totals.size)}</span>
    <button class="icon-btn" title={t('Columns')} aria-label={t('Columns')} onclick={columnsMenu}><Icon name="list" size={14} /></button>
  </div>

  {#if app.checked.length > 1}
    <div class="flex items-center gap-2 px-3 py-1.5 border-b border-accent/40 bg-menu text-[12px]">
      <span class="font-medium">{t('{count} selected', { count: app.checked.length })}</span>
      <div class="flex-1"></div>
      <select aria-label={t('Category')} class="field !h-[26px] !w-auto !py-0 text-[12px]" onchange={(e) => { const v = e.currentTarget.value; e.currentTarget.value = '#'; if (v !== '#') app.setCategory([...app.checked], v === 'auto' ? null : v); }}>
        <option value="#">{t('Category…')}</option>
        {#each app.categoryChoices() as c (c.id)}<option value={c.id}>{c.label}</option>{/each}
        <option value="auto">{t('Back to automatic')}</option>
      </select>
      <button class="icon-btn !w-7 !h-7" title={t('Clear selection')} aria-label={t('Clear selection')} onclick={() => app.clearChecks()}><Icon name="x" size={13} /></button>
    </div>
  {/if}

  <div class="flex-1 overflow-auto min-h-0" bind:this={body} bind:clientWidth={room} use:virtual.scroll use:edges>
    {#if rows.length}
      <table class="grid-table torrent-table" style="table-layout: fixed; width: {tableWidth}px; min-width: 100%">
        <colgroup>
          {#each columns as id (id)}<col style="width: {widthOf(id)}px" />{/each}
          <col style="width: 0" />
        </colgroup>
        <thead bind:this={head}>
          <tr oncontextmenu={columnsMenu}>
            {#each columns as id (id)}
              {@const c = byId.get(id)!}
              <th class="relative select-none cursor-pointer hover:text-white {c.align === 'end' ? '!text-end' : ''}" onclick={() => sortBy(id)} aria-sort={sort.col === id ? (sort.desc ? 'descending' : 'ascending') : 'none'}>
                <span class="inline-flex items-center gap-1 max-w-full truncate" title={t(c.label)}>{id === 'eta' || id === 'queue' ? c.label : t(c.label)}{#if sort.col === id}<Icon name={sort.desc ? 'chevronDown' : 'chevronUp'} size={10} />{/if}</span>
                <span
                  role="separator"
                  aria-orientation="vertical"
                  class="absolute top-0 end-0 h-full w-[6px] cursor-col-resize hover:bg-accent/40 touch-none"
                  onpointerdown={(e) => startResize(e, id)}
                  onpointermove={moveResize}
                  onpointerup={endResize}
                  onpointercancel={endResize}
                ></span>
              </th>
            {/each}
            <th class="!p-0" aria-hidden="true" data-tools-head></th>
          </tr>
        </thead>
        <tbody use:virtual.body data-shown={shown.length} data-total={rows.length} onpointerleave={() => (hovered = null)}>
          {#if slice.start % 2 === 0}<tr class="virtual-gap" aria-hidden="true"><td colspan={columns.length + 1}></td></tr>{/if}
          <tr class="virtual-gap" aria-hidden="true"><td colspan={columns.length + 1} style="height: {slice.top}px"></td></tr>
          {#each shown as d (d.id)}
            {@const on = app.selectedId === d.id || app.checked.includes(d.id)}
            <tr
              use:virtual.measure={d.id}
              data-id={d.id}
              class="cursor-default {on ? '!bg-accent/17' : ''}"
              aria-selected={on}
              onpointerenter={() => (hovered = d.id)}
              onclick={(e) => click(e, d)}
              ondblclick={() => dblclick(d)}
              oncontextmenu={(e) => rowMenu(e, d)}
            >
              {#each columns as id (id)}
                <td class={byId.get(id)!.align === 'end' ? 'text-end' : ''}>{@render cell(d, id)}</td>
              {/each}
              <td class="row-tools">
                {#if hovered === d.id}
                  <div class="row-tools-box" data-row-tools>
                    {#if running(d)}{@render tool('pause', t('Pause'), 'pause', () => pauseAll([d]))}{:else}{@render tool('play', t('Resume'), 'resume', () => resumeAll([d]))}{/if}
                    {@render tool('folderOpen', t('Show in folder'), 'folder', () => app.run(() => api.showInFolder(d.id)))}
                    {@render tool('folder', t('Move…'), 'move', () => app.moveTo([d]))}
                    {@render tool('edit', t('Rename…'), 'rename', () => app.askRename(d))}
                    {#if canScan(d)}{@render tool('scan', d.cloudState ? t('Scan again') : t('Scan for malware'), 'scan', () => app.scanInCloud(d))}{/if}
                    {#if canCheck(d)}{@render tool(app.vtBusy === d.id ? 'refresh' : 'virus', t('Check this file on VirusTotal'), 'virustotal', () => app.virusTotal(d), false, app.vtBusy !== null)}{/if}
                    {@render tool('trash', t('Remove'), 'remove', () => app.askRemove([d]), true)}
                  </div>
                {/if}
              </td>
            </tr>
          {/each}
          <tr class="virtual-gap" aria-hidden="true"><td colspan={columns.length + 1} style="height: {slice.bottom}px"></td></tr>
        </tbody>
      </table>
    {:else}
      <div class="h-full flex flex-col items-center justify-center text-center p-8">
        <div class="float-soft w-14 h-14 rounded-full flex items-center justify-center mb-4"><Icon name="magnet" size={26} stroke={1.6} /></div>
        <h3 class="text-[15px] font-semibold mb-1.5">{t('No torrents here')}</h3>
        <p class="text-[12.5px] text-muted max-w-sm mb-5 leading-relaxed">{t('Add a torrent file or a magnet link, or drop a .torrent file here.')}</p>
        <button type="button" class="btn btn-primary" onclick={() => app.openAdd({ url: '', kind: 'torrent' })}><Icon name="plus" size={12} />{t('Add')}</button>
      </div>
    {/if}
  </div>
  <div class="h-[24px] px-3 flex items-center gap-4 border-t border-line text-[11px] text-muted flex-shrink-0 tabular-nums">
    <span class="flex items-center gap-1 text-accent"><Icon name="down" size={11} />{speed(totals.down)}</span>
    <span class="flex items-center gap-1 text-seed"><Icon name="up" size={11} />{speed(totals.up)}</span>
    {#if app.stats.torrent?.dhtNodes != null}<span>DHT: {app.stats.torrent.dhtNodes}</span>{/if}
    {#if app.stats.torrent?.listenPort}<span>{t('Port')}: {app.stats.torrent.listenPort}</span>{/if}
  </div>
</div>

{#if headerMenu}
  <div use:place={headerMenu} class="columns-menu fixed z-[70] w-max min-w-[220px] max-w-[min(380px,calc(100vw-16px))] max-h-[calc(100vh-16px)] overflow-y-auto bg-menu border border-line rounded-[10px] shadow-2xl p-1 text-[12px]" role="menu">
    {#each COLUMNS as c (c.id)}
      <label class="h-[28px] px-2.5 rounded-[7px] flex items-center gap-2 cursor-pointer hover:bg-hover {c.id === 'name' ? 'opacity-50 cursor-default' : ''}">
        <input type="checkbox" checked={columns.includes(c.id)} disabled={c.id === 'name'} onchange={() => toggleColumn(c.id)} />
        <span class="truncate">{c.id === 'eta' || c.id === 'queue' ? c.label : t(c.label)}</span>
      </label>
    {/each}
    <div class="my-1 h-px bg-line"></div>
    <button type="button" class="w-full h-[28px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer hover:bg-hover" onclick={() => { headerMenu = null; if (app.settings) app.saveSettings({ ...app.settings, torrentColumns: [] }); }}><Icon name="refresh" size={12} />{t('Reset columns')}</button>
  </div>
{/if}

{#if menu && targets.length}
  {@const one = targets.length === 1 ? targets[0] : null}
  <div use:place={menu} class="torrent-menu fixed z-[70] w-max min-w-[240px] max-w-[min(380px,calc(100vw-16px))] max-h-[calc(100vh-16px)] overflow-y-auto bg-menu border border-line rounded-[10px] shadow-2xl p-1 text-[12px]" role="menu">
    {@render menuItem('play', t('Resume'), () => resumeAll(targets), false, !targets.some((d) => !running(d)))}
    {@render menuItem('pause', t('Pause'), () => pauseAll(targets), false, !targets.some(running))}
    {#if targets.some((d) => d.completedAt === null)}
      {@render menuItem(targets.every((d) => d.torrent?.sequential) ? 'check' : 'list', t('Download in sequential order'), () => { const on = !targets.every((d) => d.torrent?.sequential); each(targets, (d) => api.torrentPieceOrder(d.id, on, !!d.torrent?.firstLast)); })}
      {@render menuItem(targets.every((d) => d.torrent?.firstLast) ? 'check' : 'cube', t('Download first and last pieces first'), () => { const on = !targets.every((d) => d.torrent?.firstLast); each(targets, (d) => api.torrentPieceOrder(d.id, !!d.torrent?.sequential, on)); })}
    {/if}
    {@render menuItem(targets.every((d) => d.torrent?.forced) ? 'check' : 'bolt', t('Force start'), () => { const on = !targets.every((d) => d.torrent?.forced); each(targets, (d) => api.torrentForceStart(d.id, on)); })}
    {@render menuItem('trash', t('Remove'), () => app.askRemove(targets), true)}
    <div class="my-1 h-px bg-line"></div>
    {@render menuItem('folder', t('Move…'), () => app.moveTo(targets))}
    {@render menuItem('folder', one && autoManaged(one, ctx) ? t('Stop automatic torrent management') : t('Automatic torrent management'), () => one && app.run(() => api.torrentAutoManage(one.id, !autoManaged(one, ctx))), false, !one)}
    {@render menuItem('seed', one?.torrent?.superSeed ? t('Stop super seeding') : t('Super seeding'), () => one && app.run(() => api.torrentSharing(one.id, one.torrent?.uploadSlots ?? null, !one.torrent?.superSeed, one.torrent?.share ?? null)), false, !one)}
    {@render menuItem('edit', t('Rename…'), () => one && app.askRename(one), false, !one)}
    {@render menuItem('folderOpen', t('Show in folder'), () => one && app.run(() => api.showInFolder(one.id)), false, !one)}
    {@render menuItem('file', t('Open'), () => one && app.run(() => api.openFile(one.id)), false, !one || one.status !== 'completed')}
    {@render menuItem('archive', t('Extract'), () => one && app.run(() => api.extractDownload(one.id)), false, !one || one.status !== 'completed' || one.extractState === 'extracting')}
    {#if app.settings?.cloudScanButton !== false}
      {@render menuItem('scan', one?.cloudState ? t('Scan again') : t('Scan for malware'), () => scanAll(targets), false, !targets.some(canScan))}
    {/if}
    {#if app.settings?.virustotalButton !== false}
      {@render menuItem('virus', t('Check this file on VirusTotal'), () => one && app.virusTotal(one), false, !one || !canCheck(one) || app.vtBusy !== null)}
    {/if}
    <div class="my-1 h-px bg-line"></div>
    {@render subItem('queue', t('Queue'), 'queue')}
    {#if menu.sub === 'queue'}
      <div class="ms-5 ps-1 border-s border-line">
        {@render menuItem('chevronUp', t('Move up in the queue'), () => one && app.run(() => api.moveInQueue(one.id, 'up')), false, !one)}
        {@render menuItem('chevronDown', t('Move down in the queue'), () => one && app.run(() => api.moveInQueue(one.id, 'down')), false, !one)}
        {@render menuItem('chevronUp', t('Move to top'), () => one && app.run(() => api.moveInQueue(one.id, 'top')), false, !one)}
        {@render menuItem('chevronDown', t('Move to bottom'), () => one && app.run(() => api.moveInQueue(one.id, 'bottom')), false, !one)}
      </div>
    {/if}
    {@render subItem('folder', t('Category'), 'category')}
    {#if menu.sub === 'category'}
      <div class="ms-5 ps-1 border-s border-line">
        {#each app.categoryChoices() as c (c.id)}
          {@render menuItem(targets.every((d) => app.categoryOf(d) === c.id) ? 'check' : 'folder', c.label, () => app.setCategory(targets.map((d) => d.id), c.id as CategoryFilter))}
        {/each}
        {@render menuItem('refresh', t('Back to automatic'), () => app.setCategory(targets.map((d) => d.id), null))}
      </div>
    {/if}
    {@render menuItem('hash', t('Tags & notes'), () => one && openTab(one, 'notes'), false, !one)}
    {@render menuItem('gauge', t('Speed limit'), () => one && openTab(one, 'options'), false, !one)}
    <div class="my-1 h-px bg-line"></div>
    {@render menuItem('refresh', t('Force recheck'), () => each(targets, (d) => api.torrentRecheck(d.id)))}
    {@render menuItem('globe', t('Ask the trackers again'), () => each(targets, (d) => api.torrentAskAgain(d.id)))}
    <div class="my-1 h-px bg-line"></div>
    {@render subItem('copy', t('Copy'), 'copy')}
    {#if menu.sub === 'copy'}
      <div class="ms-5 ps-1 border-s border-line">
        {@render menuItem('file', t('Copy name'), () => copy(targets.map((d) => d.name).join('\n')))}
        {@render menuItem('hash', t('Copy info hash'), () => copy(targets.map((d) => d.torrent?.infoHash ?? '').filter(Boolean).join('\n')))}
        {#if targets.some((d) => d.torrent?.infoHashV2)}
          {@render menuItem('hash', t('Copy info hash v2'), () => copy(targets.map((d) => d.torrent?.infoHashV2 ?? '').filter(Boolean).join('\n')))}
        {/if}
        {@render menuItem('magnet', t('Copy magnet link'), () => copy(targets.map(magnetOf).filter(Boolean).join('\n')))}
      </div>
    {/if}
    {@render menuItem('file', t('Export .torrent file'), () => one && exportTorrent(one), false, !one || !one.torrent?.infoHash)}
  </div>
{/if}
