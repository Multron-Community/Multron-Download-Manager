<script lang="ts">
  import { app } from '../lib/store.svelte';
  import { api, errorText } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { bytes } from '../lib/format';
  import { defaultFocus } from '../lib/focus';
  import Icon from './Icon.svelte';

  let p = $derived(app.playback);
  let busy = $derived(p ? ['resolving', 'adding'].includes(p.state) : false);
  let stepText = $derived(
    !p
      ? ''
      : p.state === 'resolving'
        ? t('Getting the torrent’s file list…')
        : p.state === 'adding'
          ? t('Preparing the file for playback…')
          : p.state === 'choose'
            ? t('This torrent has several videos. Choose one:')
            : p.state === 'ready'
              ? p.opened
                ? t('Opened in your media player.')
                : t('No app is set to open .m3u playlists. Show the playlist and open it with your player, for example VLC.')
              : p.state === 'ended'
                ? t('Playback ended and the temporary file was deleted.')
                : p.state === 'cancelled'
                  ? t('Cancelled.')
                  : p.error ?? ''
  );

  async function act(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && p && app.stopWatching()} />

{#if p}
  <div class="fixed inset-0 bg-black/60 backdrop-blur-sm z-50 flex items-center justify-center p-4" role="presentation">
    <div class="w-full max-w-[480px] bg-menu border border-line rounded-[14px] shadow-2xl p-5 space-y-4" role="dialog" aria-modal="true" aria-label={t('Watch in system player')}>
      <div class="flex items-start gap-3">
        <div class="w-10 h-10 rounded-full bg-accent-strong/25 text-accent flex items-center justify-center flex-shrink-0">
          <Icon name={p.state === 'failed' ? 'alert' : 'play'} size={17} class={p.state === 'failed' ? 'text-bad' : ''} />
        </div>
        <div class="min-w-0 flex-1">
          <h2 class="text-[15px] font-semibold">{t('Watch in system player')}</h2>
          <p class="text-[12px] text-muted truncate" title={p.title}>{p.title || t('Torrent')}</p>
        </div>
        <button class="icon-btn" title={t('Close')} onclick={() => app.stopWatching()}><Icon name="x" size={14} /></button>
      </div>

      <div class="flex items-start gap-2 text-[12.5px] {p.state === 'failed' ? 'text-bad' : ''}">
        {#if busy}<Icon name="refresh" size={14} class="animate-spin mt-[1px] flex-shrink-0 text-accent" />{/if}
        <span class="leading-relaxed break-words">{stepText}</span>
      </div>

      {#if p.state === 'choose'}
        <div class="max-h-[260px] overflow-y-auto rounded-[10px] border border-line divide-y divide-line">
          {#each p.files as f, i (f.index)}
            <button type="button" use:defaultFocus={i === 0} class="w-full px-3 py-2 flex items-center gap-3 text-start text-[12.5px] hover:bg-hover cursor-pointer" onclick={() => app.choosePlaybackFile(f.index)}>
              <Icon name="film" size={14} class="text-muted flex-shrink-0" />
              <span class="flex-1 min-w-0 truncate" title={f.name}>{f.name}</span>
              <span class="text-[11px] text-dim flex-shrink-0">{bytes(f.size)}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#if p.state === 'ready' || busy}
        <p class="text-[11px] text-dim leading-relaxed">
          {t('The file downloads while it plays, so keep Multron Download Manager running. Your player decodes the video itself; if it cannot play the format, try another player.')}
          {#if p.reused}{t('This torrent was already in your downloads, so that download is used.')}{/if}
          {#if p.temporary}{t('The video is kept only while it plays and is deleted a few minutes after your player is closed. To keep it, use Download.')}{/if}
        </p>
      {/if}

      <div class="flex justify-end gap-2">
        {#if p.state === 'ready'}
          {#if p.temporary}
            <button class="btn" onclick={() => act(() => app.stopPlayback())}><Icon name="x" size={13} />{t('Stop playback')}</button>
          {/if}
          <button class="btn" onclick={() => act(() => api.playbackReveal(p!.id))}><Icon name="folderOpen" size={13} />{t('Show playlist')}</button>
          <button class="btn btn-accent" use:defaultFocus onclick={() => act(() => api.playbackOpen(p!.id))}><Icon name="play" size={13} />{t('Open again')}</button>
        {:else if busy}
          <button class="btn" use:defaultFocus onclick={() => app.stopWatching()}>{t('Cancel')}</button>
        {:else if p.state === 'choose'}
          <button class="btn" onclick={() => app.stopWatching()}>{t('Cancel')}</button>
        {:else}
          <button class="btn" use:defaultFocus onclick={() => app.stopWatching()}>{t('Close')}</button>
        {/if}
      </div>
    </div>
  </div>
{/if}
