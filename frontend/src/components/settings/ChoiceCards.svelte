<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';

  type Choice = { id: string; label: string; desc: string; icon: string; badge?: string; example?: string; big?: boolean };
  let { label, choices, value, name, onpick }: { label: string; choices: Choice[]; value: string; name: string; onpick: (id: string) => void } = $props();

  function key(e: KeyboardEvent) {
    const at = Math.max(0, choices.findIndex((c) => c.id === value));
    const step = e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = choices[(at + step + choices.length) % choices.length];
    onpick(next.id);
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-choice="${next.id}"]`)?.focus();
  }
</script>

<div class="grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-2.5" role="radiogroup" tabindex="-1" aria-label={label} data-choices={name} onkeydown={key}>
  {#each choices as c, i (c.id)}
    {@const on = c.id === value}
    <button
      type="button"
      role="radio"
      aria-checked={on}
      tabindex={on || (i === 0 && !choices.some((x) => x.id === value)) ? 0 : -1}
      data-choice={c.id}
      class="choice-card text-start rounded-[12px] border p-3.5 flex flex-col gap-2 min-w-0 {on ? 'on' : ''}"
      onclick={() => onpick(c.id)}
    >
      <span class="flex items-start gap-2.5">
        <span class="choice-icon {c.big ? 'w-10 h-10' : 'w-8 h-8'} rounded-[9px] flex items-center justify-center flex-shrink-0"><Icon name={c.icon} size={c.big ? 27 : 15} /></span>
        <span class="flex-1 min-w-0 text-[12.5px] font-semibold leading-tight pt-[3px] break-words">{t(c.label)}{#if c.badge}<span class="block text-[10.5px] font-medium text-accent mt-0.5">{t(c.badge)}</span>{/if}</span>
        <span class="choice-dot w-4 h-4 rounded-full border flex items-center justify-center flex-shrink-0 mt-[3px]"></span>
      </span>
      <span class="text-[11.5px] text-muted leading-snug">{t(c.desc)}</span>
      {#if c.example}<span class="text-[11px] mono text-muted mt-auto" dir="ltr">{c.example}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .choice-card {
    border-color: var(--color-line);
    background: color-mix(in srgb, currentColor 2.5%, transparent);
    transition: border-color 0.15s, background-color 0.15s, box-shadow 0.15s;
    cursor: pointer;
  }
  .choice-card:hover {
    border-color: color-mix(in srgb, var(--color-accent) 45%, transparent);
  }
  .choice-card.on {
    border-color: var(--color-accent);
    background: color-mix(in srgb, var(--color-accent) 10%, transparent);
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }
  .choice-icon {
    background: color-mix(in srgb, var(--color-accent) 14%, transparent);
    color: var(--color-accent);
  }
  .choice-dot {
    border-color: color-mix(in srgb, currentColor 35%, transparent);
  }
  .on .choice-dot {
    border-color: var(--color-accent);
    background: radial-gradient(circle, var(--color-accent) 0 45%, transparent 50%);
  }
</style>
