<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t, tc } from '../../lib/i18n.svelte';
  import { siteOf, toTop } from '../../lib/downloads';
  import { place } from '../../lib/place';
  import type { CategoryFilter, Download } from '../../types';
  import Icon from '../Icon.svelte';

  let sub = $state<string | null>(null);
  let at = $derived(app.downloadMenu);
  let targets = $derived(at ? app.downloads.filter((d) => at!.ids.includes(d.id)) : []);
  let one = $derived(targets.length === 1 ? targets[0] : null);
  let direct = $derived(targets.filter((d) => d.kind !== 'torrent'));
  let open = $derived(direct.filter((d) => d.status !== 'completed'));
  let queued = $derived(direct.filter((d) => d.status === 'queued'));
  let tags = $derived([...new Set(app.downloads.flatMap((d) => d.tags ?? []))].sort((a, b) => a.localeCompare(b)));

  const speeds = [0, 256, 512, 1024, 2048, 5120, 10240];
  const threads = [1, 2, 4, 8, 16, 32];
  const priorities: [number, string, string][] = [
    [1, 'High', 'chevronUp'],
    [0, 'Normal', 'list'],
    [-1, 'Low', 'chevronDown']
  ];
  const busy = (d: Download) => d.status === 'active' || d.status === 'queued' || !!d.seeding;
  const rests = (d: Download) => d.status === 'paused' || d.status === 'failed';
  const canScan = (d: Download) => d.status === 'completed' && d.cloudState !== 'scanning';

  $effect(() => {
    if (!at) sub = null;
  });

  function close() {
    app.downloadMenu = null;
  }

  function run(fn: () => unknown) {
    fn();
    close();
  }

  function each(items: Download[], fn: (d: Download) => Promise<unknown>) {
    return app.run(async () => {
      let problem: unknown = null;
      for (const d of items) await fn(d).catch((e) => (problem ??= e));
      if (problem) throw problem;
    });
  }

  function limitLabel(kib: number) {
    return kib === 0 ? t('Unlimited') : kib >= 1024 ? `${+(kib / 1024).toFixed(1)} MB/s` : `${kib} KB/s`;
  }

  const copy = (text: string) => app.copy(text);

  function pathOf(d: Download) {
    const slash = d.dir.includes('\\') ? '\\' : '/';
    return d.dir.endsWith(slash) ? d.dir + d.name : d.dir + slash + d.name;
  }

  function check(items: Download[]) {
    app.checked = items.map((d) => d.id);
  }

  function toggleTag(tag: string) {
    const on = !targets.every((d) => (d.tags ?? []).includes(tag));
    each(targets, (d) => {
      const rest = (d.tags ?? []).filter((x) => x !== tag);
      return api.setDownloadMeta(d.id, on ? [...rest, tag] : rest, d.note ?? '');
    });
  }

  function notes(d: Download) {
    app.checked = [];
    app.selectedId = d.id;
    app.wantedTab = 'notes';
  }
</script>

<svelte:window
  onpointerdown={(e) => at && !(e.target as HTMLElement).closest('.download-menu') && close()}
  onkeydown={(e) => at && e.key === 'Escape' && close()}
  onwheel={(e) => at && !(e.target as HTMLElement).closest('.download-menu') && close()}
  onblur={close}
/>

{#snippet item(icon: string, label: string, id: string, fn: () => unknown, disabled: boolean = false, danger: boolean = false)}
  <button type="button" role="menuitem" {disabled} data-act={id} class="w-full h-[29px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer disabled:opacity-40 disabled:cursor-default {danger ? 'hover:bg-bad/15 hover:text-bad' : 'hover:bg-hover'}" onclick={() => run(fn)}><Icon name={icon} size={13} /><span class="truncate">{label}</span></button>
{/snippet}

{#snippet more(icon: string, label: string, id: string, disabled: boolean = false)}
  <button type="button" role="menuitem" {disabled} data-sub={id} aria-expanded={sub === id} class="w-full h-[29px] px-2.5 rounded-[7px] flex items-center gap-2 text-start cursor-pointer disabled:opacity-40 disabled:cursor-default hover:bg-hover {sub === id ? 'bg-hover' : ''}" onclick={() => (sub = sub === id ? null : id)}><Icon name={icon} size={13} /><span class="truncate flex-1">{label}</span><Icon name={sub === id ? 'chevronDown' : 'chevron'} size={11} /></button>
{/snippet}

{#if at && targets.length}
  <div use:place={at} class="download-menu fixed z-[70] w-max min-w-[240px] max-w-[min(380px,calc(100vw-16px))] max-h-[calc(100vh-16px)] overflow-y-auto bg-menu border border-line rounded-[10px] shadow-2xl p-1 text-[12px]" role="menu">
    {#if !one}<div class="px-2.5 pt-1 pb-1 text-[11px] text-dim">{t('{count} selected', { count: targets.length })}</div>{/if}
    {#if one?.status === 'completed'}
      {@render item('file', t('Open'), 'open', () => app.openDownload(one))}
      {@render item('folderOpen', t('Show in folder'), 'folder', () => app.run(() => api.showInFolder(one.id)))}
    {/if}
    {#if targets.some(rests) || !one}
      {@render item('play', targets.every((d) => d.status === 'failed') ? t('Retry') : t('Resume'), 'resume', () => each(targets.filter(rests), (d) => api.resume(d.id)), !targets.some(rests))}
    {/if}
    {#if targets.some(busy) || !one}
      {@render item('pause', t('Pause'), 'pause', () => each(targets.filter(busy), (d) => api.pause(d.id)), !targets.some(busy))}
    {/if}
    {#if open.some((d) => d.status !== 'active')}
      {@render item('bolt', t('Start now, without waiting in the queue'), 'now', () => each(open.filter((d) => d.status !== 'active'), (d) => api.startNow(d.id)))}
    {/if}
    {#if targets.some((d) => d.status !== 'completed')}
      {@render item('clock', t('Start at a set time…'), 'start-at', () => (app.startTimeFor = targets.filter((d) => d.status !== 'completed').map((d) => d.id)))}
    {/if}
    {#if one && one.status !== 'completed' && one.kind !== 'torrent' && !one.media?.audioUrl}
      {@render item('link', t('New link…'), 'new-link', () => app.askLink(one.id))}
    {/if}
    <div class="my-1 h-px bg-line"></div>
    {#if open.length}
      {@render more('sort', t('Priority'), 'priority')}
      {#if sub === 'priority'}
        <div class="ms-5 ps-1 border-s border-line">
          {#each priorities as [value, label, icon] (value)}
            {@render item(open.every((d) => (d.priority ?? 0) === value) ? 'check' : icon, t(label), `priority-${value}`, () => app.run(() => api.setPriority(open.map((d) => d.id), value)))}
          {/each}
        </div>
      {/if}
    {/if}
    {#if queued.length}
      {@render more('queue', t('Queue'), 'queue')}
      {#if sub === 'queue'}
        <div class="ms-5 ps-1 border-s border-line">
          {@render item('chevronUp', t('Move up in the queue'), 'up', () => one && app.run(() => api.moveInQueue(one.id, 'up')), !one)}
          {@render item('chevronDown', t('Move down in the queue'), 'down', () => one && app.run(() => api.moveInQueue(one.id, 'down')), !one)}
          {@render item('chevronUp', t('Move to top'), 'top', () => each(toTop(queued), (d) => api.moveInQueue(d.id, 'top')))}
          {@render item('chevronDown', t('Move to bottom'), 'bottom', () => each(toTop(queued).reverse(), (d) => api.moveInQueue(d.id, 'bottom')))}
        </div>
      {/if}
    {/if}
    {#if open.length}
      {@render more('gauge', t('Speed limit'), 'speed')}
      {#if sub === 'speed'}
        <div class="ms-5 ps-1 border-s border-line">
          {#each speeds as kib (kib)}
            {@render item(open.every((d) => d.speedLimit === kib) ? 'check' : 'gauge', limitLabel(kib), `speed-${kib}`, () => each(open, (d) => api.setSpeedLimit(d.id, kib)))}
          {/each}
        </div>
      {/if}
      {@render more('bolt', t('Connections'), 'threads')}
      {#if sub === 'threads'}
        <div class="ms-5 ps-1 border-s border-line">
          {#each threads as n (n)}
            {@render item(open.every((d) => d.threads === n) ? 'check' : 'link', String(n), `threads-${n}`, () => each(open, (d) => api.setThreads(d.id, n)))}
          {/each}
        </div>
      {/if}
    {/if}
    {@render more('folder', t('Category'), 'category')}
    {#if sub === 'category'}
      <div class="ms-5 ps-1 border-s border-line">
        {#each app.categoryChoices() as c (c.id)}
          {@render item(targets.every((d) => app.categoryOf(d) === c.id) ? 'check' : 'folder', c.label, `category-${c.id}`, () => app.setCategory(targets.map((d) => d.id), c.id as CategoryFilter))}
        {/each}
        {@render item('refresh', t('Back to automatic'), 'category-auto', () => app.setCategory(targets.map((d) => d.id), null))}
      </div>
    {/if}
    {#if tags.length}
      {@render more('hash', t('Tags'), 'tags')}
      {#if sub === 'tags'}
        <div class="ms-5 ps-1 border-s border-line">
          {#each tags as tag (tag)}
            {@render item(targets.every((d) => (d.tags ?? []).includes(tag)) ? 'check' : 'hash', tag, `tag-${tag}`, () => toggleTag(tag))}
          {/each}
        </div>
      {/if}
    {/if}
    {@render item('doc', t('Tags & notes'), 'notes', () => one && notes(one), !one || one.kind === 'torrent')}
    <div class="my-1 h-px bg-line"></div>
    {@render item('folder', t('Move…'), 'move', () => app.moveTo(targets.filter((d) => d.kind !== 'media' || d.status === 'completed')), !targets.some((d) => d.kind !== 'media' || d.status === 'completed'))}
    {@render item('edit', t('Rename…'), 'rename', () => one && app.askRename(one), !one || (one.kind === 'media' && one.status !== 'completed'))}
    {@render more('copy', t('Copy'), 'copy')}
    {#if sub === 'copy'}
      <div class="ms-5 ps-1 border-s border-line">
        {@render item('link', t('Copy link'), 'copy-link', () => copy(targets.map((d) => d.url).filter(Boolean).join('\n')))}
        {@render item('file', t('Copy name'), 'copy-name', () => copy(targets.map((d) => d.name).join('\n')))}
        {@render item('folder', t('Copy the file path'), 'copy-path', () => copy(targets.map(pathOf).join('\n')))}
      </div>
    {/if}
    {#if one && /^https?:/i.test(one.referrer ?? '')}
      {@render item('globe', t('Open the web page'), 'page', () => one.referrer && app.run(() => api.openUrl(one.referrer!)))}
    {/if}
    {#if one && one.kind !== 'torrent' && /^https?:/i.test(one.url)}
      {@render item('down', t('Download again…'), 'again', () => app.openAdd({ url: one.url, referrer: one.referrer, allowDuplicate: true }))}
    {/if}
    {#if app.settings?.cloudScanButton !== false && targets.some((d) => d.status === 'completed')}
      {@render item('scan', one?.cloudState ? t('Scan again') : t('Scan for malware'), 'scan', () => (one ? app.scanInCloud(one) : each(targets.filter(canScan), (d) => api.cloudScan(d.id))), !targets.some(canScan))}
    {/if}
    {#if one?.status === 'completed' && !one.quarantined && app.settings?.virustotalButton !== false}
      {@render item('virus', t('Check this file on VirusTotal'), 'virustotal', () => app.virusTotal(one), app.vtBusy !== null)}
    {/if}
    <div class="my-1 h-px bg-line"></div>
    {@render more('check', t('Select'), 'select')}
    {#if sub === 'select'}
      <div class="ms-5 ps-1 border-s border-line">
        {@render item('list', t('Select all'), 'select-all', () => app.checkAll())}
        {@render item('refresh', t('Invert selection'), 'select-invert', () => check(app.filtered.filter((d) => !targets.includes(d))))}
        {#if one && siteOf(one)}
          {@render item('globe', t('All from {site}', { site: siteOf(one) }), 'select-site', () => check(app.filtered.filter((d) => siteOf(d) === siteOf(one))))}
        {/if}
        {#if one}
          {@render item('filter', t('All with the status: {status}', { status: tc('status', { active: 'Active', queued: 'Queued', paused: 'Paused', completed: 'Completed', failed: 'Failed' }[one.status]) }), 'select-status', () => check(app.filtered.filter((d) => d.status === one.status)))}
        {/if}
      </div>
    {/if}
    {@render item('trash', t('Remove'), 'remove', () => app.askRemove(targets), false, true)}
  </div>
{/if}
