<script lang="ts">
  import { onMount } from 'svelte';
  import { ask } from '../../lib/dialogs';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('browser', () => ({
    installedBrowsers: null as import('../../types').Browser[] | null
  }));

  function extensionBrowser(origin: string) {
    if (origin.startsWith('moz-extension://')) return 'Firefox';
    if (origin.startsWith('safari-web-extension://')) return 'Safari';
    return 'Chrome / Edge / Brave / Opera / Vivaldi';
  }

  async function removeExtension(origin: string) {
    const name = extensionBrowser(origin);
    const sure = await ask(t('Remove the Multron Download Manager extension from {name}? It removes itself within half a minute while the browser is open.', { name }), {
      title: t('Remove from browser'),
      kind: 'warning'
    });
    if (!sure) return;
    try {
      app.settings = await api.removeExtension(origin);
      app.toast('success', t('The extension removes itself from {name} within half a minute while the browser is open.', { name }));
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  function setupFor(id: string) {
    app.extensionSetupBrowser = id;
    app.extensionSetupOpen = true;
  }

  async function removeEverywhere() {
    const sure = await ask(t('Remove the Multron Download Manager extension from every browser and forget all connections? Multron Download Manager also stops registering itself with your browsers. You can install it again at any time.'), {
      title: t('Remove completely'),
      kind: 'warning'
    });
    if (!sure) return;
    try {
      app.settings = await api.removeExtensionEverywhere();
      if (draft) {
        draft.trustedExtensions = [];
        draft.extensionSetupDone = false;
      }
      app.toast('success', t('The extension removes itself from every open browser within half a minute.'));
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  const STATES = {
    ok: { label: 'Connected', box: 'border-ok/30 bg-ok/2', color: 'text-ok', icon: 'check' },
    attention: { label: 'Needs attention', box: 'border-warn/40 bg-warn/2', color: 'text-warn', icon: 'alert' },
    missing: { label: 'Not connected', box: 'border-bad/30 bg-bad/2', color: 'text-bad', icon: 'x' },
    unknown: { label: 'Installed', box: 'border-line bg-subtle/40', color: 'text-dim', icon: 'globe' }
  } as const;

  async function look() {
    try {
      own.installedBrowsers = await api.browserList();
    } catch {
      own.installedBrowsers ??= [];
    }
  }

  $effect(() => {
    void app.settings?.trustedExtensions;
    void look();
  });

  onMount(() => {
    const again = setInterval(() => document.hidden || look(), 10000);
    return () => clearInterval(again);
  });
</script>

<div class="flex items-center gap-2 text-[12px] mb-2">
  <span class="w-[8px] h-[8px] rounded-full {page.bridge?.running ? 'bg-ok' : 'bg-bad'}"></span>
  {page.bridge?.running ? t('Listening on {address}', { address: `127.0.0.1:${page.bridge.port}` }) : page.bridge?.error ?? t('Not running')}
</div>
{@render toggle('Enable the browser extension bridge', 'A local-only endpoint (127.0.0.1) the Multron Download Manager extension uses to send downloads.', draft.bridgeEnabled, (v) => (draft!.bridgeEnabled = v))}
{@render row('Bridge port', 'Must match the port set in the extension (default 6801).')}
<input aria-label={t('Bridge port')} type="number" min="1024" max="65535" class="field !w-[120px] mt-1" bind:value={draft.bridgePort} />
{@render toggle('Click\'n\'Load for link-protection sites', 'On by default. Link-protection sites (filecrypt, keeplinks, linkcrypt and others) have a Click\'n\'Load button that sends their links to a download manager. Their links then open here for review, together with the archive passwords. If such a page shows a CAPTCHA, solve it in the browser first; Multron Download Manager never solves CAPTCHAs by itself.', draft.clickNLoad, (v) => (draft!.clickNLoad = v))}
<div class="ps-[42px] {draft.clickNLoad ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle('Only from known link-protection sites', 'Click\'n\'Load links are accepted only from known link-protection sites, not from any web page.', draft.clickNLoadKnownOnly, (v) => (draft!.clickNLoadKnownOnly = v))}
</div>
{@render toggle('Show a progress window for each browser download', 'On by default. Downloads the browser extension sends start right away and a small window shows their progress, speed and details, with a speed limiter and what to do when they finish. With Ask before every download on, that window asks first.', draft.progressWindow, (v) => (draft!.progressWindow = v))}
{@render toggle('Ask before every download', 'On by default. Every download the browser extension sends opens its own small window, separate from the main window, where you can change the folder, the file name, the quality or the SHA-256. The download then starts in that window with its progress and details, and also appears in the main list.', draft.confirmBrowserDownloads, (v) => (draft!.confirmBrowserDownloads = v))}
{@render toggle('Show only the options the site needs', 'On by default. On sites that only have sound, such as SoundCloud or Bandcamp, the extension menu and the new download window show only the audio formats, without video qualities or video formats.', draft.siteOptions, (v) => (draft!.siteOptions = v))}
{@render toggle('Show the download icon in fullscreen videos', 'On by default. When a video plays in fullscreen, the browser extension shows a small download icon in the top-left corner. Its × button hides it on that page only; turn this off to hide it everywhere.', draft.fullscreenVideoButton, (v) => (draft!.fullscreenVideoButton = v))}
{@render row('Ignore files smaller than (KB)', 'Smaller files stay in the browser. 1024 KB is 1 MB, and 0 takes every file.')}
<input aria-label={t('Ignore files smaller than (KB)')} type="number" min="0" class="field !w-[120px] mt-1" data-min-size bind:value={draft.browserMinSizeKb} />
{@render group('Download window')}
{@render toggle('Remember the folder I choose', 'The new download window opens with the folder you saved to last time. Turn this off to forget it and use the default download folder again.', draft.rememberDir, (v) => { draft!.rememberDir = v; if (!v) draft!.rememberedDir = ''; })}
{#if draft.rememberDir && draft.rememberedDir}
  <div class="ps-[42px] flex items-center gap-2 text-[11.5px] text-muted min-w-0 mb-1.5">
    <Icon name="folder" size={12} class="flex-shrink-0" />
    <span class="truncate" title={draft.rememberedDir}>{draft.rememberedDir}</span>
    <button type="button" class="btn !py-0.5 !px-2 !text-[11px] flex-shrink-0" onclick={() => (draft!.rememberedDir = '')}>{t('Forget')}</button>
  </div>
{/if}
{#if draft.rememberDir && draft.rememberedTorrentDir}
  <div class="ps-[42px] flex items-center gap-2 text-[11.5px] text-muted min-w-0 mb-1.5">
    <Icon name="magnet" size={12} class="flex-shrink-0" />
    <span class="truncate" title={draft.rememberedTorrentDir}>{draft.rememberedTorrentDir}</span>
    <button type="button" class="btn !py-0.5 !px-2 !text-[11px] flex-shrink-0" onclick={() => (draft!.rememberedTorrentDir = '')}>{t('Forget')}</button>
  </div>
{/if}
{@render toggle('Remember what to do when a download finishes', 'The choices on the When finished tab of the download window are kept for the next downloads.', draft.askRememberFinish, (v) => { draft!.askRememberFinish = v; if (!v) { draft!.askOpenFile = false; draft!.askOpenFolder = false; draft!.askCloseWindow = false; } })}
<div class="ps-[42px] {draft.askRememberFinish ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle('Open the file when this download finishes', '', draft.askOpenFile, (v) => (draft!.askOpenFile = v))}
  {@render toggle('Open its folder when this download finishes', '', draft.askOpenFolder, (v) => (draft!.askOpenFolder = v))}
  {@render toggle('Close this window when this download finishes', '', draft.askCloseWindow, (v) => (draft!.askCloseWindow = v))}
</div>
{@render group('Install the extension')}
<p class="text-[12px] text-muted leading-relaxed">
  {t('The setup assistant finds your browsers, prepares the extension folder, opens the extensions page and connects the extension automatically.')}
  {t('Connected extensions')}: <span class="text-white">{app.settings?.trustedExtensions.length ?? 0}</span>
</p>
{@render group('Installed browsers')}
{#if own.installedBrowsers === null}
  <p class="text-[12px] text-muted">{t('Looking for browsers…')}</p>
{:else if own.installedBrowsers.length === 0}
  <p class="text-[12px] text-muted">{t('No supported browser was found. Open the extension folder and load it from your browser’s extensions page.')}</p>
{:else}
  <div class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,310px),1fr))] gap-2 mt-1">
    {#each own.installedBrowsers as b (b.id)}
      {@const state = STATES[b.extension ?? 'unknown']}
      <div class="flex flex-wrap items-center gap-2 p-2 rounded-[9px] border {state.box} text-[12px]" data-extension={b.extension ?? 'unknown'}>
        <Icon name={state.icon} size={15} class="{state.color} flex-shrink-0" />
        <div class="min-w-0 flex-auto leading-tight">
          <div class="font-medium truncate" title={b.path}>{b.name}</div>
          <div class="text-[10.5px] text-dim">{b.engine === 'firefox' ? 'Firefox' : 'Chromium'} · <span class={state.color}>{t(state.label)}</span></div>
        </div>
        <button class="btn !h-[26px] ms-auto" onclick={() => setupFor(b.id)}><Icon name="puzzle" size={12} />{t(b.extension === 'ok' ? 'Reinstall' : 'Install extension')}</button>
      </div>
    {/each}
  </div>
{/if}
{@render group('Connected extensions')}
{#if !app.settings?.trustedExtensions.length}
  <p class="text-[12px] text-muted">{t('None yet.')}</p>
{/if}
{#if app.settings?.trustedExtensions.length}
  <div class="mt-3 space-y-1.5">
    {#each app.settings.trustedExtensions as o (o)}
      <div class="flex flex-wrap items-center gap-2 p-2 rounded-[9px] border border-line bg-subtle/40 text-[12px]">
        <Icon name="puzzle" size={13} class="text-accent flex-shrink-0" />
        <div class="min-w-[min(240px,calc(100%-30px))] flex-1">
          <div class="font-medium">{extensionBrowser(o)}</div>
          <div class="mono text-dim truncate" title={o}>{o}</div>
        </div>
        <button class="btn !h-[26px]" onclick={() => (app.extensionSetupOpen = true)}><Icon name="refresh" size={12} />{t('Reinstall')}</button>
        <button class="btn btn-danger !h-[26px]" onclick={() => removeExtension(o)}><Icon name="trash" size={12} />{t('Remove from browser')}</button>
      </div>
    {/each}
  </div>
{/if}
<div class="flex gap-2 mt-3 flex-wrap">
  <button class="btn btn-accent" onclick={() => (app.extensionSetupOpen = true)}>
    <Icon name="puzzle" size={13} />{t('Open setup assistant')}
  </button>
  <button class="btn" onclick={() => app.run(async () => api.openPath(await api.extensionDir()))}>
    <Icon name="folderOpen" size={13} />{t('Open extension folder')}
  </button>
  <button class="btn btn-danger" onclick={removeEverywhere}>
    <Icon name="trash" size={13} />{t('Remove completely')}
  </button>
  <button class="btn" onclick={() => api.openUrl('https://github.com/Multron-Community/Multron-Download-Manager/releases/latest')}>
    <Icon name="globe" size={13} />{t('Open releases page')}
  </button>
</div>
