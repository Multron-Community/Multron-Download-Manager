<script lang="ts">
  import { onMount } from 'svelte';
  import { open as openDialog, ask } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { i18n, t, setLanguage } from '../../lib/i18n.svelte';
  import { bytes, date } from '../../lib/format';
  import type { BackupFile, Settings } from '../../types';
  import Icon from '../Icon.svelte';
  import { page, remember, clock } from '../../lib/settings-page.svelte';
  import { toggle } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('backup', () => ({
    backupSecrets: false,
    backupBusy: false,
    backupDir: '',
    backupFiles: [] as BackupFile[],
    backingUp: false,
    customBackup: false
  }));

  async function resetAllSettings() {
    const yes = await ask(t('Reset every setting to its default? Your downloads, download history and the connection to the browser extension stay, but site logins, rules, categories, feeds and keys are removed. Save a backup first if you may want them back.'), { title: t('Reset all settings'), kind: 'warning', okLabel: t('Reset'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    try {
      app.settings = await api.resetSettings();
      page.resetDraft();
      await setLanguage(app.settings.language);
      app.toast('success', t('All settings were reset'));
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  async function exportBackup() {
    const { save: saveDialog } = await import('@tauri-apps/plugin-dialog');
    const path = await saveDialog({ defaultPath: `multron-backup-${new Date().toISOString().slice(0, 10)}.json`, filters: [{ name: 'JSON', extensions: ['json'] }] });
    if (!path) return;
    own.backupBusy = true;
    await app.run(() => api.backupExport(path, own.backupSecrets), t('Backup saved'));
    own.backupBusy = false;
  }

  async function importBackup() {
    const path = await openDialog({ multiple: false, filters: [{ name: 'JSON', extensions: ['json'] }] });
    if (typeof path !== 'string') return;
    const yes = await ask(t('Restore this backup? Your current settings are replaced by the ones in the file, and downloads from the file that are not in the list yet are added.'), { title: t('Restore backup'), kind: 'warning', okLabel: t('Restore'), cancelLabel: t('Cancel') }).catch(() => false);
    if (!yes) return;
    own.backupBusy = true;
    try {
      const [added, settings] = await api.backupImport(path);
      app.settings = settings;
      page.resetDraft();
      app.toast('success', t('Backup restored. {count} downloads were added to the list.', { count: added }));
    } catch (e) {
      app.toast('error', errorText(e));
    } finally {
      own.backupBusy = false;
    }
  }

  const BACKUP_PRESETS: { id: string; label: string; count: number; unit: Settings['autoBackupUnit'] }[] = [
    { id: 'week', label: 'Every week', count: 1, unit: 'week' },
    { id: 'month', label: 'Every month', count: 1, unit: 'month' },
    { id: 'month3', label: 'Every 3 months', count: 3, unit: 'month' },
    { id: 'month6', label: 'Every 6 months', count: 6, unit: 'month' }
  ];

  let backupPreset = $derived(draft ? (BACKUP_PRESETS.find((p) => p.count === draft!.autoBackupCount && p.unit === draft!.autoBackupUnit)?.id ?? 'custom') : 'custom');

  async function loadBackups() {
    try {
      [own.backupDir, own.backupFiles] = await api.autoBackups();
    } catch {
      own.backupFiles = [];
    }
  }

  async function backupNow() {
    own.backingUp = true;
    try {
      await api.autoBackupNow();
      app.toast('success', t('Backup saved'));
      await loadBackups();
    } catch (e) {
      app.toast('error', errorText(e));
    } finally {
      own.backingUp = false;
    }
  }

  async function browseBackupDir() {
    const res = await openDialog({ directory: true, defaultPath: draft?.autoBackupDir || own.backupDir || undefined });
    if (typeof res === 'string' && draft) draft.autoBackupDir = res;
  }

  onMount(loadBackups);
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-3">{t('Save your settings, categories, rules, site logins, the download list and the download history into one file, and restore them later or on another computer.')}</p>
<div class="rounded-[12px] border border-line p-4 space-y-3 max-w-[620px]">
  <div class="flex items-center gap-3">
    <div class="w-[36px] h-[36px] rounded-[10px] bg-accent/15 text-accent flex items-center justify-center"><Icon name="down" size={16} /></div>
    <div class="flex-1"><div class="text-[13px] font-semibold">{t('Create a backup')}</div><div class="text-[11.5px] text-muted">{t('Saves everything into a .json file.')}</div></div>
    <button class="btn btn-primary" disabled={own.backupBusy} onclick={exportBackup}>{t('Save backup…')}</button>
  </div>
  <label class="flex items-start gap-2 text-[12px] cursor-pointer ps-[48px]"><input type="checkbox" class="mt-[2px]" bind:checked={own.backupSecrets} /><span>{t('Include passwords and keys')}<span class="block text-[11px] text-warn">{t('They are written into the file as plain text, so keep the file safe. Without this, saved passwords stay only on this computer.')}</span></span></label>
</div>
<div class="rounded-[12px] border border-line p-4 mt-3 max-w-[620px]">
  <div class="flex items-center gap-3">
    <div class="w-[36px] h-[36px] rounded-[10px] bg-accent/15 text-accent flex items-center justify-center"><Icon name="up" size={16} /></div>
    <div class="flex-1"><div class="text-[13px] font-semibold">{t('Restore a backup')}</div><div class="text-[11.5px] text-muted">{t('Replaces the settings and adds the downloads that are missing from the list.')}</div></div>
    <button class="btn" disabled={own.backupBusy} onclick={importBackup}>{t('Open backup…')}</button>
  </div>
</div>
<div class="rounded-[12px] border border-bad/30 p-4 mt-3 max-w-[620px]">
  <div class="flex items-center gap-3">
    <div class="w-[36px] h-[36px] rounded-[10px] bg-bad/15 text-bad flex items-center justify-center"><Icon name="refresh" size={16} /></div>
    <div class="flex-1"><div class="text-[13px] font-semibold">{t('Reset all settings')}</div><div class="text-[11.5px] text-muted">{t('Puts every setting back to its default. Downloads, history and the browser extension connection stay.')}</div></div>
    <button class="btn hover:!text-bad" onclick={resetAllSettings}>{t('Reset…')}</button>
  </div>
</div>
<div class="rounded-[12px] border border-line p-4 mt-3 max-w-[620px] space-y-3">
  <div class="flex items-center gap-3">
    <div class="w-[36px] h-[36px] rounded-[10px] bg-accent/15 text-accent flex items-center justify-center"><Icon name="clock" size={16} /></div>
    <div class="flex-1"><div class="text-[13px] font-semibold">{t('Automatic backup')}</div><div class="text-[11.5px] text-muted">{t('Off by default. Saves a backup by itself on a schedule, without passwords and keys.')}</div></div>
    <input type="checkbox" class="toggle" aria-label={t('Automatic backup')} bind:checked={draft.autoBackup} />
  </div>
  <div class="ps-[48px] space-y-3 {draft.autoBackup ? '' : 'opacity-45 pointer-events-none'}">
    <div class="flex flex-wrap gap-1.5">
      {#each BACKUP_PRESETS as p (p.id)}
        <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {backupPreset === p.id && !own.customBackup ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => { draft!.autoBackupCount = p.count; draft!.autoBackupUnit = p.unit; own.customBackup = false; }}>{t(p.label)}</button>
      {/each}
      <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {backupPreset === 'custom' || own.customBackup ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (own.customBackup = true)}>{t('Custom')}</button>
    </div>
    {#if backupPreset === 'custom' || own.customBackup}
      <div class="flex items-center gap-2 text-[12px] text-muted">
        <span>{t('Every')}</span>
        <input aria-label={t('Every')} type="number" min="1" max="120" class="field !h-[30px] !w-[72px] text-[12px]" bind:value={draft.autoBackupCount} />
        <select aria-label={t('Every')} class="field !h-[30px] !w-auto text-[12px]" bind:value={draft.autoBackupUnit}>
          <option value="day">{t('days')}</option>
          <option value="week">{t('weeks')}</option>
          <option value="month">{t('months')}</option>
          <option value="year">{t('years')}</option>
        </select>
      </div>
    {/if}
    <div class="flex items-center gap-2 text-[12px] text-muted">
      <span>{t('Keep the last')}</span>
      <input aria-label={t('Keep the last')} type="number" min="1" max="100" class="field !h-[30px] !w-[72px] text-[12px]" bind:value={draft.autoBackupKeep} />
      <span>{t('backups; older ones are deleted.')}</span>
    </div>
    <div>
      <span class="label">{t('Backup folder')}</span>
      <div class="flex gap-2 mt-1">
        <input class="field !h-[30px] flex-1 min-w-0 text-[12px]" aria-label={t('Backup folder')} placeholder={own.backupDir} bind:value={draft.autoBackupDir} />
        <button aria-label={t('Browse')} class="btn !h-[30px]" onclick={browseBackupDir}><Icon name="folder" size={12} /></button>
      </div>
    </div>
  </div>
  <div class="ps-[48px] flex items-center gap-2 flex-wrap">
    <button class="btn !h-[30px]" disabled={own.backingUp} onclick={backupNow}><Icon name={own.backingUp ? 'refresh' : 'down'} size={12} class={own.backingUp ? 'animate-spin' : ''} />{t('Back up now')}</button>
    {#if own.backupDir}<button class="btn !h-[30px]" onclick={() => api.openPath(own.backupDir).catch(() => app.toast('info', t('No backups yet.')))}><Icon name="folderOpen" size={12} />{t('Open folder')}</button>{/if}
    <span class="text-[11.5px] text-dim">{own.backupFiles.length ? t('Last backup: {date}', { date: date(own.backupFiles[0].created, i18n.lang) }) : t('No backups yet.')}</span>
  </div>
  {#if own.backupFiles.length}
    <div class="ps-[48px]">
      <div class="rounded-[10px] border border-line max-h-[180px] overflow-y-auto">
        {#each own.backupFiles as b (b.path)}
          <div class="flex items-center gap-2 px-3 h-[32px] border-b border-line/50 text-[12px]">
            <Icon name="archive" size={12} class="text-muted" />
            <span class="flex-1 truncate" title={b.path}>{date(b.created, i18n.lang)}</span>
            <span class="text-[11px] text-dim">{bytes(b.size)}</span>
          </div>
        {/each}
      </div>
      <p class="text-[11px] text-dim mt-1">{t('Restore one with Open backup… above.')}</p>
    </div>
  {/if}
</div>
