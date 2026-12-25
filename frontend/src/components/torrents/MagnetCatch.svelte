<script lang="ts">
  import type { Download } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    item: Download;
    compact?: boolean;
    tone?: string;
  }
  let { item, compact = false, tone = '' }: Props = $props();
  let caught = $state<'ok' | 'drop' | null>(null);
  let waiting = $derived(item.phase === 'metadata' && !item.error && item.status !== 'failed' && item.status !== 'paused');
  let playing = $derived(!!caught || waiting);
  let played = $state(false);
  $effect(() => {
    if (playing) played = true;
  });
  let catchTimer: ReturnType<typeof setTimeout> | undefined;
  let lastPhase: string | null | undefined = undefined;
  let lastFailed: boolean | undefined = undefined;
  function playCatch(kind: 'ok' | 'drop') {
    caught = kind;
    clearTimeout(catchTimer);
    catchTimer = setTimeout(() => (caught = null), 1900);
  }
  $effect(() => {
    const phase = item.phase;
    const failed = item.status === 'failed' || !!item.error;
    const was = lastPhase;
    const wasFailed = lastFailed;
    lastPhase = phase;
    lastFailed = failed;
    if (failed) {
      if (wasFailed === false) playCatch('drop');
      return;
    }
    if (phase === 'metadata') return;
    const justAdded = was === undefined && Date.now() - item.createdAt < 8000;
    if (was === 'metadata' || justAdded) playCatch('ok');
  });
  $effect(() => () => clearTimeout(catchTimer));
</script>

{#snippet scene()}
  <span class="magnet-catch absolute inset-0 rounded-[10px] {caught === 'drop' ? 'is-drop' : caught ? '' : 'is-wait'}" aria-hidden="true"><span class="magnet-catch-magnet absolute left-[2px] bottom-[2px] flex"><Icon name="magnet" size={18} /></span><span class="magnet-catch-bucket absolute right-[3px] bottom-[5px] flex text-fg-soft"><Icon name="bucket" size={9} /></span></span>
{/snippet}

{#if compact}
  <span class="magnet-mark {playing ? 'is-playing' : played ? 'was-playing' : ''} {tone}">
    <span class="magnet-mark-still"><Icon name="magnet" size={13} /></span>
    {#if playing}<span class="magnet-mark-stage">{@render scene()}</span>{/if}
  </span>
{:else if playing}
  {@render scene()}
{/if}
