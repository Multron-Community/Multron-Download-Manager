<script lang="ts">
  import { open as openDialog, ask } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { lock } from '../../lib/lock.svelte';
  import { page, remember, sep } from '../../lib/settings-page.svelte';
  import { toggle, row, group } from './parts.svelte';
  import TorrentFolders from './TorrentFolders.svelte';

  const draft = $derived(page.draft!);
  const own = remember('files', () => ({
    newPassword: '',
    shownPasswords: new Set() as Set<number>,
    shredDriveSsd: undefined as boolean | null | undefined
  }));

  function addPassword() {
    const p = own.newPassword.trim();
    if (!p || !draft) return;
    if (!draft.extractPasswords.includes(p)) draft.extractPasswords = [...draft.extractPasswords.filter((x) => x.trim()), p];
    own.newPassword = '';
  }

  const AFTER_EXTRACT: { id: 'keep' | 'recycle' | 'delete' | 'shred'; icon: string; title: string; desc: string }[] = [
    { id: 'keep', icon: 'archive', title: 'Keep the archive', desc: 'Nothing is deleted.' },
    { id: 'recycle', icon: 'refresh', title: 'Move it to the Recycle Bin', desc: 'You can still get it back from the Recycle Bin.' },
    { id: 'delete', icon: 'trash', title: 'Delete it', desc: 'Deleted for good, without the Recycle Bin.' },
    { id: 'shred', icon: 'shred', title: 'Shred it', desc: 'Overwritten before it is deleted, so it cannot be recovered.' },
  ];

  const SHRED_PASSES: { n: number; title: string; desc: string }[] = [
    { n: 0, title: 'Automatic (recommended)', desc: '1 pass on SSDs, 3 passes on hard disks' },
    { n: 1, title: '1 pass', desc: 'Random data. Fast, enough for SSDs and modern disks' },
    { n: 3, title: '3 passes', desc: 'Random, random, zeros (DoD 5220.22-M style)' },
    { n: 7, title: '7 passes', desc: 'Thorough and slow, for hard disks' },
  ];

  let shredDriveFor = '';

  const CATEGORY_NAMES: [string, string][] = [
    ['video', 'Video'],
    ['music', 'Music'],
    ['documents', 'Documents'],
    ['archives', 'Archives'],
    ['programs', 'Programs'],
    ['images', 'Images'],
    ['other', 'Other']
  ];

  function setCategoryFolder(key: string, value: string) {
    if (!draft) return;
    const next = { ...draft.categoryFolders };
    if (value.trim()) next[key] = value;
    else delete next[key];
    draft.categoryFolders = next;
  }

  async function browseCategory(key: string) {
    const res = await openDialog({ directory: true, defaultPath: draft?.categoryFolders[key] || draft?.downloadDir || undefined });
    if (typeof res === 'string') setCategoryFolder(key, res);
  }

  async function browseCustom(i: number) {
    const res = await openDialog({ directory: true, defaultPath: draft?.customCategories[i]?.folder || draft?.downloadDir || undefined });
    if (typeof res === 'string' && draft) draft.customCategories[i].folder = res;
  }

  async function browseDir() {
    const res = await openDialog({ directory: true, defaultPath: draft?.downloadDir || undefined });
    if (typeof res === 'string' && draft) draft.downloadDir = res;
  }

  async function resetCategories() {
    if (!draft) return;
    const yes = await ask(t('Reset all categories? Your own categories are removed and the folders and order go back to the defaults. Downloaded files are not moved or deleted.'), { title: t('Reset categories'), kind: 'warning', okLabel: t('Reset'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    draft.customCategories = [];
    draft.categoryFolders = {};
    draft.categoryOrder = [];
    draft.sidebarLayout = (draft.sidebarLayout ?? []).map((g) => ({ ...g, items: g.items.filter((i) => !i.startsWith('cat:')) }));
    await page.save();
    if (app.categoryFilter !== 'all' && String(app.categoryFilter).startsWith('custom:')) app.categoryFilter = 'all';
    app.toast('success', t('Categories were reset'));
  }

  $effect(() => {
    const dir = draft?.downloadDir;
    if (!dir || dir === shredDriveFor) return;
    shredDriveFor = dir;
    api.shredDrive(dir).then((v) => (own.shredDriveSsd = v)).catch(() => (own.shredDriveSsd = null));
  });
</script>

{@render row('Default download folder')}
<div class="flex gap-2 mt-1">
  <input aria-label={t('Default download folder')} class="field" bind:value={draft.downloadDir} />
  <button class="btn" onclick={browseDir}><Icon name="folder" size={13} />{t('Browse')}</button>
</div>
<TorrentFolders />
{@render toggle('Link grabber: watch the clipboard for links', 'Off by default. Links you copy (http, https and magnet, also several at once) are collected, and a card offers to add them, like JDownloader’s link grabber. Links already in the list are skipped.', draft.clipboardMonitor, (v) => (draft!.clipboardMonitor = v))}
{@render toggle('Delete downloaded files when removing a download', 'Ticks “Also delete the downloaded files” in the remove dialog by default, so removing a download also deletes its files from the disk. You can still untick it each time.', draft.deleteFilesByDefault, (v) => (draft!.deleteFilesByDefault = v))}
{@render toggle('Always shred downloaded files when deleting them', 'Off by default. Files deleted from Multron Download Manager are overwritten before they are deleted, so programs like Recuva or Disk Drill cannot bring them back. Unfinished parts are shredded too. The remove dialog lets you choose each time.', draft.shredDownloads, (v) => (draft!.shredDownloads = v))}
{@render row('Shredding', 'How shredded files are overwritten. Used when you shred in the remove dialog, with the setting above, and for archives set to “Shred it”.')}
<div class="grid grid-cols-2 gap-2 mt-2 max-w-[560px]">
  {#each SHRED_PASSES as { n, title, desc } (n)}
    <button type="button" class="text-start rounded-[10px] border px-3 py-2 transition-colors cursor-pointer {draft.shredPasses === n ? 'border-accent/60 bg-raised' : 'border-line hover:bg-hover'}" onclick={() => (draft!.shredPasses = n)}>
      <span class="block text-[12.5px] {draft.shredPasses === n ? 'text-white' : ''}">{t(title)}</span>
      <span class="block text-[11px] text-muted leading-snug mt-0.5">{t(desc)}</span>
    </button>
  {/each}
</div>
<p class="text-[11px] text-muted leading-snug mt-2 max-w-[560px]">
  {#if own.shredDriveSsd === true}{t('The download folder is on an SSD: {count} pass(es). On SSDs one pass is enough; the drive also wipes the freed space by itself (TRIM).', { count: draft.shredPasses || 1 })}
  {:else if own.shredDriveSsd === false}{t('The download folder is on a hard disk: {count} pass(es).', { count: draft.shredPasses || 3 })}
  {:else if own.shredDriveSsd === null}{t('The drive type of the download folder is unknown, so Automatic uses 3 passes.')}{/if}
  {t('Alternate data streams and the file name are wiped too.')}
</p>
{@render toggle('Sort into category folders', 'Video, Music, Documents, Archives, Programs, Images and Other sub-folders.', draft.organizeByCategory, (v) => (draft!.organizeByCategory = v))}
{#if draft.organizeByCategory}
  {@render row('Category folders', 'Leave a folder empty to use a sub-folder named after the category in the download folder. The names follow the app language.')}
  <div class="space-y-1.5 mt-2">
    {#each CATEGORY_NAMES as [key, label]}
      <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span class="w-[110px] text-[12px] text-muted flex-shrink-0">{t(label)}</span>
        <input class="field flex-1 min-w-[min(290px,calc(100%-50px))]" placeholder={`${draft.downloadDir}${sep}${t(label)}`} value={draft.categoryFolders[key] ?? ''} oninput={(e) => setCategoryFolder(key, e.currentTarget.value)} />
        <button class="btn" title={t('Browse')} onclick={() => browseCategory(key)}><Icon name="folder" size={13} /></button>
      </div>
    {/each}
  </div>
  {@render row('Custom categories', 'Files with these extensions go to their own folder, before the categories above.')}
  <div class="space-y-1.5 mt-2">
    {#each draft.customCategories as c, i}
      <div class="flex flex-wrap items-center gap-2">
        <input class="field !w-[120px]" placeholder={t('Name')} bind:value={c.name} />
        <input class="field !w-auto flex-1 min-w-[190px]" placeholder={t('Extensions, for example epub mobi')} value={c.extensions.join(' ')} oninput={(e) => (c.extensions = e.currentTarget.value.split(/[\s,]+/).filter(Boolean))} />
        <input class="field flex-1 min-w-[min(330px,calc(100%-100px))]" placeholder={t('Folder (empty: a sub-folder in the download folder)')} bind:value={c.folder} />
        <button class="btn" title={t('Browse')} onclick={() => browseCustom(i)}><Icon name="folder" size={13} /></button>
        <button class="btn" title={t('Remove')} onclick={() => (draft!.customCategories = draft!.customCategories.filter((_, j) => j !== i))}><Icon name="x" size={13} /></button>
      </div>
    {/each}
    <button class="btn" onclick={() => (draft!.customCategories = [...draft!.customCategories, { name: '', extensions: [], folder: '' }])}><Icon name="plus" size={13} />{t('Add category')}</button>
  </div>
{/if}
<div class="flex items-center gap-3 mt-3">
  <button class="btn" onclick={resetCategories}><Icon name="refresh" size={13} />{t('Reset categories')}</button>
  <span class="text-[11px] text-muted leading-snug">{t('Removes your own categories and their icons, empties the category folders and puts the categories back in their original order and place in the sidebar.')}</span>
</div>

{@render group('Archives')}
{@render toggle('Extract archives automatically', 'On by default. Finished archives are unpacked by themselves: ZIP, 7z, RAR, tar and compressed files (.gz, .tgz, .bz2, .xz, .zst, .lz), also when they are larger than 50 GB. Split archives (name.part1.rar, name.7z.001, name.zip.001) are unpacked when all of their parts have finished. No other program is needed.', draft.autoExtract, (v) => (draft!.autoExtract = v))}
<div class="ps-[42px] {draft.autoExtract ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle('Extract into a folder named after the archive', 'On by default, so the files of different archives do not mix.', draft.extractSubfolder, (v) => (draft!.extractSubfolder = v))}
  <div class="ps-[42px] {draft.extractSubfolder ? '' : 'opacity-45 pointer-events-none'}">
    {@render toggle('Skip the extra folder when the archive has one', 'On by default. When everything in an archive is inside one folder, that folder is put next to the archive instead of into a second folder named after the archive.', draft.extractSkipSingleFolder, (v) => (draft!.extractSkipSingleFolder = v))}
  </div>
  {@render row('After extracting', 'What happens to the archive and all of its parts once everything was extracted without errors.')}
  <div class="grid grid-cols-2 gap-2 mt-2 max-w-[560px]">
    {#each AFTER_EXTRACT as o (o.id)}
      <button type="button" class="text-start rounded-[10px] border px-3 py-2 transition-colors cursor-pointer {draft.archiveAfterExtract === o.id ? 'border-accent/60 bg-raised' : 'border-line hover:bg-hover'}" onclick={() => (draft!.archiveAfterExtract = o.id)}>
        <span class="flex items-center gap-1.5 text-[12.5px] {draft.archiveAfterExtract === o.id ? 'text-white' : ''}"><Icon name={o.icon} size={12} />{t(o.title)}</span>
        <span class="block text-[11px] text-muted leading-snug mt-0.5">{t(o.desc)}</span>
      </button>
    {/each}
  </div>
</div>
{@render row('Passwords for archives', 'With one saved password, locked archives use it by themselves. With several, you choose which one to use, or they are tried one after another. Passwords that link-protection sites send with Click\'n\'Load are added here by themselves.')}
<div class="mt-2 max-w-[560px] rounded-[10px] border border-line overflow-hidden">
  {#each draft.extractPasswords as _, i (i)}
    <div class="flex items-center gap-2 px-2.5 h-[38px] border-b border-line/60 bg-panel/40">
      <span class="w-[18px] text-[11px] text-dim text-end flex-shrink-0">{i + 1}</span>
      <Icon name="lock" size={12} class="text-muted flex-shrink-0" />
      <input aria-label={t('Passwords for archives')} class="flex-1 min-w-0 h-[28px] px-2 bg-transparent text-[12.5px] mono outline-none rounded-[6px] focus:bg-bg" type={own.shownPasswords.has(i) ? 'text' : 'password'} autocomplete="off" bind:value={draft.extractPasswords[i]} />
      <button class="icon-btn !w-7 !h-7" title={own.shownPasswords.has(i) ? t('Hide') : t('Show')} onclick={() => { const n = new Set(own.shownPasswords); if (n.has(i)) n.delete(i); else n.add(i); own.shownPasswords = n; }}><Icon name="eye" size={12} /></button>
      <button class="icon-btn !w-7 !h-7" title={t('Move up')} disabled={i === 0} onclick={() => { const l = [...draft!.extractPasswords]; [l[i - 1], l[i]] = [l[i], l[i - 1]]; draft!.extractPasswords = l; }}><Icon name="chevronUp" size={12} /></button>
      <button class="icon-btn !w-7 !h-7" title={t('Move down')} disabled={i === draft.extractPasswords.length - 1} onclick={() => { const l = [...draft!.extractPasswords]; [l[i + 1], l[i]] = [l[i], l[i + 1]]; draft!.extractPasswords = l; }}><Icon name="chevronDown" size={12} /></button>
      <button class="icon-btn !w-7 !h-7 hover:!text-bad" title={t('Remove')} onclick={() => { draft!.extractPasswords = draft!.extractPasswords.filter((_, j) => j !== i); own.shownPasswords = new Set(); }}><Icon name="trash" size={12} /></button>
    </div>
  {:else}
    <p class="px-3 py-3 text-[12px] text-dim border-b border-line/60">{t('No passwords saved yet.')}</p>
  {/each}
  <div class="flex items-center gap-2 px-2.5 py-2">
    <input class="field !h-[30px] flex-1 min-w-0 mono text-[12px]" type="password" autocomplete="off" placeholder={t('New password…')} bind:value={own.newPassword} onkeydown={(e) => e.key === 'Enter' && addPassword()} />
    <button class="btn !h-[30px]" disabled={!own.newPassword.trim()} onclick={addPassword}><Icon name="plus" size={12} />{t('Add')}</button>
  </div>
</div>
{@render toggle('Ask which password to use when several are saved', 'On by default. A locked archive shows Choose a password in the list, where you pick one, type another or try them all. Turned off, the passwords are tried in the order above.', draft.extractAskPassword, (v) => (draft!.extractAskPassword = v))}
