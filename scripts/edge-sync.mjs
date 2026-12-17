import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { compareVersions } from './cws-sync.mjs';

export const STORE_ID = '0RDCKFP9H480';
export const PRODUCT_ID = '65d18f96-9286-46b0-94ee-c71ae8c1ba22';
const API = process.env.EDGE_API_URL || 'https://api.addons.microsoftedge.microsoft.com';
const PUBLIC = process.env.EDGE_PUBLIC_URL || 'https://microsoftedge.microsoft.com/addons/getproductdetails';
const NOTES =
  'Update of Multron Download Manager Browser Extension. It works together with the free Multron Download Manager desktop app (https://github.com/Multron-Community/Multron-Download-Manager/releases/latest): install and start the app, install the extension, press Allow in the app, then click a file link on any site; the download appears in the app. No account is needed.';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function storeDetails(fetcher = fetch) {
  const res = await fetcher(`${PUBLIC}/${process.env.EDGE_STORE_ID?.trim() || STORE_ID}`);
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`Edge Add-ons answered HTTP ${res.status}`);
  const json = await res.json();
  return { version: json.version || null, crxId: json.crxId || null };
}

function credentials() {
  const client = process.env.EDGE_CLIENT_ID?.trim();
  const key = process.env.EDGE_API_KEY?.trim();
  return client && key ? { client, key, product: process.env.EDGE_PRODUCT_ID?.trim() || PRODUCT_ID } : null;
}

async function call(creds, method, url, body, headers = {}) {
  const res = await fetch(url, { method, headers: { Authorization: `ApiKey ${creds.key}`, 'X-ClientID': creds.client, ...headers }, body });
  const text = await res.text();
  let json = {};
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = { raw: text };
  }
  if (!res.ok) {
    const err = new Error(`HTTP ${res.status}: ${String(json.message || json.errorCode || json.raw || res.statusText).slice(0, 600)}`);
    err.status = res.status;
    throw err;
  }
  return { json, location: res.headers.get('location') };
}

export const operationId = (location) => String(location || '').split('/').filter(Boolean).pop() || '';

async function waitFor(creds, url) {
  for (let i = 0; i < 60; i++) {
    if (i) await sleep(Number(process.env.EDGE_POLL_MS || 5000));
    const { json } = await call(creds, 'GET', url);
    if (json.status && json.status !== 'InProgress') return json;
  }
  return { status: 'InProgress' };
}

const reason = (op) => [op.message, op.errorCode, ...(op.errors ?? []).map((e) => e.message)].filter(Boolean).join('; ');

async function status(version) {
  const found = await storeDetails();
  if (!found) return { state: 'not-listed', storeVersion: null };
  if (found.version && compareVersions(found.version, version) >= 0) return { state: 'published', storeVersion: found.version };
  return { state: credentials() ? 'missing' : 'no-keys', storeVersion: found.version };
}

async function submit(version, zip) {
  const found = await status(version);
  if (found.state !== 'missing') return found;
  const creds = credentials();
  const base = `${API}/v1/products/${creds.product}/submissions`;
  const upload = await call(creds, 'POST', `${base}/draft/package`, fs.readFileSync(zip), { 'Content-Type': 'application/zip' });
  const uploaded = await waitFor(creds, `${base}/draft/package/operations/${operationId(upload.location)}`);
  if (uploaded.status !== 'Succeeded') {
    const text = reason(uploaded);
    return { state: /in ?progress|review|pending/i.test(text) ? 'busy' : 'error', detail: `the upload of ${path.basename(zip)} ended as ${uploaded.status}: ${text}` };
  }
  const publish = await call(creds, 'POST', base, JSON.stringify({ notes: NOTES }), { 'Content-Type': 'application/json' });
  const published = await waitFor(creds, `${base}/operations/${operationId(publish.location)}`);
  if (published.status === 'Failed') {
    const text = reason(published);
    return { state: /in ?progress|review|pending/i.test(text) ? 'busy' : 'error', detail: `publishing ended as Failed: ${text}` };
  }
  return { state: 'submitted', detail: `publishing: ${published.status}` };
}

async function main() {
  const [command, version, zip] = process.argv.slice(2);
  if (!['status', 'submit'].includes(command) || !version || (command === 'submit' && !zip)) {
    console.error('usage: node scripts/edge-sync.mjs status <version> | submit <version> <zip>');
    process.exit(2);
  }
  try {
    const result = command === 'status' ? await status(version) : await submit(version, zip);
    if (result.detail) console.error(result.detail);
    console.log(command === 'status' ? `${result.state} ${result.storeVersion || '-'}` : result.state);
  } catch (e) {
    const auth = e.status === 401 || e.status === 403;
    console.error(auth ? `${e.message}. Check EDGE_CLIENT_ID and EDGE_API_KEY (Partner Center > Microsoft Edge > Publish API); API keys expire and must be renewed there.` : e.message);
    console.log(`${auth ? 'auth-error' : 'error'}${command === 'status' ? ' -' : ''}`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
