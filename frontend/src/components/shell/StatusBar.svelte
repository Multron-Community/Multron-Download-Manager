<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { percent, speed } from '../../lib/format';
  import { rain, type Drop } from '../../lib/rain';
  import Icon from '../Icon.svelte';
  import type { BridgeStatus } from '../../types';

  let bridge = $state<BridgeStatus | null>(null);

  onMount(() => {
    const load = async () => {
      try {
        bridge = await api.bridgeStatus();
      } catch {
        bridge = null;
      }
    };
    load();
    const id = setInterval(load, 5000);
    return () => clearInterval(id);
  });

  let torrent = $derived(app.stats.torrent);

  const ICON = 13;

  function canopyAt(x: number): number | null {
    const u = (x / ICON) * 24;
    const d = u - 12;
    if (Math.abs(d) >= 9) return null;
    return ((12 - Math.sqrt(81 - d * d)) / 24) * ICON;
  }

  function rainLevel(active: number): number {
    if (active <= 0) return 0;
    if (active === 1) return 4;
    if (active <= 3) return 7;
    if (active <= 7) return 11;
    return 15;
  }

  let drops = $derived.by(() => {
    const count = rainLevel(app.stats.active);
    const speedUp = Math.min(app.stats.active, 10) * 0.035;
    const drops: Drop[] = [];
    for (let i = 0; i < count; i++) {
      const x = -4 + ((i * 7.31 + 1.7) % 19.5);
      const canopy = canopyAt(x);
      drops.push({
        x,
        from: -4 - ((i * 3.7) % 3),
        to: canopy === null ? ICON + 3 : canopy - 2.5,
        seconds: Math.max(0.42, 0.85 - speedUp + ((i * 0.13) % 0.25)),
        delay: -((i * 0.377) % 1.2),
        falls: canopy === null ? 1 : 0.88,
        splash: canopy !== null
      });
    }
    return drops;
  });
  const bridgeText = $derived(bridge?.running ? t('Browser bridge · {address}', { address: `127.0.0.1:${bridge.port}` }) : (bridge?.error ?? t('Browser bridge off')));
</script>

<footer class="status-bar h-[26px] px-3 border-t border-line flex items-center justify-between text-[11px] text-muted flex-shrink-0 gap-4">
  <div class="flex items-center gap-4 min-w-0">
    <span class="flex items-center gap-1 min-w-0" title={bridgeText}>
      <span class="w-[7px] h-[7px] rounded-full flex-shrink-0 {bridge?.running ? 'bg-ok' : 'bg-bad'}"></span>
      <span class="truncate">{bridgeText}</span>
    </span>
    {#if app.toolProgress}
      <span class="text-accent truncate">
        {t('Installing')} {app.toolProgress.tool}… {app.toolProgress.total ? Math.round((app.toolProgress.downloaded / app.toolProgress.total) * 100) + '%' : ''}
      </span>
    {/if}
    {#if app.updateLoading}
      <span class="text-accent truncate" data-update-loading>
        {t('Downloading {name}', { name: app.appUpdateProgress?.tool ?? 'Multron Download Manager' })}{app.appUpdateProgress?.total ? ` · ${Math.floor(percent(app.appUpdateProgress.downloaded, app.appUpdateProgress.total))}%` : '…'}
      </span>
    {:else if app.updateReady}
      <button class="text-ok hover:underline cursor-pointer" data-update-offer onclick={() => app.installUpdate()}>
        {t('Restart to update to {version}', { version: app.updateReady.version })}
      </button>
    {:else if app.appUpdate?.hasUpdate && !app.toolProgress}
      <button class="text-warn hover:underline cursor-pointer" data-update-offer onclick={() => app.downloadUpdate()}>
        {t('Update {version} available', { version: app.appUpdate.latest ?? '' })}
      </button>
    {/if}
  </div>
  <div class="flex items-center gap-4 max-[1060px]:gap-2.5 flex-shrink-0">
    {#if torrent}
      <span class="flex items-center gap-1" title={t('Mainline DHT')}>
        <Icon name="globe" size={12} />
        {torrent.dhtEnabled ? t('DHT {count} nodes', { count: torrent.dhtNodes ?? 0 }) : t('DHT off')}
      </span>
      <span class="flex items-center gap-1" title={t('Connected peers')}><Icon name="users" size={12} />{torrent.peers}</span>
      {#if torrent.listenPort}
        <span class="max-[1060px]:hidden" title={t('Incoming TCP/UDP port')}>{t('Port')} {torrent.listenPort}</span>
      {/if}
    {/if}
    <label class="flex items-center gap-1 cursor-pointer {app.settings?.whenDone && app.settings.whenDone !== 'nothing' ? 'text-warn' : ''}" title={t('When all downloads have finished')}>
      <Icon name="power" size={11} />
      <select class="bg-transparent outline-none text-[11px] [field-sizing:content]" value={app.settings?.whenDone ?? 'nothing'} onchange={(e) => app.setWhenDone(e.currentTarget.value as 'nothing' | 'sleep' | 'shutdown' | 'quit')}>
        <option value="nothing">{t('Do nothing')}</option>
        <option value="sleep">{t('Sleep')}</option>
        <option value="shutdown">{t('Shut down')}</option>
        <option value="quit">{t('Quit Multron Download Manager')}</option>
      </select>
    </label>
    <button
      class="flex items-center justify-center gap-1 min-w-[20px] h-[20px] cursor-pointer hover:text-white {app.stats.altSpeed ? 'text-warn' : ''}"
      title={app.stats.altSpeed ? t('Alternative speed limits are on (click to turn off)') : t('Turn on alternative speed limits')}
      onclick={() => app.toggleAltSpeed()}
    >
      <Icon name="turtle" size={13} />
    </button>
    {#if app.stats.away}
      <span class="flex items-center gap-1 text-ok" title={t('Nobody is using the computer, so the speed limits are lifted until you return')}>
        <Icon name="bolt" size={12} />
        <span class="text-[11px]">{t('Full speed')}</span>
      </span>
    {/if}
    {#if app.settings?.torEnabled}
      <button
        type="button"
        class="flex items-center gap-1 cursor-pointer rounded-full px-1.5 py-[1px] tor-mark transition-colors"
        title={t('Downloads go through Tor')}
        onclick={() => { app.view = 'settings'; app.settingsSection = 'anonymity'; }}
      >
        <Icon name="eye" size={12} stroke={2.4} />
        <span class="text-[11px] font-medium">Tor</span>
      </button>
    {/if}
    {#if app.captchas.length}
      <button
        type="button"
        class="flex items-center gap-1 cursor-pointer rounded-full px-1.5 py-[1px] text-warn bg-warn/10 hover:bg-warn/20 transition-colors"
        title={t('Sites that wait for you to solve a CAPTCHA')}
        onclick={() => (app.captchaPanel = !app.captchaPanel)}
      >
        <Icon name="lock" size={12} stroke={2.4} />
        <span class="text-[11px] font-medium">{app.captchas.length === 1 ? t('1 CAPTCHA waiting') : t('{count} CAPTCHAs waiting', { count: app.captchas.length })}</span>
      </button>
    {/if}
    {#if app.settings?.cloudScan && app.settings?.cloudScanAccepted}
      <button
        type="button"
        class="flex items-center gap-1 cursor-pointer rounded-full px-1.5 py-[1px] text-ok bg-ok/10 hover:bg-ok/20 transition-colors"
        title={t('Protected: Multron Cloud scans new downloads automatically')}
        onclick={() => { app.view = 'settings'; app.settingsSection = 'cloud'; }}
      >
        <span class="umbrella">
          <Icon name="shield" size={ICON} stroke={2.4} />
          {#if drops.length}
            <canvas class="rain" style="width: {ICON + 12}px; height: {ICON + 16}px" aria-hidden="true" use:rain={{ drops, size: 1, left: -6, top: -8, whileIdle: true }}></canvas>
          {/if}
        </span>
        <span class="text-[11px] font-medium">{t('Protected')}</span>
      </button>
    {/if}
    <span class="flex items-center gap-1 text-accent"><Icon name="down" size={11} />{speed(app.stats.downloadSpeed)}</span>
    <span class="flex items-center gap-1 text-seed"><Icon name="up" size={11} />{speed(app.stats.uploadSpeed)}</span>
    <span class="text-muted max-[1060px]:hidden">v{app.version}</span>
  </div>
</footer>

<style>
  .umbrella {
    position: relative;
    display: inline-flex;
  }
  .rain {
    position: absolute;
    left: -6px;
    top: -8px;
    opacity: 0.75;
    pointer-events: none;
  }
</style>
