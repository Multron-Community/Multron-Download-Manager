<script lang="ts">
  import { untrack } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { bytes } from '../../lib/format';
  import { failureText } from '../../lib/failure-text';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import { answered, isOver, linkReady, refused, type NewLinkAnswer } from '../../lib/new-links';
  import Icon from '../Icon.svelte';

  let id = $derived(app.newLinks.waiting[0]);
  let item = $derived(app.downloads.find((d) => d.id === id));
  let then = $state<{ url: string; status: string } | null>(null);
  let value = $state('');
  let busy = $state(false);
  let error = $state('');
  let other = $state<NewLinkAnswer | null>(null);
  let box = $state<HTMLInputElement>();
  let page = $derived(/^https?:/i.test(item?.referrer ?? '') ? item!.referrer! : null);

  $effect(() => {
    if (!id) return;
    const now = untrack(() => item);
    then = now ? { url: now.url, status: now.status } : null;
    value = '';
    error = '';
    other = null;
    api.waitForLink(id).catch(() => {});
    return () => {
      api.waitForLink(null).catch(() => {});
    };
  });

  $effect(() => {
    box?.focus();
  });

  $effect(() => {
    if (id && !busy && (!item || (then && isOver(then, item)))) done(id);
  });

  function done(which: string) {
    app.newLinks = answered(app.newLinks, which);
  }

  function close() {
    if (!busy) app.newLinks = refused(Date.now());
  }

  async function save(startOver: boolean) {
    const which = id;
    if (!which || busy || !linkReady(value)) return;
    busy = true;
    error = '';
    try {
      const answer = await api.changeDownloadLink(which, value.trim(), startOver);
      if (answer.taken) done(which);
      else other = answer;
    } catch (e) {
      error = failureText(String(e));
    } finally {
      busy = false;
    }
  }
</script>

{#if id && item}
  <div use:dialog={close} class="fixed inset-0 z-[80] bg-black/60 backdrop-blur-sm flex items-center justify-center p-4" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="w-full max-w-[520px] max-h-full overflow-y-auto bg-menu border border-line rounded-[14px] shadow-2xl p-5" role="dialog" aria-modal="true" aria-label={t('Enter a new link')} data-new-link={item.id}>
      <form class="space-y-3" onsubmit={(e) => { e.preventDefault(); save(false); }}>
        <div class="flex items-start gap-3">
          <div class="w-[38px] h-[38px] rounded-full bg-warn/15 text-warn flex items-center justify-center flex-shrink-0"><Icon name="link" size={17} /></div>
          <div class="min-w-0 flex-1">
            <h2 class="text-[15px] font-semibold">{t('Enter a new link')}</h2>
            <p class="text-[12px] text-muted truncate" title={item.name}>{item.name}</p>
          </div>
          {#if app.newLinks.waiting.length > 1}<span class="text-[11px] text-muted mono" data-new-link-count>1 / {app.newLinks.waiting.length}</span>{/if}
        </div>
        {#if item.error && item.status === 'failed'}<p class="text-[12px] text-bad break-words" title={item.error}>{failureText(item.error)}</p>{/if}
        <p class="text-[12px] text-muted leading-snug">{t('Open the web page and start the download there again, or paste the new link here.')} {t('If it is the same file, what is already downloaded is kept.')}</p>
        <p class="text-[11px] text-dim mono truncate select-text" title={item.url}>{item.url}</p>
        <input class="field w-full" type="text" inputmode="url" spellcheck="false" autocomplete="off" placeholder="https://" aria-label={t('Enter a new link')} bind:this={box} bind:value oninput={() => { other = null; error = ''; }} data-new-link-field />
        {#if error}<p class="text-[12px] text-bad break-words" role="alert" data-new-link-error>{error}</p>{/if}
        {#if other}
          <p class="text-[12px] text-warn leading-snug" role="alert" data-new-link-other>
            {t('This is a different file. It has to be downloaded from the start.')}
            {#if other.was && other.size && other.was !== other.size}<span class="mono whitespace-nowrap">{bytes(other.was)} → {bytes(other.size)}</span>{/if}
          </p>
        {/if}
        <div class="flex justify-end gap-2 flex-wrap">
          {#if page}<button type="button" class="btn me-auto" data-new-link-page onclick={() => app.run(() => api.openUrl(page!))}><Icon name="globe" size={12} />{t('Open the web page')}</button>{/if}
          <button type="button" class="btn" disabled={busy} onclick={close}>{t('Cancel')}</button>
          {#if other}
            <button type="button" class="btn btn-primary" disabled={busy} data-new-link-over onclick={() => save(true)}>{t('Download from the start')}</button>
          {:else}
            <button class="btn btn-primary" disabled={busy || !linkReady(value)} data-new-link-save>{busy ? t('Checking…') : t('Resume')}</button>
          {/if}
        </div>
      </form>
    </div>
  </div>
{/if}
