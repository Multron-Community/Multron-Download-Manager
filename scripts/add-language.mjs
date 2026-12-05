#!/usr/bin/env node
// Adds a language or fills in missing strings with DeepL, Azure Translator or OpenCode.
//
//   node scripts/add-language.mjs et                 new language (Estonian), name from Intl
//   node scripts/add-language.mjs et "Eesti" "Estonian"
//   node scripts/add-language.mjs --update           fill missing strings in every lang/*.ini
//   node scripts/add-language.mjs --update de fr     only these languages
//
// Options:
//   --provider auto|deepl|azure|opencode   auto (default): DeepL, then Azure, then OpenCode
//   --model <id>                  OpenCode model (default opencode/deepseek-v4.1-flash-free; list: opencode models)
//   --extension                   also create extension/_locales/<locale>/messages.json
//   --dry-run                     only print what would be translated and how many characters
//   --provider echo               offline test: copies the English text, sends nothing
//
// Keys are read from environment variables only, never from files:
//   DEEPL_API_KEY                 DeepL API Free (500 000 characters a month) or Pro
//   AZURE_TRANSLATOR_KEY          Azure Translator, free tier F0 (2 000 000 characters a month)
//   AZURE_TRANSLATOR_REGION       e.g. westeurope (needed for regional resources)
//   OpenCode needs no key for its free models; OPENCODE_CLI can point to opencode(-cli).exe
//
// Existing translations are never overwritten: only keys that are missing get translated.
// Progress is saved after every batch, so a stopped run (quota, network) continues where it left off.

import { execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { collectKeys, readIni } from './i18n-check.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const langDir = path.join(root, 'lang');
const extDir = path.join(root, 'extension');

const CONTEXT =
  'User interface text of Multron Download Manager, a desktop download manager app (buttons, labels, settings descriptions and messages). Keep it short and natural, address the user politely.';

const PROTECT = [
  String.raw`\{[\w.]+\}`,
  String.raw`\$\d+`,
  String.raw`https?://\S+`,
  'Multron Download Manager',
  'Multron',
  String.raw`\b(?:Ctrl|Shift|Alt|Cmd|⌘)\+[\w⌘+]+`,
  String.raw`\b(?:Windows|macOS|Linux|Chrome|Chromium|Firefox|Edge|Brave|Opera|Vivaldi|GitHub|yt-dlp|FFmpeg|Deno|BitTorrent|SOCKS5|IPv4|IPv6|Recuva|Disk Drill|VirusTotal|Bearer|TRIM|DoD 5220\.22-M)\b`,
];
const PROTECT_RE = new RegExp(PROTECT.join('|'), 'g');

const NOTES = {
  Seeds: 'BitTorrent column: number of seeders. Use the term common in torrent apps of that language, never the word for plant seeds.',
  Seeders: 'BitTorrent: peers that have the whole file. Use the term common in torrent apps of that language.',
  Leechers: 'BitTorrent: peers that are still downloading. Use the term common in torrent apps of that language.',
  Peers: 'BitTorrent: other computers sharing the torrent.',
  Hoster: 'a file hosting service such as Rapidgator or Mega.',
  Hosters: 'file hosting services such as Rapidgator or Mega.',
  'conn.': 'abbreviation of "connections", shown after a number.',
  'Connect directly to': 'label in front of a list of sites that skip the proxy (not a command).',
  'Create one': 'button next to a password field that generates a new password.',
  'Add downloads': 'a permission in the list "What the remote control may do" (not a command).',
  'Remove downloads and delete their files': 'a permission in the list "What the remote control may do" (not a command).',
  'One browser at a time': 'button: set up the browser extension separately in each browser.',
  Opened: 'status of a browser in the setup list: its extension page was opened.',
  Waiting: 'status of a browser in the setup list.',
  'Keep the archive': 'option for what happens to an archive after extracting.',
  'Delete it': 'option for what happens to an archive after extracting; "it" is the archive.',
  'Shred it': 'option for what happens to an archive after extracting: overwrite it so it cannot be recovered, then delete.',
  'Move it to the Recycle Bin': 'option for what happens to an archive after extracting; "it" is the archive.',
  Shredding: 'settings section title: overwriting files so they cannot be recovered.',
  'Test speed': 'button that measures how fast each DNS server answers.',
  'Use the fastest': 'button that picks the fastest DNS server.',
};

const CHROME_LOCALES = new Set(
  'ar am bg bn ca cs da de el en en_GB en_US es es_419 et fa fi fil fr gu he hi hr hu id it ja kn ko lt lv ml mr ms nl no pl pt_BR pt_PT ro ru sk sl sr sv sw ta te th tr uk vi zh_CN zh_TW'.split(' '),
);

function parseArgs(argv) {
  const o = { provider: 'auto', model: 'opencode/deepseek-v4.1-flash-free', update: false, extension: false, dryRun: false, codes: [], names: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--update') o.update = true;
    else if (a === '--model') o.model = argv[++i];
    else if (a.startsWith('--model=')) o.model = a.slice(8);
    else if (a === '--extension') o.extension = true;
    else if (a === '--dry-run') o.dryRun = true;
    else if (a === '--provider') o.provider = argv[++i];
    else if (a.startsWith('--provider=')) o.provider = a.slice(11);
    else if (a === '-h' || a === '--help') o.help = true;
    else if (a.startsWith('--')) throw new Error(`Unknown option ${a}`);
    else if (!o.update && o.codes.length) o.names.push(a);
    else o.codes.push(a.toLowerCase().replace(/_/g, '-'));
  }
  return o;
}

const validCode = (c) => /^[a-z]{2,3}(-[a-z0-9]{2,8})*$/.test(c);

function displayName(code, inLocale) {
  try {
    const tag = code.replace(/^zh-cn$/, 'zh-Hans').replace(/^zh-tw$/, 'zh-Hant');
    const n = new Intl.DisplayNames([inLocale === 'self' ? tag : inLocale], { type: 'language' }).of(tag);
    if (!n || n.toLowerCase() === tag.toLowerCase()) return null;
    return n.charAt(0).toLocaleUpperCase(inLocale === 'self' ? tag : 'en') + n.slice(1);
  } catch {
    return null;
  }
}

const escXml = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const unescXml = (s) =>
  s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;|&apos;/g, "'").replace(/&amp;/g, '&');

function protect(text, open, close) {
  let out = '';
  let last = 0;
  const tokens = [];
  for (const m of text.matchAll(PROTECT_RE)) {
    out += escXml(text.slice(last, m.index)) + open + escXml(m[0]) + close;
    tokens.push(m[0]);
    last = m.index + m[0].length;
  }
  return { markup: out + escXml(text.slice(last)), tokens };
}

function unprotect(markup) {
  return unescXml(markup.replace(/<\/?(?:x|span)\b[^>]*>/g, '')).replace(/[ \t]+$/g, '');
}

function tokensKept(source, tokens, result) {
  const count = (s, t) => s.split(t).length - 1;
  for (const t of new Set(tokens)) if (count(result, t) < count(source, t)) return false;
  return !/<\/?(?:x|span)\b/.test(result);
}

async function request(url, init, what) {
  for (let attempt = 0; ; attempt++) {
    let res;
    try {
      res = await fetch(url, init);
    } catch (e) {
      if (attempt >= 4) throw new Error(`${what}: ${e.message}`);
      await sleep(2000 * (attempt + 1));
      continue;
    }
    if (res.ok) return res.json();
    const body = (await res.text()).slice(0, 300);
    if (res.status === 456 || (res.status === 403 && /quota/i.test(body))) {
      const err = new Error(`${what}: the monthly character limit is used up (HTTP ${res.status}).`);
      err.quota = true;
      throw err;
    }
    if ((res.status === 429 || res.status >= 500) && attempt < 6) {
      const wait = Number(res.headers.get('retry-after')) * 1000 || 5000 * (attempt + 1);
      console.log(`  ${what}: HTTP ${res.status}, waiting ${Math.round(wait / 1000)} s`);
      await sleep(wait);
      continue;
    }
    throw new Error(`${what}: HTTP ${res.status} ${body}`);
  }
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function deepl() {
  const key = process.env.DEEPL_API_KEY;
  if (!key) return null;
  const base = key.trim().endsWith(':fx') ? 'https://api-free.deepl.com' : 'https://api.deepl.com';
  const headers = { Authorization: `DeepL-Auth-Key ${key.trim()}`, 'Content-Type': 'application/json' };
  let targets;
  return {
    name: 'DeepL',
    maxItems: 50,
    maxChars: 25000,
    async target(code) {
      targets ??= new Set((await request(`${base}/v2/languages?type=target`, { headers }, 'DeepL languages')).map((l) => l.language.toUpperCase()));
      const special = { 'zh-cn': ['ZH-HANS', 'ZH'], 'zh-tw': ['ZH-HANT'], 'pt-br': ['PT-BR'], 'pt-pt': ['PT-PT'], nb: ['NB'], no: ['NB'], en: [] };
      const cands = special[code] ?? [code.toUpperCase(), code.split('-')[0].toUpperCase()];
      return cands.find((c) => targets.has(c)) ?? null;
    },
    async usage() {
      const u = await request(`${base}/v2/usage`, { headers }, 'DeepL usage');
      return u.character_limit ? { used: u.character_count, limit: u.character_limit } : null;
    },
    async translate(texts, target) {
      const prepared = texts.map((t) => protect(t, '<x>', '</x>'));
      const body = {
        text: prepared.map((p) => p.markup),
        source_lang: 'EN',
        target_lang: target,
        tag_handling: 'xml',
        ignore_tags: ['x'],
        preserve_formatting: true,
        formality: 'prefer_more',
        context: CONTEXT,
      };
      const r = await request(`${base}/v2/translate`, { method: 'POST', headers, body: JSON.stringify(body) }, 'DeepL');
      return r.translations.map((t, i) => ({ text: unprotect(t.text), tokens: prepared[i].tokens }));
    },
  };
}

function azure() {
  const key = process.env.AZURE_TRANSLATOR_KEY;
  if (!key) return null;
  const region = process.env.AZURE_TRANSLATOR_REGION;
  const base = 'https://api.cognitive.microsofttranslator.com';
  let targets;
  return {
    name: 'Azure',
    maxItems: 100,
    maxChars: 9000,
    async target(code) {
      targets ??= new Map(
        Object.keys((await request(`${base}/languages?api-version=3.0&scope=translation`, {}, 'Azure languages')).translation).map((c) => [c.toLowerCase(), c]),
      );
      const special = { 'zh-cn': 'zh-hans', 'zh-tw': 'zh-hant', 'pt-br': 'pt', sr: 'sr-cyrl', no: 'nb' };
      const cands = [special[code], code, code.split('-')[0]].filter(Boolean);
      const hit = cands.find((c) => targets.has(c));
      return hit ? targets.get(hit) : null;
    },
    async usage() {
      return null;
    },
    async translate(texts, target) {
      const prepared = texts.map((t) => protect(t, '<span class="notranslate">', '</span>'));
      const headers = { 'Ocp-Apim-Subscription-Key': key.trim(), 'Content-Type': 'application/json' };
      if (region) headers['Ocp-Apim-Subscription-Region'] = region.trim();
      const url = `${base}/translate?api-version=3.0&from=en&to=${encodeURIComponent(target)}&textType=html`;
      const r = await request(url, { method: 'POST', headers, body: JSON.stringify(prepared.map((p) => ({ Text: p.markup }))) }, 'Azure');
      return r.map((t, i) => ({ text: unprotect(t.translations[0].text), tokens: prepared[i].tokens }));
    },
  };
}

function echo() {
  return {
    name: 'echo (offline test)',
    maxItems: 50,
    maxChars: 25000,
    target: async (code) => code,
    usage: async () => null,
    async translate(texts) {
      return texts.map((t) => {
        const p = protect(t, '<x>', '</x>');
        return { text: unprotect(p.markup), tokens: p.tokens };
      });
    },
  };
}

function findOpencode() {
  const cands = [
    process.env.OPENCODE_CLI,
    process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'Programs', 'ai.opencode.desktop', 'resources', 'opencode-cli.exe'),
    path.join(os.homedir(), '.opencode', 'bin', process.platform === 'win32' ? 'opencode.exe' : 'opencode'),
  ].filter(Boolean);
  const found = cands.find((c) => fs.existsSync(c));
  if (found) return found;
  for (const dir of (process.env.PATH || '').split(path.delimiter)) {
    for (const name of process.platform === 'win32' ? ['opencode.exe', 'opencode.cmd'] : ['opencode']) {
      if (dir && fs.existsSync(path.join(dir, name))) return path.join(dir, name);
    }
  }
  return null;
}

function runOpencode(cli, model, prompt, cwd) {
  return new Promise((resolve, reject) => {
    const child = execFile(cli, ['run', '-m', model, prompt], { cwd, timeout: 300000, maxBuffer: 16 * 1024 * 1024, windowsHide: true }, (err, stdout, stderr) => {
      if (err && !stdout) reject(new Error(`OpenCode: ${(stderr || err.message).toString().trim().split('\n').pop().slice(0, 300)}`));
      else resolve(stdout.toString());
    });
    child.stdin?.end();
  });
}

function lastJsonArray(text, length) {
  const clean = text.replace(/\x1b\[[0-9;]*[A-Za-z]/g, '');
  for (let end = clean.lastIndexOf(']'); end > 0; end = clean.lastIndexOf(']', end - 1)) {
    for (let start = clean.lastIndexOf('[', end); start >= 0; start = clean.lastIndexOf('[', start - 1)) {
      try {
        const arr = JSON.parse(clean.slice(start, end + 1));
        if (Array.isArray(arr) && arr.length === length && arr.every((s) => typeof s === 'string')) return arr;
      } catch {}
    }
  }
  return null;
}

function opencode(model) {
  const cli = findOpencode();
  if (!cli) return null;
  let cwd;
  const ask = async (texts, language, glossary) => {
    const terms = (glossary || []).map(([en, tr]) => `${en} = ${tr}`).join('\n');
    const notes = texts
      .map((t, i) => (NOTES[t] ? `#${i + 1} "${t}": ${NOTES[t]}` : ''))
      .filter(Boolean)
      .join('\n');
    const prompt = [
      `Translate these user interface strings of Multron Download Manager, a desktop download manager app, from English into ${language}.`,
      'Rules: natural, short UI wording as used by popular apps in that language; polite form; keep {placeholders}, $1, URLs, keyboard shortcuts and product names (Multron, Windows, yt-dlp, FFmpeg, BitTorrent, SOCKS5, DNS, HTTP) exactly as they are; keep line breaks; a short label stays a label, a button stays an imperative; text in quotes is the name of another button or option, translate it the way that option would be translated.',
      terms ? `Use the same terms as the existing translation:\n${terms}` : '',
      notes ? `Where these strings appear:\n${notes}` : '',
      'Do not use any tools and do not create files. Reply with ONLY a JSON array of strings, in the same order and with the same number of items as the input, nothing else.',
      JSON.stringify(texts),
    ]
      .filter(Boolean)
      .join('\n\n');
    for (let attempt = 0; attempt < 2; attempt++) {
      const t0 = Date.now();
      cwd ??= fs.mkdtempSync(path.join(os.tmpdir(), 'multron-translate-'));
      const out = await runOpencode(cli, model, prompt, cwd);
      if (process.env.MULTRON_DEBUG) console.log(`
  [opencode ${texts.length} strings, ${((Date.now() - t0) / 1000).toFixed(0)} s, ${lastJsonArray(out, texts.length) ? "ok" : "unparsed: " + JSON.stringify(out.slice(-300))}]`);
      const arr = lastJsonArray(out, texts.length);
      if (arr) return arr;
    }
    if (texts.length === 1) return [''];
    const half = Math.ceil(texts.length / 2);
    return [...(await ask(texts.slice(0, half), language, glossary)), ...(await ask(texts.slice(half), language, glossary))];
  };
  return {
    name: `OpenCode (${model})`,
    maxItems: 40,
    maxChars: 6000,
    parallel: 3,
    target: async (code) => displayName(code, 'en') || code,
    usage: async () => null,
    async translate(texts, language, glossary) {
      const out = await ask(texts, language, glossary);
      return out.map((t, i) => ({ text: t, tokens: texts[i].match(PROTECT_RE) || [] }));
    },
  };
}

function glossaryFor(dict) {
  return Object.entries(dict)
    .filter(([k, v]) => k.length <= 32 && !/[{|\n]/.test(k) && v && v !== k)
    .sort((a, b) => a[0].length - b[0].length)
    .slice(0, 120);
}

async function pickProvider(choice, code, opts = {}) {
  if (choice === 'echo') return { provider: echo(), target: code };
  const model = opts.model || 'opencode/deepseek-v4.1-flash-free';
  const order =
    choice === 'deepl' ? [deepl()] : choice === 'azure' ? [azure()] : choice === 'opencode' ? [opencode(model)] : [deepl(), azure(), opencode(model)];
  const available = order.filter(Boolean);
  if (!available.length) {
    throw new Error(
      choice === 'azure'
        ? 'Set AZURE_TRANSLATOR_KEY (and AZURE_TRANSLATOR_REGION) first.'
        : choice === 'deepl'
          ? 'Set DEEPL_API_KEY first.'
          : choice === 'opencode'
            ? 'OpenCode was not found. Install it or set OPENCODE_CLI to opencode(-cli).exe.'
            : 'Set DEEPL_API_KEY or AZURE_TRANSLATOR_KEY, or install OpenCode.',
    );
  }
  for (const p of available) {
    const target = await p.target(code);
    if (target) return { provider: p, target };
  }
  throw new Error(`${available.map((p) => p.name).join(' and ')} cannot translate into "${code}".`);
}

const escKey = (k) =>
  k
    .replace(/\\/g, '\\\\')
    .replace(/=/g, '\\=')
    .replace(/\n/g, '\\n')
    .replace(/\t/g, '\\t')
    .replace(/^[;#]/, (c) => '\\' + c)
    .replace(/^ | $/g, '\\s');
const escValue = (v) => v.replace(/\\/g, '\\\\').replace(/\n/g, '\\n').replace(/\t/g, '\\t').replace(/^ | $/g, '\\s');

function englishText(key) {
  const m = /^[a-z][\w-]*\|(.+)$/s.exec(key);
  return m ? m[1] : key;
}

function batches(items, maxItems, maxChars) {
  const out = [];
  let cur = [];
  let chars = 0;
  for (const it of items) {
    const len = it.text.length + 40;
    if (cur.length && (cur.length >= maxItems || chars + len > maxChars)) {
      out.push(cur);
      cur = [];
      chars = 0;
    }
    cur.push(it);
    chars += len;
  }
  if (cur.length) out.push(cur);
  return out;
}

function newFile(file, code, name, english) {
  fs.writeFileSync(file, `[language]\ncode=${code}\nname=${name}\nenglish=${english}\n\n[strings]\n`);
}

function appendLines(file, lines) {
  let text = fs.readFileSync(file, 'utf8');
  if (!text.endsWith('\n')) text += '\n';
  fs.writeFileSync(file, text + lines.join('\n') + '\n');
}

async function translateMissing({ code, file, items, opts, label, glossary }) {
  if (!items.length) {
    console.log(`${label}: nothing missing`);
    return { done: 0, failed: [] };
  }
  const chars = items.reduce((n, it) => n + it.text.length, 0);
  if (opts.dryRun) {
    let via = '';
    try {
      const { provider, target } = await pickProvider(opts.provider, code, opts);
      via = ` via ${provider.name} (${target})`;
    } catch (e) {
      via = ` (${e.message})`;
    }
    console.log(`${label}: ${items.length} strings, ${chars} characters${via}`);
    return { done: 0, failed: [] };
  }
  const { provider, target } = await pickProvider(opts.provider, code, opts);
  console.log(`${label}: ${items.length} strings, ${chars} characters via ${provider.name} (${target})`);
  const failed = [];
  let done = 0;
  const queue = batches(items, provider.maxItems, provider.maxChars);
  const worker = async () => {
    for (let batch = queue.shift(); batch; batch = queue.shift()) {
      const res = await provider.translate(
        batch.map((b) => b.text),
        target,
        glossary,
      );
      const lines = [];
      batch.forEach((b, i) => {
        const t = res[i].text.trim();
        if (!t || !tokensKept(b.text, res[i].tokens, t)) {
          failed.push(b.key);
          return;
        }
        lines.push(b.write(t));
        done++;
      });
      if (lines.length) save(file, lines);
      process.stdout.write(`  ${done}/${items.length}\r`);
    }
  };
  await Promise.all(Array.from({ length: Math.min(provider.parallel || 1, queue.length) }, worker));
  process.stdout.write('\n');
  return { done, failed };
}

function save(file, lines) {
  if (file.endsWith('.ini')) appendLines(file, lines);
  else {
    const json = JSON.parse(fs.readFileSync(file, 'utf8'));
    for (const l of lines) Object.assign(json, l);
    fs.writeFileSync(file, JSON.stringify(json, null, 2) + '\n');
  }
}

async function doIni(code, opts, names) {
  const en = readIni(path.join(langDir, 'en.ini'));
  const file = path.join(langDir, `${code}.ini`);
  if (!fs.existsSync(file)) {
    if (opts.update) throw new Error(`lang/${code}.ini does not exist; leave out --update to create it.`);
    const name = names[0] || displayName(code, 'self') || code;
    const english = names[1] || displayName(code, 'en') || name;
    if (!opts.dryRun) {
      newFile(file, code, name, english);
      console.log(`Created lang/${code}.ini (${name} / ${english})`);
    } else console.log(`Would create lang/${code}.ini (${name} / ${english})`);
  }
  const have = fs.existsSync(file) ? readIni(file) : {};
  const items = collectKeys()
    .filter((k) => !have[k])
    .map((k) => ({ key: k, text: en[k] || englishText(k), write: (t) => `${escKey(k)}=${escValue(t)}` }));
  return translateMissing({ code, file, items, opts, label: `lang/${code}.ini`, glossary: glossaryFor(have) });
}

function chromeLocale(code) {
  const special = { 'pt-br': 'pt_BR', 'pt-pt': 'pt_PT', 'zh-cn': 'zh_CN', 'zh-tw': 'zh_TW', nb: 'no' };
  const loc = special[code] ?? code.replace('-', '_');
  return CHROME_LOCALES.has(loc) ? loc : CHROME_LOCALES.has(code.split('-')[0]) ? code.split('-')[0] : null;
}

async function doExtension(code, opts) {
  const loc = chromeLocale(code);
  if (!loc) {
    console.log(`extension: browsers have no "${code}" locale, the add-on stays in English for it`);
    return { done: 0, failed: [] };
  }
  const en = JSON.parse(fs.readFileSync(path.join(extDir, '_locales', 'en', 'messages.json'), 'utf8'));
  const dir = path.join(extDir, '_locales', loc);
  const file = path.join(dir, 'messages.json');
  if (!opts.dryRun && !fs.existsSync(file)) {
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(file, '{}\n');
  }
  const have = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : {};
  const items = Object.entries(en)
    .filter(([k]) => !have[k]?.message)
    .map(([k, v]) => ({
      key: k,
      text: v.message,
      write: (t) => ({ [k]: { ...v, message: k === 'extName' ? v.message : t } }),
    }));
  const ini = path.join(langDir, `${code}.ini`);
  const glossary = fs.existsSync(ini) ? glossaryFor(readIni(ini)) : [];
  const r = await translateMissing({ code, file, items, opts, label: `extension/_locales/${loc}`, glossary });
  if (!opts.dryRun) registerExtensionLocale(code, loc);
  return r;
}

function registerExtensionLocale(code, loc) {
  const bg = path.join(extDir, 'background.js');
  const text = fs.readFileSync(bg, 'utf8');
  const m = /const LOCALE_DIRS = \{([^}]*)\};/.exec(text);
  if (!m) return console.log('extension: LOCALE_DIRS not found in background.js, add the language there by hand');
  const key = /^[a-z]+$/.test(code) ? code : `'${code}'`;
  if (new RegExp(`(^|[\\s,{])${key.replace(/[-']/g, '\\$&')}:`).test(m[1])) return;
  const updated = text.replace(m[0], `const LOCALE_DIRS = {${m[1].replace(/\s*$/, '')}, ${key}: '${loc}' };`);
  fs.writeFileSync(bg, updated);
  console.log(`extension: added ${code} → ${loc} to LOCALE_DIRS in background.js`);
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help || (!opts.update && !opts.codes.length)) {
    console.log(fs.readFileSync(fileURLToPath(import.meta.url), 'utf8').split('\n').slice(1, 22).map((l) => l.replace(/^\/\/ ?/, '')).join('\n'));
    return;
  }
  let codes = opts.codes;
  if (opts.update && !codes.length) {
    codes = fs
      .readdirSync(langDir)
      .filter((f) => f.endsWith('.ini') && f !== 'en.ini')
      .map((f) => f.slice(0, -4));
  }
  for (const c of codes) if (!validCode(c) || c === 'en') throw new Error(`"${c}" is not a usable language code (examples: et, lv, sl, he, ar, pt-pt).`);

  if (!opts.dryRun && opts.provider !== 'echo') {
    const d = deepl();
    if (d) {
      const u = await d.usage().catch(() => null);
      if (u) console.log(`DeepL: ${u.used.toLocaleString('en')} of ${u.limit.toLocaleString('en')} characters used this month`);
    }
  }

  const failedAll = [];
  let quota = false;
  for (const code of codes) {
    try {
      const r = await doIni(code, opts, opts.update ? [] : opts.names);
      for (const k of r.failed) failedAll.push(`${code}.ini: ${JSON.stringify(k)}`);
      if (opts.extension) {
        const e = await doExtension(code, opts);
        for (const k of e.failed) failedAll.push(`${code} extension: ${k}`);
      }
    } catch (e) {
      console.error(`${code}: ${e.message}`);
      process.exitCode = 1;
      if (e.quota) {
        quota = true;
        break;
      }
    }
  }
  if (failedAll.length) {
    console.log(`\nLeft in English because a placeholder or name got lost in translation (${failedAll.length}):`);
    for (const f of failedAll) console.log(`  ${f}`);
    console.log('Run the same command again to retry them, or translate them by hand.');
  }
  if (quota) console.log('\nWhat was translated so far is saved. Run the same command after the limit resets, or use --provider azure.');
  if (!opts.dryRun) console.log('\nCheck: node scripts/i18n-check.mjs');
}

main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
