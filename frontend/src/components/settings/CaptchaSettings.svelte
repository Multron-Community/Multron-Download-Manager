<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { lock } from '../../lib/lock.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, group } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

<div class="rounded-[12px] border border-line bg-raised/60 p-4 flex gap-3 items-start">
  <div class="w-[38px] h-[38px] rounded-[10px] bg-accent/15 text-accent flex items-center justify-center flex-shrink-0"><Icon name="robot" size={18} /></div>
  <div class="space-y-1">
    <div class="text-[13px] font-semibold">{t('You solve CAPTCHAs, everything else is automatic')}</div>
    <p class="text-[11.5px] text-muted leading-relaxed">{t('Some sites show a CAPTCHA before they give the file. Multron Download Manager recognizes it, opens the page for you, lets you know and tries the download again by itself once you have solved it. It never solves CAPTCHAs by itself and never sends them to solving services.')}</p>
  </div>
</div>

{@render group('When a site asks for a CAPTCHA')}
{@render toggle('Open the page in my browser automatically', 'On by default. The page opens in your default browser right away. Solve it there; the browser extension then hands the download over.', draft.captchaOpenBrowser, (v) => (draft!.captchaOpenBrowser = v))}
{@render toggle('Play a sound', 'On by default. A short chime plays when a new CAPTCHA is waiting.', draft.captchaSound, (v) => (draft!.captchaSound = v))}
{@render toggle('Show a notice', 'On by default. A notice appears in the corner of the screen, even when the window is in the background.', draft.captchaNotice, (v) => (draft!.captchaNotice = v))}

{@render group('After solving')}
{@render toggle('Try the download again automatically', 'On by default. While the CAPTCHA is waiting, the download is retried at the interval below, so it continues by itself once the site lets it through.', draft.captchaAutoRetry, (v) => (draft!.captchaAutoRetry = v))}
<div class="grid grid-cols-[minmax(0,1fr)_120px] gap-x-4 gap-y-3 items-center max-w-[560px] mt-2 {draft.captchaAutoRetry ? '' : 'opacity-45 pointer-events-none'}">
  <span class="text-[12.5px]">{t('Retry every (seconds)')}</span>
  <input aria-label={t('Retry every (seconds)')} type="number" min="10" max="600" class="field" bind:value={draft.captchaRetrySecs} />
</div>
<div class="grid grid-cols-[minmax(0,1fr)_120px] gap-x-4 gap-y-3 items-center max-w-[560px] mt-3">
  <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Give up after (seconds)')}</span><span class="text-[11px] text-muted">{t('A CAPTCHA that was not solved by then leaves the waiting list.')}</span></span>
  <input aria-label={t('Give up after (seconds)')} type="number" min="30" max="3600" class="field" bind:value={draft.captchaTimeoutSecs} />
</div>

{#if app.captchas.length}
  {@render group('Waiting now')}
  {#each app.captchas as c (c.id)}
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 py-2 border-b border-line/50 text-[12px]">
      <Icon name="lock" size={13} class="text-warn flex-shrink-0" />
      <span class="flex-1 min-w-[min(230px,calc(100%-30px))]"><span class="font-medium">{c.site}</span> <span class="text-muted">· {c.kind}</span></span>
      <button class="btn !h-[26px]" onclick={() => api.captchaOpen(c.id).catch(() => {})}>{t('Open in browser')}</button>
      <button class="icon-btn" title={t('Dismiss')} onclick={() => api.captchaDismiss(c.id)}><Icon name="x" size={12} /></button>
    </div>
  {/each}
{/if}
