<script lang="ts">
  import { i18n, t } from '../../lib/i18n.svelte';
  import { count, date, shortDate } from '../../lib/format';
  import { rain, type Drop } from '../../lib/rain';
  import type { CloudStatus, HistoryEntry } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    accepted: boolean;
    realtime: boolean;
    history: HistoryEntry[];
    quarantined: number;
    status: CloudStatus | null;
    checking: boolean;
    onall: () => void;
    onfiles: () => void;
    onfolder: () => void;
    oncheck: () => void;
  }
  let { accepted, realtime, history, quarantined, status, checking, onall, onfiles, onfolder, oncheck }: Props = $props();

  const RAIN: [number, number, number][] = [
    [23, 57, 0],
    [36, 47, -0.9],
    [49, 42, -1.7],
    [71, 42, -0.45],
    [84, 47, -1.3],
    [97, 57, -2.1]
  ];
  const GROUND = 117;
  const TIPS = [10, 30, 50, 70, 90, 110];

  const level = $derived(!accepted ? 'off' : realtime ? 'on' : 'partly');
  const drops: Drop[] = $derived(RAIN.map(([x, y, delay]) => ({ x, from: 18, to: level === 'on' ? y - 7 : GROUND, seconds: 2.6, delay, falls: 0.52, splash: true })));
  const link = $derived(level === 'off' ? 'off' : status ? (status.online ? 'on' : 'failed') : checking ? 'connecting' : 'unknown');
  const linkTone = $derived({ off: 'text-muted', on: 'text-ok', failed: 'text-bad', connecting: 'text-warn', unknown: 'text-muted' }[link]);
  const files = $derived(history.reduce((n, h) => n + h.files, 0));
  const threats = $derived(history.reduce((n, h) => n + h.threats, 0));
  const last = $derived(history.reduce((at, h) => Math.max(at, h.at), 0));
  const tiles = $derived([
    { icon: 'file', label: t('Files scanned'), value: count(files, i18n.lang), tone: '' },
    { icon: 'virus', label: t('Threats found'), value: count(threats, i18n.lang), tone: threats ? 'text-bad' : '' },
    { icon: 'quarantine', label: t('In quarantine'), value: count(quarantined, i18n.lang), tone: quarantined ? 'text-warn' : '' },
    { icon: 'clock', label: t('Last scan'), value: shortDate(last, i18n.lang), hint: date(last, i18n.lang), tone: '' }
  ]);
</script>

<section class="cloud-hero" data-cloud-umbrella={level}>
  <div class="flex items-center gap-5 flex-wrap">
    <div class="cloud-umbrella" aria-hidden="true">
      <span class="cloud-pulse"></span>
      <canvas class="cloud-rain" data-fall={drops[0].to} use:rain={{ drops, size: 4.4 }}></canvas>
      <svg viewBox="0 0 120 132" width="120" height="132">
        <defs>
          <linearGradient id="umbrella-a" x1="0" y1="0" x2="0.6" y2="1">
            <stop offset="0" class="umbrella-light" />
            <stop offset="1" class="umbrella-base" />
          </linearGradient>
          <linearGradient id="umbrella-b" x1="0" y1="0" x2="0.4" y2="1">
            <stop offset="0" class="umbrella-base" />
            <stop offset="1" class="umbrella-deep" />
          </linearGradient>
          <linearGradient id="umbrella-metal" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stop-color="#f4f7fb" />
            <stop offset="0.5" stop-color="#b9c3d1" />
            <stop offset="1" stop-color="#7c8798" />
          </linearGradient>
          <linearGradient id="umbrella-wood" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stop-color="#e2ab72" />
            <stop offset="1" stop-color="#8d5a2e" />
          </linearGradient>
          <linearGradient id="umbrella-cloud" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" class="umbrella-cloud-top" />
            <stop offset="1" class="umbrella-cloud-low" />
          </linearGradient>
        </defs>
        <path class="cloud-puff" fill="url(#umbrella-cloud)" d="M32 23a8.5 8.5 0 0 1-.6-17A13 13 0 0 1 54 4.6 11 11 0 0 1 72 3.4 12 12 0 0 1 89 7.2 8 8 0 0 1 88 23z" />
        <g class="cloud-umbrella-sway">
          <path class="cloud-umbrella-back" d="M12 80Q60 60 108 80 60 90 12 80z" />
          <rect x="58.2" y="38" width="3.6" height="66" rx="1.8" fill="url(#umbrella-metal)" />
          <path class="cloud-umbrella-grip" stroke="url(#umbrella-wood)" d="M60 100v13a9 9 0 0 1-18 0v-2" />
          <path class="cloud-umbrella-shine" d="M59 102v10.5a8 8 0 0 1-8 8" />
          <g class="cloud-umbrella-closed">
            <path fill="url(#umbrella-b)" d="M60 38C53 50 49.5 70 52 91q8 5 16 0C70.5 70 67 50 60 38z" />
            <path fill="url(#umbrella-a)" d="M60 38C53 50 49.5 70 52 91q3.5 2.2 6.5 2.4C55 74 56 54 60 38z" />
            <path class="cloud-umbrella-fold" d="M60 41c2.6 16 3.6 34 2.8 52" />
            <rect class="cloud-umbrella-strap" x="50" y="75" width="20" height="4.6" rx="2.3" />
          </g>
          <g class="cloud-umbrella-canopy">
            <path fill="url(#umbrella-a)" d="M60 40C32 40 10 56 10 82q10-9 20 0c2-20 14-36 30-42z" />
            <path fill="url(#umbrella-b)" d="M60 40C44 46 32 62 30 82q10-9 20 0c0-18 4-32 10-42z" />
            <path class="cloud-umbrella-top" fill="url(#umbrella-a)" d="M60 40C54 50 50 64 50 82q10-9 20 0c0-18-4-32-10-42z" />
            <path fill="url(#umbrella-b)" d="M60 40c6 10 10 24 10 42q10-9 20 0C88 62 76 46 60 40z" />
            <path fill="url(#umbrella-a)" d="M60 40c16 6 28 22 30 42q10-9 20 0c0-26-22-42-50-42z" />
            <path class="cloud-umbrella-shade" d="M60 40c28 0 50 16 50 42q-10-9-20 0-2-28-30-42z" />
            <path class="cloud-umbrella-ribs" d="M30 82c2-20 14-36 30-42 16 6 28 22 30 42M50 82c0-18 4-32 10-42 6 10 10 24 10 42" />
            <path class="cloud-umbrella-shine" d="M18 68c4-11 12-18.5 24-22.5" />
            {#each TIPS as x (x)}<circle cx={x} cy="82.5" r="1.7" fill="url(#umbrella-metal)" />{/each}
          </g>
          <path d="M60 30.5c1.7 2.5 2.4 6 2.6 9.5h-5.2c.2-3.5.9-7 2.6-9.5z" fill="url(#umbrella-metal)" />
        </g>
      </svg>
    </div>
    <div class="flex-1 min-w-[220px]">
      <h3 class="text-[18px] font-semibold leading-tight flex items-center gap-2 flex-wrap">
        {level === 'on' ? t('Your downloads are protected') : level === 'partly' ? t('Real-time scan is off') : t('Multron Cloud is off')}
        <span class="px-1.5 rounded bg-warn/15 text-warn text-[10px] font-semibold uppercase tracking-wide">{t('Testing')}</span>
      </h3>
      <p class="text-[12px] text-muted leading-snug mt-1">
        {level === 'on'
          ? t('Finished downloads are checked as soon as they arrive.')
          : level === 'partly'
            ? t('Downloads are only checked when you start a scan.')
            : t('Accept the agreement below to check your downloads in the cloud.')}
      </p>
      <button type="button" class="mt-2 text-[11.5px] flex items-center gap-1.5 cursor-pointer enabled:hover:underline disabled:cursor-default {linkTone}" disabled={checking || link === 'off'} title={link === 'failed' ? (status?.message ?? '') : ''} data-cloud-status={link} onclick={oncheck}>
        <span class="w-[7px] h-[7px] rounded-full {link === 'off' ? 'border border-current' : 'bg-current'} {checking && link !== 'on' && link !== 'off' ? 'animate-pulse' : ''}"></span>
        {link === 'off'
          ? t('Disconnected from Multron Cloud')
          : link === 'on'
            ? t('Connected to Multron Cloud ({ms} ms)', { ms: status?.ms ?? 0 })
            : link === 'failed'
              ? t('Multron Cloud does not answer right now')
              : link === 'connecting'
                ? t('Connecting to Multron Cloud…')
                : t('Check the connection to the cloud')}
      </button>
    </div>
  </div>
  <div class="grid grid-cols-[repeat(auto-fit,minmax(132px,1fr))] gap-2 mt-4">
    {#each tiles as tile (tile.icon)}
      <div class="cloud-tile">
        <div class="text-[10.5px] text-muted flex items-center gap-1.5 min-h-[18px] leading-tight"><Icon name={tile.icon} size={tile.icon === 'quarantine' ? 15 : 13} class="flex-shrink-0" /><span>{tile.label}</span></div>
        <div class="text-[15px] leading-tight font-semibold tabular-nums mt-0.5 {tile.tone}" title={tile.hint ?? tile.value}>{tile.value}</div>
      </div>
    {/each}
  </div>
  <div class="flex flex-wrap gap-2 mt-3">
    <button type="button" class="btn btn-accent" disabled={!accepted} onclick={onall}><Icon name="cloudScan" size={13} />{t('Scan all')}</button>
    <button type="button" class="btn" disabled={!accepted} data-cloud-files onclick={onfiles}><Icon name="file" size={13} />{t('Scan files…')}</button>
    <button type="button" class="btn" disabled={!accepted} onclick={onfolder}><Icon name="folderOpen" size={13} />{t('Scan a folder…')}</button>
  </div>
</section>
