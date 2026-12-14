import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { root } from './lib.mjs';

const REPO = 'https://github.com/Multron-Community/Multron-Download-Manager';
const PKG = 'net-misc/multron-download-manager-bin';

const [version, out] = process.argv.slice(2);
const debsAt = process.argv.indexOf('--debs');
const debDir = debsAt > 0 ? process.argv[debsAt + 1] : null;
if (!/^\d+\.\d+\.\d+$/.test(version ?? '') || !out) {
  console.error('Usage: node scripts/gentoo-overlay.mjs <version> <out-dir> [--debs <dir>]');
  process.exit(1);
}

function copyTree(from, to) {
  fs.mkdirSync(to, { recursive: true });
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const src = path.join(from, entry.name);
    const dst = path.join(to, entry.name);
    if (entry.isDirectory()) copyTree(src, dst);
    else fs.copyFileSync(src, dst);
  }
}

async function debBytes(arch) {
  const name = `Multron.Download.Manager_${version}_${arch}.deb`;
  if (debDir) {
    const found = fs.readdirSync(debDir).find((f) => f.endsWith(`_${version}_${arch}.deb`));
    if (!found) return null;
    return { name, bytes: fs.readFileSync(path.join(debDir, found)), file: path.join(debDir, found) };
  }
  const url = `${REPO}/releases/download/v${version}/${name}`;
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}. Is v${version} published with its .deb files?`);
  return { name, bytes: Buffer.from(await res.arrayBuffer()) };
}

const src = path.join(root, 'packaging', 'gentoo');
const pkgDir = path.join(out, PKG);
fs.rmSync(pkgDir, { recursive: true, force: true });
copyTree(src, out);
const template = path.join(pkgDir, 'multron-download-manager-bin.ebuild');
fs.renameSync(template, path.join(pkgDir, `multron-download-manager-bin-${version}.ebuild`));

const lines = [];
const files = {};
for (const arch of ['amd64', 'arm64']) {
  const deb = await debBytes(arch);
  if (!deb) {
    console.log(`No ${arch} .deb in ${debDir}; the Manifest leaves it out.`);
    continue;
  }
  const blake = crypto.createHash('blake2b512').update(deb.bytes).digest('hex');
  const sha512 = crypto.createHash('sha512').update(deb.bytes).digest('hex');
  lines.push(`DIST ${deb.name} ${deb.bytes.length} BLAKE2B ${blake} SHA512 ${sha512}`);
  if (deb.file) files[deb.name] = deb.file;
  console.log(`${deb.name}  ${deb.bytes.length} bytes`);
}
if (!lines.length) throw new Error('No .deb file found');
fs.writeFileSync(path.join(pkgDir, 'Manifest'), lines.sort().join('\n') + '\n');
if (debDir) fs.writeFileSync(path.join(out, 'distfiles.json'), JSON.stringify(files, null, 2) + '\n');
console.log(`Gentoo overlay for ${version} -> ${out}`);
