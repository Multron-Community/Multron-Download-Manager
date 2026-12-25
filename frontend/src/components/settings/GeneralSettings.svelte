<script lang="ts">
  import { play } from '../../lib/sounds';
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { toggle, group } from './parts.svelte';

  const draft = $derived(page.draft!);

  let startupLabel = $derived(
    app.platform === 'windows' ? t('Start with Windows') : app.platform === 'macos' ? t('Open at login') : t('Start when I log in')
  );

  let startupHint = $derived(
    app.platform === 'windows'
      ? t('Adds Multron Download Manager to the Windows startup apps (Settings › Apps › Startup). It starts hidden in the tray so browser downloads always work.')
      : app.platform === 'macos'
        ? t('Adds Multron Download Manager to Login Items (System Settings › General › Login Items). It starts hidden in the menu bar so browser downloads always work.')
        : t('Adds an autostart entry (~/.config/autostart) that GNOME, KDE, Xfce and other desktops run at login. Multron Download Manager starts hidden in the tray.')
  );
</script>

{@render toggle('Keep the computer awake while downloading', 'On by default. The computer does not go to sleep while a download is running. The screen can still turn off.', draft.preventSleep, (v) => (draft!.preventSleep = v))}
{@render group('Startup')}
{@render toggle(startupLabel, startupHint, draft.launchAtStartup, (v) => (draft!.launchAtStartup = v))}
{@render toggle('Start minimized to the tray', '', draft.startMinimized, (v) => (draft!.startMinimized = v))}
{@render toggle('Resume unfinished downloads on startup', '', draft.resumeOnStartup, (v) => (draft!.resumeOnStartup = v))}
{@render group('Shutdown')}
{@render toggle('Keep running in the background when the window is closed', 'Downloads, seeding and the browser bridge keep working. Quit from the tray icon.', draft.closeToTray, (v) => (draft!.closeToTray = v))}
{@render toggle('Show notifications', 'When downloads finish, fail or a SHA-256 check completes.', draft.notifications, (v) => (draft!.notifications = v))}
<div class="flex items-start gap-2">
  <div class="flex-1">{@render toggle('Play a sound when a download finishes', 'On by default. A short chime plays when a download is complete.', draft.soundOnComplete, (v) => (draft!.soundOnComplete = v))}</div>
  <button type="button" class="btn !h-[26px] !text-[11.5px] mt-[6px]" onclick={() => play('done')}>{t('Test')}</button>
</div>
<div class="flex items-start gap-2">
  <div class="flex-1">{@render toggle('Play a sound when a download fails', 'A lower tone plays when a download fails.', draft.soundOnFail, (v) => (draft!.soundOnFail = v))}</div>
  <button type="button" class="btn !h-[26px] !text-[11.5px] mt-[6px]" onclick={() => play('failed')}>{t('Test')}</button>
</div>
{@render toggle('Show a notice when a download starts or ends', 'A card in the corner of the screen when a download starts, finishes or fails, also when Multron Download Manager is in the background or minimized.', draft.downloadNotices, (v) => (draft!.downloadNotices = v))}
{@render toggle('Show a notice when a scan finishes', 'A card in the corner of the screen with the result of the Multron Cloud scan.', draft.scanNotices, (v) => (draft!.scanNotices = v))}
{@render toggle('Also show notices inside the window', 'Off by default. While the window is in front, the cards appear inside it instead of the corner of the screen.', draft.inAppNotices, (v) => (draft!.inAppNotices = v))}
