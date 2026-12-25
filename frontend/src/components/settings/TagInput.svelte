<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';

  let { values, label, placeholder = '', name, clean, set }: { values: string[]; label: string; placeholder?: string; name: string; clean: (text: string) => string; set: (values: string[]) => void } = $props();
  let text = $state('');

  function add() {
    const fresh = text.split(/[\s,;]+/).map(clean).filter(Boolean);
    text = '';
    if (fresh.length) set([...new Set([...values, ...fresh])].sort());
  }
</script>

<div class="flex flex-wrap items-center gap-1.5 rounded-[9px] border border-line bg-panel p-1.5 max-w-[560px]" data-tags={name}>
  {#each values as v (v)}
    <span class="h-[24px] ps-2.5 pe-1 rounded-full bg-raised border border-line text-[11.5px] mono flex items-center gap-1">
      <bdi>{v}</bdi>
      <button type="button" class="w-[17px] h-[17px] rounded-full flex items-center justify-center text-dim hover:text-bad cursor-pointer" aria-label={t('Remove {name}', { name: v })} onclick={() => set(values.filter((x) => x !== v))}><Icon name="x" size={10} /></button>
    </span>
  {/each}
  <input
    class="flex-1 min-w-[140px] h-[24px] bg-transparent outline-none text-[12px] mono px-1.5"
    bind:value={text}
    {placeholder}
    aria-label={label}
    spellcheck="false"
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ',' || e.key === ';') {
        e.preventDefault();
        add();
      } else if (e.key === 'Backspace' && !text && values.length) set(values.slice(0, -1));
    }}
    onblur={add}
  />
</div>
