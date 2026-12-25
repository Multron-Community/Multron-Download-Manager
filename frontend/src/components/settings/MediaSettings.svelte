<script lang="ts">
  import { CONTAINERS, QUALITIES } from '../../lib/qualities';
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row, pkgHint } from './parts.svelte';

  const draft = $derived(page.draft!);

  const browsers = ['', 'chrome', 'firefox', 'edge', 'brave', 'opera', 'vivaldi', 'chromium', 'safari'];
</script>

<div class="rounded-[10px] border border-line bg-panel p-3 text-[12px] space-y-2">
  <div class="flex items-center justify-between gap-3">
    <span>yt-dlp {page.tools?.ytdlpVersion ? `· ${page.tools.ytdlpVersion}` : page.tools?.ytdlpInstalled ? '' : '· ' + (page.tools?.systemTools ? t('not installed') : t('not installed (downloaded on first use)'))}</span>
    {#if page.tools?.systemTools}
      {#if !page.tools.ytdlpInstalled}
        {@render pkgHint('yt-dlp')}
      {/if}
    {:else}
      <button class="btn" disabled={page.toolBusy !== null} onclick={() => page.runTool('ytdlp')}>
        <Icon name="refresh" size={13} />{page.toolBusy === 'ytdlp' ? t('Downloading…') : page.tools?.ytdlpInstalled ? t('Update from GitHub') : t('Install from GitHub')}
      </button>
    {/if}
  </div>
  <div class="flex items-center justify-between gap-3">
    <span>FFmpeg · {page.tools?.ffmpegAvailable ? (page.tools.ffmpegManaged ? t('installed by Multron Download Manager') : t('found on this system')) : t('not found — needed for 1080p+ and MP3')}</span>
    {#if page.tools?.ffmpegAutoInstall}
      <button class="btn" disabled={page.toolBusy !== null} onclick={() => page.runTool('ffmpeg')}>
        <Icon name="down" size={13} />{page.toolBusy === 'ffmpeg' ? t('Downloading…') : page.tools?.ffmpegManaged ? t('Reinstall') : t('Install')}
      </button>
    {:else if !page.tools?.ffmpegAvailable}
      {@render pkgHint('ffmpeg')}
    {/if}
  </div>
  <div class="flex items-center justify-between gap-3">
    <span>Deno {page.tools?.denoVersion ? `· ${page.tools.denoVersion} · ` : '· '}{page.tools?.denoAvailable ? (page.tools.denoManaged ? t('installed by Multron Download Manager') : t('found on this system')) : page.tools?.systemTools ? t('not installed') : t('not installed — installed with the first YouTube video, needed for full YouTube speed')}</span>
    {#if page.tools?.denoAutoInstall}
      <button class="btn" disabled={page.toolBusy !== null} onclick={() => page.runTool('deno')}>
        <Icon name="down" size={13} />{page.toolBusy === 'deno' ? t('Downloading…') : page.tools?.denoManaged ? t('Reinstall') : t('Install')}
      </button>
    {/if}
  </div>
  {#if app.toolProgress}
    <div class="w-full h-[4px] bg-line rounded overflow-hidden">
      <div class="h-full bg-accent" style="width: {app.toolProgress.total ? (app.toolProgress.downloaded / app.toolProgress.total) * 100 : 30}%"></div>
    </div>
  {/if}
</div>
<div class="flex items-start gap-2 p-3 rounded-[10px] border border-line bg-subtle/40 text-[12px] my-2">
  <Icon name="refresh" size={14} class="text-accent mt-[1px] flex-shrink-0" />
  <span class="text-muted leading-relaxed">{page.tools?.systemTools ? t('This copy comes from your system, so your package manager updates it.') : t('yt-dlp and FFmpeg are kept up to date automatically. Multron Download Manager checks for new versions when it starts and every few hours, and updates them while no video is downloading.')}</span>
</div>
{@render row('Default quality')}
<select aria-label={t('Default quality')} class="field !w-auto min-w-[220px] max-w-full mt-1" bind:value={draft.mediaQuality}>
  {#each QUALITIES as q}
    <option value={q.id}>{t(q.label)}</option>
  {/each}
</select>
{@render toggle('Show only the qualities the video has', 'On by default. The quality list in the new download window and in the browser extension goes up to the highest quality of the video, and Best shows which one that is. A default quality the video does not have becomes Best.', draft.mediaAvailableQualities, (v) => (draft!.mediaAvailableQualities = v))}
{@render toggle('Load video sizes in advance', 'On by default. The browser extension finds out the size of each quality as soon as its download button appears on a video page, so the quality menu opens right away with the sizes already there instead of showing Checking sizes. Turn it off to look the sizes up only when you open the menu.', draft.mediaPreloadSizes, (v) => (draft!.mediaPreloadSizes = v))}
{@render toggle('Start video downloads faster', 'On by default. When you pick a quality right after the sizes were looked up, the download reuses what was found then instead of asking the site again, so it starts a few seconds sooner. If that information has expired, the video is looked up again by itself.', draft.mediaReuseInfo, (v) => (draft!.mediaReuseInfo = v))}
{#if !page.tools?.systemTools}
  {@render toggle('Check helper programs before installing them', 'On by default. yt-dlp is installed only when its list of checksums carries the signature of the yt-dlp developers, Deno only when it matches the checksum Deno publishes, and FFmpeg only when it is in the list of builds checked and signed by Multron Download Manager. Turn it off only if a helper program cannot be installed otherwise.', draft.verifyTools, (v) => (draft!.verifyTools = v))}
{/if}
{@render row('Video container')}
<select aria-label={t('Video container')} class="field !w-auto min-w-[220px] max-w-full mt-1" bind:value={draft.mediaContainer}>
  {#each CONTAINERS as c}<option value={c.id}>{t(c.label)}</option>{/each}
</select>
{@render row('Use cookies from browser', 'For private, age-restricted or login-only media (Instagram, private Reddit…). The extension already sends the page cookies; this is a fallback for links added by hand.')}
<select aria-label={t('Use cookies from browser')} class="field !w-auto min-w-[220px] max-w-full mt-1" bind:value={draft.cookiesFromBrowser}>
  {#each browsers as b}<option value={b}>{b || 'None'}</option>{/each}
</select>
{@render toggle('Embed metadata', '', draft.embedMetadata, (v) => (draft!.embedMetadata = v))}
{@render toggle('Embed thumbnail', '', draft.embedThumbnail, (v) => (draft!.embedThumbnail = v))}
