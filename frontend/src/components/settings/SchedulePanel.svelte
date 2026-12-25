<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { i18n, t } from '../../lib/i18n.svelte';
  import { CELLS, HOURS, cellAt, dayBar, hourOf, modeOf, nextChange, paint, ready, stateAt, weekday, type Hour, type Mode } from '../../lib/schedule';
  import type { Settings } from '../../types';
  import Icon from '../Icon.svelte';
  import ChoiceCards from './ChoiceCards.svelte';

  let { draft, set, onHold }: { draft: Settings; set: (patch: Partial<Settings>) => void; onHold: (until: number) => void } = $props();

  const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  const BRUSHES: { id: Hour; label: string; icon: string }[] = [
    { id: '0', label: 'Full speed', icon: 'bolt' },
    { id: '1', label: 'Slow', icon: 'turtle' },
    { id: '2', label: 'Downloads wait', icon: 'pause' }
  ];
  const MODES = [
    { id: 'off', label: 'No schedule', icon: 'play', desc: 'Downloads start as soon as it is their turn, at any time of the day.' },
    { id: 'times', label: 'Fixed times', icon: 'clock', desc: 'Start and stop downloads at a set time, and slow them down between two times.' },
    { id: 'week', label: 'Weekly plan', icon: 'plan', desc: 'Paint every hour of the week: full speed, slow, or downloads wait.' }
  ];

  let now = $state(new Date());
  let brush = $state<Hour>('2');
  let from = $state<number | null>(null);
  let to = $state(0);
  let focus = $state(0);
  let mode = $derived(modeOf(draft));
  let held = $derived(draft.scheduleHoldUntil > now.getTime());
  let level = $derived(stateAt(draft, now));
  let next = $derived(nextChange(draft, now));
  let bar = $derived(dayBar(draft, now));
  let tone = $derived(held || mode === 'off' ? 'off' : level === '2' ? 'wait' : level === '1' ? 'slow' : 'full');
  let preview = $derived(from === null ? draft.weekPlan : paint(draft.weekPlan, from, to, brush));
  let marker = $derived(((now.getHours() * 60 + now.getMinutes()) / (HOURS * 60)) * 100);

  const clock = (d: Date) => d.toLocaleTimeString(i18n.lang, { hour: '2-digit', minute: '2-digit' });
  const when = (d: Date) => (d.toDateString() === now.toDateString() ? clock(d) : `${d.toLocaleDateString(i18n.lang, { weekday: 'long' })} ${clock(d)}`);

  let title = $derived(
    held ? t('The schedule rests until {time}', { time: when(new Date(draft.scheduleHoldUntil)) })
    : mode === 'off' ? t('No schedule')
    : level === '2' ? t('Downloads wait')
    : level === '1' ? t('Slow')
    : t('Full speed')
  );
  let line = $derived(
    held ? t('Downloads run at full speed until then.')
    : mode === 'off' ? t('Downloads start as soon as it is their turn, at any time of the day.')
    : !next ? t('Nothing changes in the next 7 days.')
    : next.to === 'start' ? t('Downloads start: {time}', { time: when(next.at) })
    : next.to === 'stop' ? t('Downloads stop: {time}', { time: when(next.at) })
    : next.to === 'slow' ? t('Slow from: {time}', { time: when(next.at) })
    : next.to === 'wait' ? t('Downloads wait from: {time}', { time: when(next.at) })
    : t('Full speed from: {time}', { time: when(next.at) })
  );

  onMount(() => {
    const timer = setInterval(() => (now = new Date()), 15000);
    return () => clearInterval(timer);
  });

  function pick(id: string) {
    const m = id as Mode;
    if (m === 'off') set({ weekPlanEnabled: false, schedulerEnabled: false, altScheduleEnabled: false });
    else if (m === 'week') set({ weekPlanEnabled: true });
    else set({ weekPlanEnabled: false, schedulerEnabled: draft.schedulerEnabled || !draft.altScheduleEnabled });
  }

  function flip(key: 'schedulerDays' | 'altScheduleDays', d: number) {
    const days = new Set(draft[key]);
    if (!days.delete(d)) days.add(d);
    set({ [key]: [...days].sort() });
  }

  function finish() {
    if (from === null) return;
    set({ weekPlan: preview });
    from = null;
  }

  function touch(e: PointerEvent) {
    if (from === null) return;
    const cell = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-cell]')?.dataset.cell;
    if (cell) to = Number(cell);
  }

  function key(e: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: HOURS, ArrowUp: -HOURS }[e.key];
    if (step) {
      e.preventDefault();
      focus = (focus + step + CELLS) % CELLS;
      (e.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-cell="${focus}"]`)?.focus();
    } else if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      set({ weekPlan: paint(draft.weekPlan, focus, focus, brush) });
    }
  }

  function nameOf(cell: number) {
    const h = cell % HOURS;
    return `${t(DAYS[Math.floor(cell / HOURS)])} ${String(h).padStart(2, '0')}:00, ${t(BRUSHES[Number(hourOf(preview, cell))].label)}`;
  }
</script>

<svelte:window onpointerup={finish} onpointermove={touch} />

{#snippet days(slow: boolean)}
  {@const name = slow ? 'altScheduleDays' : 'schedulerDays'}
  <div class="flex gap-1.5 flex-wrap" role="group">
    {#each DAYS as day, i (day)}
      <button type="button" aria-pressed={draft[name].includes(i)} class="h-[28px] px-3 rounded-full border text-[12px] cursor-pointer transition-colors {draft[name].includes(i) ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover'}" onclick={() => flip(name, i)}>{t(day)}</button>
    {/each}
  </div>
{/snippet}

<section class="plan-hero rounded-[16px] border p-5 mb-4 {tone}" data-plan-state={tone}>
  <div class="flex items-center gap-4 flex-wrap">
    <span class="plan-badge w-[58px] h-[58px] rounded-full flex items-center justify-center flex-shrink-0"><Icon name={tone === 'wait' ? 'pause' : tone === 'slow' ? 'turtle' : tone === 'full' ? 'bolt' : 'clock'} size={26} /></span>
    <div class="flex-1 min-w-[200px]" aria-live="polite">
      <h3 class="text-[16px] font-semibold leading-snug break-words">{title}</h3>
      <p class="text-[12px] text-muted mt-1 break-words" data-plan-next>{line}</p>
    </div>
    {#if held}
      <button class="btn" data-plan-hold="off" onclick={() => onHold(0)}><Icon name="play" size={13} />{t('Use the schedule again')}</button>
    {:else if mode !== 'off'}
      <button class="btn" data-plan-hold="on" onclick={() => onHold(now.getTime() + 24 * 3600 * 1000)}><Icon name="pause" size={13} />{t('Skip the next 24 hours')}</button>
    {/if}
  </div>
  {#if mode !== 'off'}
    <div class="mt-4" dir="ltr" aria-hidden="true">
      <div class="relative flex gap-[2px] h-[18px]">
        {#each bar as h, i (i)}<span class="plan-cell flex-1 rounded-[3px]" data-hour={h}></span>{/each}
        <span class="plan-now absolute -top-[3px] -bottom-[3px] w-[2px] rounded-full" style="left: {marker}%"></span>
      </div>
      <div class="flex justify-between text-[10px] text-dim mono mt-1"><span>00</span><span>06</span><span>12</span><span>18</span><span>24</span></div>
    </div>
  {/if}
</section>

<ChoiceCards name="schedule-mode" label={t('Schedule')} choices={MODES} value={mode} onpick={pick} />

{#if mode === 'week'}
  <div class="rounded-[12px] border border-line bg-panel p-4 max-[1000px]:p-2.5 mt-3" data-week-plan>
    <div class="flex items-center gap-2 flex-wrap mb-3">
      <div class="flex gap-1.5 flex-wrap" role="radiogroup" aria-label={t('Weekly plan')}>
        {#each BRUSHES as b (b.id)}
          <button type="button" role="radio" aria-checked={brush === b.id} data-brush={b.id} class="plan-brush h-[30px] px-3 rounded-[8px] border text-[12px] flex items-center gap-1.5 cursor-pointer {brush === b.id ? 'on' : ''}" onclick={() => (brush = b.id)}><span class="plan-cell w-3 h-3 rounded-[3px]" data-hour={b.id}></span>{t(b.label)}</button>
        {/each}
      </div>
      <select class="field !w-auto !h-[30px] ms-auto text-[12px]" data-ready-plan aria-label={t('Ready-made plans')} value="" onchange={(e) => { const v = e.currentTarget.value; if (v) set({ weekPlan: ready(v as 'full' | 'night' | 'work') }); e.currentTarget.value = ''; }}>
        <option value="">{t('Ready-made plans')}</option>
        <option value="night">{t('Only at night')}</option>
        <option value="work">{t('Slow during working hours')}</option>
        <option value="full">{t('Full speed all week')}</option>
      </select>
    </div>
    <div class="plan-grid select-none" dir="ltr" role="grid" tabindex="-1" aria-label={t('Weekly plan')} onkeydown={key}>
      <div class="plan-row" role="row">
        <span></span>
        {#each { length: HOURS } as _, h (h)}
          <button type="button" tabindex="-1" class="plan-label text-[9.5px] mono text-dim hover:text-white cursor-pointer" aria-label={`${String(h).padStart(2, '0')}:00`} data-column={h} onclick={() => set({ weekPlan: paint(draft.weekPlan, h, 6 * HOURS + h, brush) })}>{h % 3 === 0 ? String(h).padStart(2, '0') : '·'}</button>
        {/each}
      </div>
      {#each DAYS as day, d (day)}
        <div class="plan-row" role="row">
          <button type="button" tabindex="-1" class="text-[11px] text-muted text-start hover:text-white cursor-pointer truncate {weekday(now) === d ? 'font-semibold text-white' : ''}" data-day={d} onclick={() => set({ weekPlan: paint(draft.weekPlan, d * HOURS, d * HOURS + HOURS - 1, brush) })}>{t(day)}</button>
          {#each { length: HOURS } as _, h (h)}
            {@const cell = d * HOURS + h}
            <button
              type="button"
              role="gridcell"
              data-cell={cell}
              data-hour={hourOf(preview, cell)}
              tabindex={focus === cell ? 0 : -1}
              class="plan-cell rounded-[3px] cursor-pointer {cellAt(now) === cell ? 'is-now' : ''}"
              title={nameOf(cell)}
              aria-label={nameOf(cell)}
              onpointerdown={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).releasePointerCapture?.(e.pointerId); from = to = focus = cell; }}
            ></button>
          {/each}
        </div>
      {/each}
    </div>
    <p class="text-[11px] text-muted mt-3 leading-snug">{t('Drag over the hours to paint them. Click a day or an hour to paint the whole row or column. Downloads and torrents that wait go on by themselves afterwards; “Start now” ignores the plan.')}</p>
  </div>
{:else if mode === 'times'}
  <div class="rounded-[12px] border border-line bg-panel mt-3 divide-y divide-line/60">
    <div class="p-4 space-y-3">
      <label class="flex items-start gap-3 cursor-pointer">
        <input type="checkbox" class="toggle mt-[1px]" data-scheduler checked={draft.schedulerEnabled} onchange={(e) => set({ schedulerEnabled: e.currentTarget.checked })} />
        <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Start and stop downloads on a schedule')}</span><span class="text-[11px] text-muted leading-snug">{t('Off by default. At the start time the queue starts by itself, for example at night when the line is free. With “Download later” in the new download window you put downloads into this queue without starting them.')}</span></span>
      </label>
      <div class="space-y-3 {draft.schedulerEnabled ? '' : 'opacity-45 pointer-events-none'}">
        <div class="flex items-center gap-3 flex-wrap">
          <label class="flex items-center gap-2"><span class="label">{t('Start at')}</span><input type="time" class="field !w-[120px]" data-start value={draft.schedulerStart} oninput={(e) => e.currentTarget.value && set({ schedulerStart: e.currentTarget.value })} /></label>
          <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" checked={draft.schedulerStopEnabled} onchange={(e) => set({ schedulerStopEnabled: e.currentTarget.checked })} />{t('Stop at')}</label>
          <input type="time" aria-label={t('Stop at')} class="field !w-[120px] {draft.schedulerStopEnabled ? '' : 'opacity-45 pointer-events-none'}" value={draft.schedulerStop} oninput={(e) => e.currentTarget.value && set({ schedulerStop: e.currentTarget.value })} />
        </div>
        {@render days(false)}
        <div class="flex gap-2 flex-wrap">
          {#each [{ id: 'later', label: 'Only downloads added with “Download later”' }, { id: 'all', label: 'Every paused download' }] as opt (opt.id)}
            <button type="button" aria-pressed={draft.schedulerScope === opt.id} class="min-h-[32px] px-3 py-1 rounded-[8px] border text-[12px] cursor-pointer transition-colors {draft.schedulerScope === opt.id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => set({ schedulerScope: opt.id as 'later' | 'all' })}>{t(opt.label)}</button>
          {/each}
        </div>
        <label class="flex items-start gap-3 cursor-pointer">
          <input type="checkbox" class="toggle mt-[1px]" data-catch-up checked={draft.schedulerCatchUp} onchange={(e) => set({ schedulerCatchUp: e.currentTarget.checked })} />
          <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Make up for a missed start')}</span><span class="text-[11px] text-muted leading-snug">{t('On by default. If the computer was off or asleep at the start time, downloads start as soon as the app runs again, unless the stop time has passed.')}</span></span>
        </label>
        <p class="text-[11px] text-muted leading-snug">{t('The queue keeps its order and runs as many downloads at once as Connection → simultaneous downloads allows. “When downloads finish” can shut down or put the computer to sleep afterwards.')}</p>
      </div>
    </div>
    <div class="p-4 space-y-3">
      <label class="flex items-start gap-3 cursor-pointer">
        <input type="checkbox" class="toggle mt-[1px]" data-alt-schedule checked={draft.altScheduleEnabled} onchange={(e) => set({ altScheduleEnabled: e.currentTarget.checked })} />
        <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Switch to alternative limits automatically')}</span><span class="text-[11px] text-muted leading-snug">{t('For example during working hours or at night.')}</span></span>
      </label>
      <div class="space-y-3 {draft.altScheduleEnabled ? '' : 'opacity-45 pointer-events-none'}">
        <div class="flex items-center gap-3 flex-wrap">
          <label class="flex items-center gap-2"><span class="label">{t('From')}</span><input type="time" class="field !w-[120px]" value={draft.altScheduleFrom} oninput={(e) => e.currentTarget.value && set({ altScheduleFrom: e.currentTarget.value })} /></label>
          <label class="flex items-center gap-2"><span class="label">{t('To')}</span><input type="time" class="field !w-[120px]" value={draft.altScheduleTo} oninput={(e) => e.currentTarget.value && set({ altScheduleTo: e.currentTarget.value })} /></label>
        </div>
        {@render days(true)}
        <p class="text-[11px] text-muted">{t('A range that ends earlier than it starts runs over midnight.')}</p>
      </div>
    </div>
  </div>
{/if}

<div class="rounded-[12px] border border-line bg-panel mt-3 p-4 space-y-3">
  <div class="flex items-start gap-3">
    <span class="plan-slow w-8 h-8 rounded-[9px] flex items-center justify-center flex-shrink-0"><Icon name="turtle" size={16} /></span>
    <span class="flex flex-col gap-[2px] flex-1"><span class="text-[12.5px] font-semibold">{t('Alternative speed limits')}</span><span class="text-[11px] text-muted leading-snug">{t('How fast “Slow” is.')} {t('Apply to every download and torrent while active. 0 = unlimited.')}</span></span>
  </div>
  <div class="grid grid-cols-2 gap-4 max-w-[440px]">
    <label class="flex flex-col gap-1"><span class="label">{t('Alternative download limit (KB/s)')}</span><input type="number" min="0" class="field" data-alt-down value={draft.altDownloadLimit} oninput={(e) => set({ altDownloadLimit: Math.max(0, Number(e.currentTarget.value) || 0) })} /></label>
    <label class="flex flex-col gap-1"><span class="label">{t('Alternative upload limit (KB/s)')}</span><input type="number" min="0" class="field" value={draft.altUploadLimit} oninput={(e) => set({ altUploadLimit: Math.max(0, Number(e.currentTarget.value) || 0) })} /></label>
  </div>
  <label class="flex items-start gap-3 cursor-pointer">
    <input type="checkbox" class="toggle mt-[1px]" checked={draft.altSpeedEnabled} onchange={(e) => set({ altSpeedEnabled: e.currentTarget.checked })} />
    <span class="flex flex-col gap-[2px]"><span class="text-[12.5px]">{t('Use alternative speed limits now')}</span><span class="text-[11px] text-muted">{t('Same as the turtle button in the status bar.')}</span></span>
  </label>
</div>
<p class="text-[11px] text-muted mt-3 flex items-start gap-2"><Icon name="info" size={13} class="text-accent flex-shrink-0 mt-[1px]" /><span>{t('One download can also have its own start time: right-click it and choose “Start at a set time…”.')}</span></p>

<style>
  .plan-hero {
    --tone: var(--color-accent);
    border-color: color-mix(in srgb, var(--tone) 32%, transparent);
    background:
      radial-gradient(120% 140% at 0% 0%, color-mix(in srgb, var(--tone) 16%, transparent), transparent 60%),
      color-mix(in srgb, var(--tone) 4%, transparent);
  }
  .plan-hero.full { --tone: var(--color-ok); }
  .plan-hero.slow { --tone: var(--color-warn); }
  .plan-hero.wait { --tone: var(--color-accent); }
  .plan-hero.off { --tone: var(--color-muted); }
  .plan-badge {
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 14%, transparent);
    box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--tone) 55%, transparent);
  }
  .plan-slow {
    color: var(--color-warn);
    background: color-mix(in srgb, var(--color-warn) 14%, transparent);
  }
  .plan-grid {
    display: flex;
    flex-direction: column;
    gap: 3px;
    touch-action: none;
  }
  .plan-row {
    display: grid;
    grid-template-columns: 44px repeat(24, minmax(0, 1fr));
    gap: 2px;
    align-items: center;
  }
  @media (max-width: 1000px) {
    .plan-grid { margin-inline: -6px; }
    .plan-row { gap: 1px; }
  }
  .plan-row .plan-cell { height: 20px; }
  .plan-label { text-align: center; }
  .plan-cell { background: color-mix(in srgb, var(--color-ok) 55%, transparent); }
  .plan-cell[data-hour='1'] { background: color-mix(in srgb, var(--color-warn) 75%, transparent); }
  .plan-cell[data-hour='2'] {
    background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--color-muted) 40%, transparent) 0 3px, color-mix(in srgb, var(--color-muted) 18%, transparent) 3px 6px);
  }
  .plan-cell.is-now { box-shadow: 0 0 0 1.5px var(--color-accent); }
  button.plan-cell:hover { filter: brightness(1.25); }
  button.plan-cell:focus-visible { outline: 2px solid var(--color-accent); outline-offset: 1px; }
  .plan-now { background: var(--color-accent); }
  .plan-brush { border-color: var(--color-line); color: var(--color-muted); }
  .plan-brush.on { border-color: var(--color-accent); color: inherit; box-shadow: inset 0 0 0 1px var(--color-accent); }
</style>
