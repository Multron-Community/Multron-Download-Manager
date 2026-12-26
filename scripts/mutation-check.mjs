#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, cpSync, rmSync, mkdtempSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { availableParallelism, tmpdir } from 'node:os';

const root = resolve(import.meta.dirname, '..');
const args = process.argv.slice(2);
const opt = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};
if (args.includes('--help')) {
  console.log(`Breaks the code on purpose, one small change at a time, and checks that the tests notice each change.
A change the tests do not notice ("survived") shows a place where a real bug would slip through.
Only copies in the temporary folder are changed, never the files of the project.

  node scripts/mutation-check.mjs [--file frontend/src/lib/torrents.ts] [--first 'node --test frontend/tests/torrents.test.ts'] [--test 'node --test "frontend/tests/*.test.ts"'] [--min 90] [--limit N] [--jobs N]

--first    quick tests that run before --test; only a change they do not notice goes on to --test
--min      lowest share of changes the tests must catch, in percent (default 90)
--limit    try at most this many changes (default: all)
--jobs     copies that are tested at the same time (default: a quarter of the processor cores, 1 to 4)`);
  process.exit(0);
}
const file = resolve(root, opt('--file', 'frontend/src/lib/torrents.ts'));
const testCmd = opt('--test', 'node --test "frontend/tests/*.test.ts"');
const firstCmd = opt('--first', '');
const min = Number(opt('--min', '90'));
const limit = Number(opt('--limit', '0')) || Infinity;
const jobs = Math.max(1, Number(opt('--jobs', '0')) || Math.min(4, Math.floor(availableParallelism() / 4)));

const SWAPS = [
  ['===', '!=='],
  ['!==', '==='],
  ['>=', '<'],
  ['<=', '>'],
  ['&&', '||'],
  ['||', '&&'],
  ['??', '&&'],
  [' > ', ' >= '],
  [' < ', ' <= '],
  [' + ', ' - '],
  [' - ', ' + '],
  [' * ', ' / '],
  ['true', 'false'],
  ['false', 'true'],
  ['!d.', 'd.'],
  ['Math.max', 'Math.min'],
  ['Math.min', 'Math.max']
];

function codeRanges(line) {
  const out = [];
  let quote = null;
  let start = 0;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === '\\') i++;
      else if (c === quote) {
        quote = null;
        start = i + 1;
      }
    } else if (c === "'" || c === '"' || c === '`') {
      out.push([start, i]);
      quote = c;
    } else if (c === '/' && line[i + 1] === '/') {
      out.push([start, i]);
      return out;
    }
  }
  if (!quote) out.push([start, line.length]);
  return out;
}

function mutants(text) {
  const lines = text.split('\n');
  const found = [];
  lines.forEach((line, n) => {
    const t = line.trim();
    if (!t || t.startsWith('import ') || t.startsWith('export type') || t.startsWith('|') || /[=(,]\s*\/[^/*]/.test(line)) return;
    for (const [from, to] of codeRanges(line)) {
      const part = line.slice(from, to);
      for (const [a, b] of SWAPS) {
        let at = part.indexOf(a);
        while (at >= 0) {
          const pos = from + at;
          const before = line[pos - 1] ?? '';
          const after = line[pos + a.length] ?? '';
          const wordy = /\w/.test(a[0]);
          const clash = (wordy && /\w/.test(before)) || (wordy && /\w/.test(after)) || (a === '>=' && before === '=') || (a === '<=' && before === '=') || (a === '&&' && after === '&') || (a === '||' && after === '|') || (a === '??' && after === '=');
          if (!clash) found.push({ line: n, pos, from: a, to: b });
          at = part.indexOf(a, at + 1);
        }
      }
    }
  });
  return found;
}

const NEEDED = ['frontend', 'extension', 'lang', 'package.json'];
const SKIPPED = ['node_modules', 'dist'];
const PACKAGES = 'frontend/node_modules/@tauri-apps';

function copyOfProject() {
  const home = mkdtempSync(join(tmpdir(), 'mutation-'));
  for (const name of NEEDED) cpSync(join(root, name), join(home, name), { recursive: true, filter: (from) => !SKIPPED.includes(relative(join(root, 'frontend'), from)) });
  cpSync(join(root, PACKAGES), join(home, PACKAGES), { recursive: true });
  return home;
}

function run(home, command = testCmd) {
  return new Promise((done) => {
    const child = spawn(command, { cwd: home, shell: true, stdio: 'ignore', timeout: 300_000 });
    child.on('error', () => done(false));
    child.on('exit', (code) => done(code === 0));
  });
}

const remove = (home) => rmSync(home, { recursive: true, force: true, maxRetries: 5 });

const original = readFileSync(file, 'utf8');
const nl = original.includes('\r\n') ? '\r\n' : '\n';
const text = original.replace(/\r\n/g, '\n');
const all = mutants(text).slice(0, limit);
const name = relative(root, file);
const homes = Array.from({ length: Math.min(jobs, Math.max(1, all.length)) }, copyOfProject);

try {
  if ((firstCmd && !(await run(homes[0], firstCmd))) || !(await run(homes[0]))) {
    console.error('The tests fail before anything is changed; fix them first.');
    process.exitCode = 2;
  } else {
    const survived = [];
    let next = 0;
    let tried = 0;
    const work = async (home) => {
      while (next < all.length) {
        const m = all[next++];
        const lines = text.split('\n');
        const line = lines[m.line];
        lines[m.line] = line.slice(0, m.pos) + m.to + line.slice(m.pos + m.from.length);
        writeFileSync(join(home, name), lines.join(nl));
        if ((!firstCmd || (await run(home, firstCmd))) && (await run(home))) {
          survived.push(m);
          console.log(`  survived ${m.line + 1}: ${m.from} -> ${m.to}   ${line.trim().slice(0, 110)}`);
        }
        if (++tried % 25 === 0) console.log(`  ${tried}/${all.length} tried`);
      }
    };
    await Promise.all(homes.map(work));
    const caught = all.length - survived.length;
    const score = all.length ? (100 * caught) / all.length : 100;
    console.log(`Mutation check of ${name}: ${caught} of ${all.length} changes caught (${score.toFixed(1)}%), ${survived.length} survived`);
    if (score < min) {
      console.error(`Fewer than ${min}% were caught: add tests for the lines above.`);
      process.exitCode = 1;
    }
  }
} finally {
  homes.forEach(remove);
}
