<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import { dialog } from '../../lib/dialog';
  import Icon from '../Icon.svelte';

  let note = $state('');
  let busy = $state(false);
  let problem = $state('');
  const target = $derived(app.cloudWrong);

  function close() {
    app.cloudWrong = null;
    note = '';
    problem = '';
  }

  async function send() {
    if (!target || busy) return;
    busy = true;
    problem = '';
    try {
      const r = await api.cloudReportWrong(target.sha256, target.name, target.missed, note);
      app.toast('success', r.status === 'completed' && r.verdict ? t('An analyst has already checked this file: {result}', { result: t(r.verdict === 'malicious' ? 'Threat' : r.verdict === 'suspicious' ? 'Suspicious' : 'Clean') }) : t('Sent. An analyst will look at this file.'));
      close();
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if target}
  <div use:dialog={close} class="fixed inset-0 bg-black/60 backdrop-blur-sm z-[60] flex items-center justify-center p-4" role="presentation">
    <div class="w-full max-w-[440px] bg-menu border border-line rounded-[14px] shadow-2xl p-5 space-y-3" data-cloud-wrong>
      <h2 class="text-[15px] font-semibold flex items-center gap-2"><Icon name="cloud" size={16} />{t('Report a wrong result')}</h2>
      <div class="text-[12px] mono truncate text-muted" title={target.name}>{target.name}</div>
      <p class="text-[12.5px] text-muted leading-relaxed">{target.missed ? t('You think this file is harmful although no threat was found.') : t('You think this file is safe although it was marked as a threat.')} {t('The file name, its SHA-256 and your note are sent to the viruskov.com analysts.')}</p>
      <textarea class="field w-full h-[76px] resize-none" maxlength="500" placeholder={t('Note for the analysts (optional)')} bind:value={note}></textarea>
      {#if problem}<p class="text-[12px] text-bad select-text">{problem}</p>{/if}
      <div class="flex justify-end gap-2 pt-1">
        <button class="btn" onclick={close}>{t('Cancel')}</button>
        <button class="btn btn-accent" disabled={busy} onclick={send}>{t('Send')}</button>
      </div>
    </div>
  </div>
{/if}
