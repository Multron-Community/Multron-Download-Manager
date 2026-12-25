import { answerTypes, downloads, responses, richSample, settings } from './sample-app.mjs';

const LONG = richSample('string', 0, 'name');
const KEEP_OFF = /lock|hideNames|privateNames|startMinimized|motion|compact|torrentsInList/i;
const KEEP_LIST = ['effectsOff', 'drawCustomOff', 'sidebarLayout', 'sidebarHidden', 'torrentColumns', 'schedulerDays', 'altScheduleDays', 'searchEnabled', 'searchDisabled', 'searchMatchTitles', 'categoryOrder'];
const CHOICES = { proxyMode: 'manual', proxyType: 'socks5', drawQuality: 'custom', siteListMode: 'block', cloudSchedule: 'daily', accentColor: 'custom', accentCustom: '#2f8bff', archiveAfterExtract: 'shred', seedLimitAction: 'remove', proxyHost: 'proxy.example.org', userAgent: LONG, virustotalKey: 'a'.repeat(64) };
const QUIET = ['mandatory_update_status', 'take_pending', 'notice_list', 'playback_status', 'apply_appearance', 'app_lock_set', 'app_lock_check', 'starting_steps', 'ask_request', 'ask_progress', 'language_list', 'language_strings', 'language_reload'];

const rich = richSample('Settings');

export const fullSettings = Object.fromEntries(
  Object.entries(settings).map(([key, value]) => {
    if (key in CHOICES) return [key, CHOICES[key]];
    if (typeof value === 'boolean') return [key, KEEP_OFF.test(key) ? value : true];
    if (Array.isArray(value) && !value.length && !KEEP_LIST.includes(key) && Array.isArray(rich[key])) return [key, rich[key]];
    if (typeof value === 'string' && !value && /Dir$|Folder$|Command$|Source/.test(key)) return [key, '/home/user/Downloads/A folder with a long name/and another one'];
    return [key, value];
  })
);

export const fullResponses = Object.fromEntries(Object.entries(responses).map(([cmd, plain]) => [cmd, QUIET.includes(cmd) ? plain : richSample(answerTypes[cmd]) ?? plain]));

export const fullDownloads = downloads.map((d, i) => ({ ...d, name: i % 3 ? `${LONG.slice(0, -4)}.${d.name.split('.').pop()}` : d.name, tags: ['linux', 'a tag with a really long name', 'work'], note: LONG, error: d.error && `${d.error}. ${LONG}` }));
