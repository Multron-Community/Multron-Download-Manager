<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import SecurityPanel from './SecurityPanel.svelte';
  import LockSettings from './LockSettings.svelte';
  import TagInput from './TagInput.svelte';
  import { lock } from '../../lib/lock.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('security', () => ({
    smartscreen: null as 'on' | 'off' | 'missing' | 'unsupported' | null
  }));

  const SECURITY_KEYS = [
    'markDownloads',
    'skipTorrentPrograms',
    'checkSignatures',
    'checkRealType',
    'warnDisguisedNames',
    'askForPrograms',
    'askBeforeStartingPrograms',
    'bridgeRequirePairing',
    'tlsAcceptInvalidCerts',
    'blockInsecureRedirects',
    'blockInsecurePrograms',
    'blockPrivateLinks',
    'clickNLoad',
    'clickNLoadKnownOnly',
    'httpsOnly',
    'askBeforeOpeningFiles',
    'autoUpdate',
    'checkUpdatesOnStartup',
    'ytdlpAutoUpdate',
    'autoDetectSha256',
    'confirmBrowserDownloads',
    'cloudBlockThreats',
    'cloudQuarantine',
    'cloudRescanOnOpen',
    'forgetCookies',
    'remoteLocalOnly',
    'privacyClearCookiesOnExit',
    'autoExtract'
  ] as const;

  type SecurityKey = (typeof SECURITY_KEYS)[number];

  const securityBase: Record<SecurityKey, boolean> = {
    markDownloads: true,
    skipTorrentPrograms: true,
    checkSignatures: true,
    checkRealType: true,
    warnDisguisedNames: true,
    askForPrograms: false,
    askBeforeStartingPrograms: false,
    bridgeRequirePairing: true,
    tlsAcceptInvalidCerts: false,
    blockInsecureRedirects: false,
    blockInsecurePrograms: false,
    blockPrivateLinks: false,
    clickNLoad: true,
    clickNLoadKnownOnly: false,
    httpsOnly: false,
    askBeforeOpeningFiles: false,
    autoUpdate: true,
    checkUpdatesOnStartup: true,
    ytdlpAutoUpdate: true,
    autoDetectSha256: true,
    confirmBrowserDownloads: false,
    cloudBlockThreats: true,
    cloudQuarantine: true,
    cloudRescanOnOpen: true,
    forgetCookies: true,
    remoteLocalOnly: true,
    privacyClearCookiesOnExit: false,
    autoExtract: true
  };

  const securityStandard = { ...securityBase, askForPrograms: true, askBeforeStartingPrograms: true, blockInsecureRedirects: true, confirmBrowserDownloads: true };

  const securityHigh = { ...securityStandard, blockInsecurePrograms: true, blockPrivateLinks: true, clickNLoadKnownOnly: true, privacyClearCookiesOnExit: true };

  const SECURITY_EXTRA: Record<string, string> = {
    standard: 'Also asks before a download from the browser starts.',
    high: 'Also asks before a download from the browser starts, and removes saved browser cookies when the app closes.',
    strict: 'Also asks before a download from the browser starts, removes saved browser cookies when the app closes and does not unpack archives automatically.'
  };

  const SECURITY_LEVELS: { id: string; label: string; desc: string; values: Record<SecurityKey, boolean> }[] = [
    { id: 'basic', label: 'Basic', desc: 'Checks run quietly in the background and nothing asks for confirmation. Disguised programs and broken signatures are still marked.', values: securityBase },
    { id: 'standard', label: 'Standard (recommended)', desc: 'The default. Asks before programs are downloaded from the browser or started, and stops secure links that redirect to unencrypted ones.', values: securityStandard },
    { id: 'high', label: 'High', desc: 'Standard, and also refuses programs from unencrypted links, refuses links to your local network from the browser and accepts Click\'n\'Load only from known link-protection sites.', values: securityHigh },
    { id: 'strict', label: 'Strict', desc: 'High, and also refuses every unencrypted (http://) link, asks before any downloaded file opens and turns Click\'n\'Load off.', values: { ...securityHigh, httpsOnly: true, askBeforeOpeningFiles: true, clickNLoad: false, autoExtract: false } }
  ];

  let securityLevel = $derived.by(() => {
    const d = draft;
    if (!d) return 'standard';
    return SECURITY_LEVELS.find((l) => SECURITY_KEYS.every((k) => d[k] === l.values[k]))?.id ?? 'custom';
  });

  let securityStep = $derived(Math.max(0, SECURITY_LEVELS.findIndex((l) => l.id === securityLevel)));

  function applySecurityLevel(id: string) {
    const level = SECURITY_LEVELS.find((l) => l.id === id);
    if (!level || !draft) return;
    for (const k of SECURITY_KEYS) draft[k] = level.values[k];
  }

  function securityKey(e: KeyboardEvent) {
    const last = SECURITY_LEVELS.length - 1;
    const current = securityLevel === 'custom' ? 1 : securityStep;
    const next =
      e.key === 'ArrowUp' || e.key === 'ArrowRight' ? current + 1
      : e.key === 'ArrowDown' || e.key === 'ArrowLeft' ? current - 1
      : e.key === 'Home' ? 0
      : e.key === 'End' ? last
      : null;
    if (next === null) return;
    e.preventDefault();
    applySecurityLevel(SECURITY_LEVELS[Math.max(0, Math.min(last, next))].id);
  }

  function securityPointer(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    if (e.type === 'pointerdown') el.setPointerCapture?.(e.pointerId);
    const r = el.getBoundingClientRect();
    const last = SECURITY_LEVELS.length - 1;
    const frac = (e.clientY - r.top - 10) / Math.max(1, r.height - 20);
    const index = Math.round((1 - Math.max(0, Math.min(1, frac))) * last);
    if (securityLevel !== SECURITY_LEVELS[index].id) applySecurityLevel(SECURITY_LEVELS[index].id);
  }

  const RISKY_TYPES = ['bat', 'cmd', 'hta', 'jse', 'lnk', 'pif', 'ps1', 'scr', 'vbe', 'vbs', 'wsf'];

  async function revoke(origin: string) {
    try {
      app.settings = await api.approveExtension(origin, false);
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  onMount(() => {
    api.smartscreenStatus().then((s) => (own.smartscreen = s)).catch(() => (own.smartscreen = 'unsupported'));
  });
</script>

<SecurityPanel {draft} platform={app.platform} smartscreen={own.smartscreen} cloudOn={page.cloudOn} locked={lock.on} set={(patch) => Object.assign(draft!, patch)} open={(id) => (app.settingsSection = id)} />
<div class="security-level rounded-[12px] border border-line bg-raised p-4 mb-2" data-level={securityLevel}>
  <div class="flex flex-col gap-0.5 mb-3">
    <span class="text-[13px] font-semibold">{t('Security level')}</span>
    <span class="text-[11px] text-muted">{t('Sets all the options below at once. Changing one of them yourself makes it Custom.')}</span>
  </div>
  <div class="flex gap-5 max-[860px]:gap-3 items-stretch">
    <div class="flex flex-col items-center w-[118px] max-[860px]:w-[84px] flex-shrink-0">
      <span class="text-[11px] font-medium text-muted text-center leading-tight">{t('More protection')}</span>
      <div
        class="sec-slider relative w-[56px] h-[164px] my-2 cursor-pointer outline-none rounded-[8px]"
        role="slider"
        tabindex="0"
        aria-label={t('Security level')}
        aria-orientation="vertical"
        aria-valuemin={0}
        aria-valuemax={SECURITY_LEVELS.length - 1}
        aria-valuenow={securityLevel === 'custom' ? undefined : securityStep}
        aria-valuetext={securityLevel === 'custom' ? t('Custom') : t(SECURITY_LEVELS[securityStep].label)}
        onkeydown={securityKey}
        onpointerdown={securityPointer}
        onpointermove={(e) => e.buttons === 1 && securityPointer(e)}
      >
        <span class="sec-track absolute left-1/2 top-[10px] bottom-[10px] w-[4px] -translate-x-1/2 rounded-full"></span>
        {#each SECURITY_LEVELS as l, i (l.id)}
          <span class="sec-notch absolute left-1/2 -translate-x-1/2 w-[26px] h-[2px] rounded-full {securityLevel !== 'custom' && i <= securityStep ? 'on' : ''}" style="top: calc(10px + {(SECURITY_LEVELS.length - 1 - i) / (SECURITY_LEVELS.length - 1)} * (100% - 20px) - 1px)"></span>
        {/each}
        {#if securityLevel !== 'custom'}
          <span class="sec-thumb absolute left-1/2 w-[34px] h-[14px] rounded-[5px] -translate-x-1/2 -translate-y-1/2" style="top: calc(10px + {(SECURITY_LEVELS.length - 1 - securityStep) / (SECURITY_LEVELS.length - 1)} * (100% - 20px))"></span>
        {/if}
      </div>
      <span class="text-[11px] font-medium text-muted text-center leading-tight">{t('Fewer questions')}</span>
    </div>
    <div class="sec-info flex-1 rounded-[10px] border border-line p-4 min-w-0">
      <div class="text-[14px] font-semibold">{securityLevel === 'custom' ? t('Custom') : t(SECURITY_LEVELS[securityStep].label)}</div>
      <p class="text-[12px] text-muted leading-relaxed mt-1.5">
        {#if securityLevel === 'custom'}{t('Your own mix of the options below. Pick a level to go back to a ready-made set.')}{:else}{t(SECURITY_LEVELS[securityStep].desc)}{#if SECURITY_EXTRA[securityLevel]}{' ' + t(SECURITY_EXTRA[securityLevel])}{/if}{/if}
      </p>
      <p class="text-[11px] text-dim leading-relaxed mt-1.5">
        {t('Every level also keeps app and yt-dlp updates, checksum checks from the download page and Multron Cloud threat blocking, quarantine and re-checks turned on.')}
      </p>
    </div>
  </div>
</div>
{#if own.smartscreen && own.smartscreen !== 'unsupported'}
  {@const shield = app.platform === 'macos' ? 'Gatekeeper' : 'Windows SmartScreen'}
  {@render group(shield)}
  {#if own.smartscreen === 'missing'}
    <div class="rounded-[10px] border border-bad/40 bg-bad/10 p-3 text-[12px] flex gap-2 items-start mb-2">
      <Icon name="alert" size={14} class="text-bad mt-[1px] flex-shrink-0" />
      <span>{app.platform === 'macos' ? t('Gatekeeper could not be checked on this Mac, so these options are turned off.') : t('{name} was not found on this system. It may have been removed from the Windows image (for example a modified ISO), so these options are turned off.', { name: shield })}</span>
    </div>
  {:else if own.smartscreen === 'off'}
    <div class="rounded-[10px] border border-warn/40 bg-warn/10 p-3 text-[12px] flex gap-2 items-start mb-2">
      <Icon name="alert" size={14} class="text-warn mt-[1px] flex-shrink-0" />
      <span>{app.platform === 'macos' ? t('Gatekeeper is turned off on this Mac, so these options are turned off.') : t('SmartScreen is turned off (Windows Security › App & browser control › Reputation-based protection, or a group policy), so these options are turned off.')}</span>
    </div>
  {:else}
    <p class="text-[12px] text-ok flex items-center gap-1.5 mb-1"><Icon name={app.platform === 'macos' ? 'gate' : 'guard'} size={13} />{t('{name} is active.', { name: shield })}</p>
  {/if}
  <div class={own.smartscreen === 'on' ? '' : 'opacity-45 pointer-events-none'}>
    {@render toggle(app.platform === 'macos' ? 'Mark downloaded files for Gatekeeper' : 'Mark downloaded files for SmartScreen', app.platform === 'macos' ? 'Adds the quarantine flag, so macOS checks apps and documents from the internet when they are opened.' : 'Adds the “downloaded from the internet” mark (Mark of the Web), so Windows SmartScreen and Office check the file when it is opened, like files downloaded with a browser.', own.smartscreen === 'on' && draft.markDownloads, (v) => (draft!.markDownloads = v))}
  </div>
{/if}
{@render group('Safer downloads')}
{@render toggle('Only allow encrypted (HTTPS) links', 'Links that start with http:// are refused, because anyone on the network can read or swap what they download. Torrents are not affected.', draft.httpsOnly, (v) => (draft!.httpsOnly = v))}
{@render toggle('Do not download programs from unencrypted links', 'Programs and scripts (.exe, .msi, .bat, …) from links that start with http:// are refused, because they could be swapped on the way. Other files still download.', draft.blockInsecurePrograms, (v) => (draft!.blockInsecurePrograms = v))}
{@render toggle('Refuse links to your local network from the browser', 'Links to addresses in your own network, such as 192.168.x.x, localhost or a router, are refused when the browser extension or Click\'n\'Load sends them. A web page cannot make Multron Download Manager reach devices at home this way. Links you add yourself still work.', draft.blockPrivateLinks, (v) => (draft!.blockPrivateLinks = v))}
{@render toggle('Leave program files in torrents unticked', 'On by default. When a torrent contains programs or scripts (.exe, .bat, .scr, …), they are not selected and a warning is shown. Fake videos and games often hide malware this way.', draft.skipTorrentPrograms, (v) => (draft!.skipTorrentPrograms = v))}
{#if app.platform === 'windows'}
  {@render toggle('Check digital signatures of downloaded programs', 'On by default. Programs are checked with Windows Authenticode: signed ones show their publisher, unsigned or broken ones get a warning in the list and before they start.', draft.checkSignatures, (v) => (draft!.checkSignatures = v))}
{/if}
{@render toggle('Check the real file type', 'On by default. When a download is really a program although its name says otherwise, for example an .exe renamed to .pdf or .mp3, it is marked as a disguised program, you get an alert and it does not open without a warning.', draft.checkRealType, (v) => (draft!.checkRealType = v))}
{@render toggle('Always ask before downloading programs from the browser', 'On by default. Programs and scripts that the browser extension sends (.exe, .msi, .bat, …) open the small download window first, so nothing runnable is saved without you seeing it.', draft.askForPrograms, (v) => (draft!.askForPrograms = v))}
{@render toggle('Warn about disguised programs', 'On by default. Files whose name hides that they are programs, such as “invoice.pdf.exe” or names with hidden right-to-left characters, are marked in the list and always ask before they start.', draft.warnDisguisedNames, (v) => (draft!.warnDisguisedNames = v))}
{@render row('Blocked file types', 'Files with these endings are never downloaded, no matter where they come from. Torrents are not affected.')}
<div class="flex items-start gap-2 mt-1.5 mb-2 flex-wrap">
  <TagInput name="types" label={t('Blocked file types')} placeholder="exe, scr, …" values={draft.blockedExtensions} clean={(x) => x.toLowerCase().replace(/^[*.]+/, '')} set={(v) => (draft!.blockedExtensions = v)} />
  <button type="button" class="btn !h-auto min-h-[36px] max-w-full whitespace-normal py-1 text-start" data-block-programs disabled={RISKY_TYPES.every((x) => draft!.blockedExtensions.includes(x))} onclick={() => (draft!.blockedExtensions = [...new Set([...draft!.blockedExtensions, ...RISKY_TYPES])].sort())}><Icon name="plus" size={12} />{t('Script types often used by malware')}</button>
</div>
{@render row('Sites', 'Choose which sites downloads may come from. A name also covers everything under it: example.com includes cdn.example.com.')}
<select class="field !w-auto max-w-full mt-1.5 mb-2" data-site-mode aria-label={t('Sites')} bind:value={draft.siteListMode}>
  <option value="off">{t('Allow every site')}</option>
  <option value="block">{t('Block the sites in the list')}</option>
  <option value="allow">{t('Allow only the sites in the list')}</option>
</select>
{#if draft.siteListMode !== 'off'}
  <div class="mb-2"><TagInput name="sites" label={t('Sites')} placeholder="example.com" values={draft.siteList} clean={(x) => x.toLowerCase().replace(/^[a-z]+:\/\//, '').replace(/^(\*\.|www\.)/, '').replace(/[/?#].*$/, '')} set={(v) => (draft!.siteList = v)} /></div>
  {#if draft.siteListMode === 'allow' && draft.siteList.length === 0}<p class="text-[11.5px] text-warn mb-2 flex items-center gap-1.5"><Icon name="alert" size={12} />{t('The list is empty, so every download is refused.')}</p>{/if}
{/if}
{@render group('Opening downloaded programs')}
{@render toggle('Ask before starting downloaded programs', 'On by default, so a program you downloaded never starts by accident. Double-clicking a program (.exe, .msi, scripts, installers) or pressing its open button first shows what Multron Cloud and SmartScreen know about it. Other files open as usual.', draft.askBeforeStartingPrograms, (v) => (draft!.askBeforeStartingPrograms = v))}
{@render toggle('Ask before opening any downloaded file', 'Every downloaded file, not only programs, asks once before it opens. Documents and media can also carry harmful content.', draft.askBeforeOpeningFiles, (v) => (draft!.askBeforeOpeningFiles = v))}
{@render toggle('Require approval for browser extensions', 'Each browser extension must be approved once before it can add downloads. Web pages can never use the bridge.', draft.bridgeRequirePairing, (v) => (draft!.bridgeRequirePairing = v))}
{@render group('Trusted extensions')}
{#if app.settings?.trustedExtensions.length}
  {#each app.settings.trustedExtensions as o}
    <div class="flex items-center justify-between py-1 text-[12px]">
      <span class="mono">{o}</span>
      <button class="btn btn-danger !h-[26px]" onclick={() => revoke(o)}>{t('Revoke')}</button>
    </div>
  {/each}
{:else}
  <p class="text-[12px] text-muted">{t('None yet.')}</p>
{/if}
{@render group('Certificates')}
{@render toggle('Accept invalid TLS certificates', 'Not recommended: allows downloads from servers with expired or self-signed certificates, which also allows tampering. SHA-256 verification still protects you.', draft.tlsAcceptInvalidCerts, (v) => (draft!.tlsAcceptInvalidCerts = v))}
{@render toggle('Block redirects from HTTPS to HTTP', 'Stops a download when a secure link redirects to an unencrypted address, where the file could be swapped on the way. Connections always use TLS 1.2 or newer.', draft.blockInsecureRedirects, (v) => (draft!.blockInsecureRedirects = v))}
{@render toggle('Only use TLS 1.3', 'Off by default. Refuses servers that only speak the older TLS 1.2. Some older sites stop working.', draft.requireTls13, (v) => (draft!.requireTls13 = v))}
{@render group('App lock')}
<LockSettings {draft} set={(patch) => Object.assign(draft!, patch)} />
{@render group('Stored data')}
{@render toggle('Forget the cookies of finished downloads', 'On by default. Sign-in cookies that the browser sent with a download are removed from the saved list when it finishes. Downloading it again then uses the cookies the browser sends next time.', draft.forgetCookies, (v) => (draft!.forgetCookies = v))}
<div class="flex items-center gap-2 mt-2 flex-wrap">
  <button class="btn" onclick={() => app.run(async () => { const n = await api.clearCookies(); app.toast('success', t('{count} cookie files removed', { count: n })); })}>{t('Clear saved browser cookies')}</button>
  <button class="btn" onclick={() => api.openPath(app.dataDir)}><Icon name="folderOpen" size={13} />{t('Open data folder')}</button>
</div>
