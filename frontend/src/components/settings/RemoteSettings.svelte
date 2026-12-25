<script lang="ts">
  import { unique } from '../../lib/patch';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('remote', () => ({
    remote: null as { running: boolean; port: number; addresses: string[]; error: string | null } | null,
    showRemotePassword: false,
    remoteQr: null as { address: string; svg: string } | null
  }));

  async function toggleQr(address: string) {
    if (own.remoteQr?.address === address) {
      own.remoteQr = null;
      return;
    }
    try {
      own.remoteQr = { address, svg: await api.qrSvg(address) };
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  function refreshRemote() {
    api.remoteStatus().then((r) => (own.remote = r)).catch(() => {});
  }

  async function newRemotePassword() {
    if (!draft) return;
    draft.remotePassword = await api.remoteNewPassword();
    own.showRemotePassword = true;
  }

  const copyText = (text: string) => app.copy(text);

  $effect(() => {
    refreshRemote();
    const timer = setInterval(refreshRemote, 2000);
    return () => clearInterval(timer);
  });
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-2">{t('Control Multron from your phone, a tablet or another computer: see the downloads with their speed, add links, pause, resume, remove and change the speed limit in a web browser. Nothing needs to be installed on the other device.')}</p>
{@render toggle('Turn on remote control', 'Off by default. Changes take effect when you save.', draft.remoteEnabled, (v) => (draft!.remoteEnabled = v))}
{@render row('Password', 'At least 8 characters. Anyone who knows it can control your downloads, so use a long one.')}
<div class="flex items-center gap-2 mt-1.5">
  <input aria-label={t('Password')} class="field mono flex-1" type={own.showRemotePassword ? 'text' : 'password'} autocomplete="new-password" bind:value={draft.remotePassword} />
  <button class="icon-btn" type="button" title={own.showRemotePassword ? t('Hide') : t('Show')} onclick={() => (own.showRemotePassword = !own.showRemotePassword)}><Icon name={own.showRemotePassword ? 'eyeOff' : 'eye'} size={14} /></button>
  <button class="btn" type="button" onclick={newRemotePassword}><Icon name="refresh" size={12} />{t('Create one')}</button>
  <button class="btn" type="button" disabled={!draft.remotePassword} onclick={() => copyText(draft!.remotePassword)}><Icon name="copy" size={12} />{t('Copy')}</button>
</div>
{#if draft.remoteEnabled && draft.remotePassword.trim().length < 8}
  <p class="text-[11.5px] text-bad mt-1">{t('The password needs at least 8 characters; until then remote control stays off.')}</p>
{/if}
{@render row('Port')}
<input aria-label={t('Port')} type="number" min="1024" max="65535" class="field !w-[110px] mt-1" bind:value={draft.remotePort} />
{@render toggle('Allow other devices on my network', app.platform === 'windows' ? t('Off by default, so only this computer can open it. Turn it on to use your phone on the same Wi-Fi. Windows may ask once whether Multron may accept connections. Do not open this port on your router.') : t('Off by default, so only this computer can open it. Turn it on to use your phone on the same Wi-Fi. Your firewall may ask once whether Multron may accept connections. Do not open this port on your router.'), draft.remoteLan, (v) => (draft!.remoteLan = v))}
<div class={draft.remoteLan ? '' : 'opacity-45 pointer-events-none'}>
  {@render toggle('Only answer devices in my own network', 'On by default. Devices outside your home or office network are refused even if the port is reachable from the internet.', draft.remoteLocalOnly, (v) => (draft!.remoteLocalOnly = v))}
</div>
{@render group('What the remote control may do')}
{@render toggle('Add downloads', 'On by default. Links pasted on the other device are added here.', draft.remoteAllowAdd, (v) => (draft!.remoteAllowAdd = v))}
{@render toggle('Remove downloads and delete their files', 'Off by default.', draft.remoteAllowDelete, (v) => (draft!.remoteAllowDelete = v))}
{@render group('Status')}
{#if own.remote?.running}
  <p class="text-[12px] text-ok">{t('Running. Open one of these addresses in a browser:')}</p>
  {#each unique(own.remote.addresses) as address (address)}
    <div class="flex items-center gap-2 mt-1.5">
      <span class="mono text-[12.5px] flex-1 select-text">{address}</span>
      <button class="btn !h-[28px]" type="button" onclick={() => api.openUrl(address)}>{t('Open')}</button>
      <button class="btn !h-[28px]" type="button" onclick={() => copyText(address)}><Icon name="copy" size={12} />{t('Copy')}</button>
      <button class="btn !h-[28px]" type="button" onclick={() => toggleQr(address)}>{t('QR code')}</button>
    </div>
    {#if own.remoteQr?.address === address}
      <div class="flex items-center gap-3 mt-2">
        <div class="w-[180px] h-[180px] rounded-[8px] overflow-hidden bg-white shrink-0">{@html own.remoteQr.svg}</div>
        <p class="text-[11.5px] text-muted">{t('Scan it with the phone camera to open the remote control. The phone has to be on the same network.')}</p>
      </div>
    {/if}
  {/each}
{:else if own.remote?.error}
  <p class="text-[12px] text-bad">{own.remote.error}</p>
{:else}
  <p class="text-[12px] text-muted">{t('Off.')}</p>
{/if}
<ul class="text-[11px] text-muted leading-relaxed mt-3 list-disc ps-4 space-y-0.5">
  <li>{t('After 5 wrong passwords a device has to wait 10 minutes.')}</li>
  <li>{t('The connection is not encrypted, so use it only on networks you trust, such as your home Wi-Fi.')}</li>
  <li>{t('Saving a new password logs out every device.')}</li>
</ul>
