import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import path from 'node:path';
import { root } from './lib.mjs';

const AGENT = 'Multron-Download-Manager-site-check/1.0 (+https://github.com/Multron-Community/Multron-Download-Manager)';
const FILE_TYPES = /\.(zip|7z|rar|exe|msi|dmg|pkg|iso|img|deb|rpm|apk|appimage|jar|tar|tgz|tbz2?|txz|gz|bz2|xz|zst|lz|bin|dat|pdf|epub|mp3|mp4|mkv|webm|ogg|flac|wav|avi|mov|nc|csv|dta|sav|rds|h5|hdf5|fits|zipx|cab|whl|gem|nupkg|vsix|xpi|crx|ttf|otf|woff2?|svg|png|jpe?g|tiff?|psd|blend|stl|obj|glb|sqlite|db|json|xml|txt)$/i;
const NOT_DOMAINS = new Set(['rs', 'js', 'mjs', 'json', 'ts', 'toml', 'svelte', 'html', 'css', 'png', 'svg', 'jpg', 'zip', 'exe', 'msi', 'mkv', 'mp4', 'dmg', 'bin', 'iso', 'pdf', 'tar', 'txt', 'gz', 'xz', 'part', 'ini', 'log', 'xml', 'example', 'quarantine', 'portable', 'setup', 'torrent', 'deb', 'rpm', 'appimage', 'apk', 'jar', 'md', 'py', 'sh', 'ps1', 'bat', 'cmd', 'lnk', 'dll', 'so', 'dylib', 'local', 'test', 'invalid', 'localhost', 'internal', 'lan', 'home', 'arpa', 'floorp', 'webm', 'mp3', 'ogg', 'flac', 'wav', 'avi', 'mov', 'srt', 'vtt', 'nfo', 'rar', '7z', 'cab', 'img', 'vhd', 'vmdk', 'ova', 'yml', 'yaml', 'lock', 'cfg', 'conf', 'tmp', 'bak', 'old', 'new', 'url', 'desktop']);
const MIN_SIZE = 256 << 10;
const MAX_SIZE = 150 << 20;

function usage() {
  console.error('Usage:');
  console.error('  node scripts/site-check.mjs discover <out.json> [--count n] [--seed text]');
  console.error('  node scripts/site-check.mjs judge <sites.json> <multron-report.jsonl> [--summary file] [--failures file]');
  process.exit(2);
}

function option(name, fallback) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : fallback;
}

function random(seed) {
  let state = crypto.createHash('sha256').update(seed).digest().readUInt32LE(0) || 1;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 4294967296;
  };
}

function shuffle(list, rand) {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

async function get(url, options = {}, seconds = 30) {
  return fetch(url, {
    redirect: 'follow',
    ...options,
    headers: { 'User-Agent': AGENT, ...(options.headers ?? {}) },
    signal: AbortSignal.timeout(seconds * 1000),
  });
}

function registrable(host) {
  const parts = host.toLowerCase().replace(/^www\./, '').split('.');
  const twoLevel = /^(co|com|org|net|ac|gov|edu)$/.test(parts.at(-2) ?? '') && (parts.at(-1) ?? '').length === 2;
  return parts.slice(twoLevel ? -3 : -2).join('.');
}

function multronSites() {
  const domains = new Set();
  const pattern = /["'`](?:https?:\/\/)?((?:[a-z0-9-]+\.)+[a-z]{2,})(?:[/:"'`])/gi;
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (/\.(rs|js|mjs|ts|svelte|json)$/.test(entry.name)) {
        for (const m of fs.readFileSync(full, 'utf8').matchAll(pattern)) {
          const tld = m[1].split('.').at(-1).toLowerCase();
          if (!NOT_DOMAINS.has(tld) && !/(^|\.)example\./i.test(m[1])) domains.add(registrable(m[1]));
        }
      }
    }
  };
  for (const dir of ['src-tauri/src', 'extension', 'frontend/src']) {
    if (fs.existsSync(path.join(root, dir))) walk(path.join(root, dir));
  }
  return domains;
}

async function fromWikidata(seed) {
  const query = `SELECT ?url WHERE { ?item wdt:P4945 ?url . } ORDER BY MD5(CONCAT(STR(?url), "${seed.replace(/"/g, '')}")) LIMIT 6000`;
  const res = await get(`https://query.wikidata.org/sparql?query=${encodeURIComponent(query)}`, {
    headers: { Accept: 'application/sparql-results+json' },
  }, 120);
  if (!res.ok) throw new Error(`Wikidata answered HTTP ${res.status}`);
  const data = await res.json();
  return data.results.bindings
    .map((b) => b.url.value)
    .filter((u) => /^https?:\/\//.test(u))
    .filter((u) => FILE_TYPES.test(new URL(u).pathname))
    .map((url) => ({ url, source: 'Wikidata download link' }));
}

async function fromArchMirrors() {
  const res = await get('https://archlinux.org/mirrors/status/json/');
  if (!res.ok) throw new Error(`archlinux.org answered HTTP ${res.status}`);
  const data = await res.json();
  return data.urls
    .filter((m) => m.active && m.isos && /^https?$/.test(m.protocol) && (m.completion_pct ?? 0) > 0.99)
    .map((m) => ({ url: `${m.url}iso/latest/arch/boot/x86_64/vmlinuz-linux`, source: `Arch Linux mirror (${m.country || 'unknown country'})` }));
}

async function fromDebianMirrors() {
  const res = await get('https://mirror-master.debian.org/status/Mirrors.masterlist');
  if (!res.ok) throw new Error(`mirror-master.debian.org answered HTTP ${res.status}`);
  const out = [];
  for (const block of (await res.text()).split(/\n\s*\n/)) {
    const site = block.match(/^Site:\s*(\S+)/m)?.[1];
    const archive = block.match(/^Archive-http:\s*(\S+)/m)?.[1];
    const country = block.match(/^Country:\s*\S+\s+(.+)$/m)?.[1];
    if (site && archive) {
      out.push({ url: `http://${site}${archive.replace(/\/?$/, '/')}dists/stable/main/Contents-all.gz`, source: `Debian mirror (${country?.trim() || 'unknown country'})` });
    }
  }
  return out;
}

async function inspect(candidate) {
  try {
    let res = await get(candidate.url, { method: 'HEAD' }, 15);
    let size = Number(res.headers.get('content-length'));
    if (!res.ok || !size) {
      res = await get(candidate.url, { headers: { Range: 'bytes=0-0' } }, 15);
      await res.body?.cancel();
      size = Number(res.headers.get('content-range')?.split('/')[1]) || Number(res.headers.get('content-length'));
      if (res.status !== 206 && res.status !== 200) return null;
    }
    const type = res.headers.get('content-type') ?? '';
    if (/text\/html/i.test(type) || !size || size < MIN_SIZE || size > MAX_SIZE) return null;
    return { ...candidate, host: new URL(res.url || candidate.url).host, size };
  } catch {
    return null;
  }
}

async function discover(out) {
  const count = Number(option('--count', '10'));
  const seed = option('--seed', new Date().toISOString().slice(0, 10));
  const rand = random(seed);
  const excluded = multronSites();
  const sources = [
    ['Wikidata', () => fromWikidata(seed)],
    ['Arch Linux mirrors', fromArchMirrors],
    ['Debian mirrors', fromDebianMirrors],
  ];
  const pools = [];
  for (const [name, load] of sources) {
    try {
      const found = (await load()).filter((c) => !excluded.has(registrable(new URL(c.url).host)));
      console.log(`${name}: ${found.length} candidates`);
      pools.push(shuffle(found, rand));
    } catch (e) {
      console.log(`::warning::${name} could not be read: ${e.message}`);
    }
  }
  if (!pools.length) throw new Error('No source of sites could be read');
  const wanted = { Wikidata: Math.ceil(count / 2) };
  const chosen = [];
  const hosts = new Set();
  let tried = 0;
  for (const [index, pool] of pools.entries()) {
    const share = index === 0 && sources[0][0] === 'Wikidata' ? wanted.Wikidata : Math.ceil((count - chosen.length) / (pools.length - index));
    let taken = 0;
    for (let i = 0; i < pool.length && taken < share && chosen.length < count; i += 12) {
      const batch = pool.slice(i, i + 12).filter((c) => !hosts.has(new URL(c.url).host));
      tried += batch.length;
      for (const site of await Promise.all(batch.map(inspect))) {
        if (site && !hosts.has(site.host) && taken < share && chosen.length < count) {
          hosts.add(site.host);
          chosen.push(site);
          taken++;
        }
      }
      if (i > 240) break;
    }
  }
  fs.writeFileSync(out, JSON.stringify({ seed, excluded: [...excluded].sort(), sites: chosen }, null, 2) + '\n');
  fs.writeFileSync(out.replace(/\.json$/, '') + '.txt', chosen.map((s) => s.url).join('\n') + '\n');
  console.log(`Picked ${chosen.length} files from ${tried} addresses tried (seed ${seed}); ${excluded.size} sites Multron knows were left out.`);
  for (const s of chosen) console.log(`  ${(s.size / 1048576).toFixed(1).padStart(6)} MB  ${s.url}  [${s.source}]`);
}

function rawGet(url, deadline, hops = 0) {
  return new Promise((resolve, reject) => {
    const lib = url.startsWith('https:') ? https : http;
    const req = lib.get(url, { headers: { 'User-Agent': AGENT, 'Accept-Encoding': 'identity' } }, (res) => {
      const to = res.headers.location;
      if (res.statusCode >= 300 && res.statusCode < 400 && to && hops < 10) {
        res.resume();
        resolve(rawGet(new URL(to, url).href, deadline, hops + 1));
        return;
      }
      resolve(res);
    });
    req.setTimeout(Math.max(1, deadline - Date.now()), () => req.destroy(new Error('timed out')));
    req.on('error', reject);
  });
}

async function reference(url) {
  const deadline = Date.now() + 300 * 1000;
  const res = await rawGet(url, deadline);
  if (res.statusCode < 200 || res.statusCode >= 300) {
    res.resume();
    throw new Error(`HTTP ${res.statusCode}`);
  }
  const hash = crypto.createHash('sha256');
  let size = 0;
  for await (const chunk of res) {
    if (Date.now() > deadline) throw new Error('timed out');
    hash.update(chunk);
    size += chunk.length;
  }
  return { size, sha256: hash.digest('hex') };
}

async function tryReference(url) {
  try {
    return { ok: true, ...(await reference(url)) };
  } catch (e) {
    return { ok: false, error: e.cause?.code ?? e.message };
  }
}

async function judge(sitesFile, reportFile) {
  const { sites } = JSON.parse(fs.readFileSync(sitesFile, 'utf8'));
  const reports = new Map(
    fs.readFileSync(reportFile, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).map((r) => [r.url, r]),
  );
  const rows = [];
  for (const site of sites) {
    const mine = reports.get(site.url) ?? { ok: false, error: 'not in the Multron report' };
    let ref = await tryReference(site.url);
    let verdict;
    let note = '';
    if (!ref.ok) {
      verdict = 'site';
      note = `the site did not serve the file to a plain download either (${ref.error})`;
    } else if (!mine.ok) {
      const again = await tryReference(site.url);
      if (!again.ok) {
        verdict = 'site';
        note = `the site stopped answering (${again.error}); Multron: ${mine.error}`;
      } else {
        verdict = 'multron';
        note = `a plain download works, Multron failed at the ${mine.stage}: ${mine.error}`;
      }
    } else if (mine.sha256 !== ref.sha256) {
      const again = await tryReference(site.url);
      if (again.ok && again.sha256 !== ref.sha256) {
        verdict = 'site';
        note = 'the site serves different bytes on every download';
      } else {
        verdict = 'multron';
        note = `Multron's file differs from a plain download (${mine.size} vs ${ref.size} bytes, ${mine.connections} connections)`;
      }
    } else {
      verdict = 'ok';
      note = `${(mine.size / 1048576).toFixed(1)} MB, ${mine.connections} connection(s), ${mine.seconds.toFixed(1)} s, same SHA-256 as a plain download`;
    }
    rows.push({ ...site, verdict, note });
    const mark = { ok: 'OK  ', site: 'SITE', multron: 'FAIL' }[verdict];
    console.log(`${mark} ${site.url}\n     ${note}`);
    if (verdict === 'site') console.log(`::warning title=Site problem, not Multron::${site.url}: ${note}`);
    if (verdict === 'multron') console.log(`::error title=Multron could not download it::${site.url}: ${note}`);
  }
  const summary = [
    '### Downloads from discovered sites',
    '',
    '| Result | File | Where it was found | Details |',
    '| --- | --- | --- | --- |',
    ...rows.map((r) => `| ${{ ok: '✅ works', site: '🌐 site problem', multron: '❌ Multron problem' }[r.verdict]} | ${r.url} | ${r.source} | ${r.note.replace(/[\\|]/g, '\\$&')} |`),
    '',
    `${rows.filter((r) => r.verdict === 'ok').length} worked, ${rows.filter((r) => r.verdict === 'site').length} were problems of the site, ${rows.filter((r) => r.verdict === 'multron').length} were problems of Multron.`,
  ].join('\n');
  const summaryFile = option('--summary');
  if (summaryFile) fs.appendFileSync(summaryFile, summary + '\n');
  const failuresFile = option('--failures');
  const failures = rows.filter((r) => r.verdict === 'multron');
  if (failuresFile) fs.writeFileSync(failuresFile, failures.map((r) => `- ${r.url} (${r.source}): ${r.note}`).join('\n') + (failures.length ? '\n' : ''));
  if (failures.length) process.exit(1);
}

const [command, a, b] = process.argv.slice(2);
if (command === 'discover' && a) await discover(a);
else if (command === 'judge' && a && b) await judge(a, b);
else usage();
