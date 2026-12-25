<script lang="ts">
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle } from './parts.svelte';

  const draft = $derived(page.draft!);
</script>

{@render toggle('Ask for a SHA-256 before every download', 'The New Task dialog asks for the expected SHA-256 of each file (browser downloads open the dialog too). When the download finishes the file is hashed and compared automatically; a mismatch marks the download as failed.', draft.askSha256, (v) => (draft!.askSha256 = v))}
{@render toggle('Find checksums automatically', 'Looks for "<file>.sha256", "SHA256SUMS" and similar files next to the download and fills the expected hash in for you.', draft.autoDetectSha256, (v) => (draft!.autoDetectSha256 = v))}
<p class="text-[11px] text-muted mt-3">{t('Torrents are always verified piece by piece with the hashes in the torrent itself.')}</p>
