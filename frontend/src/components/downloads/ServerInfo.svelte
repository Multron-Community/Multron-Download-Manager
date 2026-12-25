<script lang="ts">
  import { i18n } from '../../lib/i18n.svelte';
  import { countryName, pingTone } from '../../lib/server';

  let { country = null, ms = null, title = '' }: { country?: string | null; ms?: number | null; title?: string } = $props();

  const tones = { ok: 'text-ok', warn: 'text-warn', bad: 'text-bad' };
</script>

<span class="inline-flex items-center gap-[5px]" dir="ltr" data-server-info title={title || countryName(country, i18n.lang)}>
  {#if country}<span class="mono text-[9.5px] leading-none font-semibold px-[4px] py-[2px] rounded-[4px] bg-raised border border-line text-fg-soft" data-country={country}>{country}</span>{/if}
  {#if ms}<span class={tones[pingTone(ms)]} data-ping>{ms} ms</span>{/if}
</span>
