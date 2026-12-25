<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, remember, cleanHost } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('connection', () => ({
    newException: { host: '', connections: 16 }
  }));

  function addException() {
    const host = cleanHost(own.newException.host);
    if (!draft || !host) return;
    const connections = Math.min(100, Math.max(1, Math.round(Number(own.newException.connections) || 8)));
    draft.serverExceptions = [...draft.serverExceptions.filter((e) => cleanHost(e.host) !== host), { host, connections, enabled: true }];
    own.newException = { host: '', connections: 16 };
  }
</script>

{@render row('Connections per download', 'Each download is split into this many parallel connections (default 8). Idle connections take over the slowest ranges so the line stays saturated until the end. You can also change it per download while it runs.')}
<div class="flex items-center gap-3 mt-2">
  <input aria-label={t('Connections per download')} type="range" min="1" max="100" bind:value={draft.threads} class="w-[300px] accent-[var(--color-accent-strong)]" />
  <input aria-label={t('Connections per download')} type="number" min="1" max="100" class="field !w-[80px]" bind:value={draft.threads} />
</div>
{@render toggle('Reconnect slow connections', 'On by default. A connection that stays far slower than the others of the same download is closed and opened again, often to a faster server of the site. Not used while a speed limit is on.', draft.replaceSlowConnections, (v) => (draft!.replaceSlowConnections = v))}
{@render toggle('Use every server of a site', 'On by default. Many download sites answer from several servers. The connections of a download are spread over all of them instead of all going to the first one, which is faster when one server is busy. Not used with the Tor proxy.', draft.spreadConnections, (v) => (draft!.spreadConnections = v))}
{@render toggle('Show the country and ping of servers and trackers', 'On by default. The country is looked up on this computer in a list from DB-IP.com (about 4 MB) that is downloaded once a month, so addresses are not sent anywhere. Not used through a proxy or Tor.', draft.showServerInfo !== false, (v) => (draft!.showServerInfo = v))}
{@render toggle('Add connections automatically', 'On by default. Adds more connections, up to 64, as long as each step makes the download clearly faster. Uses fewer if the site refuses them.', draft.autoConnections, (v) => (draft!.autoConnections = v))}
{#if draft.autoConnections}
  <div class={Number(draft.threads) >= 16 ? 'opacity-45' : ''}>
    {@render toggle('Start big files with 16 connections', 'On by default. Files at least as big as the size below start with 16 connections instead of the number above, so they reach full speed sooner. Only when the number above is lower than 16, the server allows resuming and no speed limit, site limit or server exception applies.', draft.fastStartBigFiles, (v) => (draft!.fastStartBigFiles = v))}
    {#if draft.fastStartBigFiles}
      {@render row('Big files from (MB)', 'Default 32 MB.')}
      <input aria-label={t('Big files from (MB)')} type="number" min="1" max="102400" class="field !w-[120px] mt-1" bind:value={draft.fastStartMinMb} />
    {/if}
  </div>
  {#if Number(draft.threads) >= 16}
    <p class="text-[11px] text-muted ps-[42px]">{t('Your number of connections is already 16 or more, so big files start with that number.')}</p>
  {/if}
{/if}
{@render group('Server exceptions')}
<p class="text-[11.5px] text-muted leading-relaxed mb-2">{t('Downloads from these servers always use their own number of connections instead of the one above: more for a fast mirror, fewer for a host that allows only a few. Subdomains are included.')}</p>
{#each draft.serverExceptions as e, i (i)}
  <div class="grid grid-cols-[22px_minmax(0,1fr)_150px_auto] gap-2 items-center py-1.5 border-b border-line/40">
    <input aria-label={t('Enabled')} type="checkbox" bind:checked={e.enabled} />
    <input aria-label={t('Server')} class="field !h-[30px] mono text-[12px]" bind:value={e.host} />
    <label class="flex items-center gap-1.5 text-[11px] text-muted"><input type="number" min="1" max="100" class="field !h-[30px] !w-[70px] text-[12px]" bind:value={e.connections} />{t('connections')}</label>
    <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => (draft!.serverExceptions = draft!.serverExceptions.filter((_, j) => j !== i))}><Icon name="trash" size={12} /></button>
  </div>
{:else}
  <p class="py-2 text-[12px] text-muted">{t('No server exceptions yet.')}</p>
{/each}
<div class="flex flex-wrap gap-2 items-center mt-2">
  <input class="field !h-[30px] mono text-[12px] flex-1 min-w-[min(350px,100%)]" placeholder={t('Server, for example mirror.example.com')} bind:value={own.newException.host} onkeydown={(e) => e.key === 'Enter' && addException()} />
  <label class="flex items-center gap-1.5 text-[11px] text-muted"><input type="number" min="1" max="100" class="field !h-[30px] !w-[70px] text-[12px]" bind:value={own.newException.connections} />{t('connections')}</label>
  <button class="btn !h-[30px]" disabled={!own.newException.host.trim()} onclick={addException}><Icon name="plus" size={12} />{t('Add server')}</button>
</div>
{@render group('Queue')}
{@render toggle(t('Sequential download (one at a time)'), t('Direct and media downloads start one after another in queue order. Reorder them with the arrows on queued downloads. Same as the “One at a time” button at the top.'), draft.sequential, (v) => (draft!.sequential = v))}
{@render row('Simultaneous downloads', 'How many direct/media downloads run at once; the rest wait in the queue. Torrents are not limited.')}
<input aria-label={t('Simultaneous downloads')} type="number" min="1" max="32" class="field !w-[100px] mt-1" bind:value={draft.maxConcurrent} />
{@render toggle('Put new downloads at the top of the queue', 'Off by default. A new download or torrent starts before the ones that are already waiting.', draft.queueNewFirst, (v) => (draft!.queueNewFirst = v))}
{@render toggle('Don’t make small files wait', 'On by default. Files under 10 MB start at once even when all download slots are busy. Up to 4 such files can run on top of the limit above.', draft.quickSmallFiles, (v) => (draft!.quickSmallFiles = v))}
{@render row('Retries per connection')}
<input aria-label={t('Retries per connection')} type="number" min="0" max="50" class="field !w-[100px] mt-1" bind:value={draft.retries} />
{@render group('Failed downloads')}
{@render row('Try failed downloads again automatically', 'Failed downloads are started again after the waiting time, as often as set. Downloads that failed for a reason a retry cannot fix (not found, login, CAPTCHA, SHA-256, threat) are left alone. 0 minutes = off.')}
<div class="flex items-center gap-3 mt-1 flex-wrap">
  <label class="flex items-center gap-2 text-[12px]"><span class="text-muted">{t('Wait (minutes)')}</span><input type="number" min="0" max="1440" class="field !w-[90px]" bind:value={draft.autoRetryMinutes} /></label>
  <label class="flex items-center gap-2 text-[12px] {draft.autoRetryMinutes ? '' : 'opacity-45 pointer-events-none'}"><span class="text-muted">{t('At most (times)')}</span><input type="number" min="1" max="50" class="field !w-[80px]" bind:value={draft.autoRetryMax} /></label>
</div>
{@render toggle('Ask for a new link when the old one no longer works', 'On by default. When a link has expired or the file is gone, a window opens where you can enter the new link.', draft.askNewLink, (v) => (draft!.askNewLink = v))}
{@render group('Disk space')}
{@render row('Pause downloads when free space drops below (GB)', 'Default 1 GB. Running downloads are paused before the drive fills up, and you get a warning. 0 = off.')}
<input aria-label={t('Pause downloads when free space drops below (GB)')} type="number" min="0" max="10000" class="field !w-[100px] mt-1" bind:value={draft.minFreeGb} />
{@render row('User-Agent', 'Sent with direct downloads unless the browser extension provides its own.')}
<input aria-label={t('User-Agent')} class="field mono mt-1" bind:value={draft.userAgent} />
