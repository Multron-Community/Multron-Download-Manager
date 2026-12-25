<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t, i18n } from '../../lib/i18n.svelte';
  import { date } from '../../lib/format';
  import type { UpdateReport } from '../../types';
  import Icon from '../Icon.svelte';
  import UpdatePanel from './UpdatePanel.svelte';
  import { page, remember, type ToolId, clock } from '../../lib/settings-page.svelte';
  import { chip, pkgHint, autoSwitch, progressBar, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('about', () => ({
    checkingOne: null as string | null
  }));

  let updateProgress = $derived(app.appUpdateProgress && !app.appUpdateProgress.done ? app.appUpdateProgress : null);

  let appStatus = $derived.by((): { text: string; tone: 'ok' | 'warn' | 'bad' | 'muted'; busy: boolean } | null => {
    const m = app.mandatoryUpdate;
    if (m?.phase === 'installing') return { text: t('Installing Multron Download Manager {version}. The app restarts by itself.', { version: m.version }), tone: 'muted', busy: true };
    if (m?.phase === 'failed') return { text: t('The update to {version} could not be installed: {error}', { version: m.version, error: m.error ?? '' }), tone: 'bad', busy: false };
    if (updateProgress) return { text: t('Downloading {name}', { name: updateProgress.tool }), tone: 'muted', busy: true };
    if (app.updateBusy || m?.phase === 'downloading') return { text: app.appUpdateProgress?.done ? t('Checking the signature and SHA-256 of the download…') : t('Starting the download…'), tone: 'muted', busy: true };
    if (app.updateReady) return { text: t('Multron Download Manager {version} is downloaded and ready.', { version: app.updateReady.version }), tone: 'ok', busy: false };
    return null;
  });

  async function skipUpdate(version: string) {
    if (!app.settings || !draft) return;
    draft.skippedUpdate = version;
    await app.saveSettings({ ...app.settings, skippedUpdate: version });
    await checkOne('app');
  }

  const PLATFORM_NAMES: Record<string, string> = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };

  type ChipTone = 'ok' | 'warn' | 'bad' | 'muted';

  const COMPONENTS: { id: ToolId; name: string; icon: string; desc: string; setting: 'ytdlpAutoUpdate' | 'ffmpegAutoUpdate' | 'denoAutoUpdate' }[] = [
    { id: 'ytdlp', name: 'yt-dlp', icon: 'film', desc: 'Reads videos and music from YouTube and many other sites. Sites change often, so it needs frequent updates.', setting: 'ytdlpAutoUpdate' },
    { id: 'ffmpeg', name: 'FFmpeg', icon: 'disc', desc: 'Joins video and audio into one file and converts media formats.', setting: 'ffmpegAutoUpdate' },
    { id: 'deno', name: 'Deno', icon: 'code', desc: 'Runs the scripts some sites need before yt-dlp can read them, for example YouTube.', setting: 'denoAutoUpdate' }
  ];

  function updateCount(r: UpdateReport) {
    return (r.app.hasUpdate && !r.appManagedBy ? 1 : 0) + r.components.filter((c) => c.updateAvailable).length;
  }

  function componentState(c: UpdateReport['components'][number]): [ChipTone, string] {
    if (!c.installed && c.managed && c.error) return ['bad', 'Not working'];
    if (!c.installed) return ['muted', 'Not installed'];
    if (!c.managed) return ['muted', 'From your system'];
    if (c.error) return ['bad', 'Could not check'];
    if (c.updateAvailable) return ['warn', 'Update available'];
    return ['ok', 'Up to date'];
  }

  async function checkOne(id: 'app' | ToolId) {
    if (!page.updates) return page.checkUpdates();
    own.checkingOne = id;
    try {
      if (id === 'app') {
        const appInfo = await api.checkAppUpdate();
        page.updates = { ...page.updates, app: appInfo };
      } else {
        const info = await api.checkComponent(id);
        page.updates = { ...page.updates, components: page.updates.components.map((x) => (x.id === id ? info : x)) };
      }
      page.checkedTimes = { ...page.checkedTimes, [id]: Date.now() };
    } catch (e) {
      app.toast('error', errorText(e));
    } finally {
      own.checkingOne = null;
    }
  }

  onMount(() => {
    if (page.autoChecked) return;
    page.autoChecked = true;
    page.checkUpdates();
  });
</script>

{#snippet checkButton(id: 'app' | ToolId)}
  <button class="btn !h-[28px] !px-2.5 !text-[11.5px]" disabled={page.checking || own.checkingOne !== null} title={page.checkedTimes[id] ? t('Last checked {time}', { time: date(page.checkedTimes[id], i18n.lang) }) : ''} onclick={() => checkOne(id)}><Icon name="refresh" size={12} class={page.checking || own.checkingOne === id ? 'animate-spin' : ''} />{t('Check')}</button>
{/snippet}

<div class="flex items-center gap-4 mb-4">
  <img src="/logo.png" alt="" class="w-14 h-14 rounded-full" />
  <div class="flex-1 min-w-0">
    <div class="text-[15px] font-semibold">Multron Download Manager</div>
    <div class="text-[12px] text-muted break-words">{t('Version')} {app.version} · {PLATFORM_NAMES[app.platform] ?? app.platform} · © 2026 Multron Community · <button class="underline" onclick={() => api.openUrl('https://github.com/Multron-Community/Multron-Download-Manager/blob/main/LICENSE')}>GPL-3.0-or-later</button></div>
  </div>
</div>

{@render group('Updates')}
<UpdatePanel
  {draft}
  updates={page.updates}
  checking={page.checking}
  pending={page.updates ? updateCount(page.updates) : 0}
  failed={!!page.updates && (!!page.updates.app.error || page.updates.components.some((c) => c.managed && !!c.error))}
  status={appStatus}
  progress={updateProgress}
  set={(patch) => Object.assign(draft!, patch)}
  onCheck={page.checkUpdates}
  onSkip={skipUpdate}
/>
{#if page.updates?.appManagedBy}
  <div class="rounded-[12px] border border-line bg-panel p-3.5 text-[11.5px] text-muted" data-managed-by={page.updates.appManagedBy}>{page.updates.appManagedBy === 'flatpak' ? t('This copy is installed from Flathub, so your software center updates it.') : page.updates.appManagedBy === 'aur' ? t('This copy is installed from the AUR, so pacman or your AUR helper updates it.') : page.updates.appManagedBy === 'msstore' ? t('This copy is installed from the Microsoft Store, so the Store updates it.') : page.updates.appManagedBy === 'distro' ? t('This copy comes from your distribution, so your package manager updates it.') : t('This copy is installed from the Snap Store, so snap updates it.')}</div>
{/if}

<h4 class="text-[12.5px] font-semibold mt-5 mb-2">{t('Helper programs')}</h4>
<div class="space-y-2.5">
  {#each COMPONENTS as c (c.id)}
    {@const info = page.updates?.components.find((x) => x.id === c.id)}
    {@const auto = draft[c.setting]}
    <div class="rounded-[12px] border border-line bg-panel p-3.5 space-y-2.5">
      <div class="flex items-start gap-3 flex-wrap">
        <div class="w-9 h-9 rounded-[10px] file-badge flex items-center justify-center flex-shrink-0"><Icon name={c.icon} size={16} /></div>
        <div class="flex-1 min-w-[200px]">
          <div class="flex items-center gap-2 flex-wrap">
            <span class="text-[13px] font-semibold">{c.name}</span>
            {#if info}{@render chip(componentState(info))}{/if}
          </div>
          <p class="text-[11.5px] text-muted leading-snug mt-0.5">{t(c.desc)}</p>
          {#if info && (info.installed || info.latest)}
            <div class="text-[11.5px] mono text-dim mt-1 truncate" title={info.path ?? ''}>{info.installed ? `${t('Installed')} ${info.installed}` : t('Not installed')}{info.latest ? ` · ${c.id === 'ffmpeg' ? t('Newest build') : t('Newest')} ${info.latest}` : ''}{page.checkedTimes[c.id] ? ` · ${t('Checked at {time}', { time: clock(page.checkedTimes[c.id]) })}` : ''}</div>
          {/if}
          {#if info?.error}<div class="text-[11.5px] text-bad mt-1 break-words">{info.error}</div>{/if}
        </div>
        <div class="flex-shrink-0 flex items-center gap-2 flex-wrap ms-auto">
          {@render checkButton(c.id)}
          {#if info && !page.tools?.systemTools && (info.updateAvailable || !info.installed)}
            <button class="btn {info.updateAvailable ? 'btn-primary' : ''}" disabled={page.toolBusy !== null} onclick={() => page.runTool(c.id)}>{page.toolBusy === c.id ? t('Downloading…') : info.updateAvailable ? t('Update now') : t('Install')}</button>
          {/if}
        </div>
      </div>
      {#if app.toolProgress && app.toolProgress.tool.startsWith(c.name)}
        {@render progressBar(app.toolProgress)}
      {:else if page.toolBusy === c.id}
        <div class="flex items-center gap-2 text-[11.5px] rounded-[8px] px-2.5 py-2 bg-subtle/60 text-muted"><Icon name="refresh" size={12} class="animate-spin flex-shrink-0" />{t('Starting the download…')}</div>
      {/if}
      {#if info && !info.managed && info.installed}
        <div class="text-[11.5px] text-muted">{t('This copy comes from your system, so your package manager updates it.')}</div>
      {:else if page.tools?.systemTools}
        {#if c.id !== 'deno'}
          {@render pkgHint(c.id === 'ytdlp' ? 'yt-dlp' : 'ffmpeg')}
        {/if}
      {:else}
        {@render autoSwitch(auto, (v) => (draft![c.setting] = v), auto ? t('Updated in the background when nothing is downloading with it.') : t('Only updated when you press Update now.'))}
      {/if}
    </div>
  {/each}

  <div class="rounded-[12px] border border-line bg-panel p-3.5 flex items-start gap-3 flex-wrap">
    <div class="w-9 h-9 rounded-[10px] file-badge flex items-center justify-center flex-shrink-0"><Icon name="puzzle" size={16} /></div>
    <div class="flex-1 min-w-0">
      <div class="flex items-center gap-2 flex-wrap"><span class="text-[13px] font-semibold">{t('Browser extension')}</span><span class="text-[10.5px] px-1.5 py-[1px] rounded-full border border-line text-muted">{t('With the app')}</span></div>
      <p class="text-[11.5px] text-muted leading-snug mt-0.5">{t('Updated together with Multron Download Manager: when the app is newer, the extension reloads itself from the updated folder. The Firefox add-on is updated by Firefox from addons.mozilla.org.')}</p>
      <div class="text-[11.5px] mono text-dim mt-1">{t('Version')} {app.version}</div>
    </div>
  </div>

  {#if draft.ipFilterEnabled && draft.ipFilterSource.trim()}
    <div class="rounded-[12px] border border-line bg-panel p-3.5 flex items-start gap-3 flex-wrap">
      <div class="w-9 h-9 rounded-[10px] file-badge flex items-center justify-center flex-shrink-0"><Icon name="filter" size={16} /></div>
      <div class="flex-1 min-w-0">
        <div class="text-[13px] font-semibold">{t('IP filter list')}</div>
        <p class="text-[11.5px] text-muted leading-snug mt-0.5">{t('Loaded again every {days} days from the source set in Torrent → IP Filters.', { days: Number(draft.ipFilterReloadDays) || 7 })}</p>
        <div class="text-[11.5px] mono text-dim mt-1 truncate" title={draft.ipFilterSource}>{draft.ipFilterSource}</div>
      </div>
      <button class="btn flex-shrink-0 ms-auto" onclick={page.loadFilterNow}>{t('Reload now')}</button>
    </div>
  {/if}
</div>
<div class="flex flex-wrap gap-2 mt-5">
  <button class="btn" onclick={() => api.openUrl('https://github.com/Multron-Community/Multron-Download-Manager')}><Icon name="globe" size={13} />GitHub</button>
  <button class="btn" onclick={() => api.openUrl('https://discord.gg/xXmQw3MUAR')}><svg width="13" height="13" viewBox="-0.5 2 25 25" fill="#5865F2" aria-hidden="true"><path d="M17.5 4.96c-1.33-.6-2.76-1.03-4.26-1.25-.19.34-.4.75-.56 1.12-1.57-.23-3.14-.23-4.69 0-.17-.37-.38-.78-.57-1.12-1.5.22-2.93.65-4.26 1.25C.13 10.63-.4 16.2.22 21.68c1.78 1.3 3.51 2.08 5.23 2.6.43-.58.82-1.19 1.16-1.83-1.68-.62-2.31-1.65-2.31-1.65s.19.12.51.29c.14.07.28.14.41.21.32.14.65.26.98.37 2.1.72 4.31.96 6.55.96 2.23 0 4.45-.24 6.55-.96.33-.11.66-.23.98-.37.14-.07.27-.14.41-.21.32-.17.51-.29.51-.29s-.62 1.03-2.31 1.65c.34.64.73 1.25 1.16 1.83 1.72-.52 3.45-1.3 5.23-2.6.68-6.17-.43-11.64-2.92-16.72zM7.74 17.54c-1.14 0-2.07-1.04-2.07-2.31 0-1.27.92-2.31 2.07-2.31 1.16 0 2.08 1.05 2.07 2.31 0 1.27-.92 2.31-2.07 2.31zm8.52 0c-1.14 0-2.07-1.04-2.07-2.31 0-1.27.92-2.31 2.07-2.31 1.16 0 2.08 1.05 2.07 2.31 0 1.27-.92 2.31-2.07 2.31z" /></svg>Discord</button>
  <button class="btn max-w-full whitespace-normal h-auto min-h-[30px] py-1 text-start" onclick={() => api.openUrl('https://www.patreon.com/cw/multron')}><svg width="12" height="12" viewBox="0 0 24 24" fill="#FF424D" aria-hidden="true" class="flex-shrink-0"><path d="M15.386.524c-4.764 0-8.64 3.876-8.64 8.64 0 4.75 3.876 8.613 8.64 8.613 4.75 0 8.614-3.864 8.614-8.613C24 4.4 20.136.524 15.386.524M.003 23.537h4.22V.524H.003" /></svg>{t('Support Multron Download Manager on Patreon')}</button>
  <button class="btn" onclick={() => api.openUrl('https://github.com/Multron-Community/Multron-Download-Manager/releases')}>{t('Releases')}</button>
</div>
