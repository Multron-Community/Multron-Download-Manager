// Tells whether the browser extension changed since a version that is already in a store.
//   node scripts/extension-changed.mjs <store version> [ref]   prints: changed | unchanged
// Compares the extension files and the scripts that build the store packages between the tag
// v<store version> and ref (default HEAD). The "version" field of manifest.json is ignored,
// because every release raises it. Without that tag the answer is "changed".
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const PATHS = ['extension', 'scripts/extension-builds.mjs', 'scripts/package-extension.mjs'];

const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });

function manifestWithoutVersion(cwd, ref) {
  try {
    const manifest = JSON.parse(git(cwd, 'show', `${ref}:extension/manifest.json`));
    delete manifest.version;
    return JSON.stringify(manifest);
  } catch {
    return null;
  }
}

export function extensionChanged(cwd, storeVersion, ref = 'HEAD') {
  const base = `v${storeVersion}`;
  try {
    git(cwd, 'rev-parse', '-q', '--verify', `refs/tags/${base}^{commit}`);
  } catch {
    return { changed: true, files: [], reason: `there is no tag ${base} to compare with` };
  }
  const files = git(cwd, 'diff', '--name-only', base, ref, '--', ...PATHS)
    .split('\n')
    .map((f) => f.trim())
    .filter(Boolean)
    .filter((f) => f !== 'extension/manifest.json' || manifestWithoutVersion(cwd, base) !== manifestWithoutVersion(cwd, ref));
  const reason = files.length
    ? `${files.length} file(s) changed since ${base}: ${files.slice(0, 5).join(', ')}${files.length > 5 ? ', …' : ''}`
    : `only the version number changed since ${base}`;
  return { changed: files.length > 0, files, reason };
}

function main() {
  const [storeVersion, ref = 'HEAD'] = process.argv.slice(2);
  if (!storeVersion) {
    console.error('usage: node scripts/extension-changed.mjs <store version> [ref]');
    process.exit(2);
  }
  const result = extensionChanged(process.cwd(), storeVersion.replace(/^v/, ''), ref);
  console.error(result.reason);
  console.log(result.changed ? 'changed' : 'unchanged');
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
