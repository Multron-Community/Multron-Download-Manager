<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import SchedulePanel from './SchedulePanel.svelte';
  import { page } from '../../lib/settings-page.svelte';

  const draft = $derived(page.draft!);

  async function holdSchedule(until: number) {
    if (!app.settings || !draft) return;
    draft.scheduleHoldUntil = until;
    await app.saveSettings({ ...app.settings, scheduleHoldUntil: until });
  }
</script>

<SchedulePanel {draft} set={(patch) => Object.assign(draft!, patch)} onHold={holdSchedule} />
