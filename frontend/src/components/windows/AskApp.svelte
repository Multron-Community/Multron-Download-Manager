<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { setLanguage, t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import { applyAppearance } from '../../lib/theme';
  import { failureText } from '../../lib/failure-text';
  import { bytes, duration, percent, speed } from '../../lib/format';
  import type { Download } from '../../types';
  import { invoke } from '@tauri-apps/api/core';
  import { PROGRAM_FILE } from '../../lib/files';
  import NewTaskModal from '../downloads/NewTaskModal.svelte';
  import Icon from '../Icon.svelte';
  import SpeedGraph from '../downloads/SpeedGraph.svelte';

  const win = getCurrentWindow();
  let id = $state<string | null>(null);
  let item = $state<Download | null>(null);
  let gone = $state(false);
  let loading = $state(true);
  let tab = $state<'details' | 'segments' | 'connections' | 'speed' | 'finish'>('details');
  let history = $state<number[]>([]);
  let graphWidth = $state(500);
  let threads = $state(8);
  let threadsApplied = $state(false);
  let limitOn = $state(false);
  let limitKb = $state(500);
  let limitApplied = $state(false);
  let openFileWhenDone = $state(false);
  let openFolderWhenDone = $state(false);
  let closeWhenDone = $state(false);
  let rememberFinish = $state(false);
  let wasDone = false;

  async function saveFinish() {
    const s = app.settings;
    if (!s) return;
    if (rememberFinish) {
      await act(() => app.saveSettings({ ...s, askRememberFinish: true, askOpenFile: openFileWhenDone, askOpenFolder: openFolderWhenDone, askCloseWindow: closeWhenDone }));
    } else if (s.askRememberFinish) {
      await act(() => app.saveSettings({ ...s, askRememberFinish: false, askOpenFile: false, askOpenFolder: false, askCloseWindow: false }));
    }
  }

  const LIMIT_PRESETS = [64, 128, 256, 512, 1024, 2048, 5120];
  const THREAD_PRESETS = [1, 2, 4, 8, 16, 32, 64, 100];

  $effect(() => {
    if (item && !limitApplied) {
      limitOn = item.speedLimit > 0;
      if (item.speedLimit > 0) limitKb = item.speedLimit;
      limitApplied = true;
    }
  });

  $effect(() => {
    if (item && !threadsApplied) {
      threads = item.threads || 8;
      threadsApplied = true;
    }
  });

  let tabs = $derived.by(() => {
    const list: [typeof tab, string][] = [['details', 'Details']];
    if (item?.kind === 'http' && item.segments.length > 1) list.push(['segments', 'Segments']);
    if (item && item.kind !== 'torrent') list.push(['connections', 'Connections']);
    list.push(['speed', 'Speed limiter'], ['finish', 'When finished']);
    return list;
  });

  $effect(() => {
    if (!tabs.some(([k]) => k === tab)) tab = 'details';
  });

  let peak = $derived(Math.max(0, ...history));
  let average = $derived.by(() => {
    const moving = history.filter((v) => v > 0);
    if (moving.length > 2) return moving.reduce((a, b) => a + b, 0) / moving.length;
    if (item?.completedAt && item.createdAt && item.completedAt > item.createdAt) return item.downloaded / ((item.completedAt - item.createdAt) / 1000);
    return 0;
  });

  function track(d: Download | null) {
    if (d && d.status === 'active') history = [...history.slice(-119), d.speed];
  }

  async function applyThreads(value: number) {
    if (!item) return;
    threads = Math.min(100, Math.max(1, Math.round(Number(value) || 1)));
    await act(() => api.setThreads(item!.id, threads));
  }

  $effect(() => {
    const now = item?.status === 'completed';
    if (now && !wasDone && item) {
      const d = item;
      if (openFolderWhenDone) api.showInFolder(d.id).catch(() => {});
      if (openFileWhenDone) openIt();
      if (closeWhenDone) setTimeout(close, 400);
    }
    wasDone = now;
  });

  async function applyLimit() {
    if (!item) return;
    const kib = limitOn ? Math.max(1, Math.round(Number(limitKb) || 0)) : 0;
    await act(() => api.setSpeedLimit(item!.id, kib));
    app.toast('success', kib ? t('Speed limited to {speed}', { speed: speed(kib * 1024) }) : t('Speed limit removed'));
  }

  async function setWhenDone(v: string) {
    if (!app.settings) return;
    await act(() => app.saveSettings({ ...app.settings!, whenDone: v as typeof app.settings.whenDone }));
  }

  let tool = $derived(item?.status === 'active' && item.toolName ? item.toolName : null);
  let pct = $derived(item ? (tool ? percent(item.toolDownloaded, item.toolTotal) : percent(item.downloaded, item.total)) : 0);
  let barTotal = $derived(item ? (tool ? item.toolTotal : item.total) : 0);
  const PHASES: Record<string, string> = {
    preparing: 'Preparing',
    metadata: 'Fetching metadata',
    'installing FFmpeg': 'Installing FFmpeg',
    'extracting FFmpeg': 'Extracting FFmpeg',
    'installing Deno': 'Installing Deno',
    'extracting Deno': 'Extracting Deno',
    merging: 'Merging',
    converting: 'Converting',
    finishing: 'Finishing',
    'waiting for network': 'Waiting for the network',
    'waiting for adapter': 'Waiting for the network adapter',
    retrying: 'Reconnecting'
  };
  let done = $derived(item?.status === 'completed');
  let failed = $derived(item?.status === 'failed');
  let statusText = $derived.by(() => {
    if (!item) return '';
    if (item.status === 'active' && item.phase === 'waiting for host') return t('Waiting (the site asks to wait)');
    if (item.status === 'active' && item.phase === 'refreshing link') return t('Refreshing the link');
    if (item.status === 'active' && item.phase && PHASES[item.phase]) return t(PHASES[item.phase]);
    return { queued: t('Queued'), active: t('Downloading'), paused: t('Paused'), completed: t('Completed'), failed: t('Failed') }[item.status];
  });

  function close() {
    win.close().catch(() => win.destroy());
  }

  async function started(newId: string) {
    id = newId;
    await api.askStarted().catch(() => {});
    item = (await api.downloads().catch(() => [])).find((d) => d.id === newId) ?? null;
    track(item);
    await win.setSize(new LogicalSize(600, 560)).catch(() => {});
  }

  async function act(fn: () => Promise<unknown>) {
    try {
      await fn();
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  async function cancel() {
    if (!item) return close();
    if (!done) await act(() => api.remove(item!.id, true));
    close();
  }

  function askInOwnWindow(d: Download) {
    invoke('open_confirm_window', { id: d.id })
      .catch(() => invoke('notice_show_download', { id: d.id, start: true }))
      .catch(() => {})
      .finally(close);
  }

  function openIt() {
    const d = item;
    if (!d) return;
    if (app.disguised(d) || app.settings?.askBeforeOpeningFiles || (PROGRAM_FILE.test(d.name) && app.settings?.askBeforeStartingPrograms !== false)) {
      askInOwnWindow(d);
      return;
    }
    api.openFile(d.id).catch((e) => {
      const s = String(e);
      if (/confirm_start|blocked_threat/.test(s)) askInOwnWindow(d);
      else if (/rescan_needed|in_quarantine/.test(s)) invoke('notice_show_download', { id: d.id, start: true }).catch(() => {});
      else app.toast('error', s);
    });
  }

  onMount(() => {
    let stop: (() => void) | undefined;
    (async () => {
      const got = await api.askRequest().catch(() => null);
      const watch = got ? null : await api.askProgress().catch(() => null);
      if (!got && !watch) {
        loading = false;
        close();
        return;
      }
      const settings = got ? got[1] : watch![1];
      app.settings = settings;
      rememberFinish = !!settings.askRememberFinish;
      openFileWhenDone = rememberFinish && !!settings.askOpenFile;
      openFolderWhenDone = rememberFinish && !!settings.askOpenFolder;
      closeWhenDone = rememberFinish && !!settings.askCloseWindow;
      await setLanguage(settings.language);
      await applyAppearance(settings, true);
      if (document.documentElement.dataset.transparent !== 'true') {
        document.documentElement.style.background = 'var(--color-bg)';
        document.body.style.background = 'var(--color-bg)';
      }
      stop = await listen<Download[]>('downloads://changed', (e) => {
        if (!id) return;
        const next = e.payload.find((d) => d.id === id) ?? null;
        if (!next && item) gone = true;
        item = next;
        track(next);
      });
      const stopPatch = await listen<Download[]>('downloads://patch', (e) => {
        const next = id ? e.payload.find((d) => d.id === id) : undefined;
        if (!next) return;
        item = next;
        track(next);
      });
      const stopList = stop;
      stop = () => {
        stopList();
        stopPatch();
      };
      loading = false;
      if (got) app.openAdd(got[0]);
      else await started(watch![0]);
    })();
    return () => stop?.();
  });
</script>

<div class="h-screen w-screen bg-bg text-white overflow-hidden" use:dialog={() => !id && close()}>
  {#if loading}
    <div class="h-full flex items-center justify-center text-muted"><Icon name="refresh" size={18} class="animate-spin" /></div>
  {:else if !id}
    <NewTaskModal windowed onAdded={started} onClose={close} />
  {:else}
    <div class="h-full flex flex-col p-5 gap-4">
      <div class="flex items-start gap-3 min-w-0">
        <div class="w-[42px] h-[42px] rounded-[12px] flex items-center justify-center flex-shrink-0 {done ? 'bg-ok/15 text-ok status-pop' : failed ? 'bg-bad/15 text-bad status-pop' : 'file-badge'} {item?.status === 'active' ? 'is-active' : ''}">
          <Icon name={done ? 'check' : failed ? 'alert' : 'down'} size={20} />
        </div>
        <div class="min-w-0 flex-1">
          <div class="text-[14px] font-semibold truncate" title={item?.name}>{item?.name || t('Download file')}</div>
          <div class="text-[11px] text-dim truncate" title={item?.url}>{item?.url}</div>
        </div>
      </div>

      <div class="ask-scroll flex-1 min-h-0 overflow-y-auto flex flex-col gap-4 -me-3 pe-3">
      {#if item && (item.cloudState === 'threat' || item.cloudState === 'suspicious')}
        <div class="rounded-[10px] overflow-hidden border border-bad/50 flex-shrink-0">
          <div class="px-3 py-2 flex items-center gap-2 text-[#fff] text-[12.5px] font-semibold" style="background: linear-gradient(135deg, #c62828, #ff5a4f)">
            <Icon name="virus" size={15} />{item.cloudState === 'threat' ? t('Threat found in a download') : t('Suspicious file')}
          </div>
          <div class="px-3 py-2 bg-bad/10 text-[12px] space-y-2">
            <div class="break-words">{item.cloudDetail || t('No details')}</div>
            <button class="btn btn-primary !h-[26px] !text-[11.5px]" style="background:#d32f2f;border-color:#d32f2f;color:#fff" onclick={() => invoke('notice_show_download', { id: item!.id, start: false, report: true }).catch(() => {})}><Icon name="alert" size={12} />{t('Show the threat')}</button>
          </div>
        </div>
      {/if}
      {#if gone}
        <p class="text-[12.5px] text-muted">{t('This download was removed from the list.')}</p>
      {:else if item}
        <div class="space-y-1.5">
          <div class="flex items-baseline justify-between text-[12px]">
            <span class={done ? 'text-ok' : failed ? 'text-bad' : 'text-muted'}>{statusText}</span>
            <span class="mono text-[18px] font-semibold">{barTotal ? `${pct.toFixed(pct >= 100 ? 0 : 1)}%` : ''}</span>
          </div>
          <div class="progress-track w-full h-[8px] rounded-full overflow-hidden">
            <div
              class="h-full rounded-full transition-[width] duration-500 ease-out {done ? 'bg-ok' : failed ? 'bg-bad/70' : item.status === 'active' ? 'bg-accent progress-active' : 'bg-dim'} {item.status === 'active' && !barTotal ? 'progress-live w-full' : ''}"
              style={barTotal || done ? `width: ${done ? 100 : pct}%` : ''}
            ></div>
          </div>
          {#if tool}
            <div class="text-[11.5px] text-accent">{t('{name} is downloaded once for video downloads: {size}', { name: tool, size: `${bytes(item.toolDownloaded)}${item.toolTotal ? ' / ' + bytes(item.toolTotal) : ''}` })}</div>
          {/if}
          {#if item.extractState === 'extracting'}
            {@const ep = item.extractTotal ? Math.min(100, ((item.extractDone ?? 0) / item.extractTotal) * 100) : 0}
            <div class="download-card rounded-[10px] border border-line px-3 py-2.5 mt-2 space-y-1.5 text-[11.5px]">
              <div class="flex items-baseline justify-between gap-2">
                <span class="flex items-center gap-1.5 text-accent"><Icon name="archive" size={12} />{item.extractTotal ? t('Extracting {percent}%', { percent: ep.toFixed(ep >= 10 ? 0 : 1) }) : t('Extracting…')}</span>
                {#if item.extractTotal}<span class="mono text-muted">{bytes(item.extractDone ?? 0)} / {bytes(item.extractTotal)}</span>{/if}
              </div>
              <div class="progress-track w-full h-[6px] rounded-full overflow-hidden">
                <div class="h-full rounded-full bg-accent progress-active transition-[width] duration-500 ease-out {item.extractTotal ? '' : 'progress-live w-full'}" style={item.extractTotal ? `width: ${ep}%` : ''}></div>
              </div>
              <div class="flex flex-wrap gap-x-3 gap-y-0.5 text-dim">
                {#if item.extractFilesTotal}<span>{t('{done} / {total} files', { done: item.extractFiles ?? 0, total: item.extractFilesTotal })}</span>{:else if item.extractFiles}<span>{item.extractFiles === 1 ? t('1 file') : t('{count} files', { count: item.extractFiles })}</span>{/if}
                {#if item.extractSpeed}<span>{speed(item.extractSpeed)}</span>{/if}
                {#if item.extractEta}<span>{t('{time} left', { time: duration(item.extractEta) })}</span>{/if}
                {#if (item.extractCount ?? 0) > 1}<span>{t('Archive {index} of {count}', { index: item.extractIndex ?? 1, count: item.extractCount ?? 1 })}</span>{/if}
              </div>
              {#if item.extractFile}<div class="truncate text-muted" title={item.extractFile}>{item.extractFile}</div>{/if}
            </div>
          {/if}
        </div>

        <div class="flex flex-wrap items-center gap-1 border-b border-line -mb-1">
          {#each tabs as [k, label] (k)}
            <button type="button" class="px-3 h-[30px] text-[12px] border-b-2 -mb-px cursor-pointer transition-colors whitespace-nowrap {tab === k ? 'border-accent text-white' : 'border-transparent text-muted hover:text-white'}" onclick={() => (tab = k)}>{t(label)}</button>
          {/each}
        </div>
        {#if tab === 'segments'}
          <div class="download-card rounded-[10px] border border-line px-4 py-3 text-[12px] flex flex-col gap-3 flex-1 min-h-[150px]">
            <div class="relative w-full h-[14px] bg-line rounded-[4px] overflow-hidden flex-shrink-0">
              {#each item.segments as s, i (i)}
                <div class="absolute top-0 h-full bg-accent/85 border-e border-bg" style="inset-inline-start: {item.total ? (s.start / item.total) * 100 : 0}%; width: {item.total ? ((s.pos - s.start) / item.total) * 100 : 0}%"></div>
              {/each}
            </div>
            <div class="segment-list grid grid-cols-2 gap-x-5 gap-y-1.5 content-start flex-1 min-h-0 overflow-y-auto -me-2 pe-2">
              {#each item.segments as s, i (i)}
                <div class="flex items-center gap-2 min-w-0">
                  <span class="text-dim mono w-[22px] text-end">{i + 1}</span>
                  <div class="flex-1 h-[5px] bg-line rounded-full overflow-hidden">
                    <div class="h-full rounded-full {s.pos >= s.end ? 'bg-ok' : 'bg-accent'}" style="width: {percent(s.pos - s.start, s.end - s.start)}%"></div>
                  </div>
                  <span class="mono text-[11px] text-muted w-[64px] text-end">{bytes(s.pos - s.start)}</span>
                </div>
              {/each}
            </div>
          </div>
        {:else if tab === 'connections'}
          <div class="download-card rounded-[10px] border border-line px-4 py-3 space-y-3 text-[12px]">
            <div class="flex items-center justify-between gap-3">
              <span>{t('Connections for this download')}</span>
              {#if item.status === 'active' && item.kind === 'http'}
                <span class="text-[11px] text-muted">{t('{count} open now', { count: item.connections })}</span>
              {/if}
            </div>
            <div class="flex items-center gap-3">
              <input aria-label={t('Connections')} type="range" min="1" max="100" bind:value={threads} class="flex-1 accent-[var(--color-accent-strong)]" onchange={() => applyThreads(threads)} />
              <input aria-label={t('Connections')} type="number" min="1" max="100" class="field !h-[30px] !w-[76px] mono text-[12px] text-center" bind:value={threads} onchange={() => applyThreads(threads)} />
            </div>
            <div class="flex flex-wrap gap-1.5">
              {#each THREAD_PRESETS as p (p)}
                <button type="button" class="h-[24px] min-w-[34px] px-2 rounded-[6px] border text-[11px] cursor-pointer {threads === p ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:text-white'}" onclick={() => applyThreads(p)}>{p}</button>
              {/each}
            </div>
            {#if item.kind === 'http' && item.total && !item.resumable}
              <p class="text-[11px] text-warn">{t('This server does not send the file in parts, so it downloads over one connection.')}</p>
            {/if}
            <p class="text-[11px] text-dim">{t('Changes take effect right away. The default for new downloads is in Settings → Connection.')}</p>
          </div>
        {:else if tab === 'speed'}
          <div class="download-card rounded-[10px] border border-line px-4 py-3 space-y-3 text-[12px]">
            <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" class="toggle" bind:checked={limitOn} />{t('Limit the speed of this download')}</label>
            <div class="flex items-center gap-2 {limitOn ? '' : 'opacity-45 pointer-events-none'}">
              <span class="text-muted">{t('Maximum')}</span>
              <input aria-label={t('Speed limit')} type="number" min="1" class="field !h-[30px] !w-[110px] mono text-[12px]" bind:value={limitKb} />
              <span class="text-muted">KB/s</span>
              <span class="text-dim">≈ {speed((Number(limitKb) || 0) * 1024)}</span>
            </div>
            <div class="flex flex-wrap gap-1.5 {limitOn ? '' : 'opacity-45 pointer-events-none'}">
              {#each LIMIT_PRESETS as p (p)}
                <button type="button" class="h-[24px] px-2 rounded-[6px] border text-[11px] cursor-pointer {Number(limitKb) === p ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:text-white'}" onclick={() => (limitKb = p)}>{speed(p * 1024)}</button>
              {/each}
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-[11px] text-dim">{t('Only this download is limited. The global limit is in Settings → Transfer.')}</span>
              <button class="btn btn-accent !h-[28px]" onclick={applyLimit}>{t('Apply')}</button>
            </div>
          </div>
        {:else if tab === 'finish'}
          <div class="download-card rounded-[10px] border border-line px-4 py-3 space-y-2 text-[12px]">
            <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={openFileWhenDone} onchange={saveFinish} />{t('Open the file when this download finishes')}</label>
            <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={openFolderWhenDone} onchange={saveFinish} />{t('Open its folder when this download finishes')}</label>
            <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={closeWhenDone} onchange={saveFinish} />{t('Close this window when this download finishes')}</label>
            <label class="flex items-center gap-2 cursor-pointer pt-1.5 mt-0.5 border-t border-line/60 text-muted"><input type="checkbox" bind:checked={rememberFinish} onchange={saveFinish} />{t('Remember these choices for the next downloads')}</label>
            <div class="pt-2 mt-1 border-t border-line/60 flex items-center gap-2">
              <span class="text-muted">{t('When all downloads finish')}</span>
              <select aria-label={t('When all downloads finish')} class="field !h-[30px] !w-auto text-[12px]" value={app.settings?.whenDone ?? 'nothing'} onchange={(e) => setWhenDone(e.currentTarget.value)}>
                <option value="nothing">{t('Do nothing')}</option>
                <option value="sleep">{t('Sleep')}</option>
                <option value="shutdown">{t('Shut down')}</option>
                <option value="quit">{t('Quit Multron Download Manager')}</option>
              </select>
            </div>
            {#if done}<p class="text-[11px] text-dim">{t('This download has already finished.')}</p>{/if}
          </div>
        {:else}
        <div class="grid grid-cols-3 gap-2">
          <div class="download-card rounded-[10px] border border-line px-3 py-2">
            <div class="text-[10.5px] text-muted uppercase tracking-wide">{t('Speed')}</div>
            <div class="mono text-[15px] font-semibold">{item.status === 'active' ? speed(item.speed) : '—'}</div>
          </div>
          <div class="download-card rounded-[10px] border border-line px-3 py-2">
            <div class="text-[10.5px] text-muted uppercase tracking-wide">{t('Time left')}</div>
            <div class="mono text-[15px] font-semibold">{item.status === 'active' && item.eta != null ? duration(item.eta) : '—'}</div>
          </div>
          <div class="download-card rounded-[10px] border border-line px-3 py-2 min-w-0">
            <div class="text-[10.5px] text-muted uppercase tracking-wide">{t('Size')}</div>
            <div class="mono text-[13px] font-semibold leading-tight">{bytes(item.downloaded)}{item.total && item.total !== item.downloaded ? ` / ${bytes(item.total)}` : ''}</div>
          </div>
        </div>
        <div class="download-card rounded-[10px] border border-line px-4 py-3 text-[12px] space-y-3">
          {#if history.length > 1}
            <div class="rounded-[8px] bg-bg/60 border border-line/60 px-2 pt-2 pb-1" bind:clientWidth={graphWidth}>
              <SpeedGraph values={history} width={Math.max(120, graphWidth - 18)} height={64} />
            </div>
          {/if}
          <div class="grid grid-cols-2 gap-x-6 gap-y-2">
            <div class="flex justify-between gap-2"><span class="text-muted">{t('Average')}</span><span class="mono">{average ? speed(average) : '—'}</span></div>
            <div class="flex justify-between gap-2"><span class="text-muted">{t('Peak')}</span><span class="mono">{peak ? speed(peak) : '—'}</span></div>
            {#if item.kind !== 'torrent'}
              <div class="flex justify-between gap-2"><span class="text-muted">{t('Connections')}</span><span class="mono">{item.status === 'active' ? `${item.connections} / ${Math.max(item.threads, item.connections)}` : item.threads}</span></div>
            {/if}
            {#if item.kind === 'http'}
              <div class="flex justify-between gap-2"><span class="text-muted">{t('Resumable')}</span><span class={item.resumable ? 'text-ok' : 'text-warn'}>{item.resumable ? t('Yes') : t('No')}</span></div>
            {/if}
            <div class="col-span-2 flex justify-between gap-3 min-w-0"><span class="text-muted flex-shrink-0">{t('Save to')}</span><span class="truncate" title={item.dir}>{item.dir}</span></div>
            {#if failed && item.error}
              <div class="col-span-2 text-bad text-[11.5px] break-words" title={item.error}>{failureText(item.error)}</div>
            {/if}
          </div>
        </div>
        {/if}
      {/if}
      </div>

      <div class="flex items-center gap-2 flex-shrink-0">
        {#if item && done}
          <button class="btn" onclick={() => act(() => api.showInFolder(item!.id))}><Icon name="folder" size={13} />{t('Show in folder')}</button>
          <div class="flex-1"></div>
          <button class="btn" onclick={close}>{t('Close')}</button>
          <button class="btn btn-primary" data-default onclick={openIt}>{t('Open')}</button>
        {:else if item}
          {#if item.status === 'paused' || failed}
            <button class="btn" onclick={() => act(() => api.resume(item!.id))}><Icon name="play" size={12} />{failed ? t('Retry') : t('Resume')}</button>
            {#if failed && item.linkGone}<button class="btn" data-ask-link onclick={() => act(() => api.openLinkWindow(item!.id))}><Icon name="link" size={12} />{t('New link…')}</button>{/if}
          {:else}
            <button class="btn" onclick={() => act(() => api.pause(item!.id))}><Icon name="pause" size={12} />{t('Pause')}</button>
          {/if}
          <button class="btn hover:!text-bad" onclick={cancel}>{t('Cancel')}</button>
          <div class="flex-1"></div>
          <button class="btn" data-default onclick={close} title={t('The download goes on in the main window.')}>{t('Hide')}</button>
        {:else}
          <div class="flex-1"></div>
          <button class="btn" onclick={close}>{t('Close')}</button>
        {/if}
      </div>
    </div>
  {/if}

  <div class="fixed bottom-3 start-3 end-3 flex flex-col gap-2 pointer-events-none">
    {#each app.toasts as toast (toast.id)}
      <div class="toast-in pointer-events-auto border border-line rounded-[12px] px-3 py-2 text-[12px] {toast.kind === 'error' ? 'text-bad' : ''}">{toast.message}</div>
    {/each}
  </div>
</div>
