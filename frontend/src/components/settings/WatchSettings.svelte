<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { page, browseInto } from '../../lib/settings-page.svelte';
  import { toggle } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render toggle('Delete .torrent files from the folder after adding', 'Instead of renaming them to .torrent.added. A copy is kept by Multron Download Manager.', draft.torrentDeleteWatched, (v) => (draft!.torrentDeleteWatched = v))}
{@render toggle('Add .torrent files from a folder automatically', 'Every .torrent file saved into the folder is added and renamed to .torrent.added.', draft.watchFolderEnabled, (v) => (draft!.watchFolderEnabled = v))}
<div class="flex gap-2 mt-1 {draft.watchFolderEnabled ? '' : 'opacity-45 pointer-events-none'}">
  <input aria-label={t('Folder')} class="field" bind:value={draft.watchFolder} />
  <button class="btn" onclick={() => browseInto((p) => (draft!.watchFolder = p), draft!.watchFolder)}><Icon name="folderOpen" size={13} />{t('Browse')}</button>
</div>
