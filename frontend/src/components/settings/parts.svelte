<script module lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { bytes, duration, percent, speed } from '../../lib/format';

  export { toggle, row, group, chip, pkgHint, autoSwitch, progressBar };
</script>

{#snippet toggle(label: string, desc: string, value: boolean, set: (v: boolean) => void)}
  <label class="settings-row flex items-start gap-3 py-[8px] px-2.5 -mx-2.5 rounded-[9px] cursor-pointer">
    <input type="checkbox" class="toggle mt-[1px]" checked={value} onchange={(e) => set(e.currentTarget.checked)} />
    <span class="flex flex-col gap-[2px]">
      <span class="text-[12.5px]">{t(label)}</span>
      {#if desc}<span class="text-[11px] text-muted leading-snug">{t(desc)}</span>{/if}
    </span>
  </label>
{/snippet}

{#snippet row(label: string, desc: string = '')}
  <div class="flex flex-col gap-[2px] pt-[6px]">
    <span class="text-[12.5px]">{t(label)}</span>
    {#if desc}<span class="text-[11px] text-muted leading-snug">{t(desc)}</span>{/if}
  </div>
{/snippet}

{#snippet group(title: string)}
  <h4 class="settings-group text-[12px] font-semibold text-white/90 mt-6 mb-1.5 pb-1.5 flex items-center gap-2"><span class="settings-group-dot"></span>{t(title)}</h4>
{/snippet}

{#snippet chip(state: [string, string])}
  <span class="text-[10.5px] px-1.5 py-[1px] rounded-full border {state[0] === 'ok' ? 'border-ok/40 text-ok bg-ok/10' : state[0] === 'warn' ? 'border-warn/40 text-warn bg-warn/10' : state[0] === 'bad' ? 'border-bad/40 text-bad bg-bad/10' : 'border-line text-muted'}">{t(state[1])}</span>
{/snippet}

{#snippet pkgHint(pkg: string)}
  <span class="mono text-[11px] text-muted flex flex-col">{#each [`sudo apt install ${pkg}`, `sudo dnf install ${pkg}`, `sudo pacman -S ${pkg}`] as cmd}<span class="whitespace-nowrap">{cmd}</span>{/each}</span>
{/snippet}

{#snippet autoSwitch(value: boolean, set: (v: boolean) => void, hint: string)}
  <label class="flex items-center gap-2.5 pt-2 border-t border-line/60 cursor-pointer">
    <input type="checkbox" class="toggle" checked={value} onchange={(e) => set(e.currentTarget.checked)} />
    <span class="flex flex-col">
      <span class="text-[12px]">{t('Update automatically')}</span>
      <span class="text-[11px] text-muted leading-snug">{hint}</span>
    </span>
  </label>
{/snippet}

{#snippet progressBar(p: { tool: string; downloaded: number; total: number | null; speed: number }, label: string = '')}
  {@const pct = p.total ? percent(p.downloaded, p.total) : null}
  <div class="space-y-1.5 text-[11.5px]">
    <div class="flex items-center justify-between gap-3">
      <span class="text-white/90 truncate">{label || t('Downloading {name}', { name: p.tool })}</span>
      <span class="mono font-semibold text-[12px]">{pct !== null ? `${Math.floor(pct)}%` : ''}</span>
    </div>
    <div class="w-full h-[8px] bg-line rounded-full overflow-hidden">
      <div class="h-full bg-accent rounded-full transition-[width] duration-300 {pct === null ? 'progress-live w-full' : ''}" style={pct !== null ? `width: ${pct}%` : ''}></div>
    </div>
    <div class="flex items-center justify-between gap-3 mono text-muted">
      <span>{bytes(p.downloaded)}{p.total ? ' / ' + bytes(p.total) : ''}</span>
      <span>{p.speed > 0 ? speed(p.speed) : '—'}{p.total && p.speed > 0 ? ' · ' + t('{time} left', { time: duration((p.total - p.downloaded) / p.speed) }) : ''}</span>
    </div>
  </div>
{/snippet}
