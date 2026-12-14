import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { root } from './lib.mjs';

const CONTEXT = 'multron-ffmpeg-builds\n';
const KEEP = 4;
const LIST_URL = 'https://raw.githubusercontent.com/Multron-Community/Multron-Download-Manager/ffmpeg-builds/ffmpeg-builds.json';
const AGENT = 'Multron-Download-Manager-ffmpeg-builds';
const PLATFORMS = {
  win64: /^ffmpeg-N-[\w.-]+-win64-gpl\.zip$/,
  linux64: /^ffmpeg-N-[\w.-]+-linux64-gpl\.tar\.xz$/,
  linuxarm64: /^ffmpeg-N-[\w.-]+-linuxarm64-gpl\.tar\.xz$/,
};

const out = process.argv[2];
if (!out) {
  console.error('Usage: FFMPEG_LIST_SIGNING_KEY=… node scripts/ffmpeg-builds.mjs <out-dir> [--unsigned]');
  process.exit(2);
}
const unsigned = process.argv.includes('--unsigned');

async function get(url, json = false) {
  const headers = { 'User-Agent': AGENT };
  if (json && url.startsWith('https://api.github.com/')) {
    headers.Accept = 'application/vnd.github+json';
    if (process.env.GH_TOKEN) headers.Authorization = `Bearer ${process.env.GH_TOKEN}`;
  }
  const res = await fetch(url, { headers, redirect: 'follow', signal: AbortSignal.timeout(600_000) });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return json ? res.json() : res;
}

async function sha256Of(url) {
  const res = await get(url);
  const hash = crypto.createHash('sha256');
  let size = 0;
  for await (const chunk of res.body) {
    hash.update(chunk);
    size += chunk.length;
  }
  return { sha256: hash.digest('hex'), size };
}

async function ytdlpBuilds() {
  const releases = await get('https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases?per_page=20', true);
  const release = releases.find((r) => r.tag_name.startsWith('autobuild-') && !r.draft);
  if (!release) throw new Error('no dated FFmpeg-Builds release found');
  const published = new Map();
  const sums = release.assets.find((a) => a.name === 'checksums.sha256');
  if (sums) {
    for (const line of (await (await get(sums.browser_download_url)).text()).split('\n')) {
      const [hash, name] = line.trim().split(/\s+\*?/);
      if (hash && name) published.set(name, hash.toLowerCase());
    }
  }
  const found = {};
  for (const [platform, pattern] of Object.entries(PLATFORMS)) {
    const asset = release.assets.find((a) => pattern.test(a.name));
    if (!asset) {
      console.log(`::warning::${release.tag_name} has no ${platform} build`);
      continue;
    }
    const { sha256, size } = await sha256Of(asset.browser_download_url);
    if (size !== asset.size) throw new Error(`${asset.name}: downloaded ${size} bytes, GitHub lists ${asset.size}`);
    const listed = published.get(asset.name);
    if (listed && listed !== sha256) throw new Error(`${asset.name}: SHA-256 ${sha256} differs from the release's checksums.sha256 (${listed})`);
    console.log(`${platform}: ${asset.name} ${sha256}${listed ? ' (matches checksums.sha256)' : ''}`);
    found[platform] = { source: release.tag_name.replace(/^autobuild-/, ''), files: [{ name: 'ffmpeg', url: asset.browser_download_url, sha256 }] };
  }
  return found;
}

async function macBuild() {
  const files = [];
  let version;
  for (const name of ['ffmpeg', 'ffprobe']) {
    const info = await get(`https://evermeet.cx/ffmpeg/info/${name}/release`, true);
    version ??= info.version;
    if (info.version !== version) throw new Error(`evermeet.cx has ffmpeg ${version} but ${name} ${info.version}`);
    const url = info.download?.zip?.url;
    if (!url || !url.startsWith('https://evermeet.cx/')) throw new Error(`evermeet.cx lists no zip for ${name}`);
    const { sha256 } = await sha256Of(url);
    console.log(`macos: ${url} ${sha256}`);
    files.push({ name, url, sha256 });
  }
  return { source: version, files };
}

async function previous() {
  try {
    return await get(LIST_URL, true);
  } catch (e) {
    console.log(`No earlier list (${e.message}); starting a new one.`);
    return { serial: 0, builds: {} };
  }
}

const old = await previous();
const fresh = await ytdlpBuilds();
try {
  fresh.macos = await macBuild();
} catch (e) {
  console.log(`::warning::the macOS build could not be checked: ${e.message}`);
}
const builds = {};
for (const platform of [...Object.keys(PLATFORMS), 'macos']) {
  const kept = (old.builds?.[platform] ?? []).filter((b) => b.source !== fresh[platform]?.source);
  builds[platform] = [...(fresh[platform] ? [fresh[platform]] : []), ...kept].slice(0, KEEP);
  if (!builds[platform].length) throw new Error(`no FFmpeg build for ${platform}`);
}
const serial = Math.max(Math.floor(Date.now() / 1000), (old.serial ?? 0) + 1);
const list = JSON.stringify({ serial, generated: new Date().toISOString(), builds }, null, 2) + '\n';
fs.mkdirSync(out, { recursive: true });
fs.writeFileSync(path.join(out, 'ffmpeg-builds.json'), list);

if (!unsigned) {
  const secret = (process.env.FFMPEG_LIST_SIGNING_KEY || '').trim();
  if (!secret) throw new Error('FFMPEG_LIST_SIGNING_KEY is not set');
  const privateKey = crypto.createPrivateKey({ key: Buffer.from(secret, 'base64'), format: 'der', type: 'pkcs8' });
  const pinned = Buffer.from(fs.readFileSync(path.join(root, 'src-tauri', 'ffmpeg-list-key.pub'), 'utf8').trim(), 'base64');
  const publicKey = crypto.createPublicKey({
    key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), pinned]),
    format: 'der',
    type: 'spki',
  });
  const message = Buffer.concat([Buffer.from(CONTEXT), Buffer.from(list)]);
  const signature = crypto.sign(null, message, privateKey);
  if (!crypto.verify(null, message, publicKey, signature)) throw new Error('FFMPEG_LIST_SIGNING_KEY does not match src-tauri/ffmpeg-list-key.pub');
  fs.writeFileSync(path.join(out, 'ffmpeg-builds.json.sig'), signature.toString('base64') + '\n');
}
console.log(`FFmpeg list ${serial} written to ${out}`);
