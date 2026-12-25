<script lang="ts">
  import { ask } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { grabber } from '../../lib/grabber.svelte';
  import ChoiceCards from './ChoiceCards.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('anonymity', () => ({
    traces: { history: true, finished: true, cookies: true, scans: true, links: true } as Record<string, boolean>,
    clearing: false,
    torState: { busy: false, text: '', tone: 'muted' } as { busy: boolean; text: string; tone: 'ok' | 'bad' | 'muted' }
  }));

  const PRIVACY_KEYS = ['webPictures', 'privacyGpc', 'privacyReferrerSiteOnly', 'privacyNoReferrer', 'privacyStripTracking', 'privacyHideNames', 'privacyNoAddressInFile', 'privacyClearHistoryOnExit', 'privacyClearFinishedOnExit', 'privacyForgetLinkgrabber', 'privacyClearScansOnExit', 'showServerInfo'] as const;

  type PrivacyValues = Record<(typeof PRIVACY_KEYS)[number], boolean>;

  const privacyBase: PrivacyValues = { webPictures: true, privacyGpc: false, privacyReferrerSiteOnly: false, privacyNoReferrer: false, privacyStripTracking: false, privacyHideNames: false, privacyNoAddressInFile: false, privacyClearHistoryOnExit: false, privacyClearFinishedOnExit: false, privacyForgetLinkgrabber: false, privacyClearScansOnExit: false, showServerInfo: true };

  const privacyMore: PrivacyValues = { ...privacyBase, privacyGpc: true, privacyReferrerSiteOnly: true, privacyStripTracking: true, privacyHideNames: true, privacyNoAddressInFile: true };

  const PRIVACY_LEVELS = [
    { id: 'standard', label: 'Normal', icon: 'faceOpen', big: true, badge: 'Recommended', desc: 'Everything works as sites expect. Your history and lists are kept.', values: privacyBase },
    { id: 'more', label: 'More private', icon: 'faceHalf', big: true, desc: 'Sites learn less about you: no tracking codes in links, only the site name as the page address, and no web address saved in your files.', values: privacyMore },
    { id: 'most', label: 'Most private', icon: 'faceMask', big: true, desc: 'Also forgets the history, finished downloads, scans and LinkGrabber links when the app closes. Some sites may refuse downloads.', values: { ...privacyMore, webPictures: false, privacyReferrerSiteOnly: false, privacyNoReferrer: true, privacyClearHistoryOnExit: true, privacyClearFinishedOnExit: true, privacyForgetLinkgrabber: true, privacyClearScansOnExit: true, showServerInfo: false } }
  ];

  let privacyLevel = $derived.by(() => {
    const d = draft;
    return d ? (PRIVACY_LEVELS.find((l) => PRIVACY_KEYS.every((k) => d[k] === l.values[k]))?.id ?? 'custom') : 'standard';
  });

  const TRACES = [
    { id: 'history', label: 'Download history' },
    { id: 'finished', label: 'Finished downloads in the list (the files stay)' },
    { id: 'cookies', label: 'Saved site cookies' },
    { id: 'scans', label: 'Scan history of Multron Cloud' },
    { id: 'links', label: 'Links in LinkGrabber' }
  ];

  async function clearTraces() {
    const what = TRACES.filter((x) => own.traces[x.id]).map((x) => x.id);
    if (!what.length) return;
    const yes = await ask(t('Delete the selected traces now? This cannot be undone. Downloaded files stay where they are.'), { title: t('Delete traces'), kind: 'warning', okLabel: t('Delete'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    own.clearing = true;
    await app.run(async () => {
      let gone = await api.clearTraces(what.filter((x) => x !== 'links'));
      if (what.includes('links')) {
        gone += grabber.links.length;
        grabber.forgetAll();
      }
      app.toast('success', t('{count} entries deleted', { count: gone }));
    });
    own.clearing = false;
  }

  async function detectTor() {
    if (!draft) return;
    own.torState = { busy: true, text: t('Looking for Tor…'), tone: 'muted' };
    const found = await api.torDetect().catch(() => null);
    if (found) {
      draft.torProxy = found;
      own.torState = { busy: false, text: t('Tor found at {address}.', { address: found }), tone: 'ok' };
    } else {
      own.torState = { busy: false, text: t('Tor was not found. Start Tor Browser (port 9150) or the Tor service (port 9050) first.'), tone: 'bad' };
    }
  }

  async function testTor() {
    if (!draft) return;
    own.torState = { busy: true, text: t('Checking the connection through Tor…'), tone: 'muted' };
    try {
      const r = await api.torCheck(draft.torProxy);
      own.torState = r.isTor
        ? { busy: false, text: t('Connected through Tor. Sites see the address {ip}, not yours.', { ip: r.ip }), tone: 'ok' }
        : { busy: false, text: t('This proxy is not Tor. Sites see {ip}.', { ip: r.ip }), tone: 'bad' };
    } catch (e) {
      own.torState = { busy: false, text: errorText(e), tone: 'bad' };
    }
  }
</script>

<p class="text-[12px] text-muted mb-2.5">{t('Choose how much sites and other people on this computer can find out. You can still change every option below.')}</p>
<ChoiceCards name="privacy-level" label={t('Privacy level')} choices={PRIVACY_LEVELS} value={privacyLevel} onpick={(id) => Object.assign(draft!, PRIVACY_LEVELS.find((l) => l.id === id)!.values)} />
{#if privacyLevel === 'custom'}<p class="text-[11.5px] text-dim mt-2">{t('Your own mix of the options below. Pick a level to go back to a ready-made set.')}</p>{/if}

{@render group('What sites learn about you')}
{@render row('Page address sent to the site (Referer)', 'Tells a site which page a download link came from. A few hosts refuse the download without it.')}
<select aria-label={t('Page address sent to the site (Referer)')} class="field !w-auto max-w-full mt-1 mb-2" data-referrer value={draft.privacyNoReferrer ? 'none' : draft.privacyReferrerSiteOnly ? 'site' : 'full'} onchange={(e) => { const v = e.currentTarget.value; draft!.privacyNoReferrer = v === 'none'; draft!.privacyReferrerSiteOnly = v === 'site'; }}>
  <option value="full">{t('The whole address')}</option>
  <option value="site">{t('Only the name of the site')}</option>
  <option value="none">{t('Nothing')}</option>
</select>
{@render toggle('Remove tracking codes from links', 'Off by default. Takes codes such as utm_source, fbclid and gclid out of a link before it is added. Links with a signature are left alone, because they would stop working.', draft.privacyStripTracking, (v) => (draft!.privacyStripTracking = v))}
{@render toggle('Ask sites not to track or sell your data', 'Sends the Global Privacy Control (Sec-GPC) and Do Not Track signals with every download. Sites decide themselves whether to follow them.', draft.privacyGpc, (v) => (draft!.privacyGpc = v))}

{@render group('On this computer')}
{@render toggle('Blur names until you point at them', 'Off by default. File names in the lists are unreadable until the mouse is over them. Useful when you share your screen.', draft.privacyBlurNames, (v) => (draft!.privacyBlurNames = v))}
{@render toggle('Hide file names in notifications', 'Notices only say that a download started, finished or failed, without its name. Useful on shared or recorded screens.', draft.privacyHideNames, (v) => (draft!.privacyHideNames = v))}
{#if app.platform === 'windows'}
  {@render toggle('Do not save the web address in downloaded files', 'Off by default. Windows keeps the address a file came from inside the file. The mark that starts the SmartScreen check stays.', draft.privacyNoAddressInFile, (v) => (draft!.privacyNoAddressInFile = v))}
{/if}
{@render toggle('Do not remember LinkGrabber links', 'Links collected in LinkGrabber are kept only while the app is open.', draft.privacyForgetLinkgrabber, (v) => (draft!.privacyForgetLinkgrabber = v))}
{@render toggle('Remove finished downloads from the list on exit', 'The list forgets completed downloads when Multron Download Manager closes. The files themselves stay where they are.', draft.privacyClearFinishedOnExit, (v) => (draft!.privacyClearFinishedOnExit = v))}
{@render row('Remove finished downloads from the list after (days)', 'Keeps the list short. Only the entries are removed, the files stay. Seeding torrents are kept. 0 = never.')}
<input aria-label={t('Remove finished downloads from the list after (days)')} type="number" min="0" max="3650" class="field !w-[100px] mt-1 mb-2" bind:value={draft.autoClearDays} />
{@render toggle('Delete saved site cookies on exit', 'Cookies that the browser extension handed over for protected downloads are deleted when Multron Download Manager closes.', draft.privacyClearCookiesOnExit, (v) => (draft!.privacyClearCookiesOnExit = v))}

{@render group('Download history')}
{@render toggle('Remember finished downloads', 'On by default. Finished downloads are kept in the download history, also after they are removed from the list.', draft.historyEnabled, (v) => (draft!.historyEnabled = v))}
<div class="ps-[42px] {draft.historyEnabled ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle('Warn about links downloaded before', 'On by default. Adding a link that is already in the history asks before downloading it again.', draft.historyWarn, (v) => (draft!.historyWarn = v))}
  {@render toggle('Clear the download history on exit', 'The history is kept only while the app is open.', draft.privacyClearHistoryOnExit, (v) => (draft!.privacyClearHistoryOnExit = v))}
  {@render row('Forget entries older than (days)', '0 = keep them. Older entries leave the history once an hour.')}
  <input aria-label={t('Forget entries older than (days)')} type="number" min="0" max="3650" class="field !w-[100px] mt-1 mb-2" data-history-days bind:value={draft.historyKeepDays} />
</div>
{@render toggle('Keep a scan history', 'On by default. Every finished scan is listed in Multron Cloud with its date, result and details.', draft.cloudHistory, (v) => (draft!.cloudHistory = v))}
{@render toggle('Clear the scan history on exit', 'Off by default. Quarantined files stay in quarantine.', draft.privacyClearScansOnExit, (v) => (draft!.privacyClearScansOnExit = v))}

{@render group('What the app connects to by itself')}
<p class="text-[11.5px] text-muted mb-1">{t('Multron Download Manager has no advertising and sends no usage statistics. Apart from your downloads and the features you turn on, it makes these connections:')}</p>
{@render toggle('Look for new versions automatically', 'On by default. Asks GitHub when the app starts and every 6 hours. When this is off, only Check now looks for a new version.', draft.checkUpdatesOnStartup, (v) => (draft!.checkUpdatesOnStartup = v))}
{@render toggle('Show pictures from websites', 'On by default. Previews of videos, web pages and podcasts are loaded from their site when you see them. The app loads them the same way as your downloads, also through your proxy or Tor.', draft.webPictures, (v) => (draft!.webPictures = v))}
{@render toggle('Update yt-dlp, FFmpeg and Deno automatically', 'On by default. Asks their download pages on GitHub and evermeet.cx for new versions. Videos may stop working when yt-dlp gets old.', draft.ytdlpAutoUpdate || draft.ffmpegAutoUpdate || draft.denoAutoUpdate, (v) => (draft!.ytdlpAutoUpdate = draft!.ffmpegAutoUpdate = draft!.denoAutoUpdate = v))}
{@render toggle('Show the country and ping of servers and trackers', 'On by default. The country is looked up on this computer in a list from DB-IP.com (about 4 MB) that is downloaded once a month, so addresses are not sent anywhere. Not used through a proxy or Tor.', draft.showServerInfo, (v) => (draft!.showServerInfo = v))}
<p class="text-[11.5px] text-muted mt-1">{t('Multron Cloud and VirusTotal are only contacted after you turn them on. Torrents connect to trackers, DHT and other people.')}</p>

{@render group('Tor')}
<div class="rounded-[12px] border border-[#7d4cdb]/40 bg-[#7d4cdb]/10 p-3.5 mb-2 text-[11.5px] text-muted leading-relaxed space-y-1.5">
  <p>{t('Tor sends downloads through three relays around the world, so the site you download from sees a Tor address instead of yours, and your internet provider only sees that you use Tor, not what you download.')}</p>
  <p>{t('Tor is slower than a direct connection, and some sites block it. Multron Download Manager does not include Tor: start Tor Browser or the Tor service, then turn this on.')}</p>
</div>
{@render toggle('Download through Tor', 'Off by default. Links and videos are downloaded through Tor, including the name lookups, so nothing leaks around it. If Tor is not running, downloads stop instead of going out directly.', draft.torEnabled, (v) => (draft!.torEnabled = v))}
<div class="flex gap-2 max-w-[560px] mt-1">
  <input class="field mono flex-1 min-w-0" bind:value={draft.torProxy} placeholder="socks5h://127.0.0.1:9050" spellcheck="false" />
  <button class="btn" type="button" disabled={own.torState.busy} onclick={detectTor}>{t('Find Tor')}</button>
  <button class="btn" type="button" disabled={own.torState.busy} onclick={testTor}>{t('Test')}</button>
</div>
{#if own.torState.text}
  <p class="text-[11.5px] mt-1.5 {own.torState.tone === 'ok' ? 'text-ok' : own.torState.tone === 'bad' ? 'text-bad' : 'text-muted'}">{own.torState.text}</p>
{/if}
{@render toggle('Block torrents while Tor is on', 'On by default and recommended. BitTorrent connects to other people directly and over UDP, which Tor cannot carry, so torrents would reveal your real address even with Tor on. The Tor Project asks people not to use BitTorrent over Tor.', draft.torBlockTorrents, (v) => (draft!.torBlockTorrents = v))}

{@render group('Delete traces now')}
<div class="rounded-[12px] border border-line bg-panel p-3.5" data-traces>
  <div class="grid grid-cols-[repeat(auto-fit,minmax(230px,1fr))] gap-x-4 gap-y-2">
    {#each TRACES as x (x.id)}
      <label class="flex items-start gap-2 text-[12px] cursor-pointer"><input type="checkbox" class="mt-[1px]" data-trace={x.id} bind:checked={own.traces[x.id]} />{t(x.label)}</label>
    {/each}
  </div>
  <button class="btn mt-3" data-clear-traces disabled={own.clearing || !TRACES.some((x) => own.traces[x.id])} onclick={clearTraces}><Icon name="trash" size={13} />{t('Delete the selected traces…')}</button>
</div>
