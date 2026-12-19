import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { compareVersions } from './cws-sync.mjs';

export const STORE_ID = '9P9VVK151GXG';
const API = process.env.MSSTORE_API_URL || 'https://manage.devcenter.microsoft.com';
const LOGIN = process.env.MSSTORE_LOGIN_URL || 'https://login.microsoftonline.com';
const PUBLIC = process.env.MSSTORE_PUBLIC_URL || 'https://displaycatalog.mp.microsoft.com/v7.0/products';
const POLL_MS = Number(process.env.MSSTORE_POLL_MS || 15000);
const NOTES_LIMIT = 1500;
const WORKING = ['CommitStarted', 'PreProcessing', 'PendingPublication', 'Certification', 'Publishing', 'Release', 'Published'];
const OTHER_SYSTEMS = /\b(linux|macos|snap|flatpak|appimage|fedora|ubuntu|gnome|kde)\b/i;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function storeVersion() {
  const res = await fetch(`${PUBLIC}/${STORE_ID}?market=US&languages=en-us`, { signal: AbortSignal.timeout(30000) });
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`the Microsoft Store answered HTTP ${res.status}`);
  const found = [...(await res.text()).matchAll(/multron-download-manager_(\d+\.\d+\.\d+)\.\d+_/g)].map((m) => m[1]);
  return found.sort(compareVersions).pop() ?? null;
}

export function releaseNotes(markdown) {
  const titles = [...markdown.matchAll(/^- \*\*(.+?)\*\*/gm)].map((m) => m[1].replace(/[`*]/g, '').trim()).filter((t) => !OTHER_SYSTEMS.test(t));
  let text = '';
  for (const title of titles) {
    const next = `${text}${text ? '\n' : ''}• ${title}`;
    if (next.length > NOTES_LIMIT) break;
    text = next;
  }
  return text || 'Fixes and improvements.';
}

export function zipOf(name, data) {
  const file = Buffer.from(name, 'utf8');
  const common = Buffer.alloc(26);
  common.writeUInt16LE(20, 0);
  common.writeUInt16LE(0x21, 8);
  common.writeUInt32LE(zlib.crc32(data), 10);
  common.writeUInt32LE(data.length, 14);
  common.writeUInt32LE(data.length, 18);
  common.writeUInt16LE(file.length, 22);
  const local = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), common, file]);
  const central = Buffer.concat([Buffer.from('PK\x01\x02\x14\x00', 'latin1'), common, Buffer.alloc(14), file]);
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06', 0, 'latin1');
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(central.length, 12);
  end.writeUInt32LE(local.length + data.length, 16);
  return Buffer.concat([local, data, central, end]);
}

export function withPackage(submission, fileName, notes) {
  const next = structuredClone(submission);
  for (const p of next.applicationPackages ?? []) p.fileStatus = 'PendingDelete';
  next.applicationPackages = [...(next.applicationPackages ?? []), { fileName, fileStatus: 'PendingUpload', minimumDirectXVersion: 'None', minimumSystemRam: 'None' }];
  for (const listing of Object.values(next.listings ?? {})) {
    if (listing.baseListing) listing.baseListing.releaseNotes = notes;
  }
  next.targetPublishMode = 'Immediate';
  return next;
}

function credentials() {
  const [tenant, client, secret] = ['TENANT_ID', 'CLIENT_ID', 'CLIENT_SECRET'].map((k) => process.env[`MSSTORE_${k}`]?.trim());
  return tenant && client && secret ? { tenant, client, secret } : null;
}

function failure(res, text) {
  let json = {};
  try {
    json = JSON.parse(text);
  } catch {
    json = {};
  }
  const said = json.error_description || json.message || json.code || text || res.statusText;
  return Object.assign(new Error(`HTTP ${res.status}: ${String(said).replace(/\s+/g, ' ').slice(0, 500)}`), { status: res.status });
}

async function signIn({ tenant, client, secret }) {
  const res = await fetch(`${LOGIN}/${encodeURIComponent(tenant)}/oauth2/token`, {
    method: 'POST',
    body: new URLSearchParams({ grant_type: 'client_credentials', client_id: client, client_secret: secret, resource: 'https://manage.devcenter.microsoft.com' }),
    signal: AbortSignal.timeout(60000)
  });
  const text = await res.text();
  if (!res.ok) throw Object.assign(failure(res, text), { auth: true });
  return JSON.parse(text).access_token;
}

async function call(token, method, url, body) {
  const tries = method === 'GET' ? 4 : 1;
  for (let i = 1; ; i++) {
    try {
      const res = await fetch(`${API}/v1.0/my/applications/${STORE_ID}${url}`, {
        method,
        headers: { Authorization: `Bearer ${token}`, ...(body ? { 'Content-Type': 'application/json; charset=utf-8' } : {}) },
        body: body ? JSON.stringify(body) : undefined,
        signal: AbortSignal.timeout(180000)
      });
      const text = await res.text();
      if (!res.ok) throw failure(res, text);
      return text ? JSON.parse(text) : {};
    } catch (e) {
      if (i >= tries || (e.status && e.status < 500 && e.status !== 429)) throw e;
      await sleep(POLL_MS * i);
    }
  }
}

async function upload(url, zip) {
  for (let i = 1; ; i++) {
    let problem;
    try {
      const res = await fetch(url.replaceAll('+', '%2B'), { method: 'PUT', headers: { 'x-ms-blob-type': 'BlockBlob' }, body: zip, signal: AbortSignal.timeout(600000) });
      if (res.ok) return;
      problem = `HTTP ${res.status}`;
    } catch (e) {
      problem = e.name;
    }
    if (i === 3) throw new Error(`the package could not be uploaded (${problem})`);
    await sleep(POLL_MS * i);
  }
}

const problems = (details) => [...(details?.errors ?? []), ...(details?.warnings ?? [])].map((e) => `${e.code}: ${e.details}`).join('; ').slice(0, 800);

async function status(version) {
  const live = await storeVersion();
  if (live && compareVersions(live, version) >= 0) return { state: 'published', store: live };
  return { state: credentials() ? 'missing' : 'no-keys', store: live };
}

async function submit(version, file, notesFile) {
  const found = await status(version);
  if (found.state !== 'missing') return found;
  const data = fs.readFileSync(file);
  const name = path.basename(file);
  if (!name.includes(`-${version}-`) || data.subarray(0, 2).toString('latin1') !== 'PK') return { state: 'error', detail: `${name} is not the package of ${version}` };
  const notes = releaseNotes(notesFile && fs.existsSync(notesFile) ? fs.readFileSync(notesFile, 'utf8') : '');
  const token = await signIn(credentials());

  const pending = (await call(token, 'GET', '')).pendingApplicationSubmission?.id;
  if (pending) {
    const { status: now, statusDetails } = await call(token, 'GET', `/submissions/${pending}/status`);
    if (WORKING.includes(now)) return { state: 'busy', detail: `the submission in Partner Center is at ${now}` };
    return { state: 'draft', detail: `Partner Center has an unfinished submission (${now}). ${problems(statusDetails)}`.trim() };
  }

  const submission = await call(token, 'POST', '/submissions');
  const at = `/submissions/${submission.id}`;
  let committing = false;
  try {
    await call(token, 'PUT', at, withPackage(submission, name, notes));
    await upload(submission.fileUploadUrl, zipOf(name, data));
    committing = true;
    await call(token, 'POST', `${at}/commit`);
  } catch (e) {
    if (!committing) await call(token, 'DELETE', at).catch(() => console.error('The unfinished submission could not be deleted; delete it in Partner Center.'));
    throw e;
  }
  let now = { status: 'CommitStarted' };
  for (let i = 0; i < 60 && now.status === 'CommitStarted'; i++) {
    await sleep(POLL_MS);
    now = await call(token, 'GET', `${at}/status`);
  }
  if (!WORKING.includes(now.status)) return { state: 'rejected', detail: `the submission ended as ${now.status}. ${problems(now.statusDetails)}` };
  return { state: 'submitted', detail: `status: ${now.status}` };
}

async function main() {
  const [command, version, file, notesFile] = process.argv.slice(2);
  if (!['status', 'submit'].includes(command) || !version || (command === 'submit' && !file)) {
    console.error('usage: node scripts/msstore-sync.mjs status <version> | submit <version> <package.msix> [release-notes.md]');
    process.exit(2);
  }
  try {
    const result = command === 'status' ? await status(version) : await submit(version, file, notesFile);
    if (result.detail) console.error(result.detail);
    console.log(command === 'status' ? `${result.state} ${result.store || '-'}` : result.state);
  } catch (e) {
    const auth = e.auth || e.status === 401 || e.status === 403;
    console.error(auth ? `${e.message}. Check the MSSTORE_TENANT_ID, MSSTORE_CLIENT_ID and MSSTORE_CLIENT_SECRET secrets and the Manager role of the app in Partner Center; keys expire and must be renewed there.` : e.message);
    console.log(`${auth ? 'auth-error' : 'error'}${command === 'status' ? ' -' : ''}`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
