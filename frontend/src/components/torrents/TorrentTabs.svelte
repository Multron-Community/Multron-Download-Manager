<script lang="ts">
  import ServerInfo from '../downloads/ServerInfo.svelte';
  import { countryName } from '../../lib/server';
  import { unique } from '../../lib/patch';
  import { onMount } from 'svelte';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t, i18n } from '../../lib/i18n.svelte';
  import { ADVICE } from '../../lib/advice';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { bytes, date, decodeBits, duration, percent, speed } from '../../lib/format';
  import { ratioText, torrentState } from '../../lib/torrents';
  import { stateText } from '../../lib/state-text';
  import type { Download, TorrentDetails } from '../../types';
  import Icon from '../Icon.svelte';
  import NotesPanel from '../shell/NotesPanel.svelte';
  import { edges } from '../../lib/edges';
  import SpeedGraph from '../downloads/SpeedGraph.svelte';
  import { VirtualList } from '../../lib/virtual.svelte';

  interface Props {
    item: Download;
    onClose: () => void;
  }
  let { item, onClose }: Props = $props();

  const tabs = ['general', 'speed', 'files', 'options', 'sources', 'peers', 'pieces', 'privacy', 'notes', 'log'];
  const labels: Record<string, string> = {
    speed: 'Speed',
    files: 'Files',
    options: 'Options',
    sources: 'Sources',
    peers: 'Peers',
    pieces: 'Pieces',
    general: 'General',
    privacy: 'Privacy',
    notes: 'Tags & notes',
    log: 'Log'
  };
  let tab = $state(app.torrentTab ?? 'general');
  $effect(() => {
    const want = app.torrentTab;
    if (want && tabs.includes(want)) {
      tab = want;
      app.torrentTab = null;
    }
  });
  let details = $state<TorrentDetails | null>(null);
  let loadError = $state<string | null>(null);
  let selection = $state<Set<number> | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);

  async function load() {
    if (!item.torrent?.infoHash) {
      loadError = 'Waiting for torrent metadata…';
      return;
    }
    try {
      details = await api.torrentDetails(item.id);
      loadError = null;
    } catch (e) {
      loadError = errorText(e);
    }
  }

  onMount(() => {
    load();
    const id = setInterval(load, 1500);
    return () => clearInterval(id);
  });

  let lastId = '';
  $effect(() => {
    if (item.id !== lastId) {
      lastId = item.id;
      details = null;
      selection = null;
      load();
    }
  });

  let history = $derived(app.itemSpeeds[item.id] ?? { down: [], up: [] });
  let ratio = $derived(ratioText(item));

  let files = $derived(details?.files ?? []);
  const fileRows = new VirtualList(29, 0, 15);
  let fileSlice = $derived(fileRows.slice(files.map((f) => String(f.index))));
  let fileShown = $derived(files.slice(fileSlice.start, fileSlice.end));
  let peers = $derived(unique(details?.peers ?? [], (p) => p.addr + ' ' + p.connection));
  const peerRows = new VirtualList(27, 0, 15);
  let peerSlice = $derived(peerRows.slice(peers.map((p) => p.addr)));
  let peerShown = $derived(peers.slice(peerSlice.start, peerSlice.end));
  let selected = $derived(selection ?? new Set(files.filter((f) => f.included).map((f) => f.index)));
  function toggle(i: number) {
    const s = new Set(selected);
    if (s.has(i)) s.delete(i);
    else s.add(i);
    selection = s;
  }
  async function applyFiles() {
    if (await app.run(() => api.torrentSetFiles(item.id, [...selected]), 'File selection updated')) selection = null;
  }

  let pieces = $derived(details?.pieces ? decodeBits(details.pieces.have, details.pieces.count) : []);
  let havePieces = $derived(pieces.filter(Boolean).length);

  $effect(() => {
    if (tab !== 'pieces' || !canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const w = canvas.clientWidth;
    const cell = pieces.length > 4000 ? 4 : pieces.length > 1500 ? 6 : 9;
    const cols = Math.max(1, Math.floor(w / cell));
    const rows = Math.ceil(pieces.length / cols);
    canvas.width = w;
    canvas.height = Math.max(cell, rows * cell);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const css = getComputedStyle(document.documentElement);
    const on = css.getPropertyValue('--color-accent').trim() || '#4fc3d1';
    const off = css.getPropertyValue('--color-line').trim() || '#2c2c2e';
    pieces.forEach((have, i) => {
      ctx.fillStyle = have ? on : off;
      ctx.fillRect((i % cols) * cell, Math.floor(i / cols) * cell, cell - 1, cell - 1);
    });
  });

  let s = $derived(app.settings);
  async function saveCertificate(certificate: string | null, key: string | null) {
    await app.run(() => api.torrentCertificate(item.id, certificate, key), 'Settings saved');
    details = await api.torrentDetails(item.id).catch(() => details);
  }

  async function chooseCertificate() {
    const filters = [{ name: 'PEM', extensions: ['pem', 'crt', 'cer', 'key', 'txt'] }];
    const certificate = await openDialog({ multiple: false, filters, title: t('Choose the certificate') }).catch(() => null);
    if (typeof certificate !== 'string') return;
    const key = await openDialog({ multiple: false, filters, title: t('Choose the private key') }).catch(() => null);
    if (typeof key !== 'string') return;
    await saveCertificate(certificate, key);
  }

  let ownLimit = $state(0);
  let ownUpload = $state(0);
  let limitFor = '';
  $effect(() => {
    if (item.id !== limitFor) {
      limitFor = item.id;
      ownLimit = item.speedLimit;
      ownUpload = item.torrent?.uploadLimit ?? 0;
    }
  });
  async function saveOwnLimit() {
    const kib = Math.max(0, Math.round(Number(ownLimit) || 0));
    const up = Math.max(0, Math.round(Number(ownUpload) || 0));
    await app.run(async () => {
      await api.setSpeedLimit(item.id, kib);
      await api.setTorrentUploadLimit(item.id, up);
    }, 'Settings saved');
  }
  let sharing = $state<{ slots: number | string | null; superSeed: boolean; mode: string; ratio: number; minutes: number; inactive: number }>({ slots: null, superSeed: false, mode: 'global', ratio: 2, minutes: 0, inactive: 0 });
  let sharingFor = '';
  $effect(() => {
    if (item.id !== sharingFor) {
      sharingFor = item.id;
      const t = item.torrent;
      const sh = t?.share;
      const none = sh && !sh.ratio && !sh.minutes && !sh.inactiveMinutes;
      sharing = {
        slots: t?.uploadSlots ?? null,
        superSeed: !!t?.superSeed,
        mode: !sh ? 'global' : none ? 'none' : 'custom',
        ratio: sh?.ratio ?? s?.seedRatio ?? 2,
        minutes: sh?.minutes ?? 0,
        inactive: sh?.inactiveMinutes ?? 0
      };
    }
  });
  async function saveSharing() {
    const n = (v: unknown) => Math.max(0, Number(v) || 0);
    const raw = sharing.slots;
    const slots = raw == null || String(raw).trim() === '' || Number.isNaN(Number(raw)) ? null : Math.round(n(raw));
    const share =
      sharing.mode === 'global' ? null : sharing.mode === 'none' ? { ratio: 0, minutes: 0, inactiveMinutes: 0 } : { ratio: n(sharing.ratio), minutes: Math.round(n(sharing.minutes)), inactiveMinutes: Math.round(n(sharing.inactive)) };
    await app.run(() => api.torrentSharing(item.id, slots, sharing.superSeed, share), 'Settings saved');
  }
  let peerSources = $state({ dht: true, pex: true, lsd: true, web: '' });
  let sourcesFor = '';
  let webBefore = '';
  $effect(() => {
    if (!details || sourcesFor === item.id) return;
    sourcesFor = item.id;
    webBefore = (details.webSeeds ?? []).join('\n');
    peerSources = { dht: !item.torrent?.noDht, pex: !item.torrent?.noPex, lsd: !item.torrent?.noLsd, web: webBefore };
  });
  async function saveSources() {
    const web = peerSources.web.split('\n').map((l) => l.trim()).filter(Boolean);
    const next = web.join('\n');
    const seeds = next === webBefore ? null : web;
    if (await app.run(() => api.torrentSources(item.id, !peerSources.dht, !peerSources.pex, !peerSources.lsd, seeds), 'Settings saved')) webBefore = next;
  }
  let opt = $state({ down: 0, up: 0, seed: true, ratio: 2 });
  $effect(() => {
    if (s) opt = { down: s.torrentDownloadLimit, up: s.torrentUploadLimit, seed: s.seedAfterComplete, ratio: s.seedRatio };
  });
  async function saveOptions() {
    if (!s) return;
    const ok = await app.saveSettings({
      ...s,
      torrentDownloadLimit: Math.max(0, Number(opt.down) || 0),
      torrentUploadLimit: Math.max(0, Number(opt.up) || 0),
      seedAfterComplete: opt.seed,
      seedRatio: Math.max(0, Number(opt.ratio) || 0)
    });
    if (ok) app.toast('success', t('Save'));
  }

  const copy = (text: string) => app.copy(text);

  const PLAYABLE = /\.(mp4|mkv|webm|avi|mov|m4v|wmv|flv|ts|mp3|flac|m4a|aac|ogg|opus|wav)$/i;

  async function play(index: number) {
    await app.watchTorrent({ downloadId: item.id, file: index, mode: 'system', title: item.name });
  }

  async function recheck() {
    await app.run(() => api.torrentRecheck(item.id), 'Checking the downloaded data…');
  }

  let serverInfo = $derived(app.settings?.showServerInfo !== false);
  let newTrackers = $state('');
  let newPeers = $state('');
  const listed = (text: string) => text.split(/[\s,]+/).filter(Boolean);
  let advice = $derived(item.advice ? ADVICE[item.advice] : null);

  async function askAgain() {
    if (await app.run(() => api.torrentAskAgain(item.id))) load();
  }

  async function addTrackers() {
    if (await app.run(() => api.torrentAddTrackers(item.id, listed(newTrackers)))) {
      newTrackers = '';
      load();
    }
  }

  async function banPeer(addr: string) {
    if (!s) return;
    const ip = addr.startsWith('[') ? addr.slice(1, addr.indexOf(']')) : addr.includes('.') ? addr.split(':')[0] : addr;
    const list = s.torrentBannedPeers ?? [];
    if (list.includes(ip)) return;
    if (await app.saveSettings({ ...s, torrentBannedPeers: [...list, ip] })) app.toast('success', t('Banned {peer}', { peer: ip }));
  }

  function focusField(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
  let editingTracker = $state<string | null>(null);
  let trackerValue = $state('');
  async function saveTracker(old: string, next: string | null) {
    editingTracker = null;
    if (next !== null && next.trim() === old.trim()) return;
    if (next !== null && !next.trim()) next = null;
    if (await app.run(() => api.torrentEditTracker(item.id, old, next), next === null ? 'Tracker removed' : 'Tracker changed')) load();
  }

  async function addPeers() {
    if (await app.run(() => api.torrentAddPeers(item.id, listed(newPeers)))) newPeers = '';
  }

  async function exportTorrent() {
    const dest = await saveDialog({ defaultPath: `${item.name}.torrent`, filters: [{ name: 'Torrent', extensions: ['torrent'] }] });
    if (dest) await app.run(() => api.torrentExport(item.id, dest), 'Torrent file saved');
  }

  const kindLabel: Record<string, string> = { tracker: 'Tracker', dht: 'DHT', lsd: 'LSD', incoming: 'Incoming', web: 'HTTP' };
  const PEER_STATES: Record<string, string> = { live: 'Connected', connecting: 'Connecting', queued: 'Queued' };
  const STATUS_WORDS: Record<string, string> = { 'Scraping…': 'Checking…', 'Scrape disabled': 'Off', 'Not listening': 'Off', 'No statistics from this tracker': 'Unknown' };
  const statusText = (status: string) => (status.startsWith('Online') ? `${t('Online')}${status.slice(6).replace(' nodes', '')}` : t(STATUS_WORDS[status] ?? (status.startsWith('Disabled') ? 'Disabled' : status)));
  const RANKS: [number, string][] = [[1, 'Normal'], [2, 'High'], [3, 'Highest']];
  function rankOf(index: number) {
    return item.torrent?.priorities?.[String(index)] ?? 1;
  }
  function setRank(index: number, rank: number) {
    app.run(() => api.torrentFilePriority(item.id, [index], rank));
  }
</script>

<div class="flex items-center justify-between border-b border-line px-2 flex-shrink-0">
  <div class="flex flex-wrap">
    {#each tabs as id}
      <button class="tab {tab === id ? 'tab-active' : ''}" onclick={() => (tab = id)}>{t(labels[id])}</button>
    {/each}
  </div>
  <div class="flex items-center gap-1 flex-shrink-0">
    <button class="icon-btn" title={t('Force recheck')} onclick={recheck}><Icon name="refresh" size={13} /></button>
    <button class="icon-btn" title={t('Export .torrent file')} onclick={exportTorrent}><Icon name="file" size={13} /></button>
    <button class="icon-btn" aria-label={t('Close')} onclick={onClose}><Icon name="x" size={13} /></button>
  </div>
</div>

<div use:edges class="flex-1 overflow-auto min-h-0 text-[12px] {tab === 'files' || tab === 'sources' || tab === 'peers' ? '' : 'p-4'}">
  {#if advice}
    <div class="flex items-center gap-2 rounded-[8px] border border-line bg-raised px-3 py-2 {tab === 'files' || tab === 'sources' || tab === 'peers' ? 'm-2' : 'mb-3'}" data-advice={item.advice}>
      <span class="text-warn flex-shrink-0"><Icon name="info" size={14} /></span>
      <span class="flex-1">{t(advice.label)}</span>
      {#if advice.section}
        <button class="btn !h-[26px]" onclick={() => { app.view = 'settings'; app.settingsSection = advice!.section!; }}>{t('Settings')}</button>
      {/if}
    </div>
  {/if}
  {#if loadError && !details && tab !== 'log' && tab !== 'options' && tab !== 'privacy' && tab !== 'general'}
    <p class="text-muted p-4">{t(loadError)}</p>
  {:else if tab === 'speed'}
    <div class="flex gap-6 items-start">
      <div class="flex-1 min-w-0 max-w-[586px] rounded-[10px] border border-line bg-bg p-3">
        <SpeedGraph values={history.down} secondary={history.up} width={560} height={150} fluid />
        <div class="flex gap-4 text-[11px] mt-2">
          <span class="text-accent">● {t('Download')}</span><span class="text-seed">● {t('Upload')}</span>
        </div>
      </div>
      <div class="grid grid-cols-[110px_1fr] gap-y-2">
        <span class="text-muted">{t('Download')}</span><span>{speed(item.speed)}</span>
        <span class="text-muted">{t('Upload')}</span><span>{speed(item.uploadSpeed)}</span>
        <span class="text-muted">{t('Downloaded')}</span><span>{bytes(item.downloaded)} / {bytes(item.total)}</span>
        <span class="text-muted">{t('Uploaded')}</span><span>{bytes(item.torrent?.uploaded ?? 0)}</span>
        <span class="text-muted">{t('Ratio')}</span><span>{ratio}</span>
        <span class="text-muted">{t('Peers')}</span><span>{item.peers}</span>
        <span class="text-muted">ETA</span><span>{duration(item.eta)}</span>
        <span class="text-muted">{t('State')}</span><span>{stateText(torrentState(item))}</span>
      </div>
    </div>
  {:else if tab === 'files'}
    <div class="flex items-center gap-2 p-2 border-b border-line">
      <button class="btn !h-[26px]" onclick={() => (selection = new Set(files.map((f) => f.index)))}>{t('Select all')}</button>
      <button class="btn !h-[26px]" onclick={() => (selection = new Set())}>{t('Select none')}</button>
      <button class="btn btn-accent !h-[26px]" disabled={!selection || selected.size === 0} onclick={applyFiles}>{t('Apply')}</button>
      <span class="text-muted ms-2">{selected.size}/{files.length} · {bytes(files.filter((f) => selected.has(f.index)).reduce((a, f) => a + f.length, 0))}</span>
    </div>
    <table class="grid-table">
      <thead><tr><th class="w-[30px]"></th><th>{t('Name')}</th><th>{t('Size')}</th><th>{t('Progress')}</th><th class="w-[120px]">{t('Priority')}</th><th class="w-[90px]"></th></tr></thead>
      <tbody use:fileRows.within data-shown={fileShown.length} data-total={files.length}>
        {#if fileSlice.start % 2 === 0}<tr class="virtual-gap" aria-hidden="true"><td colspan="6"></td></tr>{/if}
        <tr class="virtual-gap" aria-hidden="true"><td colspan="6" style="height: {fileSlice.top}px"></td></tr>
        {#each fileShown as f (f.index)}
          <tr use:fileRows.measure={String(f.index)}>
            <td><input aria-label={f.name} type="checkbox" checked={selected.has(f.index)} onchange={() => toggle(f.index)} /></td>
            <td title={f.name}>
              <div class="flex items-center gap-1 group/name min-w-0">
                <span class="truncate" ondblclick={() => app.askRename(item, f.index, f.name)} role="presentation">{f.name}</span>
                <button class="icon-btn !w-[20px] !h-[20px] flex-shrink-0 opacity-0 group-hover/name:opacity-100 focus:opacity-100" title={t('Rename…')} aria-label={t('Rename…')} data-rename-file={f.index} onclick={() => app.askRename(item, f.index, f.name)}><Icon name="edit" size={11} /></button>
              </div>
            </td>
            <td>{bytes(f.length)}</td>
            <td>
              <div class="flex items-center gap-2">
                <div class="w-[120px] h-[4px] bg-line rounded overflow-hidden"><div class="h-full bg-accent" style="width: {percent(f.progress, f.length)}%"></div></div>
                <span class="text-muted">{percent(f.progress, f.length).toFixed(1)}%</span>
              </div>
            </td>
            <td>
              <select aria-label={`${t('Priority')}: ${f.name}`} class="field !h-[22px] !py-0 !text-[11.5px] !w-auto min-w-[110px] max-w-full" data-file-priority={f.index} disabled={!selected.has(f.index)} value={rankOf(f.index)} onchange={(e) => setRank(f.index, Number(e.currentTarget.value))}>
                {#each RANKS as [v, label] (v)}<option value={v}>{t(label)}</option>{/each}
              </select>
            </td>
            <td>
              {#if PLAYABLE.test(f.name) && selected.has(f.index)}
                <button class="btn !h-[24px]" title={t('Play while downloading (streams the file in order)')} onclick={() => play(f.index)}><Icon name="play" size={11} />{t('Play')}</button>
              {/if}
            </td>
          </tr>
        {/each}
        <tr class="virtual-gap" aria-hidden="true"><td colspan="6" style="height: {fileSlice.bottom}px"></td></tr>
      </tbody>
    </table>
  {:else if tab === 'options'}
    <div class="grid grid-cols-[230px_1fr] gap-x-4 gap-y-3 max-w-[720px] items-center">
      <span class="text-muted">{t('Speed limit for this download')} (KB/s)</span>
      <div class="flex items-center gap-2">
        <input aria-label={t('Speed limit for this download')} type="number" min="0" class="field !w-[140px]" bind:value={ownLimit} onkeydown={(e) => e.key === 'Enter' && saveOwnLimit()} />
        <span class="text-[11px] text-dim">{t('0 = unlimited.')}</span>
      </div>
      <span class="text-muted">{t('Upload limit for this torrent')} (KB/s)</span>
      <div class="flex items-center gap-2">
        <input aria-label={t('Upload limit for this torrent')} type="number" min="0" class="field !w-[140px]" data-own-upload bind:value={ownUpload} onkeydown={(e) => e.key === 'Enter' && saveOwnLimit()} />
        <button class="btn" onclick={saveOwnLimit}>{t('Apply')}</button>
      </div>
      <span class="text-muted">{t('Upload slots for this torrent')}</span>
      <div class="flex items-center gap-2">
        <input type="number" min="0" class="field !w-[140px]" data-own-slots bind:value={sharing.slots} placeholder={String(s?.torrentUploadSlots || '∞')} />
        <span class="text-[11px] text-dim">{t('Empty = the global setting. 0 = unlimited.')}</span>
      </div>
      <span class="text-muted">{t('Share limits for this torrent')}</span>
      <div class="flex flex-wrap items-center gap-2">
        <select aria-label={t('Share limits for this torrent')} class="field !w-auto min-w-[180px] max-w-full" data-own-share bind:value={sharing.mode}>
          <option value="global">{t('Use the global limits')}</option>
          <option value="none">{t('No limit')}</option>
          <option value="custom">{t('Custom')}</option>
        </select>
        {#if sharing.mode === 'custom'}
          <label class="flex items-center gap-1 text-[11.5px] text-muted">{t('Ratio')}<input type="number" min="0" step="0.1" class="field !w-[72px]" data-own-ratio bind:value={sharing.ratio} /></label>
          <label class="flex items-center gap-1 text-[11.5px] text-muted">{t('Minutes')}<input type="number" min="0" class="field !w-[80px]" bind:value={sharing.minutes} /></label>
          <label class="flex items-center gap-1 text-[11.5px] text-muted">{t('Idle minutes')}<input type="number" min="0" class="field !w-[80px]" bind:value={sharing.inactive} /></label>
        {/if}
      </div>
      {#if details && details.ssl !== null}
        <span class="text-muted">{t('SSL certificate')}</span>
        <div class="flex flex-wrap items-center gap-2" data-ssl={details.ssl ? 'ready' : 'missing'}>
          <span class={details.ssl ? 'text-ok' : 'text-warn'}>{details.ssl ? t('Certificate installed') : t('No certificate yet')}</span>
          <button class="btn" data-ssl-choose onclick={chooseCertificate}>{t('Choose certificate and key…')}</button>
          {#if details.ssl}<button class="btn" data-ssl-remove onclick={() => saveCertificate(null, null)}>{t('Remove certificate')}</button>{/if}
          <span class="text-[11px] text-dim basis-full">{t('Only people with a certificate from the publisher of this torrent can share it. The private key stays on this computer.')}</span>
        </div>
      {/if}
      <span class="text-muted">{t('Super seeding')}</span>
      <label class="flex items-center gap-2"><input type="checkbox" class="toggle" data-own-super bind:checked={sharing.superSeed} /><span class="text-[11px] text-dim">{t('When the torrent is complete, peers are shown one rare piece at a time, so a new torrent spreads with less uploading.')}</span></label>
      <span></span>
      <div><button class="btn btn-accent" data-save-sharing onclick={saveSharing}>{t('Apply')}</button></div>
      <span class="text-muted">{t('Find peers for this torrent through')}</span>
      {#if item.torrent?.private}
        <span class="text-[11px] text-dim">{t('Private torrents use only their own trackers.')}</span>
      {:else}
        <div class="flex flex-wrap items-center gap-4">
          <label class="flex items-center gap-1.5"><input type="checkbox" class="toggle" data-own-dht bind:checked={peerSources.dht} />DHT</label>
          <label class="flex items-center gap-1.5"><input type="checkbox" class="toggle" data-own-pex bind:checked={peerSources.pex} />PeX</label>
          <label class="flex items-center gap-1.5"><input type="checkbox" class="toggle" data-own-lsd bind:checked={peerSources.lsd} />LSD</label>
        </div>
      {/if}
      <span class="text-muted">{t('Web sources')}</span>
      <div>
        <textarea rows="2" class="field mono !h-auto py-1.5" data-own-web placeholder="https://" bind:value={peerSources.web}></textarea>
        <span class="text-[11px] text-dim">{t('One address per line. The files are downloaded from here when the torrent finds nobody.')}</span>
      </div>
      <span></span>
      <div><button class="btn btn-accent" data-save-sources disabled={!details} onclick={saveSources}>{t('Apply')}</button></div>
      <span class="text-muted">{t('Global download limit (KB/s)')}</span>
      <input aria-label={t('Global download limit (KB/s)')} type="number" min="0" class="field !w-[140px]" bind:value={opt.down} />
      <span class="text-muted">{t('Global upload limit (KB/s)')}</span>
      <input aria-label={t('Global upload limit (KB/s)')} type="number" min="0" class="field !w-[140px]" bind:value={opt.up} />
      <span class="text-muted">{t('Keep seeding after completion')}</span>
      <input aria-label={t('Keep seeding after completion')} type="checkbox" class="toggle" bind:checked={opt.seed} />
      <span class="text-muted">{t('Stop seeding at ratio (0 = never)')}</span>
      <input aria-label={t('Stop seeding at ratio (0 = never)')} type="number" min="0" step="0.1" class="field !w-[140px]" bind:value={opt.ratio} />
      <span></span>
      <div class="flex gap-2">
        <button class="btn btn-accent" onclick={saveOptions}>{t('Apply')}</button>
        <button class="btn" onclick={() => { app.view = 'settings'; app.settingsSection = 'torrent'; }}>{t('More torrent settings')}</button>
      </div>
    </div>
  {:else if tab === 'sources'}
    <div class="flex flex-wrap items-center gap-2 p-2 border-b border-line">
      <button class="btn !h-[26px]" onclick={askAgain}><Icon name="refresh" size={12} />{t('Ask the trackers again')}</button>
      <input class="field !h-[26px] flex-1 min-w-[min(320px,100%)]" bind:value={newTrackers} placeholder="udp://tracker.opentrackr.org:1337/announce" onkeydown={(e) => e.key === 'Enter' && newTrackers.trim() && addTrackers()} />
      <button class="btn !h-[26px]" disabled={!newTrackers.trim()} onclick={addTrackers}><Icon name="plus" size={12} />{t('Add trackers to this torrent')}</button>
    </div>
    <table class="grid-table">
      <thead>
        <tr><th>{t('Type')}</th><th>{t('Details')}</th><th>{t('Status')}</th>{#if serverInfo}<th>{t('Country')}</th><th>{t('Ping')}</th>{/if}<th>{t('Peers')}</th><th>{t('Seeds')}</th><th>{t('Leechers')}</th><th>{t('Completed')}</th><th>{t('Next')}</th><th>{t('Interval')}</th><th></th></tr>
      </thead>
      <tbody>
        {#each details?.sources ?? [] as row}
          <tr>
            <td>{kindLabel[row.kind] ?? row.kind}</td>
            <td class="mono" title={row.details}>
              {#if editingTracker === row.details}
                <input aria-label={t('Edit tracker')} class="field !h-[22px] w-full mono" data-tracker-edit bind:value={trackerValue} use:focusField onkeydown={(e) => { if (e.key === 'Enter') saveTracker(row.details, trackerValue); else if (e.key === 'Escape') editingTracker = null; }} onblur={() => (editingTracker = null)} />
              {:else}{row.details}{/if}
            </td>
            <td class={row.status.startsWith('Error') ? 'text-bad' : row.status === 'OK' || row.status.startsWith('Online') || row.status === 'Enabled' || row.status === 'Connected' ? 'text-ok' : row.status === 'Failed' ? 'text-bad' : 'text-muted'} title={row.error ?? row.status}>{statusText(row.status)}</td>
            {#if serverInfo}
              <td data-tracker-country title={[countryName(row.country, i18n.lang), row.ip].filter(Boolean).join(' · ')}>{#if row.country}<ServerInfo country={row.country} /> {countryName(row.country, i18n.lang)}{/if}</td>
              <td data-tracker-ping><ServerInfo ms={row.ms} title={row.ip ?? ''} /></td>
            {/if}
            <td>{row.peers ?? ''}</td>
            <td>{row.seeds ?? ''}</td>
            <td>{row.leechers ?? ''}</td>
            <td>{row.completed ?? ''}</td>
            <td>{row.next != null ? duration(row.next) : ''}</td>
            <td>{row.interval != null ? duration(row.interval) : ''}</td>
            <td class="whitespace-nowrap">
              {#if row.kind === 'tracker'}
                <button class="icon-btn !w-[22px] !h-[20px]" data-tracker-change={row.details} title={t('Edit tracker')} aria-label={t('Edit tracker')} onclick={() => { trackerValue = row.details; editingTracker = row.details; }}><Icon name="edit" size={11} /></button>
                <button class="icon-btn !w-[22px] !h-[20px]" data-tracker-remove={row.details} title={t('Remove tracker')} aria-label={t('Remove tracker')} onclick={() => saveTracker(row.details, null)}><Icon name="x" size={11} /></button>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else if tab === 'peers'}
    <div class="flex items-center gap-2 p-2 border-b border-line">
      <input class="field !h-[26px] flex-1 min-w-0" bind:value={newPeers} placeholder="203.0.113.5:6881" onkeydown={(e) => e.key === 'Enter' && newPeers.trim() && addPeers()} />
      <button class="btn !h-[26px]" disabled={!newPeers.trim()} onclick={addPeers}><Icon name="plus" size={12} />{t('Add peers')}</button>
    </div>
    <table class="grid-table">
      <thead><tr><th>{t('Address')}</th>{#if serverInfo}<th>{t('Country')}</th>{/if}<th>{t('Client')}</th><th>{t('State')}</th><th>{t('Connection')}</th><th>{t('Downloaded')}</th><th>{t('Uploaded')}</th><th>{t('Errors')}</th><th></th></tr></thead>
      <tbody use:peerRows.within data-shown={peerShown.length} data-total={peers.length}>
        {#if peerSlice.start % 2 === 0}<tr class="virtual-gap" aria-hidden="true"><td colspan={serverInfo ? 9 : 8}></td></tr>{/if}
        <tr class="virtual-gap" aria-hidden="true"><td colspan={serverInfo ? 9 : 8} style="height: {peerSlice.top}px"></td></tr>
        {#each peerShown as p (`${p.addr} ${p.connection}`)}
          <tr use:peerRows.measure={p.addr}>
            <td class="mono" title={p.name ?? p.addr}>{p.name ? `${p.name.slice(0, 12)}….i2p` : p.addr}</td>
            {#if serverInfo}<td data-peer-country>{#if p.country}<ServerInfo country={p.country} /> {countryName(p.country, i18n.lang)}{/if}</td>{/if}
            <td>{p.client ?? '—'}</td>
            <td>{PEER_STATES[p.state] ? t(PEER_STATES[p.state]) : p.state}</td>
            <td>{p.connection ?? '—'}</td>
            <td>{bytes(p.downloaded)}</td>
            <td>{bytes(p.uploaded)}</td>
            <td>{p.errors}</td>
            <td><button class="icon-btn !w-[22px] !h-[20px]" data-ban-peer={p.addr} title={t('Ban this peer')} aria-label={t('Ban this peer')} onclick={() => banPeer(p.addr)}><Icon name="x" size={11} /></button></td>
          </tr>
        {:else}
          <tr><td colspan={serverInfo ? 9 : 8} class="text-muted">{t('No connected peers.')}</td></tr>
        {/each}
        <tr class="virtual-gap" aria-hidden="true"><td colspan={serverInfo ? 9 : 8} style="height: {peerSlice.bottom}px"></td></tr>
      </tbody>
    </table>
  {:else if tab === 'pieces'}
    <div class="flex items-center gap-4 mb-3 text-[11.5px]">
      <span>{t('Pieces')}: {havePieces} / {pieces.length}</span>
      {#if details?.info.pieceLength}<span class="text-muted">{t('Piece size')}: {bytes(details.info.pieceLength)}</span>{/if}
      <span class="flex items-center gap-1"><span class="w-[9px] h-[9px] bg-accent inline-block"></span> {t('have')}</span>
      <span class="flex items-center gap-1"><span class="w-[9px] h-[9px] bg-line inline-block"></span> {t('missing')}</span>
    </div>
    <canvas bind:this={canvas} class="w-full"></canvas>
  {:else if tab === 'general'}
    <h4 class="text-[11px] font-semibold uppercase tracking-wider text-muted mb-2">{t('Transfer')}</h4>
    <div class="grid grid-cols-[repeat(3,minmax(0,1fr))] gap-x-6 gap-y-[7px] max-w-[1000px] mb-4">
      <span><span class="text-muted">ETA:</span> {item.eta !== null && item.speed > 0 ? duration(item.eta) : '∞'}</span>
      <span><span class="text-muted">{t('Connections')}:</span> {item.peers}</span>
      <span><span class="text-muted">{t('Ratio')}:</span> {ratio}</span>
      <span><span class="text-muted">{t('Downloaded')}:</span> {bytes(item.downloaded)} / {bytes(item.total)}</span>
      <span><span class="text-muted">{t('Seeds')}:</span> {item.seeds ?? 0}</span>
      <span><span class="text-muted">{t('Down speed')}:</span> {speed(item.speed)}</span>
      <span><span class="text-muted">{t('Uploaded')}:</span> {bytes(item.torrent?.uploaded ?? 0)}</span>
      <span><span class="text-muted">{t('Peers')}:</span> {Math.max(0, item.peers - (item.seeds ?? 0))}{item.knownPeers ? ` (${item.knownPeers})` : ''}</span>
      <span><span class="text-muted">{t('Up speed')}:</span> {speed(item.uploadSpeed)}</span>
      <span><span class="text-muted">{t('Remaining')}:</span> {item.total === null ? '—' : bytes(Math.max(0, item.total - item.downloaded))}</span>
      <span><span class="text-muted">{t('Pieces')}:</span> {pieces.length ? `${havePieces} / ${pieces.length}` : '—'}</span>
      <span><span class="text-muted">{t('Speed limit')}:</span> {item.speedLimit > 0 ? speed(item.speedLimit * 1024) : t('Unlimited')} / {item.torrent?.uploadLimit ? speed(item.torrent.uploadLimit * 1024) : t('Unlimited')}</span>
    </div>
    <h4 class="text-[11px] font-semibold uppercase tracking-wider text-muted mb-2">{t('Information')}</h4>
    <div class="grid grid-cols-[130px_1fr] gap-x-4 gap-y-[7px] max-w-[1000px] mb-[7px]">
      <span class="text-muted">{t('Added on')}</span><span>{date(item.createdAt, i18n.lang)}</span>
      <span class="text-muted">{t('Completed on')}</span><span>{item.completedAt ? date(item.completedAt, i18n.lang) : '—'}</span>
    </div>
    {#if details}
    <div class="grid grid-cols-[130px_1fr] gap-x-4 gap-y-[7px] max-w-[1000px]">
      <span class="text-muted">{t('Name')}</span><span class="select-text">{details.info.name}</span>
      <span class="text-muted">{t('Info hash')}</span><span class="mono select-text">{details.info.infoHash}</span>
      {#if item.torrent?.infoHashV2}<span class="text-muted">{t('Info hash v2')}</span><span class="mono select-text break-all">{item.torrent.infoHashV2}</span>{/if}
      <span class="text-muted">{t('Size')}</span><span>{bytes(details.info.total)}</span>
      <span class="text-muted">{t('Pieces')}</span><span>{details.info.pieces}{details.info.pieceLength ? ` × ${bytes(details.info.pieceLength)}` : ''}</span>
      <span class="text-muted">{t('Private')}</span><span>{details.info.private ? t('Yes') : t('No')}</span>
      <span class="text-muted">{t('Save path')}</span>
      <span class="flex items-center gap-2"><span class="truncate">{details.info.savePath}</span><button aria-label={t('Open folder')} class="icon-btn !w-6 !h-6" onclick={() => app.run(() => api.showInFolder(item.id))}><Icon name="folderOpen" size={12} /></button></span>
      {#if details.info.comment}<span class="text-muted">{t('Comment')}</span><span class="select-text">{details.info.comment}</span>{/if}
      {#if details.info.createdBy}<span class="text-muted">{t('Created by')}</span><span>{details.info.createdBy}</span>{/if}
      {#if details.info.creationDate}<span class="text-muted">{t('Created on')}</span><span>{date(details.info.creationDate * 1000, i18n.lang)}</span>{/if}
      <span class="text-muted">{t('Magnet')}</span>
      <span class="flex items-center gap-2 min-w-0"><span class="truncate mono text-[11px]">{details.info.magnet}</span><button class="btn !h-[24px] flex-shrink-0" onclick={() => copy(details!.info.magnet)}><Icon name="copy" size={12} />{t('Copy magnet link')}</button></span>
      <span class="text-muted">{t('Trackers')}</span>
      <span class="mono text-[11px] select-text whitespace-pre-wrap">{details.info.trackers.join('\n') || '—'}</span>
    </div>
    {/if}
  {:else if tab === 'privacy'}
    {@const priv = details?.info.private ?? false}
    <div class="grid grid-cols-[230px_1fr] gap-x-4 gap-y-[7px] max-w-[900px]">
      <span class="text-muted">{t('Private torrent')}</span><span>{priv ? t('Yes') : t('No')}</span>
      <span class="text-muted">DHT</span><span>{!s?.torrentDht || priv ? t('Disabled') : t('Enabled')}</span>
      <span class="text-muted">{t('Local Service Discovery')}</span><span>{!s?.torrentLsd || priv ? t('Disabled') : t('Enabled')}</span>
      <span class="text-muted">{t('Trackers')}</span><span>{s?.torrentDisableTrackers ? t('Disabled') : t('Enabled')}</span>
      <span class="text-muted">{t('UPnP port mapping')}</span><span>{s?.torrentUpnp ? t('Enabled') : t('Disabled')}</span>
      <span class="text-muted">{t('SOCKS5 proxy')}</span><span>{s?.torrentProxy ? s.torrentProxy.replace(/\/\/.*@/, '//***@') : t('Off')}</span>
      <span class="text-muted">{t('Bound network interface')}</span><span>{s?.torrentBindInterface || t('Any adapter (the system decides)')}</span>
      <span class="text-muted">{t('IPv4 only')}</span><span>{s?.torrentIpv4Only ? t('Yes') : t('No')}</span>
      <span class="text-muted">{t('IP filter')}</span><span>{s?.ipFilterEnabled ? t('On') : t('Off')}</span>
      <span class="text-muted">{t('Client identity')}</span><span>{s?.torrentHideClient ? 'Hidden (generic name)' : 'Multron Download Manager ' + app.version}</span>
      <span></span>
      <button class="btn w-fit" onclick={() => { app.view = 'settings'; app.settingsSection = 'privacy'; }}><Icon name="eyeOff" size={13} />{t('Privacy settings')}</button>
    </div>
  {:else if tab === 'notes'}
    <div class="p-4 overflow-auto"><NotesPanel {item} /></div>
  {:else if tab === 'log'}
    <pre class="mono text-[11px] text-muted whitespace-pre-wrap select-text">{(app.logs[item.id] ?? []).join('\n') || 'No events yet.'}{details?.error ? '\nEngine error: ' + details.error : ''}</pre>
  {/if}
</div>
