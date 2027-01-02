<script lang="ts">
  import { tick } from 'svelte';
  import { ask } from '../../lib/dialogs';
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { bytes, speed } from '../../lib/format';
  import Icon from '../Icon.svelte';
  import CategoryDialog from '../downloads/CategoryDialog.svelte';
  import { tagHue } from '../../lib/tags';
  import { place } from '../../lib/place';
  import { fitLabels } from '../../lib/fit';
  import { grabber } from '../../lib/grabber.svelte';
  import type { CategoryFilter, KindFilter, SidebarGroup, StatusFilter } from '../../types';
  import { TORRENT_FILTERS, busySections, matchesFilter, torrentState, type TorrentFilter } from '../../lib/torrents';

  const statuses: { id: StatusFilter; label: string; icon: string }[] = [
    { id: 'all', label: 'All Downloads', icon: 'list' },
    { id: 'active', label: 'Active', icon: 'down' },
    { id: 'queued', label: 'Queued', icon: 'clock' },
    { id: 'paused', label: 'Paused', icon: 'pause' },
    { id: 'completed', label: 'Completed', icon: 'check' },
    { id: 'failed', label: 'Failed', icon: 'brokenArrow' }
  ];
  const kinds: { id: KindFilter; label: string; icon: string }[] = [
    { id: 'http', label: 'Direct links', icon: 'link' },
    { id: 'media', label: 'Media', icon: 'film' },
    { id: 'torrent', label: 'Torrents', icon: 'magnet' }
  ];
  const categories: { id: CategoryFilter; label: string; icon: string }[] = [
    { id: 'video', label: 'Video', icon: 'film' },
    { id: 'music', label: 'Music', icon: 'music' },
    { id: 'documents', label: 'Documents', icon: 'doc' },
    { id: 'archives', label: 'Archives', icon: 'cabinet' },
    { id: 'programs', label: 'Programs', icon: 'app' },
    { id: 'images', label: 'Images', icon: 'image' },
    { id: 'other', label: 'Other', icon: 'file' }
  ];
  const BUILT_IN: Record<string, string> = { sources: 'Sources', categories: 'Categories', tags: 'Tags', tools: 'Tools' };
  const TOOL_IDS = ['grabber', 'search', 'rss', 'stats', 'history', 'create', 'extension'];

  function pickStatus(id: StatusFilter) {
    app.view = 'downloads';
    app.statusFilter = id;
    app.kindFilter = 'all';
    app.categoryFilter = 'all';
  }
  function pickKind(id: KindFilter) {
    app.view = 'downloads';
    app.kindFilter = app.kindFilter === id ? 'all' : id;
    app.categoryFilter = 'all';
  }
  function pickCategory(id: CategoryFilter) {
    app.view = 'downloads';
    app.categoryFilter = app.categoryFilter === id ? 'all' : id;
    app.kindFilter = 'all';
  }

  let tagCounts = $derived.by(() => {
    const m = new Map<string, number>();
    for (const d of app.downloads) if (!app.separate || d.kind !== 'torrent') for (const x of d.tags ?? []) m.set(x, (m.get(x) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  });

  function pickTag(tag: string) {
    app.view = 'downloads';
    app.tagFilter = app.tagFilter === tag ? null : tag;
  }

  type Row = { id: string; label: string; short: string; icon: string; on: boolean; go: () => void; count?: number; dot?: 'ok' | 'warn'; edit?: number; title?: string; tool: boolean };
  const toggleView = (v: typeof app.view) => () => (app.view = app.view === v ? 'downloads' : v);

  let rows = $derived.by(() => {
    const map: Record<string, Row> = {};
    for (const k of kinds) {
      if (app.separate && k.id === 'torrent') continue;
      map[`kind:${k.id}`] = { id: `kind:${k.id}`, label: t(k.label), short: t(k.label), icon: k.icon, on: app.view === 'downloads' && app.kindFilter === k.id, go: () => pickKind(k.id), count: app.counts[`kind:${k.id}`] ?? 0, tool: false };
    }
    for (const c of categories) {
      map[`cat:${c.id}`] = { id: `cat:${c.id}`, label: t(c.label), short: t(c.label), icon: c.icon, on: app.view === 'downloads' && app.categoryFilter === c.id, go: () => pickCategory(c.id), count: app.counts[`cat:${c.id}`] || undefined, tool: false };
    }
    (app.settings?.customCategories ?? []).forEach((c, i) => {
      const id = `custom:${c.name}` as CategoryFilter;
      map[`cat:${id}`] = { id: `cat:${id}`, label: c.name, short: c.name, icon: c.icon || 'folder', on: app.view === 'downloads' && app.categoryFilter === id, go: () => pickCategory(id), count: app.counts[`cat:${id}`] || undefined, edit: i, title: c.extensions.map((e) => '.' + e).join(' '), tool: false };
    });
    const tool = (id: string, label: string, short: string, icon: string, on: boolean, go: () => void, extra: Partial<Row> = {}) => {
      map[id] = { id, label: t(label), short: id === 'rss' ? 'RSS' : t(short), icon, on, go, tool: true, ...extra };
    };
    tool('grabber', 'LinkGrabber', 'Links', 'link', app.view === 'grabber', toggleView('grabber'), { count: grabber.links.length || undefined });
    if (!app.separate) tool('search', 'Torrent search', 'Search', 'search', app.view === 'search', toggleView('search'));
    tool('rss', 'RSS Feeds', 'RSS', 'rss', app.view === 'rss', toggleView('rss'));
    if (app.settings?.showStats !== false) tool('stats', 'Statistics', 'Stats', 'gauge', app.view === 'stats', toggleView('stats'));
    if (app.settings?.showHistory !== false && app.settings?.historyEnabled !== false) tool('history', 'Download history', 'History', 'timeMachine', app.view === 'history', toggleView('history'));
    if (!app.separate) tool('create', 'Create torrent', 'Create', 'magnet', false, () => (app.createTorrentOpen = true));
    tool('extension', 'Browser extension', 'Extension', 'puzzle', false, () => (app.extensionSetupOpen = true), { dot: app.settings?.trustedExtensions.length ? 'ok' : 'warn' });
    return map;
  });

  let allItems = $derived.by(() => {
    const custom = (app.settings?.customCategories ?? []).map((c) => `cat:custom:${c.name}`);
    const cats = [...categories.map((c) => `cat:${c.id}`), ...custom];
    const order = (app.settings?.categoryOrder ?? []).map((o) => `cat:${o}`);
    const rank = (id: string) => (order.indexOf(id) === -1 ? order.length + cats.indexOf(id) : order.indexOf(id));
    return {
      sources: kinds.map((k) => `kind:${k.id}`),
      categories: [...cats].sort((a, b) => rank(a) - rank(b)),
      tools: TOOL_IDS
    } as Record<string, string[]>;
  });

  function normalize(saved: SidebarGroup[] | undefined): SidebarGroup[] {
    const known = new Set(Object.values(allItems).flat());
    const out: SidebarGroup[] = [];
    const groups = new Set<string>();
    const seen = new Set<string>();
    for (const g of saved ?? []) {
      if (groups.has(g.id) || !(g.id in BUILT_IN || g.id.startsWith('g-'))) continue;
      groups.add(g.id);
      const items = g.id === 'tags' ? [] : (g.items ?? []).filter((i) => known.has(i) && !seen.has(i));
      items.forEach((i) => seen.add(i));
      out.push({ id: g.id, title: g.title ?? '', items, collapsed: !!g.collapsed });
    }
    for (const id of Object.keys(BUILT_IN)) if (!groups.has(id)) out.push({ id, title: '', items: [], collapsed: false });
    for (const [home, ids] of Object.entries(allItems)) {
      const g = out.find((x) => x.id === home)!;
      for (const i of ids) if (!seen.has(i)) g.items.push(i);
    }
    return out;
  }

  let layout = $derived(normalize(app.settings?.sidebarLayout));
  const acceptsItems = (g: SidebarGroup) => g.id !== 'tags';
  const titleOf = (g: SidebarGroup) => (g.id in BUILT_IN ? t(BUILT_IN[g.id]) : g.title || t('New group'));
  let editMode = $state(false);
  let hidden = $derived(new Set(app.settings?.sidebarHidden ?? []));
  const isHidden = (id: string) => hidden.has(id);
  const visibleRows = (g: SidebarGroup) => g.items.map((i) => rows[i]).filter((r) => r && (editMode || !hidden.has(r.id)));
  const shown = (g: SidebarGroup) =>
    (editMode || !hidden.has(`group:${g.id}`)) && (g.id === 'tags' ? app.settings?.showTags !== false && tagCounts.length > 0 : true);

  async function toggleHidden(id: string) {
    if (!app.settings) return;
    const list = app.settings.sidebarHidden ?? [];
    await app.saveSettings({ ...app.settings, sidebarHidden: list.includes(id) ? list.filter((h) => h !== id) : [...list, id] });
  }
  let menu = $state<{ x: number; y: number; id: string; kind: 'item' | 'group' | 'status'; gid: string; edit: number | null } | null>(null);
  let moveOpen = $state(false);

  function openMenu(e: MouseEvent, kind: 'item' | 'group' | 'status', id: string, gid: string = '', edit: number | null = null) {
    if (app.settings?.sidebarContextMenu === false || editMode || idrag?.moved || gdrag?.moved) return;
    e.preventDefault();
    e.stopPropagation();
    moveOpen = false;
    menu = { x: e.clientX, y: e.clientY, id, kind, gid, edit };
  }

  function menuRun(fn: () => unknown) {
    fn();
    menu = null;
  }

  function itemPosition(g: SidebarGroup, id: string) {
    const vis = g.items.filter((i) => rows[i] && !hidden.has(i));
    return { index: vis.indexOf(id), count: vis.length };
  }

  function moveItemBy(id: string, delta: number) {
    const next = layout.map((g) => ({ ...g, items: [...g.items] }));
    const g = next.find((x) => x.items.includes(id));
    if (!g) return;
    const vis = g.items.filter((i) => rows[i] && !hidden.has(i));
    const other = vis[vis.indexOf(id) + delta];
    if (!other) return;
    const a = g.items.indexOf(id);
    const b = g.items.indexOf(other);
    [g.items[a], g.items[b]] = [g.items[b], g.items[a]];
    saveLayout(next);
  }

  function moveItemTo(id: string, gid: string) {
    const next = layout.map((g) => ({ ...g, items: g.items.filter((i) => i !== id) }));
    const target = next.find((g) => g.id === gid);
    if (!target) return;
    target.items.push(id);
    target.collapsed = false;
    saveLayout(next);
  }

  function moveGroupBy(gid: string, delta: number) {
    const i = layout.findIndex((g) => g.id === gid);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= layout.length) return;
    const next = [...layout];
    [next[i], next[j]] = [next[j], next[i]];
    saveLayout(next);
  }

  async function removeFromSidebar(id: string) {
    menu = null;
    if (!isHidden(id)) await toggleHidden(id);
    app.toast('info', t('Removed from the sidebar. The eye button at the bottom of the sidebar shows it again.'));
  }

  let tiles = $derived(app.settings?.sidebarShortcuts === 'tiles');
  const tileGroup = (list: Row[]) => tiles && list.length > 0 && list.every((r) => r.tool);

  async function saveLayout(next: SidebarGroup[]) {
    if (!app.settings) return;
    await app.saveSettings({ ...app.settings, sidebarLayout: next });
  }

  function toggleGroup(id: string) {
    if (justDragged) return;
    saveLayout(layout.map((g) => (g.id === id ? { ...g, collapsed: !g.collapsed } : g)));
  }

  let editing = $state<string | null>(null);
  let editText = $state('');
  let editInput = $state<HTMLInputElement>();

  let newCategory = $state<Record<string, string>>({});

  async function createCategoryIn(gid: string) {
    const name = (newCategory[gid] ?? '').trim().slice(0, 40);
    const s = app.settings;
    if (!name || !s) return;
    const builtIn = categories.some((c) => t(c.label).toLowerCase() === name.toLowerCase() || c.id === name.toLowerCase());
    if (builtIn || s.customCategories.some((c) => c.name.toLowerCase() === name.toLowerCase())) {
      app.toast('error', t('A category with this name already exists'));
      return;
    }
    const id = `cat:custom:${name}`;
    const next = layout.map((g) => ({ ...g, items: g.id === gid ? [...g.items.filter((i) => i !== id), id] : g.items.filter((i) => i !== id) }));
    await app.saveSettings({ ...s, customCategories: [...s.customCategories, { name, extensions: [], folder: '', icon: 'folder' }], sidebarLayout: next });
    newCategory = { ...newCategory, [gid]: '' };
    app.toast('success', t('Category {name} added. Drag downloads onto it.', { name }));
  }

  async function newGroup() {
    const id = 'g-' + Date.now().toString(36);
    await saveLayout([...layout, { id, title: t('New group'), items: [], collapsed: false }]);
    startRename(id, t('New group'));
  }

  async function startRename(id: string, current: string) {
    editing = id;
    editText = current;
    await tick();
    editInput?.select();
  }

  function finishRename() {
    const id = editing;
    editing = null;
    if (!id) return;
    const title = editText.trim().slice(0, 40);
    if (title) saveLayout(layout.map((g) => (g.id === id ? { ...g, title } : g)));
  }

  function removeGroup(id: string) {
    const gone = layout.find((g) => g.id === id);
    if (!gone) return;
    saveLayout(layout.filter((g) => g.id !== id));
  }

  async function resetLayout() {
    const yes = await ask(t('Reset the sidebar layout? Your own groups are removed and every item goes back to its original group and order. Downloads and categories are not changed.'), {
      title: t('Reset the sidebar layout'),
      kind: 'warning',
      okLabel: t('Reset'),
      cancelLabel: t('Cancel')
    }).catch(() => false);
    if (yes) saveLayout([]);
  }

  let justDragged = false;
  function markDragged() {
    justDragged = true;
    setTimeout(() => (justDragged = false), 0);
  }

  function overIndex(els: (HTMLElement | undefined)[], y: number) {
    for (let i = 0; i < els.length; i++) {
      const r = els[i]?.getBoundingClientRect();
      if (r && r.height && y < r.top + r.height / 2) return i;
    }
    return els.length;
  }

  let groupEls = $state<HTMLElement[]>([]);
  let gdrag = $state<{ from: number; over: number; startY: number; dy: number; moved: boolean } | null>(null);

  function startGroupDrag(e: PointerEvent, i: number) {
    if (e.button !== 0) return;
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    gdrag = { from: i, over: i, startY: e.clientY, dy: 0, moved: false };
  }

  function moveGroupDrag(e: PointerEvent) {
    if (!gdrag) return;
    gdrag.dy = e.clientY - gdrag.startY;
    if (Math.abs(gdrag.dy) > 5) gdrag.moved = true;
    if (gdrag.moved) gdrag.over = overIndex(groupEls, e.clientY);
  }

  function endGroupDrag() {
    const d = gdrag;
    gdrag = null;
    if (!d || !d.moved) return;
    markDragged();
    const target = d.over > d.from ? d.over - 1 : d.over;
    if (target === d.from) return;
    const next = [...layout];
    const [moved] = next.splice(d.from, 1);
    next.splice(target, 0, moved);
    saveLayout(next);
  }

  let idrag = $state<{ id: string; from: string; startX: number; startY: number; x: number; y: number; moved: boolean; to: string | null; index: number } | null>(null);

  function startItemDrag(e: PointerEvent, id: string, from: string) {
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    idrag = { id, from, startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY, moved: false, to: from, index: 0 };
  }

  function moveItemDrag(e: PointerEvent) {
    if (!idrag) return;
    idrag.x = e.clientX;
    idrag.y = e.clientY;
    if (Math.hypot(e.clientX - idrag.startX, e.clientY - idrag.startY) > 5) idrag.moved = true;
    if (!idrag.moved) return;
    idrag.to = null;
    let best: { gi: number; dist: number } | null = null;
    for (let gi = 0; gi < layout.length; gi++) {
      const el = groupEls[gi];
      if (!el || !acceptsItems(layout[gi])) continue;
      const r = el.getBoundingClientRect();
      if (!r.height) continue;
      const dist = e.clientY < r.top ? r.top - e.clientY : e.clientY > r.bottom ? e.clientY - r.bottom : 0;
      if (!best || dist < best.dist) best = { gi, dist };
    }
    if (!best || best.dist > 40) return;
    const g = layout[best.gi];
    const el = groupEls[best.gi]!;
    idrag.to = g.id;
    const items = [...el.querySelectorAll<HTMLElement>('[data-item]')].filter((x) => x.dataset.item !== idrag!.id);
    let index = items.length;
    for (let i = 0; i < items.length; i++) {
      const b = items[i].getBoundingClientRect();
      if (e.clientY < b.top || (e.clientY <= b.bottom && (b.width < 150 ? e.clientX < b.left + b.width / 2 : e.clientY < b.top + b.height / 2))) {
        index = i;
        break;
      }
    }
    idrag.index = index;
  }

  function endItemDrag() {
    const d = idrag;
    idrag = null;
    if (!d || !d.moved) return;
    markDragged();
    if (!d.to) return;
    const next = layout.map((g) => ({ ...g, items: g.items.filter((i) => i !== d.id) }));
    const target = next.find((g) => g.id === d.to);
    if (!target) return;
    const vis = target.items.filter((i) => rows[i]);
    const before = vis[d.index];
    const at = before ? target.items.indexOf(before) : target.items.length;
    target.items.splice(at, 0, d.id);
    target.collapsed = false;
    saveLayout(next);
  }

  function clickRow(row: Row) {
    if (justDragged) return;
    row.go();
  }

  let torrentFilterCounts = $derived.by(() => {
    const c: Record<string, number> = {};
    for (const f of TORRENT_FILTERS) c[f.id] = 0;
    for (const d of app.torrentList) {
      const state = torrentState(d);
      for (const f of TORRENT_FILTERS) if (matchesFilter(d, f.id, state)) c[f.id]++;
    }
    return c;
  });
  let torrentCategories = $derived(
    app.categoryChoices().filter((c) => (app.torrentCounts.c['cat:' + c.id] ?? 0) > 0 || String(c.id).startsWith('custom:'))
  );
  let torrentTags = $derived(
    Object.entries(app.torrentCounts.c)
      .filter(([k]) => k.startsWith('tag:'))
      .map(([k, n]) => [k.slice(4), n] as [string, number])
      .sort((a, b) => a[0].localeCompare(b[0]))
  );
  let torrentOpen = $state<Record<string, boolean>>({ categories: true, tags: true, trackers: true, tools: true });
  const torrentNoneSelected = () => app.view === 'downloads';
  function pickTorrentFilter(id: TorrentFilter) {
    app.view = 'downloads';
    app.torrentFilter = id;
  }
  function pickTorrentCategory(id: CategoryFilter) {
    app.view = 'downloads';
    app.categoryFilter = app.categoryFilter === id ? 'all' : id;
  }
  function pickTorrentTag(tag: string) {
    app.view = 'downloads';
    app.tagFilter = app.tagFilter === tag ? null : tag;
  }
  function pickTracker(host: string | null) {
    app.view = 'downloads';
    app.trackerFilter = app.trackerFilter === host ? null : host;
  }
  function switchSection(section: 'downloads' | 'torrents') {
    if (app.section !== section) {
      app.categoryFilter = 'all';
      app.tagFilter = null;
      app.kindFilter = 'all';
      app.statusFilter = 'all';
      app.torrentFilter = 'all';
      app.trackerFilter = null;
    }
    app.openSection(section);
  }
  let downloadsCount = $derived(app.downloads.length - app.torrentList.length);
  let busy = $derived(busySections(app.downloads));
  let bothSections = $derived(app.sectionShown('downloads') && app.sectionShown('torrents'));
  $effect(() => {
    if (app.separate && !app.sectionShown(app.section)) switchSection(app.section === 'torrents' ? 'downloads' : 'torrents');
  });

  let usedPct = $derived(app.disk ? ((app.disk.total - app.disk.free) / app.disk.total) * 100 : 0);
  const rowClass = (on: boolean) => `glow-target w-full h-[30px] px-[10px] rounded-[8px] flex items-center justify-between text-[12.5px] transition-colors cursor-pointer ${on ? 'bg-line text-white' : 'text-muted hover:bg-hover hover:text-white'}`;
</script>

{#snippet dropLine()}
  <div class="mx-2 my-[1px] h-[2px] rounded-full bg-accent"></div>
{/snippet}

{#snippet itemRow(row: Row, gid: string, i: number, asTile: boolean)}
  {@const lifted = idrag?.moved && idrag.id === row.id}
  {@const target = idrag?.moved && idrag.to === gid && idrag.index === i}
  {@const dropHere = !!app.itemDrag?.over && row.id === 'cat:' + app.itemDrag.over}
  {#if target && !asTile}{@render dropLine()}{/if}
  <div class="group relative {editMode && isHidden(row.id) ? 'opacity-45' : ''}" data-item={row.id}>
    <button
      type="button"
      title={row.title || t('Drag to move it to another group')}
      onpointerdown={(e) => startItemDrag(e, row.id, gid)}
      onpointermove={moveItemDrag}
      onpointerup={endItemDrag}
      onpointercancel={() => (idrag = null)}
      oncontextmenu={(e) => openMenu(e, 'item', row.id, gid, row.edit ?? null)}
      onclick={() => clickRow(row)}
      class="{asTile
        ? `sidebar-tile relative w-full h-[50px] rounded-[10px] flex flex-col items-center justify-center gap-[3px] text-[11px] font-medium cursor-pointer transition-colors min-w-0 px-1 ${row.on ? 'sidebar-tile-on' : 'text-muted hover:text-white'} ${target ? 'ring-2 ring-accent' : ''}`
        : `${rowClass(row.on)} !h-auto min-h-[30px] py-[3px]`} select-none touch-none {lifted ? 'opacity-30' : ''} {dropHere ? 'ring-2 ring-accent bg-accent/20 text-white' : ''}"
    >
      {#if asTile}
        <Icon name={row.icon} size={16} /><span class="truncate max-w-full">{row.short}</span>
        {#if row.dot}<span class="absolute top-1.5 end-1.5 w-[6px] h-[6px] rounded-full {row.dot === 'ok' ? 'bg-ok' : 'bg-warn'}"></span>{/if}
      {:else}
        <span class="flex items-center gap-[10px] min-w-0"><Icon name={row.icon} size={15} class="flex-shrink-0" /><span class={row.edit !== undefined ? 'truncate' : 'text-start leading-[1.2] [overflow-wrap:anywhere]'} title={row.label}>{row.label}</span></span>
        {#if row.dot}
          <span class="w-[7px] h-[7px] flex-shrink-0 rounded-full {row.dot === 'ok' ? 'bg-ok' : 'bg-warn'}" title={row.dot === 'ok' ? t('Connected') : t('Not connected')}></span>
        {:else if row.count !== undefined}
          <span class="text-[11px] text-dim {row.edit !== undefined ? 'group-hover:opacity-0' : ''}">{row.count}</span>
        {/if}
      {/if}
    </button>
    {#if editMode}
      {@render eye(row.id, asTile ? 'absolute end-[3px] top-[3px]' : 'absolute end-[6px] top-[5px]')}
    {:else if row.edit !== undefined && !idrag?.moved && !asTile}
      <button type="button" class="icon-btn !w-5 !h-5 absolute end-[6px] top-[5px] opacity-0 group-hover:opacity-100" title={t('Edit category')} aria-label={t('Edit category')} onclick={() => (app.categoryDialog = { index: row.edit! })}><Icon name="edit" size={11} /></button>
    {/if}
  </div>
{/snippet}

{#snippet eye(id: string, place: string)}
  {@const off = isHidden(id)}
  <button
    type="button"
    class="icon-btn !w-5 !h-5 {place} bg-panel {off ? 'text-dim' : 'text-accent'}"
    title={off ? t('Show on the main screen') : t('Hide from the main screen')}
    aria-label={off ? t('Show on the main screen') : t('Hide from the main screen')}
    aria-pressed={!off}
    onclick={(e) => {
      e.stopPropagation();
      toggleHidden(id);
    }}
  ><Icon name={off ? 'eyeOff' : 'eye'} size={11} /></button>
{/snippet}

<svelte:window
  onpointerdown={(e) => menu && !(e.target as HTMLElement).closest('.sidebar-menu') && (menu = null)}
  onkeydown={(e) => e.key === 'Escape' && (menu = null)}
  onblur={() => (menu = null)}
  onresize={() => (menu = null)}
/>

{#snippet menuItem(icon: string, label: string, run: () => void, danger: boolean = false, disabled: boolean = false)}
  <button type="button" role="menuitem" {disabled} class="w-full h-[30px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer disabled:opacity-40 disabled:cursor-default {danger ? 'hover:bg-bad/15 hover:text-bad' : 'hover:bg-hover'}" onclick={run}><Icon name={icon} size={13} /><span class="truncate" title={label}>{label}</span></button>
{/snippet}

{#if menu}
  {@const m = menu}
  {@const custom = m.kind === 'group' && m.gid.startsWith('g-') ? layout.find((g) => g.id === m.gid) : null}
  {@const gIndex = layout.findIndex((g) => g.id === m?.gid)}
  {@const grp = layout[gIndex]}
  {@const pos = m.kind === 'item' && grp ? itemPosition(grp, m.id) : null}
  <div use:place={m} class="sidebar-menu fixed z-[70] w-max min-w-[240px] max-w-[min(380px,calc(100vw-16px))] max-h-[calc(100vh-16px)] overflow-y-auto bg-menu border border-line rounded-[10px] shadow-2xl p-1 text-[12px]" role="menu">
    {#if m.kind === 'item' || m.kind === 'status'}
      {@render menuItem('chevron', t('Open'), () => menuRun(() => (m.kind === 'status' ? pickStatus(m.id.slice(7) as StatusFilter) : rows[m.id]?.go())))}
    {/if}
    {#if m.kind === 'item' && grp && pos}
      <div class="my-1 h-px bg-line"></div>
      {@render menuItem('chevronUp', t('Move up'), () => menuRun(() => moveItemBy(m.id, -1)), false, pos.index === 0)}
      {@render menuItem('chevronDown', t('Move down'), () => menuRun(() => moveItemBy(m.id, 1)), false, pos.index === pos.count - 1)}
      {@render menuItem('folderOpen', t('Move to group'), () => (moveOpen = !moveOpen))}
      {#if moveOpen}
        <div class="ms-5 ps-1 border-s border-line">
          {#each layout.filter((g) => acceptsItems(g) && g.id !== m.gid) as g (g.id)}
            {@render menuItem('list', titleOf(g), () => menuRun(() => moveItemTo(m.id, g.id)))}
          {/each}
        </div>
      {/if}
      {#if m.edit !== null}
        {@render menuItem('edit', t('Edit category'), () => menuRun(() => (app.categoryDialog = { index: m.edit })))}
      {/if}
    {/if}
    {#if m.kind === 'group' && grp}
      {@render menuItem(grp.collapsed ? 'chevronDown' : 'chevron', grp.collapsed ? t('Expand group') : t('Collapse group'), () => menuRun(() => toggleGroup(grp.id)))}
      {@render menuItem('chevronUp', t('Move group up'), () => menuRun(() => moveGroupBy(grp.id, -1)), false, gIndex === 0)}
      {@render menuItem('chevronDown', t('Move group down'), () => menuRun(() => moveGroupBy(grp.id, 1)), false, gIndex === layout.length - 1)}
      {#if grp.id === 'categories'}
        {@render menuItem('plus', t('Add category'), () => menuRun(() => (app.categoryDialog = { index: null })))}
      {/if}
      {#if custom}
        {@render menuItem('edit', t('Rename group'), () => menuRun(() => startRename(custom.id, custom.title)))}
        {@render menuItem('trash', t('Delete group'), () => menuRun(() => removeGroup(custom.id)), true)}
      {/if}
      {@render menuItem('plus', t('New group'), () => menuRun(newGroup))}
    {/if}
    <div class="my-1 h-px bg-line"></div>
    {#if m.id !== 'status:all'}
      {@render menuItem('eyeOff', m.kind === 'group' ? t('Remove group from the sidebar') : t('Remove from the sidebar'), () => removeFromSidebar(m.id))}
    {/if}
    {@render menuItem('eye', hidden.size ? t('Show hidden items ({count})', { count: hidden.size }) : t('Show or hide items'), () => menuRun(() => (editMode = true)))}
    {#if m.kind === 'group' && app.settings?.sidebarLayout?.length}
      {@render menuItem('refresh', t('Reset the sidebar layout'), () => menuRun(resetLayout))}
    {/if}
  </div>
{/if}

<aside class="[contain:size_layout] w-[220px] max-[860px]:w-[168px] bg-panel border-e border-line flex flex-col p-[14px_12px] flex-shrink-0 h-full">
  {#if app.separate && bothSections}
    <div use:fitLabels class="section-switch grid grid-cols-[minmax(0,auto)_minmax(0,auto)] gap-1 p-1 mb-3 rounded-[10px] bg-bg border border-line flex-shrink-0" role="tablist" aria-label={t('Downloads') + ' / ' + t('Torrents')}>
      {#each [['downloads', 'Downloads', 'down', downloadsCount], ['torrents', 'Torrents', 'magnet', app.torrentList.length]] as [id, label, icon, n] (id)}
        {@const on = app.section === id}
        {@const now = busy[id as 'downloads' | 'torrents']}
        <button
          type="button"
          role="tab"
          aria-selected={on}
          data-section={id}
          data-busy={now.count || undefined}
          class="section-tab relative overflow-hidden h-[30px] px-[3px] rounded-[7px] flex items-center justify-center gap-1 text-[11.5px] font-medium cursor-pointer transition-colors min-w-0 {on ? 'bg-line text-white shadow-sm' : now.count ? 'text-white hover:bg-hover' : 'text-muted hover:text-white hover:bg-hover'}"
          onclick={() => switchSection(id as 'downloads' | 'torrents')}
          title={now.count ? `${t(String(label))} · ${t('Downloading')}: ${now.count} · ${speed(now.speed)}` : t(String(label))}
        ><Icon name={String(icon)} size={12} class="flex-shrink-0 hidden min-[1500px]:block" /><span class="truncate" data-fit title={t(String(label))}>{t(String(label))}</span>{#if now.count}<span class="section-busy">{now.count}</span><span class="section-bar" class:is-open={now.progress === null} aria-hidden="true"><span style:width="{now.progress ?? 100}%"></span></span>{:else}<span class="text-[10.5px] tabular-nums max-[860px]:hidden {on ? 'text-white/70' : 'text-dim'}">{n}</span>{/if}</button>
      {/each}
    </div>
  {/if}

  {#if app.inTorrents}
  <div class="flex-1 overflow-y-auto -me-2 pe-1" data-torrent-sidebar>
    <nav class="space-y-[2px] pb-3">
      {#each TORRENT_FILTERS as f (f.id)}
        {@const on = torrentNoneSelected() && app.torrentFilter === f.id}
        <button type="button" data-torrent-filter={f.id} onclick={() => pickTorrentFilter(f.id)} class="{rowClass(on)} !h-auto min-h-[28px] py-[3px]">
          <span class="flex items-center gap-[10px] min-w-0"><Icon name={f.icon} size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t(f.label)}</span></span>
          <span class="text-[11px] {on ? 'text-white' : 'text-dim'}">{torrentFilterCounts[f.id]}</span>
        </button>
      {/each}
    </nav>
    {#snippet torrentGroup(id: string, title: string)}
      <button type="button" class="sidebar-heading w-full flex items-center gap-1 h-[24px] text-start cursor-pointer" onclick={() => (torrentOpen = { ...torrentOpen, [id]: !torrentOpen[id] })}>
        <h3 class="text-[10.5px] font-semibold uppercase tracking-wider truncate">{t(title)}</h3>
        <Icon name={torrentOpen[id] ? 'chevronDown' : 'chevron'} size={10} class="flex-shrink-0" />
      </button>
    {/snippet}
    <section class="pb-3">
      {@render torrentGroup('categories', 'Categories')}
      {#if torrentOpen.categories}
        <div class="space-y-[2px]">
          <button type="button" class="{rowClass(torrentNoneSelected() && app.categoryFilter === 'all')} !h-[28px]" onclick={() => pickTorrentCategory('all')}>
            <span class="flex items-center gap-[10px] min-w-0"><Icon name="list" size={14} /><span class="truncate" title={t('All')}>{t('All')}</span></span><span class="text-[11px] text-muted">{app.torrentList.length}</span>
          </button>
          {#each torrentCategories as c (c.id)}
            <button type="button" class="{rowClass(torrentNoneSelected() && app.categoryFilter === c.id)} !h-[28px]" onclick={() => pickTorrentCategory(c.id)}>
              <span class="flex items-center gap-[10px] min-w-0"><Icon name={categories.find((x) => x.id === c.id)?.icon ?? 'folder'} size={14} /><span class="truncate" title={c.label}>{c.label}</span></span><span class="text-[11px] text-muted">{app.torrentCounts.c['cat:' + c.id] ?? 0}</span>
            </button>
          {/each}
        </div>
      {/if}
    </section>
    {#if torrentTags.length}
      <section class="pb-3">
        {@render torrentGroup('tags', 'Tags')}
        {#if torrentOpen.tags}
          <div class="space-y-[2px]">
            {#each torrentTags as [tag, n] (tag)}
              <button type="button" onclick={() => pickTorrentTag(tag)} class="{rowClass(torrentNoneSelected() && app.tagFilter === tag)} !h-[28px]">
                <span class="flex items-center gap-[10px] min-w-0"><span class="w-[9px] h-[9px] rounded-full flex-shrink-0" style="background: hsl({tagHue(tag)} 70% 58%)"></span><span class="truncate" title={tag}>{tag}</span></span>
                <span class="text-[11px] text-muted">{n}</span>
              </button>
            {/each}
          </div>
        {/if}
      </section>
    {/if}
    <section class="pb-3">
      {@render torrentGroup('trackers', 'Trackers')}
      {#if torrentOpen.trackers}
        <div class="space-y-[2px]" data-trackers>
          <button type="button" class="{rowClass(torrentNoneSelected() && app.trackerFilter === null)} !h-auto min-h-[28px] py-[3px]" onclick={() => (app.trackerFilter = null)}>
            <span class="flex items-center gap-[10px] min-w-0"><Icon name="globe" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('All')}</span></span><span class="text-[11px] text-muted">{app.torrentList.length}</span>
          </button>
          <button type="button" class="{rowClass(torrentNoneSelected() && app.trackerFilter === '')} !h-auto min-h-[28px] py-[3px]" onclick={() => pickTracker('')}>
            <span class="flex items-center gap-[10px] min-w-0"><Icon name="users" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('Trackerless')}</span></span><span class="text-[11px] text-muted">{app.torrentCounts.trackerless}</span>
          </button>
          {#each app.torrentCounts.trackers as [host, n] (host)}
            <button type="button" class="{rowClass(torrentNoneSelected() && app.trackerFilter === host)} !h-[28px]" title={host} onclick={() => pickTracker(host)}>
              <span class="flex items-center gap-[10px] min-w-0"><Icon name="route" size={14} /><span class="truncate" title={host}>{host}</span></span><span class="text-[11px] text-muted">{n}</span>
            </button>
          {/each}
        </div>
      {/if}
    </section>
    <section class="pb-3">
      {@render torrentGroup('tools', 'Tools')}
      {#if torrentOpen.tools}
        <div class="space-y-[2px]">
          <button type="button" class="{rowClass(app.view === 'search')} !h-auto min-h-[28px] py-[3px]" onclick={() => (app.view = app.view === 'search' ? 'downloads' : 'search')}><span class="flex items-center gap-[10px] min-w-0"><Icon name="search" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('Torrent search')}</span></span></button>
          <button type="button" class="{rowClass(app.view === 'rss')} !h-auto min-h-[28px] py-[3px]" onclick={() => (app.view = app.view === 'rss' ? 'downloads' : 'rss')}><span class="flex items-center gap-[10px] min-w-0"><Icon name="rss" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('RSS Feeds')}</span></span></button>
          <button type="button" class="{rowClass(false)} !h-auto min-h-[28px] py-[3px]" onclick={() => (app.createTorrentOpen = true)}><span class="flex items-center gap-[10px] min-w-0"><Icon name="magnet" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('Create torrent')}</span></span></button>
          {#if app.settings?.showStats !== false}
            <button type="button" class="{rowClass(app.view === 'stats')} !h-auto min-h-[28px] py-[3px]" onclick={() => (app.view = app.view === 'stats' ? 'downloads' : 'stats')}><span class="flex items-center gap-[10px] min-w-0"><Icon name="gauge" size={14} /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t('Statistics')}</span></span></button>
          {/if}
        </div>
      {/if}
    </section>
  </div>
  {:else}
  <div class="flex-1 overflow-y-auto -me-2 pe-1">
    <nav class="space-y-[2px] pb-4">
      {#each statuses as s}
        {@const on = app.view === 'downloads' && app.statusFilter === s.id && app.kindFilter === 'all' && app.categoryFilter === 'all'}
        {@const sid = `status:${s.id}`}
        {#if editMode || s.id === 'all' || !isHidden(sid)}
        <div class="relative {editMode && isHidden(sid) ? 'opacity-45' : ''}">
        <button
          type="button"
          onclick={() => pickStatus(s.id)}
          oncontextmenu={(e) => openMenu(e, 'status', sid)}
          class="glow-target w-full min-h-[32px] py-[3px] px-[10px] rounded-[8px] flex items-center justify-between text-[12.5px] font-medium transition-colors cursor-pointer {on ? 'bg-line text-white' : 'text-muted hover:bg-hover hover:text-white'}"
        >
          <span class="flex items-center gap-[10px] min-w-0"><Icon name={s.icon} size={15} class="flex-shrink-0" /><span class="text-start leading-[1.2] [overflow-wrap:anywhere]">{t(s.label)}</span></span>
          <span class="flex items-center gap-1.5 text-[11px] {on ? 'text-white' : 'text-dim'} {editMode && s.id !== 'all' ? 'opacity-0' : ''}">{#if s.id === 'active' && (app.counts.active ?? 0) > 0}<span class="live-dot"></span>{/if}{#if s.id === 'all' && (app.counts.active ?? 0) > 0}<span class="live-dot live-dot-green" title={t('Downloading')}></span>{/if}{#key app.counts[s.id] ?? 0}<span class="count-bump">{app.counts[s.id] ?? 0}</span>{/key}</span>
        </button>
        {#if editMode && s.id !== 'all'}{@render eye(sid, 'absolute end-[6px] top-[6px]')}{/if}
        </div>
        {/if}
      {/each}
    </nav>

    {#each layout as g, gi (g.id)}
      {@const lifted = gdrag?.moved && gdrag.from === gi}
      {@const list = visibleRows(g)}
      {@const asTiles = tileGroup(list)}
      {#if gdrag?.moved && gdrag.over === gi && gi !== gdrag.from && gi !== gdrag.from + 1}{@render dropLine()}{/if}
      <section
        bind:this={groupEls[gi]}
        class="relative rounded-[10px] {shown(g) || (acceptsItems(g) && idrag?.moved) ? 'pb-3' : 'hidden'} {editMode && isHidden(`group:${g.id}`) ? 'opacity-45' : ''} {lifted ? 'z-20 bg-raised shadow-lg' : ''} {idrag?.moved && idrag.to === g.id && idrag.from !== g.id ? 'bg-accent/8 ring-1 ring-accent/40' : ''}"
        style={lifted ? `transform: translateY(${gdrag?.dy ?? 0}px)` : ''}
      >
        <div class="group/h flex items-center h-[26px] pe-1" role="presentation" oncontextmenu={(e) => openMenu(e, 'group', `group:${g.id}`, g.id)}>
          <button
            type="button"
            class="w-[14px] h-[20px] -ms-[2px] flex items-center justify-center text-dim opacity-0 group-hover/h:opacity-100 cursor-grab active:cursor-grabbing touch-none select-none {lifted ? 'opacity-100' : ''}"
            title={t('Drag to reorder')}
            aria-label={t('Drag to reorder')}
            onpointerdown={(e) => startGroupDrag(e, gi)}
            onpointermove={moveGroupDrag}
            onpointerup={endGroupDrag}
            onpointercancel={() => (gdrag = null)}
          ><Icon name="grip" size={12} /></button>
          {#if editing === g.id}
            <input aria-label={t('Rename')}
              bind:this={editInput}
              class="flex-1 min-w-0 h-[22px] px-1.5 bg-bg border border-accent rounded-[5px] text-[11px] outline-none"
              bind:value={editText}
              maxlength="40"
              onblur={finishRename}
              onkeydown={(e) => {
                if (e.key === 'Enter') finishRename();
                if (e.key === 'Escape') editing = null;
              }}
            />
          {:else}
            <button type="button" class="sidebar-heading flex-1 min-w-0 flex items-center gap-1 text-start cursor-pointer" onclick={() => toggleGroup(g.id)} title={g.collapsed ? t('Show') : t('Hide')}>
              <h3 class="text-[10.5px] font-semibold uppercase tracking-wider truncate">{titleOf(g)}</h3>
              <Icon name={g.collapsed ? 'chevron' : 'chevronDown'} size={10} class="flex-shrink-0 opacity-0 group-hover/h:opacity-100 {g.collapsed ? '!opacity-100' : ''}" />
              {#if g.collapsed}
                <span class="text-[10.5px] text-dim/80 ms-auto pe-1">{g.id === 'tags' ? tagCounts.length : list.length}</span>
              {/if}
            </button>
          {/if}
          {#if editMode}
            {@render eye(`group:${g.id}`, '')}
          {:else if g.id === 'categories'}
            <button type="button" class="icon-btn !w-5 !h-5 text-dim hover:!text-white" title={t('Add category')} aria-label={t('Add category')} onclick={() => (app.categoryDialog = { index: null })}><Icon name="plus" size={12} /></button>
          {:else if g.id.startsWith('g-') && editing !== g.id}
            <button type="button" class="icon-btn !w-5 !h-5 text-dim hover:!text-white opacity-0 group-hover/h:opacity-100" title={t('Rename group')} aria-label={t('Rename group')} onclick={() => startRename(g.id, g.title)}><Icon name="edit" size={11} /></button>
            <button type="button" class="icon-btn !w-5 !h-5 text-dim hover:!text-bad opacity-0 group-hover/h:opacity-100" title={t('Remove group')} aria-label={t('Remove group')} onclick={() => removeGroup(g.id)}><Icon name="x" size={11} /></button>
          {/if}
        </div>

        {#if !g.collapsed}
          {#if g.id === 'tags'}
            <div class="space-y-[2px]">
              {#each tagCounts as [tag, n] (tag)}
                <button type="button" onclick={() => pickTag(tag)} class={rowClass(app.tagFilter === tag && app.view === 'downloads')}>
                  <span class="flex items-center gap-[10px] min-w-0"><span class="w-[9px] h-[9px] rounded-full flex-shrink-0" style="background: hsl({tagHue(tag)} 70% 58%)"></span><span class="truncate" title={tag}>{tag}</span></span>
                  <span class="text-[11px] text-muted">{n}</span>
                </button>
              {/each}
            </div>
          {:else}
            <div class={asTiles ? 'grid grid-cols-2 gap-1.5' : 'space-y-[2px]'}>
              {#each list as row, i (row.id)}
                {@render itemRow(row, g.id, i, asTiles)}
              {/each}
              {#if idrag?.moved && idrag.to === g.id && idrag.index >= list.filter((r) => r.id !== idrag?.id).length && !asTiles}{@render dropLine()}{/if}
              {#if !list.length}
                <div class="rounded-[8px] border border-dashed border-line px-2 py-1.5">
                  <div class="flex items-center gap-1.5">
                    <Icon name="plus" size={12} class="text-dim flex-shrink-0" />
                    <input
                      class="flex-1 min-w-0 h-[24px] bg-transparent outline-none text-[12px] placeholder:text-dim"
                      placeholder={t('New category name…')}
                      maxlength="40"
                      value={newCategory[g.id] ?? ''}
                      oninput={(e) => (newCategory = { ...newCategory, [g.id]: e.currentTarget.value })}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') createCategoryIn(g.id);
                        else if (e.key === 'Escape') newCategory = { ...newCategory, [g.id]: '' };
                      }}
                    />
                  </div>
                  <div class="text-[10.5px] text-dim mt-0.5 leading-snug">{t('Press Enter to add it here, or drag items into this group')}</div>
                </div>
              {/if}
            </div>
          {/if}
        {/if}
      </section>
    {/each}
    {#if gdrag?.moved && gdrag.over === layout.length && gdrag.from !== layout.length - 1}{@render dropLine()}{/if}

    <div class="flex items-center gap-1 mb-1">
      <button type="button" class="flex-1 h-[28px] px-[10px] rounded-[8px] flex items-center gap-2 text-[11.5px] text-dim hover:text-white hover:bg-hover cursor-pointer" onclick={newGroup}>
        <Icon name="plus" size={12} />{t('New group')}
      </button>
      <button
        type="button"
        class="icon-btn !w-7 !h-7 {editMode ? 'text-accent' : 'text-dim'}"
        title={editMode ? t('Done') : t('Show or hide items')}
        aria-label={editMode ? t('Done') : t('Show or hide items')}
        aria-pressed={editMode}
        onclick={() => (editMode = !editMode)}
      ><Icon name={editMode ? 'check' : 'eye'} size={12} /></button>
      {#if app.settings?.sidebarLayout?.length}
        <button type="button" class="icon-btn !w-7 !h-7 text-dim" title={t('Reset the sidebar layout')} aria-label={t('Reset the sidebar layout')} onclick={resetLayout}><Icon name="refresh" size={12} /></button>
      {/if}
    </div>
    {#if editMode}
      <p class="px-[10px] text-[10.5px] text-dim leading-snug">{t('Use the eye buttons to hide groups and items you do not need. Hidden ones stay here, faded, so you can show them again.')}</p>
    {:else if hidden.size}
      <button type="button" class="w-full px-[10px] text-start text-[10.5px] text-dim hover:text-white cursor-pointer" onclick={() => (editMode = true)}>{t('{count} hidden', { count: hidden.size })}</button>
    {/if}
  </div>
  {/if}

  <div class="pt-3 mt-2 border-t border-line/60">
    <button
      type="button"
      onclick={() => (app.view = app.view === 'settings' ? 'downloads' : 'settings')}
      class="glow-target w-full h-[32px] px-[10px] rounded-[8px] flex items-center gap-[10px] text-[12.5px] font-medium cursor-pointer {app.view === 'settings' ? 'bg-line text-white' : 'text-muted hover:bg-hover hover:text-white'}"
    >
      <Icon name="settings" size={15} />{t('Settings')}
    </button>
    {#if app.disk}
      <div class="px-1 space-y-[6px] mt-3">
        <div class="flex items-center justify-between text-[11px]">
          <span class="text-muted truncate">{t('Downloads')}</span>
          <span class="text-dim">{bytes(app.disk.free)} {t('free')}</span>
        </div>
        <div class="w-full h-[4px] bg-line rounded-[2px] overflow-hidden">
          <div class="h-full rounded-[2px] transition-[width] duration-700 {usedPct > 90 ? 'bg-bad' : 'disk-fill'}" style="width: {usedPct}%"></div>
        </div>
      </div>
    {/if}
  </div>
</aside>

{#if idrag?.moved}
  {@const row = rows[idrag.id]}
  {#if row}
    <div class="fixed z-[80] pointer-events-none h-[30px] px-3 rounded-[8px] bg-raised border border-accent/50 shadow-2xl flex items-center gap-2 text-[12.5px] text-white" style="left: {idrag.x + 12}px; top: {idrag.y - 15}px">
      <Icon name={row.icon} size={14} />{row.label}
    </div>
  {/if}
{/if}

<CategoryDialog />
