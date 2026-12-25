<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, sep, browseInto } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{#if draft}
  {@render row('Save torrents to', 'Torrents have their own folder, separate from normal downloads. Empty = a Torrents folder inside the default download folder.')}
  <div class="flex gap-2 mt-1 max-w-[560px]">
    <input class="field flex-1 min-w-0" data-torrent-dir bind:value={draft.torrentDir} placeholder={`${draft.downloadDir}${sep}Torrents`} />
    <button type="button" class="btn" onclick={() => browseInto((p) => (draft!.torrentDir = p), draft?.torrentDir || draft?.downloadDir)}><Icon name="folder" size={13} />{t('Browse')}</button>
    {#if draft.torrentDir}<button type="button" class="btn" aria-label={t('Reset')} onclick={() => (draft!.torrentDir = '')}><Icon name="x" size={12} /></button>{/if}
  </div>
  {@render row('Copy .torrent files to', 'Empty = off. A copy of the .torrent file of every torrent you add is kept in this folder, also for magnet links once their file list arrives.')}
  <div class="flex gap-2 mt-1 max-w-[560px]">
    <input aria-label={t('Copy .torrent files to')} class="field flex-1 min-w-0" data-torrent-copy-dir bind:value={draft.torrentCopyDir} />
    <button type="button" class="btn" onclick={() => browseInto((p) => (draft!.torrentCopyDir = p), draft?.torrentCopyDir || draft?.downloadDir)}><Icon name="folder" size={13} />{t('Browse')}</button>
    {#if draft.torrentCopyDir}<button type="button" class="btn" aria-label={t('Reset')} onclick={() => (draft!.torrentCopyDir = '')}><Icon name="x" size={12} /></button>{/if}
  </div>
  {@render row('Copy .torrent files of finished torrents to')}
  <div class="flex gap-2 mt-1 max-w-[560px]">
    <input aria-label={t('Copy .torrent files of finished torrents to')} class="field flex-1 min-w-0" data-torrent-finished-copy bind:value={draft.torrentFinishedCopyDir} />
    <button type="button" class="btn" onclick={() => browseInto((p) => (draft!.torrentFinishedCopyDir = p), draft?.torrentFinishedCopyDir || draft?.downloadDir)}><Icon name="folder" size={13} />{t('Browse')}</button>
    {#if draft.torrentFinishedCopyDir}<button type="button" class="btn" aria-label={t('Reset')} onclick={() => (draft!.torrentFinishedCopyDir = '')}><Icon name="x" size={12} /></button>{/if}
  </div>
  {@render row('Keep unfinished torrents in', 'Empty = off. A new torrent downloads into this folder and moves to its own folder when it finishes, before the program you set to run on finish starts.')}
  <div class="flex gap-2 mt-1 max-w-[560px]">
    <input aria-label={t('Keep unfinished torrents in')} class="field flex-1 min-w-0" data-torrent-incomplete-dir bind:value={draft.torrentIncompleteDir} />
    <button type="button" class="btn" onclick={() => browseInto((p) => (draft!.torrentIncompleteDir = p), draft?.torrentIncompleteDir || draft?.downloadDir)}><Icon name="folder" size={13} />{t('Browse')}</button>
    {#if draft.torrentIncompleteDir}<button type="button" class="btn" aria-label={t('Reset')} onclick={() => (draft!.torrentIncompleteDir = '')}><Icon name="x" size={12} /></button>{/if}
  </div>
  {@render row('Content layout', 'Whether a new torrent gets a folder of its own. Original keeps the layout of the torrent: one folder for torrents with several files.')}
  <select aria-label={t('Content layout')} class="field !w-auto min-w-[260px] max-w-full mt-1" data-torrent-layout bind:value={draft.torrentContentLayout}>
    <option value="original">{t('Original')}</option>
    <option value="subfolder">{t('Always create a folder')}</option>
    <option value="nosubfolder">{t('Never create a folder')}</option>
  </select>
  {@render toggle('Automatic torrent management', 'Off by default. When on, a torrent’s folder follows its category: changing the category moves the files to that category’s folder. You can turn it on or off for each torrent from its right-click menu.', draft.torrentAutoManage, (v) => (draft!.torrentAutoManage = v))}
  {@render row('Stop a new torrent', 'qBittorrent calls this the stop condition. A stopped torrent waits in the list until you start it.')}
  <select aria-label={t('Stop a new torrent')} class="field !w-auto min-w-[260px] max-w-full mt-1" data-stop-condition bind:value={draft.torrentStopCondition}>
    <option value="none">{t('Never')}</option>
    <option value="metadata">{t('When its file list arrives')}</option>
    <option value="checked">{t('When its files are checked')}</option>
  </select>
  {@render toggle('Add .!mdm to unfinished files', 'Unfinished files end in .!mdm, so other programs do not open them by mistake. The extension is removed when the torrent finishes.', draft.torrentPartExtension, (v) => (draft!.torrentPartExtension = v))}
  {@render toggle('Check the files again when a torrent finishes', 'Everything is read from the disk once more and compared before the torrent counts as finished.', draft.torrentRecheckDone, (v) => (draft!.torrentRecheckDone = v))}
  {@render toggle('Reserve disk space for torrent files', 'The full size of each file is reserved when it starts downloading, so the disk cannot fill up halfway and the files are less fragmented. Uses the space at once.', draft.torrentPreallocate, (v) => (draft!.torrentPreallocate = v))}
{/if}
