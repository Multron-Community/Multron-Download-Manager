<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, remember, browseInto } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('rss', () => ({
    newFeed: ''
  }));

  function addFeed() {
    const url = own.newFeed.trim();
    if (!draft || !/^https?:\/\//i.test(url) || draft.rssFeeds.some((f) => f.url === url)) return;
    draft.rssFeeds = [...draft.rssFeeds, { url, name: '', enabled: true }];
    own.newFeed = '';
  }

  function addRule() {
    if (!draft) return;
    draft.rssRules = [
      ...draft.rssRules,
      { name: t('New rule'), enabled: true, mustContain: '', mustNotContain: '', useRegex: false, feeds: [], saveDir: '', startPaused: false }
    ];
  }

  function toggleRuleFeed(i: number, url: string) {
    if (!draft) return;
    const rule = draft.rssRules[i];
    const all = draft.rssFeeds.map((f) => f.url);
    const current = rule.feeds.length ? rule.feeds : all;
    const next = current.includes(url) ? current.filter((f) => f !== url) : [...current, url];
    rule.feeds = next.length === all.length ? [] : next;
  }
</script>

{@render toggle('Check RSS feeds automatically', 'New items that match a rule are downloaded on their own.', draft.rssEnabled, (v) => (draft!.rssEnabled = v))}
{@render row('Check every (minutes)')}
<input aria-label={t('Check every (minutes)')} type="number" min="5" max="1440" class="field !w-[120px] mt-1" bind:value={draft.rssInterval} />
{@render group('Feeds')}
{#each draft.rssFeeds as feed, i (i)}
  <div class="flex items-center gap-2 py-1">
    <input aria-label={t('Enabled')} type="checkbox" bind:checked={feed.enabled} />
    <input class="field !h-[28px] !w-[200px]" placeholder={t('Name')} bind:value={feed.name} />
    <span class="mono text-[11px] text-muted truncate flex-1" title={feed.url}>{feed.url}</span>
    <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => (draft!.rssFeeds = draft!.rssFeeds.filter((_, j) => j !== i))}><Icon name="trash" size={13} /></button>
  </div>
{:else}
  <p class="text-[12px] text-muted py-1">{t('No feeds yet.')}</p>
{/each}
<div class="flex gap-2 mt-2">
  <input class="field" placeholder="https://…/rss" bind:value={own.newFeed} onkeydown={(e) => e.key === 'Enter' && addFeed()} />
  <button class="btn" onclick={addFeed}><Icon name="plus" size={12} />{t('Add feed')}</button>
</div>
{@render group('Download rules')}
<p class="text-[11px] text-muted mb-2">{t('Words must all appear in the title; “|” separates alternatives (e.g. “1080p linux|ubuntu”). Turn on regex for regular expressions.')}</p>
{#each draft.rssRules as rule, i}
  <div class="rounded-[10px] border border-line bg-panel p-3 mb-2 space-y-2">
    <div class="flex items-center gap-2">
      <input aria-label={t('Enabled')} type="checkbox" class="toggle" bind:checked={rule.enabled} />
      <input aria-label={t('Name')} class="field !h-[28px] flex-1" bind:value={rule.name} />
      <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => (draft!.rssRules = draft!.rssRules.filter((_, j) => j !== i))}><Icon name="trash" size={13} /></button>
    </div>
    <div class="grid grid-cols-2 gap-2">
      <label class="flex flex-col gap-1"><span class="label">{t('Must contain')}</span><input class="field !h-[28px]" bind:value={rule.mustContain} /></label>
      <label class="flex flex-col gap-1"><span class="label">{t('Must not contain')}</span><input class="field !h-[28px]" bind:value={rule.mustNotContain} /></label>
    </div>
    <div class="flex items-center gap-4 text-[12px] flex-wrap">
      <label class="flex items-center gap-1.5"><input type="checkbox" bind:checked={rule.useRegex} />{t('Regular expressions')}</label>
      <label class="flex items-center gap-1.5"><input type="checkbox" bind:checked={rule.startPaused} />{t('Add paused')}</label>
    </div>
    {#if draft.rssFeeds.length}
      <div class="flex items-center gap-2 flex-wrap text-[11.5px]">
        <span class="label">{t('Feeds')}:</span>
        {#each draft.rssFeeds as feed}
          <label class="flex items-center gap-1"><input type="checkbox" checked={rule.feeds.length === 0 || rule.feeds.includes(feed.url)} onchange={() => toggleRuleFeed(i, feed.url)} />{feed.name || feed.url}</label>
        {/each}
      </div>
    {/if}
    <div class="flex gap-2">
      <input class="field !h-[28px]" placeholder={t('Save to (default folder when empty)')} bind:value={rule.saveDir} />
      <button aria-label={t('Browse')} class="btn !h-[28px]" onclick={() => browseInto((p) => (rule.saveDir = p), rule.saveDir)}><Icon name="folderOpen" size={12} /></button>
    </div>
  </div>
{/each}
<button class="btn" onclick={addRule}><Icon name="plus" size={12} />{t('Add rule')}</button>
