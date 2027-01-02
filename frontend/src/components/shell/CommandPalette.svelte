<script lang="ts">
  import { tick } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import { layout, parts } from '../../lib/shortcuts';
  import Icon from '../Icon.svelte';

  type Item = { id: string; label: string; hint?: string; icon: string; keys?: string; run: () => void };

  let query = $state('');
  let keys = $derived(layout(app.settings?.shortcutKeys));
  const signs = (id: string) => parts(keys.get(id) ?? '', app.platform === 'macos').join('+');
  let index = $state(0);
  let input = $state<HTMLInputElement>();

  const go = (section: string) => () => {
    app.settingsSection = section;
    app.view = 'settings';
  };
  const view = (v: typeof app.view) => () => (app.view = v);

  let actions = $derived<Item[]>([
    { id: 'new', label: t('New download'), icon: 'plus', keys: 'new', run: () => app.openAdd() },
    { id: 'pause', label: t('Pause all'), icon: 'pause', keys: 'pauseAll', run: () => app.run(api.pauseAll) },
    { id: 'resume', label: t('Resume all'), icon: 'play', keys: 'resumeAll', run: () => app.run(api.resumeAll) },
    { id: 'stop', label: t('Stop all (also stops seeding torrents)'), icon: 'stop', run: () => app.run(api.stopAll) },
    { id: 'downloads', label: t('All Downloads'), icon: 'list', run: () => { app.view = 'downloads'; app.statusFilter = 'all'; app.categoryFilter = 'all'; app.kindFilter = 'all'; app.tagFilter = null; } },
    { id: 'grabber', label: 'LinkGrabber', icon: 'link', keys: 'grabber', run: view('grabber') },
    { id: 'search', label: t('Torrent search'), icon: 'search', keys: 'torrentSearch', run: view('search') },
    { id: 'rss', label: t('RSS Feeds'), icon: 'rss', keys: 'rss', run: view('rss') },
    { id: 'stats', label: t('Statistics'), icon: 'gauge', keys: 'stats', run: view('stats') },
    { id: 'history', label: t('Download history'), icon: 'timeMachine', keys: 'history', run: view('history') },
    { id: 'create', label: t('Create torrent'), icon: 'magnet', run: () => (app.createTorrentOpen = true) },
    { id: 'category', label: t('New category'), icon: 'folder', run: () => (app.categoryDialog = { index: null }) },
    { id: 'theme', label: t('Switch between light and dark theme'), icon: 'moon', keys: 'theme', run: () => app.toggleTheme() },
    { id: 'turtle', label: t('Turn alternative speed limits on or off'), icon: 'turtle', keys: 'turtle', run: () => app.toggleAltSpeed() },
    { id: 'scanall', label: t('Scan all'), icon: 'scanAll', run: () => app.scanAllInCloud() },
    { id: 's-settings', label: t('Settings'), icon: 'settings', keys: 'settings', run: go('general') },
    ...[
      ['appearance', 'Appearance', 'palette'],
      ['shortcuts', 'Keyboard shortcuts', 'keyboard'],
      ['language', 'Language', 'lips'],
      ['files', 'Files', 'folder'],
      ['connection', 'Connection', 'link'],
      ['transfer', 'Transfer', 'van'],
      ['browser', 'Browser Integration', 'seed'],
      ['media', 'Media (yt-dlp)', 'film'],
      ['torrent', 'Torrent', 'magnet'],
      ['scheduler', 'Scheduler', 'hourglass'],
      ['logins', 'Site logins', 'users'],
      ['sitelimits', 'Per-site limits', 'gauge'],
      ['siterules', 'Site rules', 'code'],
      ['rules', 'Rename & move rules', 'edit'],
      ['automation', 'When Downloads Finish', 'power'],
      ['cloud', 'Multron Cloud', 'cloud'],
      ['anonymity', 'Privacy', 'eye'],
      ['virustotal', 'VirusTotal', 'plus'],
      ['captcha', 'CAPTCHAs', 'robot'],
      ['security', 'Security', 'lock'],
      ['backup', 'Backup & restore', 'archive'],
      ['about', 'Updates & About', 'info']
    ].map(([id, label, icon]) => ({ id: 's-' + id, label: t(label), hint: t('Settings'), icon, run: go(id) }))
  ]);

  let results = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const acts = q ? actions.filter((a) => a.label.toLowerCase().includes(q) || (a.hint ?? '').toLowerCase().includes(q)) : actions;
    const dls: Item[] = q
      ? app.downloads
          .filter((d) => d.name.toLowerCase().includes(q) || (d.tags ?? []).some((x) => x.toLowerCase().includes(q)))
          .slice(0, 8)
          .map((d) => ({
            id: 'd-' + d.id,
            label: d.name,
            hint: t('Download'),
            icon: d.kind === 'torrent' ? 'magnet' : d.kind === 'media' ? 'film' : 'file',
            run: () => {
              app.view = 'downloads';
              app.statusFilter = 'all';
              app.categoryFilter = 'all';
              app.kindFilter = 'all';
              app.tagFilter = null;
              app.selectedId = d.id;
            }
          }))
      : [];
    return [...acts, ...dls].slice(0, 40);
  });

  $effect(() => {
    if (app.paletteOpen) {
      query = '';
      index = 0;
      tick().then(() => input?.focus());
    }
  });

  $effect(() => {
    if (index >= results.length) index = Math.max(0, results.length - 1);
  });

  function choose(item: Item | undefined) {
    if (!item) return;
    app.paletteOpen = false;
    item.run();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      index = Math.min(results.length - 1, index + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      index = Math.max(0, index - 1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      choose(results[index]);
    }
  }
</script>

{#if app.paletteOpen}
  <div use:dialog={() => (app.paletteOpen = false)} class="fixed inset-0 bg-black/50 backdrop-blur-sm z-[60] flex items-start justify-center pt-[12vh] px-4" role="presentation" onclick={(e) => e.target === e.currentTarget && (app.paletteOpen = false)}>
    <div class="w-full max-w-[580px] bg-menu border border-line rounded-[14px] shadow-2xl overflow-hidden">
      <div class="flex items-center gap-2.5 px-4 h-[50px] border-b border-line">
        <Icon name="search" size={15} class="text-muted" />
        <input bind:this={input} class="flex-1 bg-transparent outline-none text-[14px]" placeholder={t('Type a command, a setting or a download…')} bind:value={query} onkeydown={onKey} />
        <kbd class="text-[10.5px] text-dim border border-line rounded px-1.5 py-[1px]">Esc</kbd>
      </div>
      <div class="max-h-[52vh] overflow-y-auto py-1.5">
        {#each results as r, i (r.id)}
          <button type="button" class="w-full px-4 min-h-[36px] py-1.5 flex items-center gap-3 text-start text-[12.5px] {i === index ? 'bg-accent/15 text-white' : 'text-muted hover:bg-hover'}" onmouseenter={() => (index = i)} onclick={() => choose(r)}>
            <Icon name={r.icon} size={14} class={i === index ? 'text-accent' : ''} />
            <span class="flex-1 min-w-0 leading-snug line-clamp-2 [overflow-wrap:anywhere]" title={r.label}>{r.label}</span>
            {#if r.hint}<span class="text-[11px] text-dim">{r.hint}</span>{/if}
            {#if r.keys && signs(r.keys)}<kbd class="text-[10.5px] text-dim border border-line rounded px-1.5 py-[1px]">{signs(r.keys)}</kbd>{/if}
          </button>
        {:else}
          <p class="px-4 py-6 text-center text-[12px] text-muted">{t('Nothing found.')}</p>
        {/each}
      </div>
      <div class="px-4 py-2 border-t border-line text-[10.5px] text-dim flex gap-4">
        <span>↑ ↓ {t('to move')}</span><span>Enter {t('to open')}</span>{#if signs('palette')}<span>{signs('palette')} {t('opens this anywhere')}</span>{/if}
      </div>
    </div>
  </div>
{/if}
