#!/usr/bin/env node
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { root } from './lib.mjs';

const args = process.argv.slice(2);
const has = (name) => args.includes(`--${name}`);
if (has('help')) {
  console.log('usage: node scripts/check-all.mjs [--all] [--quick] [--list]\n\nRuns only the checks that the changed files need, several at a time.\nChecks that measure speed run alone at the end.\n  --all    run every check\n  --quick  leave out the Rust tests, the browser tests and the long interface tests\n  --list   only show what would run');
  process.exit(0);
}

const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).split('\n').filter(Boolean);
const changed = [...new Set([...git('diff', '--name-only', 'HEAD'), ...git('diff', '--name-only', '@{upstream}', 'HEAD'), ...git('ls-files', '--others', '--exclude-standard')])];
const touches = (...starts) => has('all') || changed.some((f) => starts.some((s) => f.startsWith(s)));

const rust = touches('src-tauri/', 'lang/', 'extension/');
const page = touches('frontend/', 'lang/', 'scripts/ui', 'src-tauri/src/settings');
const addon = touches('extension/', 'scripts/extension', 'scripts/browser-drivers', 'src-tauri/src/bridge');
const node = (script, ...rest) => [process.execPath, [`scripts/${script}`, ...rest]];
const npx = (...rest) => [process.execPath, [path.join('frontend', 'node_modules', ...rest.shift().split('/')), ...rest]];
const python = process.platform === 'win32' ? 'python' : 'python3';
const languages = fs.readdirSync(path.join(root, 'lang')).length;
const parts = Math.max(1, Math.min(4, Math.floor(os.cpus().length / 2)));
const LOOK = ['proof,look,full,colours', 'windows,words', 'fit', 'long', 'scroll,keys', 'speed'];

const jobs = [
  { name: 'translations', run: node('i18n-check.mjs') },
  { name: 'commands', run: node('command-check.mjs') },
  { name: 'types of the interface', run: node('type-check.mjs') },
  { name: 'code quality', run: node('quality-check.mjs') },
  { name: 'release files', run: [python, ['-B', 'scripts/prerelease-check.py']] },
  { name: 'svelte-check', when: page, run: npx('svelte-check/bin/svelte-check', '--workspace', 'frontend', '--threshold', 'error') },
  { name: 'unit tests of the interface', when: page, run: [process.execPath, ['--test', 'frontend/tests/*.test.ts']] },
  { name: 'rustfmt', when: rust, run: ['cargo', ['fmt', '--all', '--check', '--manifest-path', 'src-tauri/Cargo.toml']] },
  { name: 'clippy', when: rust, line: 'cargo', slow: true, run: ['cargo', ['clippy', '--manifest-path', 'src-tauri/Cargo.toml', '--workspace', '--all-targets', '--', '-D', 'warnings']] },
  { name: 'Rust tests', when: rust, line: 'cargo', slow: true, run: ['cargo', ['test', '--manifest-path', 'src-tauri/Cargo.toml', '--workspace']] },
  { name: 'extension in Chrome', when: addon, alone: true, slow: true, run: node('extension-smoke.mjs') },
  { name: 'extension in Firefox', when: addon, alone: true, slow: true, run: node('extension-smoke.mjs', '--firefox') },
  { name: 'every view in English', when: page && !has('all'), slow: true, run: node('ui-smoke.mjs', '--lang', 'en') },
  ...Array.from({ length: parts }, (_, i) => ({ name: `every view in ${languages} languages, part ${i + 1} of ${parts}`, when: has('all'), slow: true, run: node('ui-smoke.mjs', '--part', `${i + 1}/${parts}`) })),
  ...LOOK.map((only) => ({ name: `look of the interface: ${only}`, when: has('all'), slow: true, alone: only === 'speed', run: node('ui-quality.mjs', '--only', only) }))
].filter((j) => (j.when ?? true) && !(j.slow && has('quick')));

if (has('list')) {
  console.log(jobs.map((j) => j.name).join('\n'));
  process.exit(0);
}

const logs = fs.mkdtempSync(path.join(os.tmpdir(), 'multron-checks-'));
const most = Math.max(2, Math.floor(os.cpus().length / 2));
const busy = new Set();
const failed = [];
let running = 0;
let alone = false;
const started = Date.now();
const seconds = (from) => `${Math.round((Date.now() - from) / 1000)} s`;

await new Promise((done) => {
  const next = () => {
    if (!jobs.length && !running) return done();
    while (running < most && !alone) {
      const at = jobs.findIndex((j) => (!j.line || !busy.has(j.line)) && (!j.alone || (!running && jobs.every((o) => o.alone))));
      if (at < 0) return;
      start(jobs.splice(at, 1)[0]);
    }
  };
  const start = (job) => {
    running++;
    alone = Boolean(job.alone);
    if (job.line) busy.add(job.line);
    const from = Date.now();
    const log = path.join(logs, `${job.name.replace(/\W+/g, '-')}.txt`);
    const out = fs.openSync(log, 'w');
    let ended = false;
    const end = (code) => {
      if (ended) return;
      ended = true;
      fs.closeSync(out);
      running--;
      alone = false;
      busy.delete(job.line);
      console.log(`${code === 0 ? 'ok  ' : 'FAIL'} ${job.name} (${seconds(from)})`);
      if (code !== 0) failed.push({ ...job, log });
      next();
    };
    const child = spawn(job.run[0], job.run[1], { cwd: root, stdio: ['ignore', out, out] });
    child.on('error', (e) => {
      fs.writeSync(out, String(e));
      end(1);
    });
    child.on('exit', end);
  };
  next();
});

for (const { name, log } of failed) {
  const lines = fs.readFileSync(log, 'utf8').split(/\r?\n/).filter((l) => l.trim());
  const telling = lines.filter((l) => /fail|error|panicked|problem|-->|not ok/i.test(l) && !/\b0 (failed|problem|error)/i.test(l));
  console.log(`\n${name}: ${log}\n${(telling.length ? telling : lines).slice(-12).map((l) => `  ${l.slice(0, 220)}`).join('\n')}`);
}
console.log(`\n${failed.length ? `${failed.length} checks failed` : 'Every check passed'} in ${seconds(started)}`);
process.exit(failed.length ? 1 : 0);
