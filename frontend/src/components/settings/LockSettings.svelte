<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { lock } from '../../lib/lock.svelte';
  import type { Settings } from '../../types';
  import Icon from '../Icon.svelte';

  let { draft, set }: { draft: Settings; set: (patch: Partial<Settings>) => void } = $props();
  let current = $state('');
  let fresh = $state('');
  let again = $state('');
  let changing = $state(false);
  let problem = $state('');
  let busy = $state(false);
  let ready = $derived(fresh.length >= 4 && fresh === again && (!lock.on || !!current));

  async function apply(password: string) {
    busy = true;
    problem = '';
    try {
      await api.appLockChange(current, password);
      await lock.refresh();
      app.toast('success', password ? t('The app lock is on.') : t('The app lock is off.'));
      changing = false;
      fresh = again = current = '';
    } catch (e) {
      problem = errorText(e);
    }
    busy = false;
  }
</script>

<div class="rounded-[12px] border border-line bg-panel p-4 space-y-3" data-app-lock={lock.on ? 'on' : 'off'}>
  <div class="flex items-start gap-3 flex-wrap">
    <span class="w-9 h-9 rounded-[10px] flex items-center justify-center flex-shrink-0 {lock.on ? 'bg-ok/15 text-ok' : 'bg-accent/12 text-accent'}"><Icon name="lock" size={17} /></span>
    <div class="flex-1 min-w-[200px]">
      <div class="text-[12.5px] font-semibold">{lock.on ? t('The app lock is on.') : t('Ask for a password when the app opens')}</div>
      <p class="text-[11px] text-muted leading-snug mt-[2px]">{t('Keeps other people who use this computer out of the window. Downloads go on while it is locked. It does not encrypt your files. If you forget the password, quit the app and delete lock.json in the data folder.')}</p>
    </div>
    {#if lock.on}<button type="button" class="btn" data-lock-now onclick={() => lock.lock()}><Icon name="lock" size={13} />{t('Lock now')}</button>{/if}
  </div>
  {#if lock.on}
    <div class="flex items-center gap-x-5 gap-y-2 flex-wrap text-[12px]">
      <label class="flex items-center gap-2">{t('Lock after (minutes without use)')}<input type="number" min="0" max="1440" class="field !w-[80px]" data-lock-minutes value={draft.lockMinutes} oninput={(e) => set({ lockMinutes: Math.max(0, Number(e.currentTarget.value) || 0) })} /></label>
      <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" data-lock-hidden checked={draft.lockWhenHidden} onchange={(e) => set({ lockWhenHidden: e.currentTarget.checked })} />{t('Lock when the window is hidden')}</label>
    </div>
    <p class="text-[11px] text-dim">{t('0 = only when the app starts.')}</p>
  {/if}
  {#if lock.on && !changing}
    <button type="button" class="btn" data-lock-change onclick={() => (changing = true)}>{t('Change or remove the password…')}</button>
  {:else}
    <form class="flex items-center gap-2 flex-wrap" onsubmit={(e) => { e.preventDefault(); if (ready && !busy) apply(fresh); }}>
      {#if lock.on}<input type="password" autocomplete="off" class="field !w-[190px]" placeholder={t('Current password')} aria-label={t('Current password')} data-lock-current bind:value={current} />{/if}
      <input type="password" autocomplete="new-password" class="field !w-[190px]" placeholder={t('New password')} aria-label={t('New password')} data-lock-new bind:value={fresh} />
      <input type="password" autocomplete="new-password" class="field !w-[190px]" placeholder={t('Repeat the password')} aria-label={t('Repeat the password')} data-lock-again bind:value={again} />
      <button class="btn btn-primary" data-lock-save disabled={!ready || busy}>{lock.on ? t('Change') : t('Turn on')}</button>
      {#if lock.on}<button type="button" class="btn btn-danger" data-lock-remove disabled={!current || busy} onclick={() => apply('')}>{t('Turn off')}</button>{/if}
    </form>
    {#if fresh && again && fresh !== again}<p class="text-[11.5px] text-warn">{t('The two passwords are different.')}</p>{:else if fresh && fresh.length < 4}<p class="text-[11.5px] text-warn">{t('At least 4 characters.')}</p>{/if}
  {/if}
  {#if problem}<p class="text-[11.5px] text-bad" role="alert">{problem}</p>{/if}
</div>
