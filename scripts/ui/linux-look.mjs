import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { audit, MEANING } from './audit.mjs';
import { fullDownloads, fullResponses, fullSettings } from './full-app.mjs';
import { scrollAudit, SCROLL_MEANING } from './scroll-audit.mjs';
import { downloads, languages, responses, settings, stats, stub } from './sample-app.mjs';
import { CLOSED, DIALOGS, READY, scrolled, VIEWS, WINDOW_READY, windows } from './views.mjs';

const [folder, lang = 'en', theme = 'dark'] = process.argv.slice(2);
const own = { language: lang, theme, motion: 'off', cloudScanAccepted: true, extensionSetupDone: true };
const both = `() => ({ ...(${audit})(), ...(${scrollAudit})() })`;
const write = (name, data, more) => {
  const start = `(${stub})(${JSON.stringify({ stats, platform: 'linux', languages, ...data })});`;
  writeFileSync(join(folder, `look-${lang}-${theme}${name}.json`), JSON.stringify({ start, audit: both, scrolled: scrolled.toString(), meaning: { ...MEANING, ...SCROLL_MEANING }, closed: CLOSED, ready: READY, hash: '', views: [...VIEWS, ...DIALOGS], ...more }));
};
const plain = { ...settings, ...own };
write('', { settings: plain, downloads, responses });
write('-full', { settings: { ...fullSettings, ...own }, downloads: fullDownloads, responses: fullResponses });
for (const w of windows(plain)) write(`-window-${w.name.replaceAll(' ', '-')}`, { settings: plain, downloads, responses: { ...responses, ...w.responses } }, { closed: '', ready: WINDOW_READY, hash: w.hash, size: w.size, views: w.steps });
