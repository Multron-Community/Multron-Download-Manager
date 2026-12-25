<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { assigned, GROUPS, layout, parts, pressed, restored, SHORTCUTS, usable } from '../../lib/shortcuts';
  import Icon from '../Icon.svelte';
  import { toggle, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  let mac = $derived(app.platform === 'macos');
  let now = $derived(layout(draft.shortcutKeys));
  let changed = $derived(SHORTCUTS.filter((s) => draft.shortcutKeys[s.id] !== undefined || now.get(s.id) !== s.keys));
  let recording = $state<string | null>(null);
  let held = $state('');
  let said = $state<{ id: string; text: string } | null>(null);

  const nameOf = (id: string) => t(SHORTCUTS.find((s) => s.id === id)?.label ?? id);

  function record(id: string) {
    recording = recording === id ? null : id;
    held = '';
    said = null;
  }

  function take({ own, lost }: { own: Record<string, string>; lost: string | null }, id: string) {
    draft.shortcutKeys = own;
    const keys = layout(own).get(id) ?? '';
    said = lost ? { id, text: t('{keys} was used for “{name}”, which now has no shortcut.', { keys: parts(keys, mac).join('+'), name: nameOf(lost) }) } : null;
  }

  const set = (id: string, keys: string) => take(assigned(id, keys, draft.shortcutKeys), id);
  const reset = (id: string) => take(restored(id, draft.shortcutKeys), id);

  function onKey(e: KeyboardEvent) {
    const id = recording;
    if (!id) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'keyup') {
      held = '';
      return;
    }
    const keys = pressed(e, mac);
    if (!keys) {
      held = [(e.ctrlKey || (mac && e.metaKey)) && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean).join('+');
      return;
    }
    if (e.repeat) return;
    recording = null;
    held = '';
    if (keys === 'Escape') return;
    if (usable(keys)) set(id, keys);
    else said = { id, text: t('These keys cannot be used here.') };
  }
</script>

<svelte:window
  onkeydowncapture={onKey}
  onkeyupcapture={onKey}
  onblur={() => (recording = null)}
  onpointerdown={(e) => recording && !(e.target as Element).closest(`[data-shortcut="${recording}"]`) && (recording = null)}
/>

{@render toggle('Keyboard shortcuts and command palette', '', draft.shortcutsEnabled, (v) => (draft.shortcutsEnabled = v))}
<p class="text-[11.5px] text-muted leading-relaxed">{t('Click a shortcut, then press the new keys. Esc cancels.')} {t('In the lists, ↑ and ↓ move the selection, Shift adds to it and Esc clears it.')}</p>

{#each GROUPS as g (g)}
  {@render group(g)}
  <div class={draft.shortcutsEnabled ? '' : 'opacity-60'}>
    {#each SHORTCUTS.filter((s) => s.group === g) as s (s.id)}
      {@const keys = now.get(s.id) ?? ''}
      {@const own = draft.shortcutKeys[s.id] !== undefined || keys !== s.keys}
      <div class="settings-row flex items-center gap-2.5 min-h-[36px] py-1 px-2.5 -mx-2.5 rounded-[9px]">
        <Icon name={s.icon} size={14} class="text-muted flex-shrink-0" />
        <div class="flex-1 min-w-0">
          <div class="text-[12.5px] leading-snug">{t(s.label)}</div>
          {#if said?.id === s.id}<div class="text-[11px] text-warn leading-snug" role="status">{said.text}</div>{/if}
        </div>
        {#if own}
          <button type="button" class="icon-btn flex-shrink-0" title={t('Reset')} aria-label={`${t('Reset')}: ${t(s.label)}`} data-shortcut-reset={s.id} onclick={() => reset(s.id)}><Icon name="refresh" size={12} /></button>
        {/if}
        {#if keys}
          <button type="button" class="icon-btn flex-shrink-0" title={t('Clear')} aria-label={`${t('Clear')}: ${t(s.label)}`} data-shortcut-clear={s.id} onclick={() => set(s.id, '')}><Icon name="x" size={12} /></button>
        {/if}
        <button
          type="button"
          data-shortcut={s.id}
          aria-label={`${t(s.label)}: ${recording === s.id ? t('Press the new keys…') : parts(keys, mac).join('+') || t('Not set')}`}
          class="min-w-[132px] min-h-[28px] px-2 py-0.5 rounded-[8px] border flex items-center justify-center gap-1 flex-shrink-0 cursor-pointer text-[11.5px] {recording === s.id ? 'border-accent bg-accent/15 text-accent' : 'border-line bg-panel hover:border-muted/60'}"
          onclick={() => record(s.id)}
        >
          {#if recording === s.id}
            {held ? parts(held, mac).join('+') + '+…' : t('Press the new keys…')}
          {:else if keys}
            {#each parts(keys, mac) as k, i (i)}<kbd class="min-w-[20px] px-1.5 py-[1px] rounded-[5px] border border-line bg-raised text-[11px] text-center">{k}</kbd>{/each}
          {:else}
            <span class="text-muted">{t('Not set')}</span>
          {/if}
        </button>
      </div>
    {/each}
  </div>
{/each}

<button type="button" class="btn mt-4" data-shortcut-reset-all disabled={!changed.length} onclick={() => { draft.shortcutKeys = {}; said = null; }}><Icon name="refresh" size={12} />{t('Reset all shortcuts')}</button>
