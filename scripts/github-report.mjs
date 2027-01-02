#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { root } from './lib.mjs';

const REPO = 'Multron-Community/Multron-Download-Manager';
const API = `https://api.github.com/repos/${REPO}`;
const args = process.argv.slice(2);
if (args.includes('--help')) {
  console.log('usage: node scripts/github-report.mjs [--days 7] [--all]\n\nShows what went wrong on GitHub since the last look: failed runs with their reason,\nknown holes in our libraries, and new issues and comments.\nGITHUB_TOKEN is optional; with it the alerts of the code scanning are shown too.');
  process.exit(0);
}
const folder = execFileSync('git', ['rev-parse', '--absolute-git-dir'], { cwd: root, encoding: 'utf8' }).trim();
const memory = path.join(folder, 'multron-github-report');
const days = args.includes('--days') ? Number(args[args.indexOf('--days') + 1]) : 7;
const last = !args.includes('--all') && !args.includes('--days') && fs.existsSync(memory) ? fs.readFileSync(memory, 'utf8').trim() : '';
const since = last || new Date(Date.now() - days * 864e5).toISOString();
const now = new Date().toISOString();

async function get(url, options = {}) {
  const headers = { 'user-agent': 'multron-github-report' };
  if (process.env.GITHUB_TOKEN && url.startsWith(API)) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  const answer = await fetch(url, { ...options, headers, signal: AbortSignal.timeout(30000) });
  if (!answer.ok) throw new Error(answer.status === 403 ? 'GitHub allows no more questions this hour' : `${answer.status} from ${new URL(url).pathname}`);
  return answer.json();
}
const line = (text) => console.log(text.replace(/\s+$/gm, ''));
const short = (text, most = 220) => (text ?? '').replace(/\s+/g, ' ').trim().slice(0, most);
let troubled = false;

async function runs() {
  const list = (await get(`${API}/actions/runs?per_page=100&created=%3E%3D${since.slice(0, 19)}Z`)).workflow_runs;
  const newest = new Map();
  for (const run of list) {
    const key = `${run.name} on ${run.head_branch}`;
    if (!newest.has(key) && run.status === 'completed' && !['skipped', 'cancelled'].includes(run.conclusion)) newest.set(key, run);
  }
  const bad = [...newest].filter(([, r]) => r.conclusion !== 'success');
  line(`GitHub runs: ${list.length}, still failing: ${bad.length}`);
  const told = await Promise.all(
    bad.slice(0, 8).map(async ([key, run]) => {
      const jobs = (await get(`${run.jobs_url}?per_page=100`)).jobs.filter((j) => !['success', 'skipped'].includes(j.conclusion));
      const why = await Promise.all(
        jobs.slice(0, 5).map(async (job) => {
          const step = job.steps.find((s) => s.conclusion === 'failure')?.name;
          const notes = await get(`${API}/check-runs/${job.id}/annotations`).catch(() => []);
          const note = notes.find((n) => n.annotation_level === 'failure' && !/^Process completed/.test(n.message));
          return `    ${job.name}: ${step ?? 'never started'}${note ? ` (${short(note.message, 160)})` : ''}`;
        })
      );
      return `  ${key}, ${run.created_at.slice(0, 16)}\n${why.join('\n')}\n    ${run.html_url}`;
    })
  );
  told.forEach(line);
  if (bad.length) troubled = true;
}

function libraries() {
  const list = [];
  const lock = fs.readFileSync(path.join(root, 'src-tauri', 'Cargo.lock'), 'utf8').replaceAll('\r', '');
  for (const [, name, version] of lock.matchAll(/name = "([^"]+)"\nversion = "([^"]+)"\nsource = "registry/g)) list.push({ ecosystem: 'crates.io', name, version });
  for (const file of ['package-lock.json', 'frontend/package-lock.json']) {
    for (const [at, p] of Object.entries(JSON.parse(fs.readFileSync(path.join(root, file), 'utf8')).packages)) {
      if (at && p.version) list.push({ ecosystem: 'npm', name: p.name ?? at.split('node_modules/').pop(), version: p.version });
    }
  }
  return list;
}

async function holes() {
  const list = libraries();
  const accepted = new Set([...fs.readFileSync(path.join(root, '.github', 'osv-scanner.toml'), 'utf8').matchAll(/^id = "([^"]+)"/gm)].map((m) => m[1]));
  const found = new Map();
  for (let i = 0; i < list.length; i += 500) {
    const part = list.slice(i, i + 500);
    const body = JSON.stringify({ queries: part.map(({ ecosystem, name, version }) => ({ package: { ecosystem, name }, version })) });
    const { results } = await get('https://api.osv.dev/v1/querybatch', { method: 'POST', body });
    results.forEach((r, k) => r.vulns?.forEach((v) => found.set(v.id, part[k])));
  }
  const open = [];
  const known = [];
  for (const [id, library] of found) {
    const hole = await get(`https://api.osv.dev/v1/vulns/${id}`);
    if ([id, ...(hole.aliases ?? [])].some((n) => accepted.has(n))) {
      known.push(`${id} ${library.name}`);
      continue;
    }
    const fixed = hole.affected?.flatMap((a) => a.ranges ?? []).flatMap((r) => r.events).map((e) => e.fixed).filter(Boolean);
    open.push(`  ${id} ${library.name} ${library.version}: ${short(hole.summary ?? hole.details, 130)}; fixed in ${fixed?.join(', ') || 'no version yet'}`);
  }
  line(`Libraries: ${list.length}, known holes: ${open.length}${known.length ? `, accepted in .github/osv-scanner.toml: ${known.join(', ')}` : ''}`);
  open.forEach(line);
  if (open.length) troubled = true;
}

async function issues() {
  const comments = (await get(`${API}/issues/comments?since=${since}&per_page=100`)).filter((c) => c.user.type !== 'Bot');
  const open = await get(`${API}/issues?state=open&per_page=100`);
  line(`Open: ${open.filter((i) => !i.pull_request).length} issues, ${open.filter((i) => i.pull_request).length} pull requests`);
  for (const i of open) line(`  #${i.number} ${i.created_at > since ? 'NEW ' : ''}${i.pull_request ? 'PR ' : ''}${short(i.title, 110)} (${i.user.login})`);
  if (comments.length) line('New comments:');
  for (const c of comments) line(`  #${c.issue_url.split('/').pop()} ${c.user.login} ${c.created_at.slice(0, 16)}: ${short(c.body)}`);
}

async function alerts() {
  if (!process.env.GITHUB_TOKEN) return;
  const list = await get(`${API}/code-scanning/alerts?state=open&per_page=100`);
  line(`Code scanning alerts: ${list.length}`);
  for (const a of list.slice(0, 15)) line(`  ${a.rule.security_severity_level ?? a.rule.severity} ${a.most_recent_instance.location?.path}: ${short(a.rule.description, 110)}`);
}

line(`Since ${since.slice(0, 16)}`);
let complete = true;
for (const part of [runs, holes, issues, alerts]) {
  try {
    await part();
  } catch (e) {
    complete = false;
    line(`${part.name}: could not be read, ${e.message}`);
  }
}
if (complete) fs.writeFileSync(memory, now);
process.exit(troubled ? 1 : complete ? 0 : 2);
