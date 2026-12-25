<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { errorText } from '../../lib/api';
  import { t, LANGUAGES, reloadLanguages, openLanguageFolder } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render row('App language', 'By default Multron Download Manager uses your Windows, macOS or Linux language. Pick a language here to change it.')}
<div class="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-1.5 mt-2">
  {#each [{ code: 'auto', name: t('System language') }, ...LANGUAGES] as l (l.code)}
    <button
      type="button"
      class="min-h-[42px] py-1 px-3 rounded-[8px] border text-[12.5px] flex items-center gap-2 cursor-pointer transition-colors text-start {draft.language === l.code ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}"
      onclick={() => (draft!.language = l.code)}
    >
      <span class="w-[14px] h-[14px] rounded-full border flex-shrink-0 flex items-center justify-center {draft.language === l.code ? 'border-accent' : 'border-line'}">
        {#if draft.language === l.code}<span class="w-[6px] h-[6px] rounded-full bg-accent"></span>{/if}
      </span>
      <span class="flex flex-col min-w-0 leading-tight [overflow-wrap:anywhere]">
        <span>{l.name}</span>
        {#if 'english' in l && l.english && l.english !== l.name}<span class="text-[11px] text-dim">{l.english}</span>{/if}
      </span>
    </button>
  {/each}
</div>
{@render group('Language files')}
<p class="text-[12px] text-muted leading-relaxed">{t('Every language is a separate .ini file in the lang folder where Multron Download Manager is installed. To add a language, copy en.ini, name the copy after the language code (for example pl.ini) and translate the text after each “=”. Press Reload to use new or changed files.')}</p>
<div class="flex gap-2 mt-2">
  <button type="button" class="btn" onclick={async () => { try { await openLanguageFolder(); } catch (e) { app.toast('error', errorText(e)); } }}><Icon name="folder" size={13} />{t('Open language folder')}</button>
  <button type="button" class="btn" onclick={async () => { await reloadLanguages(); app.toast('success', t('{count} languages loaded', { count: LANGUAGES.length })); }}><Icon name="refresh" size={13} />{t('Reload')}</button>
</div>
{@render group('Browser extension')}
<p class="text-[12px] text-muted leading-relaxed">{t('The browser extension uses the same language as the app. After you save, it switches the next time it connects, within a few seconds. Open its menu again to see the change.')}</p>
{@render group('Category folders')}
<p class="text-[12px] text-muted leading-relaxed">{t('The Video, Music, Documents and other category folders are named in the app language. When you change the language, Multron Download Manager offers to rename the folders it created.')}</p>
