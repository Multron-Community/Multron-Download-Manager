<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import { bytes } from '../../lib/format';
  import { VirtualList } from '../../lib/virtual.svelte';
  import { filesToCheck } from '../../lib/torrents';
  import Icon from '../Icon.svelte';

  let search = $state('');
  const item = $derived(app.vtFilesFor ? app.downloads.find((d) => d.id === app.vtFilesFor) : undefined);
  const files = $derived(item ? filesToCheck(item, search) : []);
  const virtual = new VirtualList(38, 0, 8);
  const keys = $derived(files.map((f) => f.name));
  const slice = $derived(virtual.slice(keys));
  const shown = $derived(files.slice(slice.start, slice.end));

  function close() {
    app.vtFilesFor = null;
    search = '';
  }
</script>

{#if item}
  <div use:dialog={close} class="fixed inset-0 bg-black/60 backdrop-blur-sm z-50 flex items-center justify-center p-4" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="w-full max-w-[620px] max-h-[80vh] bg-menu border border-line rounded-[14px] shadow-2xl p-5 flex flex-col gap-3" role="dialog" aria-modal="true" aria-label="VirusTotal" data-vt-files>
      <div class="flex items-start gap-2">
        <h2 class="text-[15px] font-semibold flex items-center gap-2 flex-1 min-w-0"><Icon name="virus" size={16} />{t('Which file should VirusTotal check?')}</h2>
        <button type="button" class="icon-btn" title={t('Close')} aria-label={t('Close')} onclick={close}><Icon name="x" size={13} /></button>
      </div>
      <p class="text-[12.5px] text-muted leading-relaxed">{t('VirusTotal checks one file at a time. Programs, scripts and archives are listed first.')}</p>
      <input class="field w-full" placeholder={t('Search')} bind:value={search} />
      <div class="flex-1 min-h-[80px] overflow-y-auto rounded-[10px] border border-line" use:virtual.scroll>
        <div use:virtual.body style="padding-top: {slice.top}px; padding-bottom: {slice.bottom}px">
          {#each shown as f (f.name)}
            <div use:virtual.measure={f.name} class="h-[38px] px-3 flex items-center gap-2 text-[12px] hover:bg-hover">
              <Icon name={f.risky ? 'alert' : 'file'} size={12} class={f.risky ? 'text-warn' : 'text-dim'} />
              <span class="truncate flex-1" title={f.name}>{f.name}</span>
              <span class="text-dim tabular-nums whitespace-nowrap">{bytes(f.length)}</span>
              <button type="button" class="chip-btn" disabled={app.vtBusy !== null} onclick={() => app.virusTotal(item, f.name)}>
                {#if app.vtBusy === `${item.id}/${f.name}`}<Icon name="refresh" size={12} class="animate-spin" />{:else}<Icon name="virus" size={12} />{/if}VirusTotal
              </button>
            </div>
          {/each}
        </div>
      </div>
    </div>
  </div>
{/if}
