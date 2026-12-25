import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 }).split('\0').filter(Boolean);
const read = (file) => fs.readFileSync(path.join(root, file), 'utf8');
const problems = [];
const fail = (rule, text) => problems.push(`${rule}: ${text}`);

const LONGEST = 900;
const ALLOWED_LONGER = {
  'extension/content.js': 1570,
  'extension/background.js': 1200,
  'scripts/prerelease-check.py': 1210,
  'src-tauri/src/browsers.rs': 1180,
  'frontend/src/lib/store.svelte.ts': 1020,
  'src-tauri/src/cli.rs': 980,
  'src-tauri/src/torrent_paths.rs': 970,
  'scripts/ui-smoke.mjs': 960,
  'src-tauri/src/manager/playback.rs': 925
};
const BUNDLE_KB = { 'index.css': 190, total: 1300 };

const skipped = /^(src-tauri\/patches|src-tauri\/gen|frontend\/public\/splash\.css|frontend\/node_modules|node_modules)\b/;
const isTest = (file) => /(^|\/)(tests?|fixtures)(\/|\.rs$)|\.test\.ts$/.test(file);
const files = [...new Set([...git('ls-files', '-z'), ...git('ls-files', '-z', '-o', '--exclude-standard')])]
  .filter((file) => !skipped.test(file) && fs.existsSync(path.join(root, file)));
const code = files.filter((file) => /\.(rs|ts|svelte|js|mjs|css|py|sh)$/.test(file));

function hiddenFromGit() {
  const places = ['frontend/src', 'src-tauri/src', 'src-tauri/cli/src', 'src-tauri/http-helper/src', 'scripts', 'lang', 'extension'];
  for (const file of git('ls-files', '-z', '-o', '-i', '--exclude-standard', '--', ...places)) {
    if (/__pycache__|extension\/build\.json$/.test(file)) continue;
    fail('git leaves out a source file', file);
  }
}

function tooLong() {
  for (const file of code) {
    if (isTest(file)) continue;
    const lines = read(file).split('\n').length;
    const limit = ALLOWED_LONGER[file] ?? LONGEST;
    if (lines > limit) fail('file is too long to read well', `${file} has ${lines} lines, the limit is ${limit}`);
  }
  for (const file of Object.keys(ALLOWED_LONGER)) if (!files.includes(file)) fail('the length list names a file that is gone', file);
}

function leftovers() {
  const rules = [
    [/\.(ts|svelte)$/, /\bconsole\.(log|debug|trace)\(/],
    [/\.(ts|svelte|js|mjs)$/, /^\s*debugger;/],
    [/\.rs$/, /\b(dbg|todo|unimplemented)!\(/],
    [/\.(rs|ts|svelte|js|mjs|py|sh|css)$/, /\b([F]IXME|[X]XX|[H]ACK)\b/],
    [/\.(rs|ts|svelte|js|mjs|py|sh|css|yml|html)$/, /^(<{7}|>{7})( |$)/],
    [/\.test\.ts$/, /\b(test|it|describe)\.only\(/]
  ];
  for (const file of code) {
    if (/^scripts\/(quality-check\.mjs|prerelease-check\.py)$/.test(file)) continue;
    read(file).split('\n').forEach((line, i) => {
      for (const [kind, pattern] of rules) if (kind.test(file) && pattern.test(line)) fail('left over from trying things out', `${file}:${i + 1} ${line.trim().slice(0, 90)}`);
    });
  }
}

function unusedModules() {
  const sources = files.filter((file) => /^frontend\/(src|tests|index\.html|vite)/.test(file) && /\.(ts|svelte|html|css)$/.test(file));
  const reached = new Set();
  const resolve = (from, target) => {
    const base = target.startsWith('/') ? path.posix.join('frontend', target) : path.posix.join(path.posix.dirname(from), target);
    return [base, `${base}.ts`, `${base}/index.ts`, base.replace(/\.js$/, '.ts')].find((x) => sources.includes(x));
  };
  const visit = (file) => {
    if (!file || reached.has(file)) return;
    reached.add(file);
    for (const m of read(file).matchAll(/(?:from\s+|import\s*\(\s*|import\s+|src=|@import\s+)["']([^"']+)["']/g)) if (/^[./]/.test(m[1])) visit(resolve(file, m[1]));
  };
  for (const file of sources) if (file.endsWith('.html')) visit(file);
  for (const file of sources) if (file.startsWith('frontend/src/') && !file.endsWith('.d.ts') && !reached.has(file)) fail('nothing uses this file', file);
  return [...reached].filter((file) => /^frontend\/src\/.*\.ts$/.test(file));
}

function unusedExports(modules) {
  const everything = files.filter((file) => /^(frontend\/(src|tests)|scripts)\//.test(file) && /\.(ts|svelte|mjs)$/.test(file)).map((file) => [file, read(file)]);
  for (const file of modules) {
    const own = read(file);
    for (const m of own.matchAll(/^export (?:async )?(?:function|const|let|class) (\w+)/gm)) {
      const word = new RegExp(`(?<![\\w$])${m[1]}(?![\\w$])`, 'g');
      if ((own.match(word) ?? []).length > 1) continue;
      if (!everything.some(([other, text]) => other !== file && word.test(text))) fail('nothing uses this function', `${file}: ${m[1]}`);
    }
  }
}

function unusedStyles() {
  const text = files.filter((file) => /^(frontend\/(src|public|index\.html)|scripts\/splash)/.test(file) && /\.(ts|svelte|js|html|mjs)$/.test(file)).map(read).join('\n');
  const parts = new Set(text.split(/[^\w-]+/));
  const starts = [...text.matchAll(/([a-z][\w-]*-)(?:\$\{|\{|' ?\+)/g)].map((m) => m[1]);
  const seen = new Set();
  for (const file of files.filter((x) => x.startsWith('frontend/src/styles/'))) {
    const css = read(file).replace(/url\("[^"]*"\)/g, 'none').replace(/\{[^{}]*\}/g, (block) => (block.includes('{') ? block : ' {} '));
    for (const m of css.matchAll(/\.(-?[a-z_][\w-]*)(?:\\.[^\s,{:>]*)?/gi)) {
      const name = m[1];
      if (m[0].includes('\\') || seen.has(name) || parts.has(name) || starts.some((x) => name.startsWith(x))) continue;
      seen.add(name);
      fail('nothing uses this style', `${file}: .${name}`);
    }
  }
}

function bundleSize() {
  const dir = path.join(root, 'frontend', 'dist', 'assets');
  if (!fs.existsSync(dir)) return fail('the size check needs a build', 'run npm --prefix frontend run build first');
  let total = 0;
  for (const name of fs.readdirSync(dir)) {
    if (!/\.(js|css)$/.test(name)) continue;
    const kb = fs.statSync(path.join(dir, name)).size / 1024;
    total += kb;
    const plain = name.replace(/-[\w-]{8}\./, '.');
    if (BUNDLE_KB[plain] && kb > BUNDLE_KB[plain]) fail('the interface grew', `${plain} is ${kb.toFixed(0)} KB, the limit is ${BUNDLE_KB[plain]} KB`);
  }
  if (total > BUNDLE_KB.total) fail('the interface grew', `all files are ${total.toFixed(0)} KB, the limit is ${BUNDLE_KB.total} KB`);
  console.log(`interface: ${total.toFixed(0)} KB`);
}

hiddenFromGit();
tooLong();
leftovers();
unusedExports(unusedModules());
unusedStyles();
if (process.argv.includes('--bundle')) bundleSize();
for (const text of problems) console.log(`  FAIL ${text}`);
console.log(`${code.length} source files looked at, ${problems.length} problem(s)`);
if (problems.length) process.exitCode = 1;
