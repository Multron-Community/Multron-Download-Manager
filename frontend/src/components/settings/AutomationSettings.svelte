<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, row } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render toggle('Open the folder when a download finishes', 'Shows the finished file in its folder. When many downloads finish together, each folder opens only once a minute.', draft.openFolderWhenDone, (v) => (draft!.openFolderWhenDone = v))}
{@render row('Remove finished downloads from the list after (days)', 'Keeps the list short. Only the entries are removed, the files stay. Seeding torrents are kept. 0 = never.')}
<input aria-label={t('Remove finished downloads from the list after (days)')} type="number" min="0" max="3650" class="field !w-[100px] mt-1 mb-2" bind:value={draft.autoClearDays} />
{@render row('Run a program when a download is added', 'The same placeholders as below. It starts as soon as the download is in the list, before the file exists.')}
<input aria-label={t('Run a program when a download is added')} class="field mono mt-1 mb-2" data-on-add bind:value={draft.onAddCommand} />
{@render row('Run a program when a download finishes', 'Placeholders: {file}, {dir}, {name}, {url}. Example: an antivirus scan or a script that moves the file.')}
<input class="field mono mt-1" placeholder={'"C:\\Tools\\scan.exe" {file}'} bind:value={draft.onCompleteCommand} />
{@render row('When all downloads have finished')}
<select aria-label={t('When all downloads have finished')} class="field !w-auto min-w-[260px] max-w-full mt-1" bind:value={draft.whenDone}>
  <option value="nothing">{t('Do nothing')}</option>
  <option value="sleep">{t('Put the computer to sleep')}</option>
  <option value="shutdown">{t('Shut down the computer')}</option>
  <option value="quit">{t('Quit Multron Download Manager')}</option>
</select>
<p class="text-[11px] text-muted mt-2">{app.platform === 'windows' ? t('Runs once, then switches back to “Do nothing”. Windows waits 60 seconds before shutting down (cancel with “shutdown /a”). Seeding torrents do not count as downloads.') : t('Runs once, then switches back to “Do nothing”. Seeding torrents do not count as downloads.')}</p>
