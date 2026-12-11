import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { appVersion, root } from './lib.mjs';

if (process.platform !== 'win32') {
  console.error('The MSIX package can only be built on Windows.');
  process.exit(1);
}

const args = process.argv.slice(2);
const version = appVersion();
const release = path.join(root, 'src-tauri', 'target', 'release');
const exe = path.join(release, 'multron-download-manager.exe');
const helper = path.join(release, 'multron-http-helper.exe');

const identity = {
  NAME: process.env.MSIX_IDENTITY_NAME || 'winball501.multron-download-manager',
  PUBLISHER: process.env.MSIX_PUBLISHER || 'CN=AEE3061D-9A48-4B36-B6CD-1B6B4CD1551D',
  PUBLISHER_DISPLAY: process.env.MSIX_PUBLISHER_DISPLAY || 'winball501',
  VERSION: `${version.split('-')[0]}.0`
};

if (!/^[A-Za-z0-9.-]{3,50}$/.test(identity.NAME)) {
  console.error(`MSIX_IDENTITY_NAME "${identity.NAME}" may only use letters, digits, dots and dashes (3-50 characters).`);
  process.exit(1);
}
if (!/^CN=/.test(identity.PUBLISHER)) {
  console.error(`MSIX_PUBLISHER "${identity.PUBLISHER}" must start with CN=, as Partner Center shows it.`);
  process.exit(1);
}

if (!args.includes('--skip-build')) {
  execFileSync(process.execPath, [path.join(root, 'scripts', 'build-windows.mjs'), ...args.filter((a) => a === '--full')], { stdio: 'inherit' });
} else {
  execFileSync(process.execPath, [path.join(root, 'scripts', 'extension-builds.mjs')], { stdio: 'inherit' });
}
for (const file of [exe, helper]) {
  if (!fs.existsSync(file)) {
    console.error(`Missing ${file}. Run without --skip-build.`);
    process.exit(1);
  }
}

function sdkTool(name) {
  const base = path.join(process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)', 'Windows Kits', '10', 'bin');
  const versions = fs.existsSync(base)
    ? fs.readdirSync(base).filter((d) => /^10\./.test(d)).sort((a, b) => b.localeCompare(a, undefined, { numeric: true }))
    : [];
  const found = versions.map((v) => path.join(base, v, 'x64', name)).find((p) => fs.existsSync(p));
  if (!found) {
    console.error(`${name} was not found. Install the Windows SDK with:\n  winget install -e --id Microsoft.WindowsSDK.10.0.26100`);
    process.exit(1);
  }
  return found;
}

const escapeXml = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

const stage = path.join(root, 'dist', 'msix', 'stage');
fs.rmSync(stage, { recursive: true, force: true });
fs.mkdirSync(path.join(stage, 'Assets'), { recursive: true });

fs.copyFileSync(exe, path.join(stage, 'multron-download-manager.exe'));
fs.copyFileSync(helper, path.join(stage, 'multron-http-helper.exe'));
for (const file of ['LICENSE', 'LICENSE-EXCEPTION.md']) {
  fs.copyFileSync(path.join(root, file), path.join(stage, file));
}
fs.mkdirSync(path.join(stage, 'lang'));
for (const file of fs.readdirSync(path.join(root, 'lang')).filter((f) => f.endsWith('.ini'))) {
  fs.copyFileSync(path.join(root, 'lang', file), path.join(stage, 'lang', file));
}
fs.cpSync(path.join(root, 'extension'), path.join(stage, 'browser-extension'), { recursive: true });
fs.cpSync(path.join(root, 'extension-build', 'firefox'), path.join(stage, 'browser-extension-firefox'), { recursive: true });
for (const icon of ['Square44x44Logo.png', 'Square71x71Logo.png', 'Square150x150Logo.png', 'StoreLogo.png']) {
  fs.copyFileSync(path.join(root, 'src-tauri', 'icons', icon), path.join(stage, 'Assets', icon));
}

let manifest = fs.readFileSync(path.join(root, 'packaging', 'msix', 'AppxManifest.xml'), 'utf8');
for (const [key, value] of Object.entries(identity)) {
  manifest = manifest.replaceAll(`{{${key}}}`, escapeXml(value));
}
if (/\{\{[A-Z_]+\}\}/.test(manifest)) {
  console.error('AppxManifest.xml has a placeholder the build does not fill.');
  process.exit(1);
}
fs.writeFileSync(path.join(stage, 'AppxManifest.xml'), manifest);

const out = path.join(root, 'dist', `Multron-Download-Manager-${version}-x64.msix`);
fs.rmSync(out, { force: true });
execFileSync(sdkTool('makeappx.exe'), ['pack', '/d', stage, '/p', out, '/o'], { stdio: 'inherit' });

if (args.includes('--sign')) {
  const pfx = process.env.MSIX_TEST_PFX;
  if (!pfx || !fs.existsSync(pfx)) {
    console.error('--sign needs MSIX_TEST_PFX set to a test certificate (.pfx) whose subject matches MSIX_PUBLISHER.');
    process.exit(1);
  }
  const signArgs = ['sign', '/fd', 'SHA256', '/f', pfx];
  if (process.env.MSIX_TEST_PFX_PASSWORD) signArgs.push('/p', process.env.MSIX_TEST_PFX_PASSWORD);
  execFileSync(sdkTool('signtool.exe'), [...signArgs, out], { stdio: 'inherit' });
}

console.log(`\nMSIX: ${path.relative(root, out)}`);
console.log(`Identity: ${identity.NAME} | ${identity.PUBLISHER} | ${identity.VERSION}`);
console.log(`Loose files for a local test: ${path.relative(root, stage)}`);
