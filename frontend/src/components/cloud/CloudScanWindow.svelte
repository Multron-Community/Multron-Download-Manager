<script lang="ts">
  import { onDestroy } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import { bytes, duration } from '../../lib/format';
  import type { CloudFinding } from '../../types';
  import Icon from '../Icon.svelte';
  import { cloudReason } from '../../lib/cloud';
  import { kindOf, scanRows, type FileKind, type ScanRow } from '../../lib/scanfiles';
  import { VirtualList } from '../../lib/virtual.svelte';

  let showFiles = $state(false);
  let filter = $state<FileKind | null>(null);
  let closed = $state<Set<string>>(new Set());
  function fold(name: string) {
    const next = new Set(closed);
    if (!next.delete(name)) next.add(name);
    closed = next;
  }
  function pick(k: FileKind) {
    filter = filter === k ? null : k;
    if (filter) showFiles = true;
  }
  const RING = 36;
  const CIRCLE = 2 * Math.PI * RING;
  let now = $state(Date.now());
  const timer = setInterval(() => (now = Date.now()), 1000);
  onDestroy(() => clearInterval(timer));

  const report = $derived(app.cloudReportFor ? app.cloudReports[app.cloudReportFor] : undefined);
  const threats = $derived(report?.findings.filter((f) => f.verdict === 'malicious' || f.verdict === 'suspicious') ?? []);
  const allFiles = $derived([...(report?.recent ?? [])].reverse());
  const files = $derived(filter ? allFiles.filter((f) => kindOf(f) === filter) : allFiles);
  const rows = $derived<ScanRow[]>(
    !showFiles ? [] : report?.running ? files.map((file, i) => ({ type: 'file', key: `r:${report.done - i}`, label: file.name, inFolder: false, file })) : scanRows(files, closed)
  );
  const virtual = new VirtualList(37, 0, 10);
  const slice = $derived(virtual.slice(rows.map((r) => r.key)));
  const visible = $derived(rows.slice(slice.start, slice.end));
  const percent = $derived(report && report.total > 0 ? Math.round((report.done / report.total) * 100) : 0);
  const elapsed = $derived(
    report?.startedMs ? Math.max(0, Math.round(((report.running || !report.finishedMs ? now : report.finishedMs) - report.startedMs) / 1000)) : 0
  );
  const remaining = $derived(
    report?.running && report.done > 0 ? Math.round((elapsed / report.done) * (report.total - report.done)) : null
  );
  const uploadPercent = $derived(report && report.stageTotal > 0 ? Math.round((report.stageSent / report.stageTotal) * 100) : 0);

  function close() {
    app.cloudReportFor = null;
  }

  let stopping = $state<string | null>(null);
  $effect(() => {
    if (!report?.running) stopping = null;
  });

  function stop() {
    if (!report) return;
    stopping = report.id;
    api.cloudScanStop(report.id).catch(() => (stopping = null));
  }

  function wrong(f: CloudFinding) {
    app.cloudWrong = { sha256: f.sha256, name: f.name, missed: f.verdict !== 'malicious' && f.verdict !== 'suspicious' };
  }

  function reveal(f: CloudFinding) {
    if (report) app.run(() => api.revealDownloadedFile(f.download || report.id, f.path));
  }

  const notScanned = $derived(!!report && !report.running && !report.stopped && report.state === 'skipped');
  const partly = $derived(!!report && !report.running && !report.stopped && report.state === 'partial');
  const reason = $derived(cloudReason(report?.summary));
  const ring = $derived(report?.running ? percent : 100);
  const tone = $derived(
    report?.threats
      ? { text: 'text-bad' }
      : report?.suspicious || notScanned || partly || report?.stopped || report?.state === 'error'
        ? { text: 'text-warn' }
        : report?.running
          ? { text: 'text-accent' }
          : { text: 'text-ok' }
  );

  function result(f: CloudFinding) {
    switch (f.verdict) {
      case 'clean':
      case 'possible_clean':
        return { text: t('Clean'), cls: 'bg-ok/15 text-ok' };
      case 'unknown':
        return { text: t('No detection'), cls: 'bg-ok/10 text-ok' };
      case 'malicious':
        return { text: t('Threat'), cls: 'bg-bad/15 text-bad' };
      case 'suspicious':
        return { text: t('Suspicious'), cls: 'bg-warn/15 text-warn' };
      case 'locked':
        return { text: t('Password needed'), cls: 'bg-warn/15 text-warn' };
      case 'skipped':
        return { text: t('Not scanned'), cls: 'bg-warn/15 text-warn' };
      default:
        return { text: t('Error'), cls: 'bg-line text-muted' };
    }
  }

  function how(f: CloudFinding) {
    if (f.verdict === 'skipped' && f.detail.startsWith('unknown to the cloud')) return t('Unknown fingerprint, not uploaded because of your settings');
    if (f.route === 'hash') return t('Known fingerprint');
    if (f.route === 'upload') return t('Uploaded and analyzed');
    if (f.verdict === 'skipped') return t('Unknown fingerprint, larger than the upload limit');
    if (f.route === 'local') return t('Checked on this PC');
    return '—';
  }
</script>

{#if app.cloudReportFor}
  <div use:dialog={close} class="fixed inset-0 bg-black/55 backdrop-blur-sm z-50 flex items-center justify-center p-4" role="presentation">
    <div class="w-full max-w-[600px] max-h-[86vh] bg-menu border border-line rounded-[16px] shadow-2xl flex flex-col overflow-hidden">
      <div class="flex items-center gap-2 px-5 pt-4">
        <span class="text-[12px] font-semibold text-muted flex items-center gap-1.5"><Icon name="cloud" size={13} />{t('Multron Cloud scan')}</span>
        <span class="px-1.5 rounded bg-warn/15 text-warn text-[9.5px] font-semibold uppercase tracking-wide">{t('Testing')}</span>
        <div class="flex-1"></div>
        <button class="icon-btn" title={t('Close')} onclick={close}><Icon name="x" size={14} /></button>
      </div>

      {#if !report}
        <div class="px-6 py-10 text-center text-[12.5px] text-muted">{t('Starting the scan…')}</div>
      {:else}
        <div class="px-6 pt-3 pb-5 flex items-center gap-5">
          <div class="relative w-[84px] h-[84px] flex-shrink-0">
            <svg viewBox="0 0 84 84" class="w-full h-full -rotate-90">
              <circle cx="42" cy="42" r={RING} fill="none" stroke="currentColor" stroke-width="6" class="text-line" />
              <circle cx="42" cy="42" r={RING} fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" class="{tone.text} transition-all duration-500" stroke-dasharray={CIRCLE} stroke-dashoffset={CIRCLE * (1 - ring / 100)} />
            </svg>
            <div class="absolute inset-0 flex items-center justify-center {tone.text}">
              {#if report.running}
                <span class="text-[16px] font-semibold text-white">{percent}%</span>
              {:else}
                <Icon name={report.threats || report.suspicious ? 'alert' : notScanned || partly || report.state === 'error' || report.stopped ? 'cloud' : 'cloudCheck'} size={28} />
              {/if}
            </div>
          </div>
          <div class="min-w-0 flex-1">
            <h2 class="text-[18px] font-semibold leading-tight">
              {#if report.running}
                {report.total ? t('Scanning {done} of {total} files', { done: Math.min(report.done + 1, report.total), total: report.total }) : t('Starting the scan…')}
              {:else if report.stopped}
                {t('Stopped after {done} of {total} files', { done: report.done, total: report.total })}
              {:else if report.threats}
                {t('Threats found')}
              {:else if report.suspicious}
                {t('Suspicious files found')}
              {:else if report.state === 'error'}
                {t('The scan could not be finished')}
              {:else if notScanned}
                {t('Not scanned')}
              {:else if partly}
                {t('Partly scanned')}
              {:else}
                {t('No threat found')}
              {/if}
            </h2>
            <div class="text-[12px] text-muted truncate mt-0.5" title={report.name ?? ''}>
              {report.id === 'all' && report.ids.length ? t('All downloads') + (report.ids.length ? ' · ' + t('{count} downloads', { count: report.ids.length }) : '') : (report.name ?? '')}
            </div>
            <div class="text-[11px] text-dim mt-1.5 flex flex-wrap gap-x-3 gap-y-0.5">
              <span class="whitespace-nowrap">{t('Elapsed')} <b class="text-muted font-semibold">{duration(elapsed)}</b></span>
              {#if remaining != null}<span class="whitespace-nowrap">{t('Remaining')} <b class="text-muted font-semibold">{duration(remaining)}</b></span>{/if}
              {#if report.uploaded}<span class="whitespace-nowrap">{t('Uploaded to the cloud')} <b class="text-muted font-semibold">{report.uploaded} · {bytes(report.uploadedBytes)}</b></span>{/if}
              {#if report.known}<span class="whitespace-nowrap">{t('Known by fingerprint')} <b class="text-muted font-semibold">{report.known}</b></span>{/if}
            </div>
            {#if !report.running && reason && (report.state === 'error' || report.stopped || report.notChecked > 0 || report.state === 'unknown')}
              <div class="text-[11.5px] mt-1.5 select-text {report.state === 'error' ? 'text-bad' : 'text-warn'}">{reason}</div>
            {/if}
          </div>
        </div>

        {#if report.running}
          <div class="mx-5 mb-4 rounded-[10px] bg-accent/8 border border-accent/25 px-3 py-2">
            <div class="text-[11.5px] text-accent flex items-center gap-1.5">
              <Icon name={report.stage === 'unpacking' ? 'archive' : report.stage === 'uploading' ? 'up' : report.stage === 'hashing' ? 'hash' : 'cloudScan'} size={12} class="flex-shrink-0" />
              <span class="truncate">
                {#if report.stage === 'queued'}
                  {t('Waiting for the other downloads to finish…')}
                {:else if report.stage === 'unpacking'}
                  {t('Looking inside the archives… {done} of {total}', { done: report.stageSent + 1, total: report.stageTotal })}
                {:else if report.stage === 'hashing'}
                  {t('Computing fingerprints (SHA-256)… {done} of {total}', { done: report.stageSent + 1, total: report.stageTotal })}
                {:else if report.stage === 'checking'}
                  {t('Sending {count} fingerprints to Multron Cloud; only files it does not know are uploaded afterwards…', { count: report.stageTotal })}
                {:else if report.stage === 'waiting'}
                  {t('Waiting for Multron Cloud to answer about {count} files that are still being analyzed…', { count: report.stageTotal })}
                {:else if report.stage === 'uploading'}
                  {t('Uploading to Multron Cloud… {percent}% · {sent} of {total}', { percent: uploadPercent, sent: bytes(report.stageSent), total: bytes(report.stageTotal) })}
                {:else if report.stage === 'analyzing'}
                  {t('Being analyzed by the viruskov.com OPEN-EDR engine…')}
                {:else if report.stage === 'reconnecting'}
                  {t('Connection lost; reconnecting to Multron Cloud…')}
                {:else}
                  {t('Connecting to Multron Cloud…')}
                {/if}
              </span>
            </div>
            {#if report.current && report.stage !== 'checking'}
              <div class="text-[11px] mono text-muted truncate mt-0.5" title={report.current}>{report.current}</div>
            {/if}
            {#if report.stage === 'uploading'}
              <div class="h-[3px] rounded-full bg-line overflow-hidden mt-1.5"><div class="h-full bg-accent transition-all" style="width: {uploadPercent}%"></div></div>
            {/if}
          </div>
        {/if}

        <div class="px-5 pb-4 flex flex-wrap gap-1.5">
          <button class="pill cursor-pointer bg-ok/12 text-ok {filter === 'clean' ? 'ring-1 ring-ok' : ''}" aria-pressed={filter === 'clean'} title={t('Show only these files')} onclick={() => pick('clean')}><Icon name="check" size={11} />{t('Clean')} <b>{report.clean}</b></button>
          {#if report.unknown}
            <button class="pill cursor-pointer bg-ok/8 text-ok/85 {filter === 'unknown' ? 'ring-1 ring-ok' : ''}" aria-pressed={filter === 'unknown'} title={t('No threat was found, but the file is not verified as clean yet')} onclick={() => pick('unknown')}>{t('No detection')} <b>{report.unknown}</b></button>
          {/if}
          <button class="pill cursor-pointer {report.threats ? 'bg-bad/15 text-bad' : 'bg-line/60 text-muted'} {filter === 'threat' ? 'ring-1 ring-bad' : ''}" aria-pressed={filter === 'threat'} title={t('Show only these files')} onclick={() => pick('threat')}>{t('Threats')} <b>{report.threats}</b></button>
          {#if report.suspicious}
            <button class="pill cursor-pointer bg-warn/15 text-warn {filter === 'suspicious' ? 'ring-1 ring-warn' : ''}" aria-pressed={filter === 'suspicious'} title={t('Show only these files')} onclick={() => pick('suspicious')}>{t('Suspicious')} <b>{report.suspicious}</b></button>
          {/if}
          {#if report.notChecked}
            <button class="pill cursor-pointer bg-line/60 text-muted {filter === 'other' ? 'ring-1 ring-muted' : ''}" aria-pressed={filter === 'other'} title={t('Show only these files')} onclick={() => pick('other')}>{t('Not checked')} <b>{report.notChecked}</b></button>
          {/if}
        </div>

        <div class="flex-1 min-h-0 overflow-y-auto px-5 pb-3 space-y-1.5">
          {#each threats as f, i (i)}
            <div class="rounded-[10px] border p-2.5 flex items-center gap-2.5 {f.verdict === 'malicious' ? 'border-bad/45 bg-bad/10' : 'border-warn/45 bg-warn/10'}">
              <Icon name="alert" size={15} class="flex-shrink-0 {f.verdict === 'malicious' ? 'text-bad' : 'text-warn'}" />
              <div class="min-w-0 flex-1">
                <div class="text-[12px] mono truncate" title={f.name}>{f.name}</div>
                <div class="text-[11px] {f.verdict === 'malicious' ? 'text-bad' : 'text-warn'} truncate select-text" title={f.detail ?? ''}>{f.verdict === 'malicious' ? t('Threat found') : t('Suspicious file')}{f.detail ? ' · ' + f.detail : ''}</div>
              </div>
              {#if f.sha256}<button class="btn !h-[26px] !text-[11.5px] flex-shrink-0" title={t('Report a wrong result')} data-scan-safe onclick={() => wrong(f)}>{t('This file is safe')}</button>{/if}
              <button class="btn !h-[26px] !text-[11.5px] flex-shrink-0" onclick={() => reveal(f)}><Icon name="folderOpen" size={12} />{t('Show in folder')}</button>
            </div>
          {/each}

          {#if allFiles.length}
            <div class="flex items-center gap-2">
              <button class="flex-1 flex items-center gap-1.5 text-[11.5px] text-muted hover:text-white py-1 cursor-pointer text-start" data-scan-show aria-expanded={showFiles} onclick={() => (showFiles = !showFiles)}>
                <Icon name="chevron" size={11} class="transition-transform {showFiles ? 'rotate-90' : ''}" />
                {t('All files')} ({filter ? files.length : report.done})
              </button>
              {#if filter}
                <button class="text-[11px] text-accent hover:underline cursor-pointer" onclick={() => (filter = null)}>{t('Show all')}</button>
              {/if}
            </div>
            {#if showFiles}
              <ul class="rounded-[10px] border border-line overflow-hidden" use:virtual.within style="padding-top: {slice.top}px; padding-bottom: {slice.bottom}px" data-scan-files={rows.length}>
                {#each visible as row (row.key)}
                  {#if row.type === 'folder'}
                    <li use:virtual.measure={row.key} class="border-b border-line/60 bg-line/25" data-scan-folder={row.name}>
                      <button type="button" class="w-full px-3 py-1.5 flex items-center gap-2 text-[11.5px] text-start cursor-pointer hover:bg-hover" aria-expanded={row.open} onclick={() => fold(row.name)}>
                        <Icon name="chevron" size={10} class="flex-shrink-0 text-dim {row.open ? 'rotate-90' : ''}" />
                        <Icon name={row.archive ? 'archive' : 'folder'} size={12} class="flex-shrink-0 {row.worst === 'threat' ? 'text-bad' : row.worst === 'suspicious' ? 'text-warn' : 'text-accent'}" />
                        <span class="truncate font-medium flex-1" title={row.name}>{row.name}</span>
                        <span class="text-dim tabular-nums flex-shrink-0">{row.count}</span>
                      </button>
                    </li>
                  {:else}
                  {@const f = row.file}
                  {@const r = result(f)}
                  <li use:virtual.measure={row.key} class="group px-3 py-1.5 flex items-center gap-3 text-[11.5px] border-b border-line/60 {row.inFolder ? 'ps-8' : ''}" title={cloudReason(f.detail) || how(f)}>
                    <div class="min-w-0 flex-1">
                      <div class="mono truncate" title={f.name}>{row.label}</div>
                      <div class="text-[10.5px] text-dim truncate">{how(f)}</div>
                    </div>
                    <span class="text-dim flex-shrink-0">{bytes(f.size)}</span>
                    <span class="px-1.5 py-[1px] rounded font-medium flex-shrink-0 {r.cls}">{r.text}</span>
                    {#if f.sha256}<button class="icon-btn !w-[22px] !h-[22px] flex-shrink-0 opacity-0 group-hover:opacity-100 focus:opacity-100" title={t('Report a wrong result')} data-scan-wrong onclick={() => wrong(f)}><Icon name="alert" size={12} /></button>{/if}
                    <button class="icon-btn !w-[22px] !h-[22px] flex-shrink-0 opacity-0 group-hover:opacity-100 focus:opacity-100" title={t('Show in folder')} onclick={() => reveal(f)}><Icon name="folderOpen" size={12} /></button>
                  </li>
                  {/if}
                {/each}
              </ul>
              {#if !files.length}
                <p class="text-[11px] text-dim py-1">{t('No file in this group.')}</p>
              {:else if !filter && report.done > files.length}
                <p class="text-[11px] text-dim py-1">{t('Only the last {count} files are shown.', { count: files.length })}</p>
              {/if}
            {/if}
          {:else if !report.running}
            <p class="text-[12px] text-muted py-1">{t('No file was checked.')}</p>
          {/if}
        </div>
      {/if}

      <div class="flex justify-end gap-2 px-5 py-3 border-t border-line">
        {#if report?.running}
          <button class="btn btn-danger" disabled={stopping === report.id} onclick={stop}>{stopping === report.id ? t('Stopping…') : t('Stop scan')}</button>
          <button class="btn btn-accent" data-default onclick={close}>{t('Keep scanning in the background')}</button>
        {:else}
          <button class="btn btn-accent" data-default onclick={close}>{t('Close')}</button>
        {/if}
      </div>
    </div>
  </div>
{/if}
