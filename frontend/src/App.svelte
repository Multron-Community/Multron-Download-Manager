<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { startZoom } from './lib/zoom';
  import { listen } from '@tauri-apps/api/event';
  import { app } from './lib/store.svelte';
  import { t } from './lib/i18n.svelte';
  import { api, errorText } from './lib/api';
  import { applyAppearance, isStill, resolveTheme } from './lib/theme';
  import { setPace } from './lib/rain';
  import { endSplash, rememberSplash, scenery, splashDone, watchStart } from './lib/splash';
  import { drawParts, reportReady } from './lib/display';
  import { builtinBackground } from './lib/backgrounds';
  import { canvasBlur, prepareWallpaper } from './lib/wallpaper';
  import { bytes, speed } from './lib/format';
  import Sidebar from './components/shell/Sidebar.svelte';
  import CommandPalette from './components/shell/CommandPalette.svelte';
  import ShortcutKeys from './components/shell/ShortcutKeys.svelte';
  import { covered, dialog } from './lib/dialog';
  import Icon from './components/Icon.svelte';
  import Header from './components/shell/Header.svelte';
  import DownloadList from './components/downloads/DownloadList.svelte';
  import TorrentView from './components/torrents/TorrentView.svelte';
  import DetailsPane from './components/downloads/DetailsPane.svelte';
  import StatusBar from './components/shell/StatusBar.svelte';
  import NewTaskModal from './components/downloads/NewTaskModal.svelte';
  import Dialogs from './components/shell/Dialogs.svelte';
  import VirusTotalPicker from './components/cloud/VirusTotalPicker.svelte';
  import PlaybackDialog from './components/torrents/PlaybackDialog.svelte';
  import ExtensionSetup from './components/settings/ExtensionSetup.svelte';
  import BatchModal from './components/downloads/BatchModal.svelte';
  import LockScreen from './components/shell/LockScreen.svelte';
  import StartTimeDialog from './components/downloads/StartTimeDialog.svelte';
  import NewLinkDialog from './components/downloads/NewLinkDialog.svelte';
  import { lock } from './lib/lock.svelte';
  import CreateTorrentModal from './components/torrents/CreateTorrentModal.svelte';
  import type { Component } from 'svelte';

  const VIEWS: Record<string, () => Promise<{ default: Component }>> = {
    settings: () => import('./components/settings/SettingsView.svelte'),
    rss: () => import('./components/views/RssView.svelte'),
    search: () => import('./components/views/SearchView.svelte'),
    grabber: () => import('./components/views/LinkGrabberView.svelte'),
    stats: () => import('./components/views/StatsView.svelte'),
    history: () => import('./components/views/HistoryView.svelte')
  };

  let initError = $state<string | null>(null);

  $effect(() => {
    const a = app.appearancePreview ?? app.settings;
    if (a && app.ready) {
      applyAppearance({
        theme: a.theme,
        accentColor: a.accentColor,
        accentCustom: a.accentCustom,
        accentContrast: a.accentContrast,
        accentText: a.accentText,
        buttonColor: a.buttonColor,
        glassEffect: a.glassEffect,
        hoverGlow: a.hoverGlow,
        clickRipple: a.clickRipple,
        stateGlow: a.stateGlow,
        motion: a.motion,
        effectsOff: a.effectsOff,
        drawParts: app.drawPartsPreview ?? drawParts(a.drawQuality, a.drawCustomOff, app.platform),
        headingColor: a.headingColor,
        lightBrightness: a.lightBrightness,
        darkBrightness: a.darkBrightness,
        roundedCorners: a.roundedCorners,
        transparency: a.transparency,
        backdropMaterial: a.backdropMaterial,
        transparencyLevel: a.transparencyLevel,
        wallpaper: !!wallpaperUrl,
        wallpaperOpacity: a.backgroundOpacity
      });
    }
  });

  $effect(() => {
    if (app.ready && app.settings) rememberSplash(app.settings);
  });
  $effect(() => {
    if (app.mandatoryUpdate) endSplash();
  });

  $effect(() => {
    document.documentElement.classList.toggle('names-hidden', app.settings?.privacyBlurNames === true);
  });

  let wallpaperSource = $state<string | null>(null);
  let wallpaperUrl = $state<string | null>(null);
  let wallpaperFor = '';
  $effect(() => {
    const path = (app.appearancePreview ?? app.settings)?.backgroundImage ?? '';
    if (path === wallpaperFor) return;
    wallpaperFor = path;
    if (!path) {
      wallpaperSource = null;
      return;
    }
    const builtin = builtinBackground(path);
    if (builtin) {
      wallpaperSource = builtin.image;
      return;
    }
    api.backgroundData(path).then((url) => {
      if (wallpaperFor === path) wallpaperSource = url;
    }).catch(() => (wallpaperSource = null));
  });
  let wallpaperBlur = $derived.by(() => {
    const a = app.appearancePreview ?? app.settings;
    return a?.backgroundBlurOn === false ? 0 : Math.max(0, a?.backgroundBlur ?? 0);
  });
  let cssBlur = $derived(canvasBlur ? 0 : wallpaperBlur);
  let viewSize = $state(0);
  let wallpaperJob = 0;
  function showWallpaper(url: string | null) {
    if (wallpaperUrl?.startsWith('blob:') && wallpaperUrl !== url) URL.revokeObjectURL(wallpaperUrl);
    wallpaperUrl = url;
  }
  $effect(() => {
    const src = wallpaperSource;
    const blur = wallpaperBlur;
    if (blur > 0) void viewSize;
    const job = ++wallpaperJob;
    if (!src) {
      showWallpaper(null);
      return;
    }
    const timer = setTimeout(() => {
      prepareWallpaper(src, blur)
        .then((url) => {
          if (job === wallpaperJob) showWallpaper(url);
          else if (url.startsWith('blob:')) URL.revokeObjectURL(url);
        })
        .catch(() => job === wallpaperJob && showWallpaper(src));
    }, untrack(() => wallpaperUrl) ? 150 : 0);
    return () => clearTimeout(timer);
  });
  let dragging = $state(false);

  onMount(() => {
    splashDone('interface');
    watchStart();
    api.startReached('interface').catch(() => {});
    lock.start().finally(() =>
      app
        .init()
        .then(() => api.startReached('ready').catch(() => {}))
        .catch((e) => (initError = errorText(e)))
        .finally(() => endSplash())
    );
    reportReady();
    const stopZoom = startZoom();

    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload;
        if (p.type === 'enter' || p.type === 'over') dragging = true;
        else if (p.type === 'leave') dragging = false;
        else if (p.type === 'drop') {
          dragging = false;
          const torrent = p.paths.find((x) => x.toLowerCase().endsWith('.torrent'));
          if (torrent) app.openAdd({ url: '', kind: 'torrent' }, torrent);
        }
      })
      .then((fn) => (unlisten = fn))
      .catch(() => {});

    const IDLE_MS = 10000;
    let windowShown = true;
    let idle = false;
    let idleTimer = 0;
    let paused = false;
    const markHidden = () => {
      const hidden = !windowShown || document.visibilityState === 'hidden';
      setPace(hidden, idle);
      if (paused === (hidden || idle)) return;
      paused = !paused;
      document.documentElement.style.setProperty('--loops', paused ? 'paused' : 'running');
    };
    const wake = () => {
      clearTimeout(idleTimer);
      idleTimer = window.setTimeout(() => {
        idle = true;
        markHidden();
      }, IDLE_MS);
      if (idle) {
        idle = false;
        markHidden();
      }
    };
    const onFocus = () => wake();
    const onBlur = () => {
      clearTimeout(idleTimer);
      idle = true;
      markHidden();
    };
    const activity = ['pointermove', 'pointerdown', 'keydown', 'wheel'] as const;
    for (const type of activity) window.addEventListener(type, wake, { passive: true, capture: true });
    window.addEventListener('focus', onFocus);
    window.addEventListener('blur', onBlur);
    wake();
    let unlistenVisibility: (() => void) | undefined;
    listen<boolean>('main-visibility', (e) => {
      windowShown = e.payload;
      markHidden();
    })
      .then((fn) => (unlistenVisibility = fn))
      .catch(() => {});
    const win = getCurrentWindow();
    Promise.all([win.isVisible(), win.isMinimized()])
      .then(([visible, minimized]) => {
        windowShown = visible && !minimized;
        markHidden();
      })
      .catch(() => {});
    document.addEventListener('visibilitychange', markHidden);

    const onPaste = (e: ClipboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (covered() || (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA'))) return;
      const text = e.clipboardData?.getData('text')?.trim();
      if (text && /^(https?:\/\/|magnet:)/i.test(text)) app.openAdd({ url: text });
    };
    window.addEventListener('paste', onPaste);
    let resizeTimer = 0;
    const onResize = () => {
      clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => (viewSize = window.innerWidth * 10000 + window.innerHeight), 400);
    };
    window.addEventListener('resize', onResize);
    return () => {
      clearTimeout(resizeTimer);
      window.removeEventListener('resize', onResize);
      unlisten?.();
      unlistenVisibility?.();
      document.removeEventListener('visibilitychange', markHidden);
      clearTimeout(idleTimer);
      for (const type of activity) window.removeEventListener(type, wake, { capture: true });
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('paste', onPaste);
      stopZoom();
    };
  });

  function updateLater() {
    app.mandatoryUpdate = null;
    api.mandatoryUpdateLater().catch(() => {});
  }

  function retryUpdate() {
    if (app.mandatoryUpdate) app.mandatoryUpdate = { ...app.mandatoryUpdate, phase: 'downloading', error: null };
    api.retryMandatoryUpdate().catch(() => {});
  }
</script>

{#if wallpaperUrl}
  <div class="fixed inset-0 -z-10 overflow-hidden pointer-events-none">
    <div class="absolute bg-cover bg-center" style={cssBlur ? `inset: -${cssBlur * 2}px; filter: blur(${cssBlur}px) saturate(1.15); background-image: url(${wallpaperUrl}); transform: translateZ(0);` : `inset: 0; background-image: url(${wallpaperUrl}); transform: translateZ(0);`}></div>
  </div>
{/if}
<div class="app-root w-screen h-screen bg-bg flex flex-col overflow-hidden {app.stats.downloadSpeed > 0 || app.stats.uploadSpeed > 0 ? 'busy' : ''}" class:covered={!!app.mandatoryUpdate}>
  {#if initError}
    <div class="m-auto text-center space-y-2">
      <p class="text-bad text-[14px]">Multron Download Manager could not start</p>
      <p class="text-muted text-[12px] mono">{initError}</p>
    </div>
  {:else if app.ready}
    <div class="app-shell flex-1 flex overflow-hidden min-h-0">
      <Sidebar />
      {#if VIEWS[app.view]}
        {#key app.view}
          {#await VIEWS[app.view]()}
            <div class="flex-1 bg-bg"></div>
          {:then view}
            <div class="view-enter flex-1 flex min-w-0 min-h-0 overflow-hidden">
              <view.default />
            </div>
          {/await}
        {/key}
      {:else}
        <div class="flex-1 flex flex-col min-w-0 min-h-0">
          <Header />
          {#if app.inTorrents}
            <TorrentView />
          {:else}
            <DownloadList />
          {/if}
          {#if app.itemDrag}
            <div class="fixed z-[200] pointer-events-none px-2.5 py-1.5 rounded-[8px] border text-[12px] shadow-lg max-w-[320px] truncate {app.itemDrag.over ? 'border-accent bg-accent text-white' : 'border-line bg-menu'}" style="left: {app.itemDrag.x + 14}px; top: {app.itemDrag.y + 10}px">
              {app.itemDrag.over ? t('Move to {name}', { name: app.categoryLabel(app.itemDrag.over as never) }) : app.itemDrag.label}
            </div>
          {/if}
          {#if app.selected}
            <DetailsPane item={app.selected} />
          {/if}
        </div>
      {/if}
    </div>
    <StatusBar />
  {/if}
</div>

{#if dragging}
  <div class="fixed inset-0 z-40 bg-accent-strong/15 border-2 border-dashed border-accent m-2 rounded-[14px] flex items-center justify-center pointer-events-none">
    <span class="text-[15px] font-semibold text-center px-6">{t('Drop .torrent files here to add them')}</span>
  </div>
{/if}

<NewTaskModal
  onAdded={(id) => {
    const done = app.addDone;
    app.addDone = null;
    done?.(id);
  }}
/>
<ExtensionSetup />
<BatchModal />
<CreateTorrentModal />
<Dialogs />
<StartTimeDialog />
<NewLinkDialog />
<LockScreen />
<VirusTotalPicker />
<PlaybackDialog />

{#if app.mandatoryUpdate}
  {@const u = app.mandatoryUpdate}
  {@const p = app.appUpdateProgress}
  {@const pct = p?.total ? Math.min(100, Math.round((p.downloaded / p.total) * 100)) : null}
  {#snippet about()}
    <h2 class="text-[16px] font-semibold">{t('Updating Multron Download Manager to {version}', { version: u.version })}</h2>
    <p class="text-[12.5px] text-muted leading-[18px] min-h-[54px] flex items-center">{u.phase === 'installing' ? t('Installing the update. Multron Download Manager restarts by itself.') + (u.asksPassword ? ' ' + t('Your system may ask for your password.') : '') : t('Downloading the update. Press Later to use the app now; the update is then installed at the next start.')}</p>
  {/snippet}
  {#snippet bar(quiet = false)}
    <div class="w-full rounded-full overflow-hidden {quiet ? 'h-[4px] track' : 'h-[6px] bg-line'}">
      <div class="h-full rounded-full {quiet ? 'fill' : 'bg-accent'} transition-[width] duration-300 {pct === null || u.phase === 'installing' ? 'progress-live w-full' : ''}" style={pct !== null && u.phase !== 'installing' ? `width: ${pct}%` : ''}></div>
    </div>
  {/snippet}
  {#snippet figures()}
    <p class="text-[11.5px] text-dim mono tabular-nums h-[16px] leading-[16px] w-full truncate">{u.phase === 'installing' || !p ? '' : (pct !== null ? pct + '% · ' : '') + bytes(p.downloaded) + (p.total ? ' / ' + bytes(p.total) : '') + ' · ' + speed(p.speed)}{u.error ? ' · ' + t('Retrying…') : ''}</p>
    {#if u.phase === 'downloading'}<button class="btn" data-update-later onclick={updateLater}>{t('Later')}</button>{/if}
  {/snippet}
  {@const light = resolveTheme(app.settings?.theme ?? 'system') === 'light'}
  {@const scene = u.phase !== 'failed' && !isStill(app.settings?.motion)}
  <div class="fixed inset-0 z-[80] flex items-center justify-center p-6 cover {scene ? `splash sheet ${light ? 'light' : ''} ${document.documentElement.classList.contains('motion-off') ? 'still' : 'moves'}` : ''}" role="alertdialog" aria-live="polite" use:dialog>
    {#if scene}
      <div class="w-full flex flex-col items-center" data-update-scene>
        <div use:scenery={light}></div>
        <div class="under">
          {@render bar(true)}
        </div>
        <div class="w-full max-w-[460px] mt-5 flex flex-col items-center text-center gap-2">
          {@render about()}
          {@render figures()}
        </div>
      </div>
    {:else}
      <div class="w-full max-w-[420px] min-h-[250px] bg-menu border border-line rounded-[16px] shadow-2xl p-6 flex flex-col items-center justify-center text-center gap-4">
        <img src="/logo.png" alt="" class="w-16 h-16 rounded-full" />
        {#if u.phase === 'failed'}
          <h2 class="text-[16px] font-semibold">{t('Multron Download Manager could not update')}</h2>
          <p class="text-[12.5px] text-muted leading-relaxed">{t('The update will be tried again the next time Multron Download Manager starts. You can keep using this version until then.')}</p>
          {#if u.error}<p class="text-[11.5px] text-bad break-words">{u.error}</p>{/if}
          <div class="flex flex-wrap justify-center gap-2">
            {#if u.page}<button class="btn" data-update-page onclick={() => api.openUrl(u.page!)}><Icon name="globe" size={13} />{t('Open releases page')}</button>{/if}
            <button class="btn" onclick={() => (app.mandatoryUpdate = null)}>{t('Continue')}</button>
            <button class="btn btn-accent" data-default onclick={retryUpdate}><Icon name="refresh" size={13} />{t('Retry')}</button>
          </div>
        {:else}
          {@render about()}
          {@render bar()}
          {@render figures()}
        {/if}
      </div>
    {/if}
  </div>
{/if}
<CommandPalette />
<ShortcutKeys />
