<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { lock } from '../../lib/lock.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('virustotal', () => ({
    showVtKey: false
  }));
</script>

<p class="text-[11.5px] text-muted leading-relaxed mb-1">{t('Check a finished download with more than 70 antivirus engines on VirusTotal. Only the file’s SHA-256 fingerprint is sent first. If VirusTotal does not know the file yet, you are asked before it is uploaded. Get a free API key on virustotal.com (your profile → API key); it allows 4 checks a minute and 500 a day.')}</p>
<div class="flex gap-2 max-w-[560px]">
  <input class="field mono flex-1 min-w-0" type={own.showVtKey ? 'text' : 'password'} autocomplete="off" spellcheck="false" placeholder={t('VirusTotal API key')} bind:value={draft.virustotalKey} />
  <button class="btn" type="button" onclick={() => (own.showVtKey = !own.showVtKey)}>{own.showVtKey ? t('Hide') : t('Show')}</button>
</div>
<div class="grid grid-cols-2 gap-2 max-w-[620px] mt-3">
  <div class="rounded-[10px] border p-3 {draft.virustotalKey ? 'border-line' : 'border-accent/50 bg-accent/5'}">
    <div class="text-[12.5px] font-semibold flex items-center gap-1.5"><Icon name="globe" size={12} />{t('Without a key')}</div>
    <p class="text-[11.5px] text-muted mt-1 leading-snug">{t('The button opens the file’s page on virustotal.com in your browser. Only its fingerprint is sent; if VirusTotal knows the file, the results show right away.')}</p>
  </div>
  <div class="rounded-[10px] border p-3 {draft.virustotalKey ? 'border-accent/50 bg-accent/5' : 'border-line'}">
    <div class="text-[12.5px] font-semibold flex items-center gap-1.5"><Icon name="lock" size={12} />{t('With a key')}</div>
    <p class="text-[11.5px] text-muted mt-1 leading-snug">{t('The results show inside Multron Download Manager, and a file VirusTotal does not know yet can be uploaded after you agree.')}</p>
  </div>
</div>
{@render toggle('Show the VirusTotal button', 'On by default. Finished downloads get a VirusTotal button next to the scan button, with or without a key.', draft.virustotalButton, (v) => (draft!.virustotalButton = v))}
