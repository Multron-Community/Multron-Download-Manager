<script lang="ts">
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page } from '../../lib/settings-page.svelte';

  const draft = $derived(page.draft!);

  function addFileRule() {
    if (!draft) return;
    draft.fileRules = [...draft.fileRules, { enabled: true, field: 'ext', pattern: '', action: 'move', target: '', appliesTo: app.inTorrents ? 'torrents' : 'downloads' }];
  }

  function moveRule(i: number, by: number) {
    if (!draft) return;
    const j = i + by;
    if (j < 0 || j >= draft.fileRules.length) return;
    const list = [...draft.fileRules];
    [list[i], list[j]] = [list[j], list[i]];
    draft.fileRules = list;
  }

  async function browseRule(i: number) {
    const r = await openDialog({ directory: true, defaultPath: draft?.fileRules[i]?.target || draft?.downloadDir || undefined });
    if (typeof r === 'string' && draft) draft.fileRules[i].target = r;
  }
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-2">{t('When a download finishes, the first matching rule renames it or moves it to another folder. Rules are checked from top to bottom. Torrents are left alone so they can keep seeding.')}</p>
<p class="text-[11.5px] text-muted leading-relaxed mb-2">{t('A rule can also be for torrents: a new torrent whose main file matches goes straight into the rule’s folder, so it can seed from there. You can give torrents and normal downloads different folders for the same file type.')}</p>
{#each draft.fileRules as r, i (i)}
  <div class="rounded-[10px] border border-line p-3 mb-2 space-y-2 {r.enabled ? '' : 'opacity-60'}">
    <div class="flex items-center gap-2 flex-wrap">
      <input aria-label={t('Enabled')} type="checkbox" bind:checked={r.enabled} />
      <select aria-label={t('Category')} class="field !h-[30px] !w-auto !text-[12px]" data-rule-applies value={r.appliesTo ?? 'downloads'} onchange={(e) => (r.appliesTo = e.currentTarget.value as 'downloads' | 'torrents' | 'all')}>
        <option value="downloads">{t('Normal downloads')}</option>
        <option value="torrents">{t('Torrents')}</option>
        <option value="all">{t('Downloads and torrents')}</option>
      </select>
      <span class="text-[12px] text-muted">{t('When')}</span>
      <select aria-label={t('When')} class="field !h-[30px] !w-auto !text-[12px]" bind:value={r.field}>
        <option value="ext">{t('the file type is')}</option>
        <option value="host">{t('the site is')}</option>
        <option value="name">{t('the name contains')}</option>
      </select>
      <input class="field !h-[30px] flex-1 min-w-[140px] mono text-[12px]" bind:value={r.pattern} placeholder={r.field === 'ext' ? 'pdf epub' : r.field === 'host' ? 'files.example.com' : '*S01E??*'} />
      <div class="flex items-center gap-1 ms-auto flex-shrink-0">
        <button class="icon-btn" title={t('Move up')} disabled={i === 0} onclick={() => moveRule(i, -1)}><Icon name="chevronUp" size={12} /></button>
        <button class="icon-btn" title={t('Move down')} disabled={i === draft.fileRules.length - 1} onclick={() => moveRule(i, 1)}><Icon name="chevronDown" size={12} /></button>
        <button class="icon-btn hover:!text-bad" title={t('Remove')} onclick={() => (draft!.fileRules = draft!.fileRules.filter((_, j) => j !== i))}><Icon name="trash" size={12} /></button>
      </div>
    </div>
    <div class="flex items-center gap-2 flex-wrap ps-[26px]">
      <select aria-label={t('Type')} class="field !h-[30px] !w-auto !text-[12px]" bind:value={r.action}>
        <option value="move">{t('move it to')}</option>
        {#if r.appliesTo !== 'torrents'}<option value="rename">{t('rename it to')}</option>{/if}
      </select>
      <input class="field !h-[30px] flex-1 min-w-[180px] {r.action === 'rename' ? 'mono' : ''} text-[12px]" bind:value={r.target} placeholder={r.action === 'rename' ? '{date} {name}' : t('Choose a folder')} />
      {#if r.action === 'move'}<button aria-label={t('Browse')} class="btn !h-[30px]" onclick={() => browseRule(i)}><Icon name="folder" size={12} /></button>{/if}
    </div>
  </div>
{:else}
  <p class="py-3 text-[12px] text-muted">{t('No rules yet.')}</p>
{/each}
<button class="btn mt-1" onclick={addFileRule}><Icon name="plus" size={12} />{t('Add rule')}</button>
<p class="text-[11px] text-muted mt-3 leading-relaxed">{t('In the name contains field, * stands for any text and ? for one character. In new names you can use {name}, {ext}, {date}, {host} and {category}; the extension is kept when {ext} is not used.')}</p>
