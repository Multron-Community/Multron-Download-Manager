// Counts the downloads of every GitHub release and of the SourceForge mirror and writes
// shields.io endpoint files (github.json, sourceforge.json, total.json, updates.json) for the README badges.
// Run by .github/workflows/download-badges.yml, which publishes them on the `badges` branch.
// Usage: node scripts/download-counts.mjs [out dir]   (GITHUB_TOKEN is used when set)
import fs from 'node:fs';
import path from 'node:path';

const REPO = process.env.GITHUB_REPOSITORY || 'Multron-Community/Multron-Download-Manager';
const SF_PROJECT = 'multron-download-manager';
const out = process.argv[2] || 'badges';

// files the app or scripts fetch by themselves; they are not downloads by people
const NOT_DOWNLOADS = [/^update\.json(\.sig)?$/, /^SHA256SUMS/, /\.xml$/];
// the app fetches update.json (with update.json.sig) only when it downloads an update, so its count is the number of in-app updates
const UPDATE_MANIFEST = 'update.json';

async function json(url, headers = {}) {
  const res = await fetch(url, { headers: { 'User-Agent': 'multron-download-badges', ...headers } });
  if (!res.ok) throw new Error(`${url} answered HTTP ${res.status}`);
  return res.json();
}

async function githubDownloads() {
  const headers = { Accept: 'application/vnd.github+json' };
  if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  let total = 0;
  let updates = 0;
  for (let page = 1; ; page++) {
    const releases = await json(`https://api.github.com/repos/${REPO}/releases?per_page=100&page=${page}`, headers);
    for (const r of releases) {
      for (const a of r.assets) {
        if (a.name === UPDATE_MANIFEST) updates += a.download_count;
        if (!NOT_DOWNLOADS.some((re) => re.test(a.name))) total += a.download_count;
      }
    }
    if (releases.length < 100) return { total, updates };
  }
}

async function sourceforgeDownloads() {
  const today = new Date().toISOString().slice(0, 10);
  const stats = await json(`https://sourceforge.net/projects/${SF_PROJECT}/files/stats/json?start_date=2000-01-01&end_date=${today}`);
  if (typeof stats.total !== 'number') throw new Error('SourceForge stats have no total');
  return stats.total;
}

function short(n) {
  if (n < 1000) return String(n);
  if (n < 1e6) return `${(n / 1e3).toFixed(n < 1e4 ? 1 : 0).replace(/\.0$/, '')}k`;
  return `${(n / 1e6).toFixed(1).replace(/\.0$/, '')}M`;
}

const { total: github, updates } = await githubDownloads();
const sourceforge = await sourceforgeDownloads();
const badges = {
  github: { label: 'GitHub downloads', message: short(github), color: '2ea44f', namedLogo: 'github' },
  sourceforge: { label: 'SourceForge', message: short(sourceforge), color: 'FF6600', namedLogo: 'sourceforge' },
  total: { label: 'total downloads', message: short(github + sourceforge), color: '2ea44f' },
  updates: { label: 'in-app updates', message: short(updates), color: '0969da' }
};
fs.mkdirSync(out, { recursive: true });
for (const [name, b] of Object.entries(badges)) {
  fs.writeFileSync(path.join(out, `${name}.json`), JSON.stringify({ schemaVersion: 1, ...(b.namedLogo ? { logoColor: 'white' } : {}), ...b }) + '\n');
}
fs.writeFileSync(path.join(out, 'counts.json'), JSON.stringify({ github, sourceforge, total: github + sourceforge, updates, updated: new Date().toISOString() }, null, 2) + '\n');
console.log(`GitHub ${github}, SourceForge ${sourceforge}, total ${github + sourceforge}, in-app updates ${updates}`);
