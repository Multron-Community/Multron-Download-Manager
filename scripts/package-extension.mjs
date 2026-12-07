import fs from 'node:fs';
import path from 'node:path';
import { appVersion, root, zipDirectory } from './lib.mjs';
import { firefox } from './extension-builds.mjs';

const version = appVersion();
for (const [name, dir] of [
  ['chromium', path.join(root, 'extension')],
  ['firefox', firefox]
]) {
  const out = path.join(root, 'dist', `multron-browser-extension-${name}-v${version}.zip`);
  const count = zipDirectory(dir, out);
  console.log(`Packed ${count} files -> ${path.relative(root, out)}`);
}

// The Chrome Web Store refuses a manifest with "key" (the store assigns its own key), so its
// upload is the Chromium build without it. It goes to dist/store, outside the release files.
const store = path.join(root, 'extension-build', 'chrome-web-store');
fs.rmSync(store, { recursive: true, force: true });
fs.cpSync(path.join(root, 'extension'), store, { recursive: true });
const manifest = JSON.parse(fs.readFileSync(path.join(store, 'manifest.json'), 'utf8'));
delete manifest.key;
fs.writeFileSync(path.join(store, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
const storeOut = path.join(root, 'dist', 'store', `multron-browser-extension-chrome-web-store-v${version}.zip`);
fs.mkdirSync(path.dirname(storeOut), { recursive: true });
console.log(`Packed ${zipDirectory(store, storeOut)} files -> ${path.relative(root, storeOut)}`);
