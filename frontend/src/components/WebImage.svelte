<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/store.svelte';
  import { picture } from '../lib/pictures';

  let { src, class: cls = '', lazy = false, children }: { src: string; class?: string; lazy?: boolean; children?: Snippet } = $props();
  let shown = $state('');
  let near = $state(false);
  let holder = $state<HTMLElement>();
  let wanted = $derived(app.settings?.webPictures !== false && (near || !lazy));

  $effect(() => {
    if (!lazy || !holder || near) return;
    const eye = new IntersectionObserver((seen) => (near ||= seen.some((s) => s.isIntersecting)), { rootMargin: '200px' });
    eye.observe(holder);
    return () => eye.disconnect();
  });

  $effect(() => {
    shown = '';
    if (!wanted || !src) return;
    let alive = true;
    picture(src).then((u) => alive && (shown = u)).catch(() => {});
    return () => {
      alive = false;
    };
  });
</script>

{#if shown}
  <img src={shown} alt="" class={cls} onerror={() => (shown = '')} />
{:else if lazy}
  <span bind:this={holder} class="flex items-center justify-center w-full h-full">{@render children?.()}</span>
{:else}
  {@render children?.()}
{/if}
