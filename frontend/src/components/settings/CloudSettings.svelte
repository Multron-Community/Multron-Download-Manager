<script lang="ts">
  import { untrack } from 'svelte';
  import { open as openDialog, ask } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { i18n, t } from '../../lib/i18n.svelte';
  import { bytes, date, speed } from '../../lib/format';
  import type { CloudStatus, QuarantineItem } from '../../types';
  import Icon from '../Icon.svelte';
  import CloudUmbrella from '../cloud/CloudUmbrella.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, chip, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('cloud', () => ({
    quarantine: [] as QuarantineItem[],
    cloudStatus: null as CloudStatus | null,
    cloudChecking: false,
    newExclusion: '',
    historyFilter: 'all' as 'all' | 'threat' | 'clean' | 'other'
  }));

  const cloudExtensionsByPlatform: Record<string, { defaults: string[]; more: string[] }> = {
    windows: {
      defaults: ['exe', 'msi', 'msix', 'appx', 'dll', 'scr', 'com', 'bat', 'cmd', 'ps1', 'vbs', 'js', 'jar', 'lnk', 'hta', 'reg'],
      more: ['zip', '7z', 'rar', 'iso', 'img', 'vhd', 'cab', 'docm', 'xlsm', 'pptm', 'pdf', 'apk']
    },
    macos: {
      defaults: ['dmg', 'pkg', 'mpkg', 'command', 'tool', 'sh', 'zsh', 'py', 'jar', 'scpt', 'dylib'],
      more: ['zip', '7z', 'rar', 'xip', 'iso', 'img', 'tar', 'gz', 'docm', 'xlsm', 'pdf', 'apk']
    },
    linux: {
      defaults: ['appimage', 'deb', 'rpm', 'run', 'bin', 'sh', 'py', 'pl', 'jar', 'flatpakref', 'snap', 'desktop'],
      more: ['zip', '7z', 'rar', 'iso', 'img', 'tar', 'gz', 'xz', 'docm', 'xlsm', 'pdf', 'apk']
    }
  };

  const cloudExtensionSet = $derived(cloudExtensionsByPlatform[app.platform] ?? cloudExtensionsByPlatform.linux);

  const cloudExtensionDefaults = $derived(cloudExtensionSet.defaults);

  const cloudExtensionChoices = $derived([...cloudExtensionSet.defaults, ...cloudExtensionSet.more]);

  function toggleExtension(ext: string, on: boolean) {
    if (!draft) return;
    const rest = draft.cloudScanExtensions.filter((x) => x !== ext);
    draft.cloudScanExtensions = on ? [...rest, ext] : rest;
  }

  const CLOUD_TABS = [
    { id: 'protection', icon: 'cloudCheck', label: 'Protection' },
    { id: 'scan', icon: 'cloudScan', label: 'Scanning' },
    { id: 'quarantine', icon: 'quarantine', label: 'Quarantine' },
    { id: 'history', icon: 'clock', label: 'Scan history' },
    { id: 'advanced', icon: 'settings', label: 'Advanced' }
  ];

  const CLOUD_CHECK_EVERY = 15_000;

  async function checkCloud() {
    if (own.cloudChecking || !page.cloudOn) return;
    own.cloudChecking = true;
    const status = await api.cloudStatus().catch(() => null);
    own.cloudStatus = page.cloudOn ? status : null;
    own.cloudChecking = false;
  }

  async function scanChosen(directory: boolean) {
    const chosen = await openDialog({ directory, multiple: true }).catch(() => null);
    const paths = chosen ? [chosen].flat() : [];
    if (!paths.length) return;
    if (await app.run(() => api.cloudScanPaths(paths))) app.cloudReportFor = 'all';
  }

  function addExclusion(entry: string) {
    const text = entry.trim();
    if (!draft || !text) return;
    if (!draft.cloudExclude.some((x) => x.toLowerCase() === text.toLowerCase())) draft.cloudExclude = [...draft.cloudExclude, text];
    own.newExclusion = '';
  }

  async function excludeFolder() {
    const chosen = await openDialog({ directory: true }).catch(() => null);
    if (typeof chosen === 'string') addExclusion(chosen);
  }

  let shownHistory = $derived(
    page.history.filter((h) =>
      own.historyFilter === 'all'
        ? true
        : own.historyFilter === 'threat'
          ? h.state === 'threat' || h.state === 'suspicious'
          : own.historyFilter === 'clean'
            ? h.state === 'clean' || h.state === 'unknown'
            : !['threat', 'suspicious', 'clean', 'unknown'].includes(h.state)
    )
  );

  async function loadProtection() {
    page.history = await api.cloudHistory().catch(() => []);
    own.quarantine = await api.quarantineList().catch(() => []);
  }

  async function restoreItem(q: QuarantineItem) {
    const yes = await ask(t('Restore {name} to its folder? Only do this if you are sure the file is safe.', { name: q.name }), { title: t('Restore from quarantine'), kind: 'warning', okLabel: t('Restore'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    if (await app.run(() => api.quarantineRestore(q.id), t('Restored'))) loadProtection();
  }

  async function deleteItem(q: QuarantineItem) {
    const yes = await ask(t('Delete {name} for good? This cannot be undone.', { name: q.name }), { title: t('Delete from quarantine'), kind: 'warning', okLabel: t('Delete'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    if (await app.run(() => api.quarantineDelete(q.id))) loadProtection();
  }

  async function clearHistory() {
    const yes = await ask(t('Clear the whole scan history?'), { title: t('Scan history'), kind: 'warning', okLabel: t('Clear'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    await api.cloudHistoryClear().catch(() => {});
    loadProtection();
  }

  const stateTone: Record<string, string> = { threat: 'text-bad', suspicious: 'text-warn', clean: 'text-ok', unknown: 'text-ok' };

  const stateLabel: Record<string, string> = { threat: 'Threat', suspicious: 'Suspicious', clean: 'Clean', unknown: 'Clean' };

  $effect(() => {
    if (!app.cloudReports.all?.running) untrack(loadProtection);
  });

  $effect(() => {
    if (!page.cloudOn) own.cloudStatus = null;
  });

  $effect(() => {
    if (!page.cloudOn || app.cloudReports.all?.running) return;
    untrack(checkCloud);
    const timer = setInterval(() => document.hidden || checkCloud(), CLOUD_CHECK_EVERY);
    return () => clearInterval(timer);
  });
</script>

<CloudUmbrella accepted={page.cloudOn} realtime={draft.cloudScan} history={page.history} quarantined={own.quarantine.length} status={own.cloudStatus} checking={own.cloudChecking} onall={() => app.scanAllInCloud()} onfiles={() => scanChosen(false)} onfolder={() => scanChosen(true)} oncheck={checkCloud} />
<div class="flex flex-wrap gap-1 border-b border-line mt-4" role="tablist">
  {#each CLOUD_TABS as tab (tab.id)}
    <button type="button" role="tab" aria-selected={page.cloudTab === tab.id} data-cloud-open={tab.id} class="tab flex items-center gap-1.5 whitespace-nowrap {page.cloudTab === tab.id ? 'tab-active' : ''}" onclick={() => (page.cloudTab = tab.id)}><Icon name={tab.icon} size={tab.icon === 'quarantine' ? 14 : 12} />{t(tab.label)}{#if tab.id === 'quarantine' && own.quarantine.length} <span class="text-dim">{own.quarantine.length}</span>{/if}</button>
  {/each}
</div>
<div class={page.cloudTab === 'protection' ? 'pt-2' : 'hidden'} data-cloud-tab="protection">
  <div class="rounded-[12px] border border-line bg-panel/60 p-3 mb-2">
    <label class="flex items-start gap-2 py-[3px] text-[12px] cursor-pointer">
      <input type="checkbox" class="mt-[2px]" checked={draft.cloudScanAccepted} onchange={(e) => { draft!.cloudScanAccepted = e.currentTarget.checked; if (!e.currentTarget.checked) draft!.cloudScan = false; }} />
      <span>{t('I have read and accept the Cloud Malware Scan License Agreement.')}</span>
    </label>
    <button class="btn mt-1.5" onclick={() => api.openUrl('https://github.com/Multron-Community/Multron-Download-Manager/blob/main/MULTRON_CLOUD_EULA.md')}><Icon name="globe" size={13} />{t('Read the agreement')}</button>
  </div>
  <div class={draft.cloudScanAccepted ? '' : 'opacity-45 pointer-events-none'}>
    {@render toggle('Scan finished downloads with Multron Cloud', 'On by default. Every download of the file types below is scanned the moment it finishes, without pressing the button. The agreement is asked when Multron Download Manager starts. The result is shown on the download as “Multron Cloud”.', draft.cloudScanAccepted && draft.cloudScan, (v) => (draft!.cloudScan = v))}
  </div>
  <div class={draft.cloudScanAccepted && draft.cloudScan ? '' : 'opacity-45 pointer-events-none'}>
    {@render toggle('Scan every file of finished torrents', 'On by default. Real-time scanning checks all files in the folder of a finished torrent, not only the file types below. Unknown files up to the upload limit are uploaded, so turn it off if you download private documents as torrents.', draft.cloudScanTorrents, (v) => (draft!.cloudScanTorrents = v))}
  </div>
  {@render toggle('Look inside archives', 'On by default. ZIP, 7z, RAR, TAR and similar archives are unpacked in a private folder, every file inside is checked and shown like in a folder, and the unpacked copies are deleted afterwards. Archives with a password are checked when you enter it.', draft.cloudScanArchives, (v) => (draft!.cloudScanArchives = v))}
  <div class={draft.cloudScanAccepted ? '' : 'opacity-45 pointer-events-none'}>
    {@render toggle('Check addresses before downloading', 'Off by default. Multron Cloud is asked about the address of a download before it starts, and known malware addresses are stopped. The part after ? and addresses in your own network are never sent. If the cloud does not answer in a few seconds, the download starts normally.', draft.cloudCheckLinks, (v) => (draft!.cloudCheckLinks = v))}
  </div>
  {@render group('When a threat is found')}
  {@render toggle('Move threats to quarantine', 'On by default. Files that Multron Cloud finds malicious are moved to a locked quarantine folder and renamed, so they cannot be started by accident. You can restore or delete them in the Quarantine tab.', draft.cloudQuarantine, (v) => (draft!.cloudQuarantine = v))}
  <div class={draft.cloudQuarantine ? '' : 'opacity-45 pointer-events-none'}>
    {@render toggle('Move suspicious files to quarantine too', 'Off by default, because suspicious files are more often false alarms. You can restore them from the quarantine.', draft.cloudQuarantineSuspicious, (v) => (draft!.cloudQuarantineSuspicious = v))}
  </div>
  {@render toggle('Block opening threats', 'On by default. Files marked as a threat or suspicious do not open from Multron Download Manager until you confirm it in a warning.', draft.cloudBlockThreats, (v) => (draft!.cloudBlockThreats = v))}
  {@render toggle('Check again before opening', 'On by default. When you open a download that was never scanned or whose last scan is older than the days below, Multron Cloud checks it first and the file opens when it is clean.', draft.cloudRescanOnOpen, (v) => (draft!.cloudRescanOnOpen = v))}
  <div class="grid grid-cols-[minmax(0,1fr)_120px] gap-x-4 items-center max-w-[560px] mt-1 ps-[42px] {draft.cloudRescanOnOpen ? '' : 'opacity-45 pointer-events-none'}">
    <span class="text-[12.5px]">{t('Scan again when the last scan is older than (days)')}</span>
    <input aria-label={t('Scan again when the last scan is older than (days)')} type="number" min="1" max="365" class="field" bind:value={draft.cloudRescanDays} />
  </div>
  {@render toggle('Send the download address of threats', 'On by default. When Multron Cloud finds a download malicious or suspicious, the address it was downloaded from and the page it came from are sent to viruskov.com with the file’s SHA-256, so that new malware sites are found and blocked sooner. The part after ? (which may hold sign-in tokens) and addresses on your own computer or local network are never sent. Nothing is sent for clean files.', draft.cloudSendThreatUrls, (v) => (draft!.cloudSendThreatUrls = v))}
  {@render group('File types')}
  <div class={draft.cloudScanAccepted && draft.cloudScan ? '' : 'opacity-45 pointer-events-none'}>
    {@render row('File types for real-time scan', 'Only these files are scanned on their own. Programs and scripts are selected by default; the Scan for malware button always checks every file.')}
    <label class="flex items-center gap-1.5 text-[12px] cursor-pointer mt-2">
      <input type="checkbox" checked={draft.cloudScanExtensions.includes('*')} onchange={(e) => toggleExtension('*', e.currentTarget.checked)} />{t('All files')}
    </label>
    <div class={draft.cloudScanExtensions.includes('*') ? 'opacity-45 pointer-events-none' : ''}>
    <div class="grid grid-cols-4 max-[860px]:grid-cols-3 gap-x-3 gap-y-1 mt-2 max-w-[460px]">
      {#each cloudExtensionChoices as ext}
        <label class="flex items-center gap-1.5 text-[12px] cursor-pointer mono">
          <input type="checkbox" checked={draft.cloudScanExtensions.includes(ext)} onchange={(e) => toggleExtension(ext, e.currentTarget.checked)} />.{ext}
        </label>
      {/each}
    </div>
    {#if draft.cloudScanExtensions.some((x) => x !== '*' && !cloudExtensionChoices.includes(x))}
      <div class="flex flex-wrap gap-1.5 mt-2">
        {#each draft.cloudScanExtensions.filter((x) => x !== '*' && !cloudExtensionChoices.includes(x)) as ext}
          <button class="h-[22px] px-2 rounded-full border border-line text-[11px] mono flex items-center gap-1 hover:border-bad/60 cursor-pointer" title={t('Remove')} onclick={() => toggleExtension(ext, false)}>.{ext}<Icon name="x" size={10} /></button>
        {/each}
      </div>
    {/if}
    <input class="field !w-full max-w-[420px] mt-2" placeholder={t('Other types, for example: iso, img, pdf')} bind:value={page.customExtensions} />
    </div>
    <div class="flex gap-2 mt-2">
      <button class="btn" onclick={() => (draft!.cloudScanExtensions = [...cloudExtensionDefaults])}>{t('Programs and scripts only')}</button>
    </div>
  </div>
</div>
<div class={page.cloudTab === 'scan' ? 'pt-2' : 'hidden'} data-cloud-tab="scan">
  <div class={draft.cloudScanAccepted ? '' : 'opacity-45 pointer-events-none'}>
    {@render row('Scheduled scan', 'All finished downloads are scanned again by themselves, so threats that became known later are found too. The app has to be running.')}
    <div class="flex flex-wrap gap-1.5 mt-2" role="radiogroup">
      {#each [['off', 'Off'], ['daily', 'Every day'], ['weekly', 'Every week'], ['monthly', 'Every month']] as [id, label] (id)}
        <button type="button" role="radio" aria-checked={draft.cloudSchedule === id} data-cloud-schedule={id} class="chip {draft.cloudSchedule === id ? 'chip-on' : ''}" onclick={() => (draft!.cloudSchedule = id)}>{t(label)}</button>
      {/each}
    </div>
  </div>
  {@render group('Never scan')}
  <p class="text-[11px] text-muted leading-snug">{t('Files in these folders and of these types are left out of real-time and full scans. A scan that you start on a file or folder still checks them.')}</p>
  <div class="flex flex-wrap gap-1.5 mt-2" data-cloud-excluded={draft.cloudExclude.length}>
    {#each draft.cloudExclude as entry (entry)}
      <button class="min-h-[24px] max-w-full px-2 rounded-full border border-line text-[11px] mono flex items-center gap-1 hover:border-bad/60 cursor-pointer" title={t('Remove')} onclick={() => (draft!.cloudExclude = draft!.cloudExclude.filter((x) => x !== entry))}><span class="truncate">{entry}</span><Icon name="x" size={10} class="flex-shrink-0" /></button>
    {/each}
  </div>
  <div class="flex gap-2 mt-2 flex-wrap">
    <input class="field !w-[260px]" placeholder={t('Folder or type, for example *.iso')} bind:value={own.newExclusion} onkeydown={(e) => e.key === 'Enter' && addExclusion(own.newExclusion)} />
    <button class="btn" type="button" disabled={!own.newExclusion.trim()} onclick={() => addExclusion(own.newExclusion)}>{t('Add')}</button>
    <button class="btn" type="button" onclick={excludeFolder}><Icon name="folderOpen" size={13} />{t('Choose a folder')}</button>
  </div>
  {@render group('Buttons')}
  {@render toggle('Show the Scan for malware button', 'On by default. Finished downloads get a button that scans them with Multron Cloud when you press it. The agreement is asked only the first time.', draft.cloudScanButton, (v) => (draft!.cloudScanButton = v))}
  {@render toggle('Show the Scan all button', 'On by default. A button in the toolbar scans every finished download in one window and lists the threats it finds.', draft.cloudScanAllButton, (v) => (draft!.cloudScanAllButton = v))}
</div>
<div class={page.cloudTab === 'quarantine' ? '' : 'hidden'} data-cloud-tab="quarantine">
  {#each own.quarantine as q (q.id)}
    <div class="flex flex-wrap items-center gap-x-3 gap-y-2 py-2.5 border-b border-line/50">
      <div class="w-[32px] h-[32px] rounded-[8px] bg-bad/15 text-bad flex items-center justify-center flex-shrink-0"><Icon name="quarantine" size={18} /></div>
      <div class="min-w-[min(270px,calc(100%-46px))] flex-1">
        <div class="text-[12.5px] font-medium truncate" title={q.original}>{q.name}</div>
        <div class="text-[11px] text-muted truncate" title={q.detail}>{q.detail} · {bytes(q.size)} · {date(q.at, i18n.lang)}</div>
      </div>
      {#if q.sha256}<button class="btn !h-[28px]" onclick={() => (app.cloudWrong = { sha256: q.sha256, name: q.name, missed: false })}>{t('This file is safe')}</button>{/if}
      <button class="btn !h-[28px]" onclick={() => restoreItem(q)}>{t('Restore')}</button>
      <button class="btn !h-[28px] hover:!text-bad" onclick={() => deleteItem(q)}><Icon name="trash" size={12} />{t('Delete')}</button>
    </div>
  {:else}
    <div class="py-6 text-center text-[12px] text-muted"><Icon name="quarantine" size={56} stroke={1.6} class="mx-auto mb-2 opacity-60" />{t('The quarantine is empty.')}</div>
  {/each}
</div>
<div class={page.cloudTab === 'history' ? 'pt-2' : 'hidden'} data-cloud-tab="history">
  {@render toggle('Keep a scan history', 'On by default. Every finished scan is listed below with its date, result and details.', draft.cloudHistory, (v) => (draft!.cloudHistory = v))}
  <div class="flex items-center gap-3 ps-[42px] mt-1 {draft.cloudHistory ? '' : 'opacity-45 pointer-events-none'}">
    <span class="text-[12.5px]">{t('Delete history older than')}</span>
    <select aria-label={t('Delete history older than')} class="field !w-auto !h-[30px] !text-[12px]" bind:value={draft.cloudHistoryDays}>
      <option value={7}>{t('1 week')}</option>
      <option value={30}>{t('1 month')}</option>
      <option value={90}>{t('3 months')}</option>
      <option value={365}>{t('1 year')}</option>
      <option value={0}>{t('Never')}</option>
    </select>
  </div>
  <div class="flex items-center gap-1.5 py-2.5 flex-wrap">
    {#each [['all', 'All'], ['threat', 'Threats'], ['clean', 'Clean'], ['other', 'Not finished']] as [id, label] (id)}
      <button class="chip {own.historyFilter === id ? 'chip-on' : ''}" onclick={() => (own.historyFilter = id as typeof own.historyFilter)}>{t(label)}</button>
    {/each}
    <div class="flex-1"></div>
    {#if page.history.length}<button class="btn !h-[26px] !text-[11.5px]" onclick={clearHistory}>{t('Clear history')}</button>{/if}
  </div>
  {#each shownHistory as h (h.id)}
    <div class="grid grid-cols-[minmax(0,1fr)_110px_150px] gap-3 items-center py-2 border-b border-line/40 text-[12px]">
      <div class="min-w-0">
        <div class="truncate font-medium" title={h.name}>{h.download === 'all' && h.name === 'All downloads' ? t('All downloads') : h.name}</div>
        <div class="text-[11px] text-muted truncate" title={h.detail}>{h.detail}</div>
      </div>
      <span class="flex items-center gap-1 {stateTone[h.state] ?? 'text-muted'}">
        <Icon name={h.state === 'threat' ? 'virus' : h.state === 'suspicious' ? 'alert' : 'cloudCheck'} size={11} />{t(stateLabel[h.state] ?? 'Not finished')}{h.quarantined ? ' · ' + t('Quarantined') : ''}
      </span>
      <span class="text-[11px] text-dim text-end">{date(h.at, i18n.lang)}</span>
    </div>
  {:else}
    <p class="py-6 text-center text-[12px] text-muted">{t('No scans yet.')}</p>
  {/each}
</div>
<div class={page.cloudTab === 'advanced' ? 'pt-2' : 'hidden'} data-cloud-tab="advanced">
  {@render toggle('Tell me about clean results too', 'On by default. Turn it off to be notified only when a threat is found or a scan could not be finished.', draft.cloudNotifyClean, (v) => (draft!.cloudNotifyClean = v))}
  {@render group('Speed')}
  {@render toggle('Scan after the other downloads finish', 'Off by default. Automatic scans wait until no other download is running, so they do not slow each other down. Until then the new file is not checked yet.', draft.cloudWaitForDownloads, (v) => (draft!.cloudWaitForDownloads = v))}
  {@render row('Files read at once', 'Automatic suits most computers. More files are quicker on an SSD; choose 1 for a hard disk.')}
  <select aria-label={t('Files read at once')} class="field !w-auto mt-1 mb-2" data-cloud-readers bind:value={draft.cloudReaders}>
    <option value={0}>{t('Automatic')}</option>
    {#each [1, 2, 3, 4, 6, 8] as n (n)}<option value={n}>{n}</option>{/each}
  </select>
  {@render group('Cloud connection')}
  {@render toggle('Compress uploads (faster on slow connections)', 'On by default. Unknown files are compressed with Brotli before they are uploaded. Turn it off on a very fast network to save CPU time.', draft.cloudCompressUploads, (v) => (draft!.cloudCompressUploads = v))}
  {@render toggle('Remember file fingerprints', 'On by default. Files that have not changed since the last scan are not hashed again, so repeated scans start sooner.', draft.cloudFingerprintCache, (v) => (draft!.cloudFingerprintCache = v))}
  {@render row('Connections', 'Parallel connections to the cloud server (1 to 8, default 4); more connections upload more unknown files at once.')}
  <input aria-label={t('Connections')} type="number" min="1" max="8" class="field !w-[100px] mt-1 mb-2" bind:value={draft.cloudConnections} />
  {@render group('Uploads')}
  {@render row('Unknown files to upload', 'Multron Cloud knows most files by their fingerprint. Choose what may be uploaded when it does not know a file. Files that stay here are shown as not scanned.')}
  <select aria-label={t('Unknown files to upload')} class="field !w-auto mt-1 mb-2" data-cloud-uploads bind:value={draft.cloudUploads}>
    <option value="all">{t('All files')}</option>
    <option value="programs">{t('Programs and scripts only')}</option>
    <option value="nothing">{t('Nothing, only fingerprints')}</option>
  </select>
  {@render row('Upload speed limit for scans (KB/s)', '0 = no limit. Keeps your connection free while files are uploaded for scanning.')}
  <input aria-label={t('Upload speed limit for scans (KB/s)')} type="number" min="0" step="64" class="field !w-[100px] mt-1 mb-2" data-cloud-upload-speed bind:value={draft.cloudUploadLimitKb} />
  {@render row('Upload limit (MB)', 'Larger files are only checked by their hash and are never uploaded. Default 15 MB, at most 100 MB.')}
  <input aria-label={t('Upload limit (MB)')} type="number" min="1" max="100" class="field !w-[100px] mt-1" bind:value={draft.cloudScanLimitMb} />
  {@render row('Upload limit for the button (MB)', 'Default 100 MB, the most Multron Cloud accepts. Larger files are only checked by their hash.')}
  <input aria-label={t('Upload limit for the button (MB)')} type="number" min="1" max="100" class="field !w-[100px] mt-1" bind:value={draft.cloudScanManualLimitMb} />
</div>
