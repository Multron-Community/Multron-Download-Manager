<script lang="ts">
  import { unique } from '../../lib/patch';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import type { SiteRule } from '../../types';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('siterules', () => ({
    ruleTest: null as { index: number; url: string; busy: boolean; result: string[] | null; error: string | null } | null
  }));

  const blankRule = (): SiteRule => ({ enabled: true, name: '', host: '', pattern: '', onlyRule: true, follow: false, onAdd: false });

  async function testRule(i: number) {
    if (!draft || !own.ruleTest) return;
    own.ruleTest = { ...own.ruleTest, busy: true, result: null, error: null };
    try {
      const scan = await api.siteRuleTest(draft.siteRules[i], own.ruleTest.url);
      own.ruleTest = { ...own.ruleTest, busy: false, result: scan.isFile ? [own.ruleTest.url] : scan.links.map((l) => l.url) };
    } catch (e) {
      own.ruleTest = { ...own.ruleTest, busy: false, error: errorText(e) };
    }
  }

  async function copyRules() {
    if (!draft) return;
    await app.copy(JSON.stringify({ multronSiteRules: 1, rules: draft.siteRules }, null, 2), 'Copied to the clipboard');
  }

  async function pasteRules() {
    if (!draft) return;
    try {
      const data = JSON.parse(await navigator.clipboard.readText());
      const list: unknown[] = Array.isArray(data) ? data : Array.isArray(data?.rules) ? data.rules : [data];
      const rules = list
        .filter((r): r is Record<string, unknown> => !!r && typeof r === 'object' && typeof (r as Record<string, unknown>).host === 'string' && typeof (r as Record<string, unknown>).pattern === 'string')
        .map((r) => ({ ...blankRule(), name: String(r.name ?? ''), host: String(r.host), pattern: String(r.pattern), onlyRule: r.onlyRule !== false, follow: r.follow === true, onAdd: r.onAdd === true }));
      if (!rules.length) throw new Error('none');
      draft.siteRules = [...draft.siteRules, ...rules];
      app.toast('success', t('{count} rules added', { count: rules.length }));
    } catch {
      app.toast('error', t('The clipboard has no site rules. Copy rules shared as JSON first.'));
    }
  }
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-3">{t('Teach Multron Download Manager how to find the download links on a website. A rule matches a site and picks links from its pages with a pattern (a regular expression; the first group in brackets is the link). LinkGrabber uses the rule when it scans a page of that site, and the rule can also turn a page link you add into its real download link. Rules only read pages; they cannot run code.')}</p>
<div class="flex items-center gap-2 mb-3 flex-wrap">
  <button class="btn btn-accent" onclick={() => (draft!.siteRules = [...draft!.siteRules, blankRule()])}><Icon name="plus" size={12} />{t('Add a rule')}</button>
  <button class="btn" disabled={!draft.siteRules.length} onclick={copyRules}><Icon name="code" size={12} />{t('Copy rules')}</button>
  <button class="btn" onclick={pasteRules}><Icon name="down" size={12} />{t('Paste rules')}</button>
</div>
<div class="space-y-3 max-w-[760px]">
  {#each draft.siteRules as r, i (i)}
    <div class="rounded-[12px] border border-line p-3.5 space-y-2.5 {r.enabled ? '' : 'opacity-60'}">
      <div class="flex items-center gap-2">
        <input type="checkbox" class="toggle" title={t('Use this rule')} bind:checked={r.enabled} />
        <input class="field !h-[30px] flex-1 min-w-0 text-[12.5px] font-medium" placeholder={t('Rule name, for example My file host')} bind:value={r.name} />
        <button class="icon-btn" title={t('Move up')} disabled={i === 0} onclick={() => { const l = [...draft!.siteRules]; [l[i - 1], l[i]] = [l[i], l[i - 1]]; draft!.siteRules = l; }}><Icon name="chevronUp" size={12} /></button>
        <button class="icon-btn" title={t('Move down')} disabled={i === draft.siteRules.length - 1} onclick={() => { const l = [...draft!.siteRules]; [l[i + 1], l[i]] = [l[i], l[i + 1]]; draft!.siteRules = l; }}><Icon name="chevronDown" size={12} /></button>
        <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => { draft!.siteRules = draft!.siteRules.filter((_, j) => j !== i); own.ruleTest = null; }}><Icon name="trash" size={12} /></button>
      </div>
      <div class="grid grid-cols-[110px_minmax(0,1fr)] gap-x-3 gap-y-2 items-center text-[12px]">
        <span class="text-muted">{t('Site')}</span>
        <input class="field !h-[30px] mono text-[12px]" placeholder="files.example.com" bind:value={r.host} />
        <span class="text-muted">{t('Link pattern')}</span>
        <input class="field !h-[30px] mono text-[12px]" placeholder={'href="(https://cdn\.example\.com/[^"]+)"'} bind:value={r.pattern} />
      </div>
      <div class="flex flex-wrap gap-x-5 gap-y-1.5 ps-[122px] max-[860px]:ps-0 text-[12px] text-muted">
        <label class="flex items-center gap-1.5 cursor-pointer" title={t('Off: the links the rule finds are added to everything LinkGrabber finds on the page.')}><input type="checkbox" bind:checked={r.onlyRule} />{t('Only the links the rule finds')}</label>
        <label class="flex items-center gap-1.5 cursor-pointer" title={t('Opens each link the rule finds (up to 20) and uses the pattern again there. For sites with a download page in between.')}><input type="checkbox" bind:checked={r.follow} />{t('Follow the found links one step')}</label>
        <label class="flex items-center gap-1.5 cursor-pointer" title={t('When you add a page link of this site as a download, the first link the rule finds is downloaded instead.')}><input type="checkbox" bind:checked={r.onAdd} />{t('Use when adding a download')}</label>
      </div>
      <div class="ps-[122px] max-[860px]:ps-0">
        {#if own.ruleTest?.index === i}
          <div class="flex gap-2">
            <input class="field !h-[30px] flex-1 min-w-0 text-[12px]" placeholder={t('A page address of this site to test the rule on')} bind:value={own.ruleTest.url} onkeydown={(e) => e.key === 'Enter' && testRule(i)} />
            <button class="btn !h-[30px]" disabled={!own.ruleTest.url.trim() || own.ruleTest.busy || !r.pattern.trim()} onclick={() => testRule(i)}><Icon name={own.ruleTest.busy ? 'refresh' : 'play'} size={12} class={own.ruleTest.busy ? 'animate-spin' : ''} />{t('Test')}</button>
            <button class="icon-btn" aria-label={t('Close')} onclick={() => (own.ruleTest = null)}><Icon name="x" size={12} /></button>
          </div>
          {#if own.ruleTest.error}<p class="text-[11.5px] text-bad mt-1.5">{own.ruleTest.error}</p>{/if}
          {#if own.ruleTest.result}
            <div class="mt-1.5 rounded-[8px] border border-line max-h-[160px] overflow-y-auto">
              <div class="px-2.5 py-1 text-[11px] text-dim border-b border-line/60">{t('{count} links found', { count: own.ruleTest.result.length })}</div>
              {#each unique(own.ruleTest.result).slice(0, 200) as u (u)}<div class="px-2.5 py-1 text-[11px] mono truncate" title={u}>{u}</div>{/each}
            </div>
          {/if}
        {:else}
          <button class="text-[11.5px] text-accent hover:underline" onclick={() => (own.ruleTest = { index: i, url: r.host ? `https://${r.host}/` : '', busy: false, result: null, error: null })}>{t('Test the rule on a page…')}</button>
        {/if}
      </div>
    </div>
  {:else}
    <p class="text-[12px] text-muted">{t('No site rules yet. Most sites work without one; add a rule for a site whose files LinkGrabber does not find.')}</p>
  {/each}
</div>
