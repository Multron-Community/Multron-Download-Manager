<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import type { Settings } from '../../types';
  import Icon from '../Icon.svelte';

  type Check = { id: string; label: string; ok: boolean; fix?: Partial<Settings>; go?: string };
  let { draft, platform, smartscreen, cloudOn, locked, set, open }: { draft: Settings; platform: string; smartscreen: string | null; cloudOn: boolean; locked: boolean; set: (patch: Partial<Settings>) => void; open: (section: string) => void } = $props();

  let checks = $derived.by(() => {
    const list: Check[] = [
      { id: 'certificates', label: 'Certificates of websites are checked', ok: !draft.tlsAcceptInvalidCerts, fix: { tlsAcceptInvalidCerts: false } },
      { id: 'redirects', label: 'Block redirects from HTTPS to HTTP', ok: draft.blockInsecureRedirects, fix: { blockInsecureRedirects: true } },
      { id: 'type', label: 'Check the real file type', ok: draft.checkRealType, fix: { checkRealType: true } },
      { id: 'disguised', label: 'Warn about disguised programs', ok: draft.warnDisguisedNames, fix: { warnDisguisedNames: true } },
      { id: 'starting', label: 'Ask before starting downloaded programs', ok: draft.askBeforeStartingPrograms, fix: { askBeforeStartingPrograms: true } },
      { id: 'extensions', label: 'Require approval for browser extensions', ok: draft.bridgeRequirePairing, fix: { bridgeRequirePairing: true } },
      { id: 'updates', label: 'Look for new versions automatically', ok: draft.checkUpdatesOnStartup, fix: { checkUpdatesOnStartup: true } },
      { id: 'cloud', label: 'Multron Cloud', ok: cloudOn, go: 'cloud' }
    ];
    if (platform === 'windows') list.push({ id: 'signatures', label: 'Check digital signatures of downloaded programs', ok: draft.checkSignatures, fix: { checkSignatures: true } });
    if (smartscreen === 'on') list.push({ id: 'mark', label: platform === 'macos' ? 'Mark downloaded files for Gatekeeper' : 'Mark downloaded files for SmartScreen', ok: draft.markDownloads, fix: { markDownloads: true } });
    return list;
  });
  let good = $derived(checks.filter((c) => c.ok).length);
  let weak = $derived(checks.filter((c) => !c.ok));
  let tone = $derived(weak.length === 0 ? 'ok' : weak.some((c) => c.id === 'certificates') || weak.length > 3 ? 'bad' : 'warn');
  let share = $derived(good / checks.length);
  const ROUND = 2 * Math.PI * 27;
</script>

<section class="guard-hero rounded-[16px] border p-5 mb-3 {tone}" data-security-panel={tone}>
  <div class="flex items-center gap-4 flex-wrap">
    <span class="guard-ring relative w-[66px] h-[66px] flex items-center justify-center flex-shrink-0">
      <svg viewBox="0 0 60 60" class="absolute inset-0 -rotate-90" aria-hidden="true">
        <circle cx="30" cy="30" r="27" fill="none" stroke-width="4" class="ring-back" />
        <circle cx="30" cy="30" r="27" fill="none" stroke-width="4" stroke-linecap="round" class="ring-front" stroke-dasharray={ROUND} stroke-dashoffset={ROUND * (1 - share)} />
      </svg>
      <Icon name={weak.length ? 'alert' : 'guard'} size={26} />
    </span>
    <div class="flex-1 min-w-[200px]" aria-live="polite">
      <h3 class="text-[16px] font-semibold leading-snug break-words">{weak.length ? t('Some protections are off') : t('You are well protected')}</h3>
      <p class="text-[12px] text-muted mt-1" data-security-score>{t('{on} of {all} recommended protections are on', { on: good, all: checks.length })}</p>
    </div>
    {#if weak.some((c) => c.fix)}
      <button class="btn btn-primary" data-security-fix onclick={() => set(Object.assign({}, ...weak.map((c) => c.fix ?? {})))}><Icon name="check" size={13} />{t('Turn all on')}</button>
    {/if}
  </div>
  <ul class="grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-x-4 gap-y-1.5 mt-4 text-[12px]">
    {#each checks as c (c.id)}
      <li class="flex items-center gap-2 min-h-[26px]" data-check={c.id} data-ok={c.ok}>
        <span class="w-[18px] h-[18px] rounded-full flex items-center justify-center flex-shrink-0 {c.ok ? 'bg-ok/15 text-ok' : 'bg-warn/15 text-warn'}"><Icon name={c.ok ? 'check' : 'alert'} size={11} /></span>
        <span class="flex-1 min-w-0 break-words {c.ok ? 'text-muted' : ''}">{t(c.label)}</span>
        {#if !c.ok}<button class="text-accent hover:underline flex-shrink-0 cursor-pointer" onclick={() => (c.fix ? set(c.fix) : open(c.go!))}>{c.fix ? t('Turn on') : t('Open')}</button>{/if}
      </li>
    {/each}
  </ul>
  {#if locked}<p class="text-[11.5px] text-ok flex items-center gap-1.5 mt-3"><Icon name="lock" size={12} />{t('The app lock is on.')}</p>{/if}
</section>

<style>
  .guard-hero {
    --tone: var(--color-ok);
    border-color: color-mix(in srgb, var(--tone) 32%, transparent);
    background:
      radial-gradient(120% 140% at 0% 0%, color-mix(in srgb, var(--tone) 16%, transparent), transparent 60%),
      color-mix(in srgb, var(--tone) 4%, transparent);
  }
  .guard-hero.warn { --tone: var(--color-warn); }
  .guard-hero.bad { --tone: var(--color-bad); }
  .guard-ring { color: var(--tone); }
  .ring-back { stroke: color-mix(in srgb, var(--tone) 18%, transparent); }
  .ring-front { stroke: var(--tone); transition: stroke-dashoffset 0.6s cubic-bezier(0.22, 1, 0.36, 1); }
  :global(:root.motion-off) .ring-front { transition: none; }
</style>
