<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { t, i18n } from '../../lib/i18n.svelte';
  import { bytes, date, percent } from '../../lib/format';
  import { nextVersions, noteLines } from '../../lib/release';
  import type { Settings, UpdateReport } from '../../types';
  import ChoiceCards from './ChoiceCards.svelte';
  import Icon from '../Icon.svelte';

  type Status = { text: string; tone: 'ok' | 'warn' | 'bad' | 'muted'; busy: boolean } | null;
  type Progress = { tool: string; downloaded: number; total: number | null; speed: number } | null;
  let {
    draft,
    updates,
    checking,
    pending,
    failed,
    status,
    progress,
    set,
    onCheck,
    onSkip
  }: {
    draft: Settings;
    updates: UpdateReport | null;
    checking: boolean;
    pending: number;
    failed: boolean;
    status: Status;
    progress: Progress;
    set: (patch: Partial<Settings>) => void;
    onCheck: () => void;
    onSkip: (version: string) => void;
  } = $props();

  let open = $state(false);
  let info = $derived(updates?.app ?? null);
  let held = $derived(info?.held ?? null);
  let own = $derived(!updates?.appManagedBy);
  let offered = $derived(own && info?.hasUpdate ? info.latest : null);
  let notes = $derived(offered ? noteLines(info?.notes) : []);
  let next = $derived(nextVersions(app.version));
  let loading = $derived(own && app.updateLoading);
  let looking = $derived(checking && !loading);
  let tone = $derived(loading ? 'warn' : checking || !updates ? 'muted' : pending ? 'warn' : failed ? 'bad' : 'ok');
  let title = $derived(
    loading ? t('Downloading {name}', { name: progress?.tool ?? `Multron Download Manager ${offered ?? ''}`.trim() })
    : checking ? t('Checking for updates…')
    : !updates ? t('Not checked yet')
    : app.updateReady && own ? t('Multron Download Manager {version} is downloaded and ready.', { version: app.updateReady.version })
    : offered ? t('Version {version} is available', { version: offered })
    : pending === 1 ? t('1 update available')
    : pending ? t('{count} updates available', { count: pending })
    : failed ? t('Could not check')
    : t('Everything is up to date')
  );
  let heldText = $derived(
    !held ? ''
    : held.why === 'skipped' ? t('You skipped version {version}.', { version: held.version })
    : held.why === 'new' ? t('Version {version} is out. You chose to wait, so it is installed after {date}.', { version: held.version, date: date(held.until ?? 0, i18n.lang) })
    : held.kind === 'big' ? t('Version {version} is out, but it is a big update and you chose small updates only.', { version: held.version })
    : t('Version {version} is out, but it is a small update and you chose big updates only.', { version: held.version })
  );
  const WAITS = [0, 3, 7, 14, 30];
  let kinds = $derived([
    { id: 'all', label: 'All updates', icon: 'seal', badge: 'Recommended', desc: 'Every new version, big and small. Small updates often fix faults and security holes.', example: `${next.small} · ${next.big}` },
    { id: 'big', label: 'Big updates only', icon: 'star', desc: 'Only versions with new features. Fixes reach you with the next big version, so security fixes can arrive late.', example: next.big },
    { id: 'small', label: 'Small updates only', icon: 'bolt', desc: 'Only fixes for the version you have. New features wait until you change this.', example: next.small }
  ]);
</script>

<section class="update-hero rounded-[16px] border p-5 mb-3 {tone}" data-update-panel={tone}>
  <div class="flex items-center gap-4 flex-wrap">
    <span class="update-badge relative w-[58px] h-[58px] rounded-full flex items-center justify-center flex-shrink-0 {looking ? 'checking' : ''}">
      <img src="/logo.png" alt="" class="w-11 h-11 rounded-full" />
      <span class="update-mark absolute -bottom-0.5 -end-0.5 w-[22px] h-[22px] rounded-full flex items-center justify-center"><Icon name={looking ? 'refresh' : tone === 'warn' ? 'down' : tone === 'bad' ? 'alert' : tone === 'ok' ? 'check' : 'clock'} size={12} class={looking ? 'animate-spin' : ''} /></span>
    </span>
    <div class="flex-1 min-w-[200px]" aria-live="polite">
      <h3 class="text-[16px] font-semibold leading-snug break-words">{title}</h3>
      <p class="text-[12px] text-muted mt-1 break-words">{t('Installed')} <span class="mono">{app.version}</span>{updates ? ` · ${t('Last checked {time}', { time: date(updates.checkedAt, i18n.lang) })}` : ''}</p>
    </div>
    <div class="flex items-center gap-2 flex-wrap ms-auto">
      <button class="btn" data-check-updates disabled={checking || loading} onclick={onCheck}><Icon name="refresh" size={13} class={looking ? 'animate-spin' : ''} />{t('Check now')}</button>
      {#if loading}
        <button class="btn btn-primary" data-update-now disabled><Icon name="down" size={13} />{t('Downloading…')}</button>
      {:else if app.updateReady && own}
        <button class="btn btn-primary" onclick={() => app.installUpdate()}>{t('Restart and update')}</button>
      {:else if offered}
        <button class="btn btn-primary" data-update-now onclick={() => app.downloadUpdate()}><Icon name="down" size={13} />{t('Update now')}</button>
      {/if}
    </div>
  </div>

  {#if offered && info}
    <div class="flex items-center gap-2 flex-wrap mt-4 text-[12px]">
      <span class="mono px-2 py-[3px] rounded-[7px] bg-subtle/70" dir="ltr">{app.version} → {offered}</span>
      {#if info.kind}<span class="px-2 py-[3px] rounded-full border border-warn/40 bg-warn/10 text-warn text-[11px]" data-update-kind={info.kind}>{info.kind === 'big' ? t('Big update') : t('Small update')}</span>{/if}
      {#if info.publishedAt}<span class="text-muted">{t('Released on {date}', { date: date(Date.parse(info.publishedAt), i18n.lang) })}</span>{/if}
      {#if info.asset?.size}<span class="text-muted">{bytes(info.asset.size)}</span>{/if}
    </div>
  {/if}

  {#if progress}
    {@const pct = progress.total ? percent(progress.downloaded, progress.total) : null}
    <div class="mt-4 space-y-1.5 text-[11.5px]">
      <div class="w-full h-[8px] bg-line rounded-full overflow-hidden"><div class="h-full bg-accent rounded-full transition-[width] duration-300 {pct === null ? 'progress-live w-full' : ''}" style={pct !== null ? `width: ${pct}%` : ''}></div></div>
      <div class="flex justify-between gap-3 mono text-muted"><span>{bytes(progress.downloaded)}{progress.total ? ` / ${bytes(progress.total)}` : ''}</span><span>{bytes(progress.speed)}/s</span><span class="font-semibold text-fg">{pct !== null ? `${Math.floor(pct)}%` : ''}</span></div>
    </div>
  {:else if status}
    <div class="flex items-center gap-2 text-[11.5px] rounded-[8px] px-2.5 py-2 mt-4 {status.tone === 'ok' ? 'bg-ok/10 text-ok' : status.tone === 'bad' ? 'bg-bad/10 text-bad' : 'bg-subtle/60 text-muted'}">
      <Icon name={status.busy ? 'refresh' : status.tone === 'bad' ? 'alert' : 'check'} size={12} class="flex-shrink-0 {status.busy ? 'animate-spin' : ''}" />
      <span class="break-words min-w-0">{status.text}</span>
    </div>
  {/if}
  {#if info?.error}<p class="text-[11.5px] text-bad mt-3 break-words">{info.error}</p>{/if}

  {#if offered && info}
    <div class="flex items-center gap-x-4 gap-y-1.5 flex-wrap mt-4 text-[12px]">
      {#if notes.length}<button class="text-accent hover:underline inline-flex items-center gap-1" aria-expanded={open} data-update-notes onclick={() => (open = !open)}><Icon name={open ? 'chevronUp' : 'chevronDown'} size={12} />{t('What is new')}</button>{/if}
      <button class="text-accent hover:underline inline-flex items-center gap-1" onclick={() => api.openUrl(info!.url)}><Icon name="globe" size={12} />{t('Release page')}</button>
      {#if !loading}<button class="text-muted hover:underline" data-skip-update onclick={() => onSkip(offered!)}>{t('Skip this version')}</button>{/if}
    </div>
    {#if open && notes.length}
      <div class="mt-3 rounded-[10px] border border-line bg-panel p-3.5 max-h-[300px] overflow-y-auto text-[12px] leading-relaxed" dir="auto" data-notes-list>
        {#each notes as n, i (i)}
          {#if n.kind === 'title'}<div class="font-semibold mt-2 first:mt-0">{n.text}</div>
          {:else if n.kind === 'item'}<div class="ps-4 relative text-muted"><span class="absolute start-1 text-accent">•</span>{n.text}</div>
          {:else}<p class="text-muted">{n.text}</p>{/if}
        {/each}
      </div>
    {/if}
  {/if}

  {#if held && own}
    <div class="mt-4 rounded-[10px] border border-line bg-panel p-3 flex items-center gap-x-3 gap-y-2 flex-wrap text-[12px]" data-held-update={held.why}>
      <Icon name="info" size={14} class="text-accent flex-shrink-0" />
      <span class="flex-1 min-w-[200px] text-muted">{heldText}</span>
      <span class="flex items-center gap-2 flex-wrap">
        <button class="btn !h-[28px] !text-[11.5px]" onclick={() => api.openUrl(held!.url)}>{t('What is new')}</button>
        {#if held.why === 'skipped'}<button class="btn !h-[28px] !text-[11.5px]" data-unskip onclick={() => onSkip('')}>{t('Do not skip it')}</button>{/if}
        <button class="btn !h-[28px] !text-[11.5px]" data-install-held disabled={loading} onclick={() => app.downloadUpdate(true)}>{t('Install it anyway')}</button>
      </span>
    </div>
  {/if}
</section>

{#if own}
  <h4 class="text-[12.5px] font-semibold mt-5 mb-2">{t('Which updates do you want?')}</h4>
  <ChoiceCards name="update-kinds" label={t('Which updates do you want?')} choices={kinds} value={draft.updateKinds} onpick={(id) => set({ updateKinds: id as Settings['updateKinds'] })} />

  <div class="rounded-[12px] border border-line bg-panel mt-3 divide-y divide-line/60">
    <label class="flex items-start gap-3 p-3.5 cursor-pointer">
      <input type="checkbox" class="toggle mt-[1px]" data-auto-check checked={draft.checkUpdatesOnStartup} onchange={(e) => set({ checkUpdatesOnStartup: e.currentTarget.checked })} />
      <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Look for new versions automatically')}</span><span class="text-[11px] text-muted leading-snug">{t('On by default. Asks GitHub when the app starts and every 6 hours. When this is off, only Check now looks for a new version.')}</span></span>
    </label>
    <label class="flex items-start gap-3 p-3.5 {draft.checkUpdatesOnStartup ? 'cursor-pointer' : 'opacity-45 pointer-events-none'}">
      <input type="checkbox" class="toggle mt-[1px]" data-auto-install checked={draft.autoUpdate} disabled={!draft.checkUpdatesOnStartup} onchange={(e) => set({ autoUpdate: e.currentTarget.checked })} />
      <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Update automatically')}</span><span class="text-[11px] text-muted leading-snug">{draft.autoUpdate ? t('New versions are installed when the app starts or closes.') : t('You are told about new versions and install them yourself.')}</span></span>
    </label>
    <div class="flex items-center gap-3 p-3.5 flex-wrap">
      <span class="flex flex-col gap-[2px] flex-1 min-w-[220px]"><span class="text-[12.5px]">{t('Wait before a new version is offered')}</span><span class="text-[11px] text-muted leading-snug">{t('Leaves time to find faults in a brand-new version. Security fixes wait just as long.')}</span></span>
      <select class="field !w-auto" data-update-wait aria-label={t('Wait before a new version is offered')} value={draft.updateWaitDays} onchange={(e) => set({ updateWaitDays: Number(e.currentTarget.value) })}>
        {#each WAITS.includes(draft.updateWaitDays) ? WAITS : [...WAITS, draft.updateWaitDays] as d (d)}<option value={d}>{d ? t('{count} days', { count: d }) : t('Do not wait')}</option>{/each}
      </select>
    </div>
    <div class="flex items-start gap-2.5 p-3.5 text-[11px] text-muted leading-snug"><Icon name="lock" size={13} class="text-ok flex-shrink-0 mt-[1px]" /><span>{t('The program itself. A new version is downloaded from GitHub and only installed if its signature and SHA-256 match.')}</span></div>
  </div>
{/if}

<style>
  .update-hero {
    --tone: var(--color-muted);
    border-color: color-mix(in srgb, var(--tone) 32%, transparent);
    background:
      radial-gradient(120% 140% at 0% 0%, color-mix(in srgb, var(--tone) 16%, transparent), transparent 60%),
      color-mix(in srgb, var(--tone) 4%, transparent);
  }
  .update-hero.ok { --tone: var(--color-ok); }
  .update-hero.warn { --tone: var(--color-warn); }
  .update-hero.bad { --tone: var(--color-bad); }
  .update-badge {
    background: color-mix(in srgb, var(--tone) 14%, transparent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--tone) 55%, transparent);
  }
  .update-mark {
    background: var(--tone);
    color: #fff;
  }
</style>
