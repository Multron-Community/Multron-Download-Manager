import type { Component } from 'svelte';
import AppearanceSettings from './AppearanceSettings.svelte';
import LanguageSettings from './LanguageSettings.svelte';
import DisplaySettings from './DisplaySettings.svelte';
import GeneralSettings from './GeneralSettings.svelte';
import ShortcutSettings from './ShortcutSettings.svelte';
import FilesSettings from './FilesSettings.svelte';
import ConnectionSettings from './ConnectionSettings.svelte';
import NetworkSettings from './NetworkSettings.svelte';
import TransferSettings from './TransferSettings.svelte';
import SiteLimitSettings from './SiteLimitSettings.svelte';
import RulesSettings from './RulesSettings.svelte';
import SiteRuleSettings from './SiteRuleSettings.svelte';
import BackupSettings from './BackupSettings.svelte';
import RemoteSettings from './RemoteSettings.svelte';
import LoginsSettings from './LoginsSettings.svelte';
import SchedulerSettings from './SchedulerSettings.svelte';
import IntegritySettings from './IntegritySettings.svelte';
import BrowserSettings from './BrowserSettings.svelte';
import MediaSettings from './MediaSettings.svelte';
import TorrentSettings from './TorrentSettings.svelte';
import QueueSettings from './QueueSettings.svelte';
import WatchSettings from './WatchSettings.svelte';
import RssSettings from './RssSettings.svelte';
import AutomationSettings from './AutomationSettings.svelte';
import TrackersSettings from './TrackersSettings.svelte';
import SeedingSettings from './SeedingSettings.svelte';
import TorrentPrivacySettings from './TorrentPrivacySettings.svelte';
import IpFilterSettings from './IpFilterSettings.svelte';
import ComponentsSettings from './ComponentsSettings.svelte';
import CloudSettings from './CloudSettings.svelte';
import PrivacySettings from './PrivacySettings.svelte';
import VirusTotalSettings from './VirusTotalSettings.svelte';
import CaptchaSettings from './CaptchaSettings.svelte';
import SecuritySettings from './SecuritySettings.svelte';
import UpdateSettings from './UpdateSettings.svelte';

export const PAGES: Record<string, Component> = {
  appearance: AppearanceSettings,
  language: LanguageSettings,
  display: DisplaySettings,
  general: GeneralSettings,
  shortcuts: ShortcutSettings,
  files: FilesSettings,
  connection: ConnectionSettings,
  network: NetworkSettings,
  transfer: TransferSettings,
  sitelimits: SiteLimitSettings,
  rules: RulesSettings,
  siterules: SiteRuleSettings,
  backup: BackupSettings,
  remote: RemoteSettings,
  logins: LoginsSettings,
  scheduler: SchedulerSettings,
  integrity: IntegritySettings,
  browser: BrowserSettings,
  media: MediaSettings,
  torrent: TorrentSettings,
  queue: QueueSettings,
  watch: WatchSettings,
  rss: RssSettings,
  automation: AutomationSettings,
  trackers: TrackersSettings,
  seeding: SeedingSettings,
  privacy: TorrentPrivacySettings,
  ipfilters: IpFilterSettings,
  components: ComponentsSettings,
  cloud: CloudSettings,
  anonymity: PrivacySettings,
  virustotal: VirusTotalSettings,
  captcha: CaptchaSettings,
  security: SecuritySettings,
  about: UpdateSettings
};
