<script lang="ts">
  import { tick } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { covered } from '../../lib/dialog';
  import { toTop } from '../../lib/downloads';
  import { actionFor, between, pressed, stepped, worksOnControls, worksWhileTyping } from '../../lib/shortcuts';
  import type { Download } from '../../types';

  const TEXT = 'textarea, [contenteditable="true"], input:not([type="checkbox"]):not([type="radio"]):not([type="range"]):not([type="button"])';
  const CONTROL = 'button, a[href], summary, select, input, [role="menuitem"], [role="grid"], [role="radiogroup"], [role="slider"]';

  let targets = $derived(app.checkedItems.length ? app.checkedItems : app.selected ? [app.selected] : []);

  const busy = (d: Download) => d.status === 'active' || d.status === 'queued' || !!d.seeding;
  const rests = (d: Download) => d.status === 'paused' || d.status === 'failed' || (d.kind === 'torrent' && d.status === 'completed' && !d.seeding);

  function each(items: Download[], fn: (d: Download) => Promise<unknown>) {
    return app.run(async () => {
      let problem: unknown = null;
      for (const d of items) await fn(d).catch((e) => (problem ??= e));
      if (problem) throw problem;
    });
  }

  function openSettings(section: string) {
    app.settingsSection = section;
    app.view = 'settings';
  }

  function search() {
    if (!document.querySelector('[data-search]')) app.view = 'downloads';
    tick().then(() => {
      const field = document.querySelector<HTMLInputElement>('[data-search]');
      field?.focus();
      field?.select();
    });
  }

  function toggle(items: Download[]) {
    const stopped = items.filter(rests);
    if (stopped.length) each(stopped, (d) => api.resume(d.id));
    else each(items.filter(busy), (d) => api.pause(d.id));
  }

  function openOne(d: Download) {
    if (d.status !== 'completed') return false;
    if (d.kind === 'torrent') app.run(() => api.showInFolder(d.id));
    else app.openDownload(d);
    return true;
  }

  const ANYWHERE: Record<string, () => unknown> = {
    new: () => app.openAdd(),
    torrentFile: () => app.openAdd({ url: '', kind: 'torrent' }),
    pauseAll: () => app.run(api.pauseAll),
    resumeAll: () => app.run(api.resumeAll),
    search,
    keys: () => openSettings('shortcuts'),
    turtle: () => app.toggleAltSpeed(),
    theme: () => app.toggleTheme(),
    quit: () => api.quit(),
    downloads: () => app.openSection('downloads'),
    torrents: () => (app.sectionShown('torrents') ? app.openSection('torrents') : app.openSection('downloads')),
    torrentSearch: () => (app.view = 'search'),
    rss: () => (app.view = 'rss'),
    stats: () => (app.view = 'stats'),
    grabber: () => (app.view = 'grabber'),
    history: () => (app.view = 'history'),
    settings: () => openSettings('general')
  };

  function onList(id: string): boolean {
    if (app.view !== 'downloads') return false;
    if (id === 'all') {
      app.checkAll();
      return true;
    }
    if (!targets.length) return false;
    const one = targets.length === 1 ? targets[0] : null;
    const queued = targets.filter((d) => d.status === 'queued' || d.kind === 'torrent');
    if (id === 'toggle') toggle(targets);
    else if (id === 'remove') app.askRemove(targets);
    else if (id === 'move') app.moveTo(targets);
    else if (id === 'copyLink') {
      if (window.getSelection()?.toString()) return false;
      app.copy(targets.map((d) => d.url || d.torrent?.source || '').filter(Boolean).join('\n'));
    } else if (id === 'top') each(toTop(queued), (d) => api.moveInQueue(d.id, 'top'));
    else if (id === 'bottom') each(toTop(queued).reverse(), (d) => api.moveInQueue(d.id, 'bottom'));
    else if (!one) return false;
    else if (id === 'open') return openOne(one);
    else if (id === 'folder') app.run(() => api.showInFolder(one.id));
    else if (id === 'rename') app.askRename(one);
    else if (id === 'up' || id === 'down') app.run(() => api.moveInQueue(one.id, id));
    return true;
  }

  function walk(e: KeyboardEvent): boolean {
    if (app.view !== 'downloads' || e.ctrlKey || e.metaKey || e.altKey) return false;
    if (e.key === 'Escape' && app.checked.length) {
      app.clearChecks();
      return true;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return false;
    const next = stepped(app.visibleOrder, app.selectedId, e.key);
    if (!next) return false;
    if (e.shiftKey) {
      app.checkAnchor ??= app.selectedId ?? next;
      app.checked = between(app.visibleOrder, app.checkAnchor, next);
    } else {
      app.checked = [];
      app.checkAnchor = next;
    }
    app.selectedId = next;
    app.reveal?.(next);
    return true;
  }

  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    const keys = pressed(e, app.platform === 'macos');
    const id = actionFor(keys, app.settings?.shortcutKeys, app.settings?.shortcutsEnabled !== false);
    if (id === 'palette' && (app.paletteOpen || !covered())) {
      e.preventDefault();
      app.paletteOpen = !app.paletteOpen;
      return;
    }
    if (covered()) return;
    const el = e.target instanceof Element ? e.target : null;
    if (el?.closest(TEXT)) {
      if (!worksWhileTyping(keys)) return;
    } else if (el?.closest(CONTROL) && !worksOnControls(keys)) return;
    const done = id ? (ANYWHERE[id] ? (ANYWHERE[id](), true) : onList(id)) : walk(e);
    if (done) e.preventDefault();
  }
</script>

<svelte:window onkeydown={onKey} />
