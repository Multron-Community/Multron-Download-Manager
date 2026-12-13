// Keeps the Chrome Web Store item in step with a release.
//   node scripts/cws-sync.mjs status <version>        prints the state (published | review | staged | rejected | older-in-review | missing |
//                                                     no-keys | auth-error | error) and the newest version the store has, or "-"
//   node scripts/cws-sync.mjs submit <version> <zip>  uploads the ZIP and sends it to review when the store does not have the version yet
// Needs CWS_SERVICE_ACCOUNT (the service account's JSON key) and CWS_PUBLISHER_ID.
import crypto from 'node:crypto';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

export const ITEM_ID = 'hgkcmkfmkomikbfpgihbmilcbmbejlme';
const API = 'https://chromewebstore.googleapis.com';
const SCOPE = 'https://www.googleapis.com/auth/chromewebstore';

export function compareVersions(a, b) {
  const pa = String(a).split('.').map(Number);
  const pb = String(b).split('.').map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] || 0) - (pb[i] || 0);
    if (d) return Math.sign(d);
  }
  return 0;
}

export function storeVersion(status) {
  const live = [status.publishedItemRevisionStatus, status.submittedItemRevisionStatus].filter((r) => r && !['REJECTED', 'CANCELLED'].includes(r.state));
  return live.flatMap(versionsOf).sort(compareVersions).pop() ?? null;
}

const versionsOf = (revision) => (revision?.distributionChannels ?? []).map((c) => c.crxVersion).filter(Boolean);

export function classify(status, version) {
  const published = versionsOf(status.publishedItemRevisionStatus);
  if (published.some((v) => compareVersions(v, version) >= 0)) return 'published';
  const submitted = status.submittedItemRevisionStatus;
  if (versionsOf(submitted).some((v) => compareVersions(v, version) >= 0)) {
    switch (submitted.state) {
      case 'PENDING_REVIEW':
        return 'review';
      case 'STAGED':
        return 'staged';
      case 'PUBLISHED':
      case 'PUBLISHED_TO_TESTERS':
        return 'published';
      case 'REJECTED':
        return 'rejected';
      default:
        return 'missing';
    }
  }
  if (submitted?.state === 'PENDING_REVIEW') return 'older-in-review';
  return 'missing';
}

const b64url = (data) => Buffer.from(data).toString('base64url');

export function serviceAccountJwt(key, now = Math.floor(Date.now() / 1000)) {
  const head = b64url(JSON.stringify({ alg: 'RS256', typ: 'JWT' }));
  const body = b64url(
    JSON.stringify({ iss: key.client_email, scope: SCOPE, aud: key.token_uri || 'https://oauth2.googleapis.com/token', iat: now, exp: now + 3600 })
  );
  const sig = crypto.createSign('RSA-SHA256').update(`${head}.${body}`).sign(key.private_key, 'base64url');
  return `${head}.${body}.${sig}`;
}

async function accessToken(key) {
  const res = await fetch(key.token_uri || 'https://oauth2.googleapis.com/token', {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams({ grant_type: 'urn:ietf:params:oauth:grant-type:jwt-bearer', assertion: serviceAccountJwt(key) })
  });
  const json = await res.json().catch(() => ({}));
  if (!res.ok || !json.access_token) {
    const err = new Error(`Google refused the service account key (HTTP ${res.status}): ${String(json.error_description || json.error || 'no access token').replace(/\.$/, '')}`);
    err.status = 401;
    throw err;
  }
  return json.access_token;
}

async function call(token, method, url, body, headers = {}) {
  const res = await fetch(url, { method, headers: { Authorization: `Bearer ${token}`, ...headers }, body });
  const text = await res.text();
  let json = {};
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = { raw: text };
  }
  if (!res.ok) {
    const reason = json.error?.message || json.raw || text || res.statusText;
    const err = new Error(`HTTP ${res.status}: ${String(reason).slice(0, 600)}`);
    err.status = res.status;
    throw err;
  }
  return json;
}

function credentials() {
  const raw = process.env.CWS_SERVICE_ACCOUNT;
  const publisher = process.env.CWS_PUBLISHER_ID?.trim();
  if (!raw || !publisher) return null;
  const key = JSON.parse(raw);
  if (!key.client_email || !key.private_key) throw new Error('CWS_SERVICE_ACCOUNT is not a service account JSON key (client_email or private_key is missing)');
  return { key, name: `publishers/${publisher}/items/${process.env.CWS_ITEM_ID?.trim() || ITEM_ID}` };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function status(version) {
  const creds = credentials();
  if (!creds) return { state: 'no-keys', storeVersion: null };
  const token = await accessToken(creds.key);
  const info = await call(token, 'GET', `${API}/v2/${creds.name}:fetchStatus`);
  return { state: classify(info, version), storeVersion: storeVersion(info), token, creds };
}

async function submit(version, zip) {
  const found = await status(version);
  if (found.state !== 'missing') return found;
  const { token, creds } = found;
  const upload = await call(token, 'POST', `${API}/upload/v2/${creds.name}:upload`, fs.readFileSync(zip), { 'Content-Type': 'application/zip' });
  let state = upload.uploadState;
  for (let i = 0; state === 'IN_PROGRESS' && i < 60; i++) {
    await sleep(5000);
    state = (await call(token, 'GET', `${API}/v2/${creds.name}:fetchStatus`)).lastAsyncUploadState;
  }
  if (state !== 'SUCCEEDED') throw new Error(`the upload of ${path.basename(zip)} (${version}) ended as ${state || 'unknown'}`);
  const published = await call(token, 'POST', `${API}/v2/${creds.name}:publish`, JSON.stringify({ publishType: 'DEFAULT_PUBLISH' }), {
    'Content-Type': 'application/json'
  });
  const warnings = (published.warningInfo?.warnings ?? []).map((w) => `${w.reason}: ${w.description}`);
  return { state: 'submitted', review: published.state, warnings };
}

async function main() {
  const [command, version, zip] = process.argv.slice(2);
  if (!['status', 'submit'].includes(command) || !version || (command === 'submit' && !zip)) {
    console.error('usage: node scripts/cws-sync.mjs status <version> | submit <version> <zip>');
    process.exit(2);
  }
  try {
    const result = command === 'status' ? await status(version) : await submit(version, zip);
    if (result.warnings?.length) console.error(`Chrome Web Store warnings: ${result.warnings.join('; ')}`);
    if (result.review) console.error(`Chrome Web Store state after publish: ${result.review}`);
    console.log(command === 'status' ? `${result.state} ${result.storeVersion || '-'}` : result.state);
  } catch (e) {
    const auth = e.status === 401 || e.status === 403;
    console.error(auth ? `${e.message}. Check that the service account's email is added in the Chrome Web Store Developer Dashboard (Account) and that CWS_PUBLISHER_ID is the publisher ID from Publisher > Settings.` : e.message);
    console.log(`${auth ? 'auth-error' : 'error'}${command === 'status' ? ' -' : ''}`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
