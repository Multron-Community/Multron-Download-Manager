<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { lock } from '../../lib/lock.svelte';
  import Icon from '../Icon.svelte';

  let password = $state('');
  let problem = $state('');
  let busy = $state(false);
  let field = $state<HTMLInputElement>();

  onMount(() => {
    const timer = setInterval(() => lock.idle(app.settings?.lockMinutes ?? 0), 5000);
    const away = () => document.visibilityState === 'hidden' && app.settings?.lockWhenHidden && lock.lock();
    const seen = () => lock.seen();
    const stop = (e: KeyboardEvent) => {
      if (lock.locked && !(e.target as HTMLElement | null)?.closest?.('[data-lock-screen]')) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
    };
    document.addEventListener('visibilitychange', away);
    window.addEventListener('pointermove', seen, { passive: true });
    window.addEventListener('keydown', seen);
    window.addEventListener('keydown', stop, true);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', away);
      window.removeEventListener('pointermove', seen);
      window.removeEventListener('keydown', seen);
      window.removeEventListener('keydown', stop, true);
    };
  });

  $effect(() => {
    if (lock.locked) field?.focus();
  });

  async function open(e: Event) {
    e.preventDefault();
    if (busy || !password) return;
    busy = true;
    try {
      problem = (await lock.open(password)) ? '' : t('The password is wrong.');
    } catch (x) {
      problem = errorText(x);
    }
    password = '';
    busy = false;
    field?.focus();
  }
</script>

{#if lock.locked}
  <div class="fixed inset-0 z-[500] cover flex items-center justify-center p-6" data-lock-screen role="dialog" aria-modal="true" aria-label={t('App lock')}>
    <form class="w-full max-w-[320px] flex flex-col items-center gap-4 text-center" onsubmit={open}>
      <span class="w-[72px] h-[72px] rounded-full bg-accent/12 text-accent flex items-center justify-center"><Icon name="lock" size={32} /></span>
      <h2 class="text-[17px] font-semibold">{t('Multron Download Manager is locked')}</h2>
      <p class="text-[12px] text-muted">{t('Downloads go on in the background.')}</p>
      <input bind:this={field} bind:value={password} type="password" autocomplete="off" class="field text-center" aria-label={t('Password')} placeholder={t('Password')} data-lock-password />
      {#if problem}<p class="text-[12px] text-bad" role="alert">{problem}</p>{/if}
      <button class="btn btn-primary w-full justify-center" disabled={busy || !password}>{t('Unlock')}</button>
    </form>
  </div>
{/if}
