import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { releaseNotes, zipOf } from './msstore-sync.mjs';

const script = fileURLToPath(new URL('./msstore-sync.mjs', import.meta.url));
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'multron-msstore-'));
const msix = path.join(work, 'Multron-Download-Manager-9.9.9-x64.msix');
const notes = path.join(work, 'notes.md');
fs.writeFileSync(msix, Buffer.concat([Buffer.from('PK'), Buffer.alloc(5000, 7)]));
fs.writeFileSync(notes, '- **Torrents are faster.** Long text.\n- **A smoother window on Linux.** Long text.\n- **New `button`.** Text.\n');

async function store(plan, run) {
  const seen = [];
  let polls = 0;
  const server = http.createServer(async (req, res) => {
    const parts = [];
    for await (const c of req) parts.push(c);
    const body = Buffer.concat(parts);
    const url = req.url.split('?')[0];
    seen.push({ key: `${req.method} ${url}`, url: req.url, body, headers: req.headers });
    const send = (code, json) => res.writeHead(code, { 'Content-Type': 'application/json' }).end(json === undefined ? '' : JSON.stringify(json));
    const app = '/v1.0/my/applications/9P9VVK151GXG';
    if (url === '/products/9P9VVK151GXG') return send(200, { name: `multron-download-manager_${plan.live ?? '1.3.0'}.0_x64__id` });
    if (url === '/tenant/oauth2/token') return plan.badKey ? send(401, { error_description: 'invalid client secret' }) : send(200, { access_token: 'token-1' });
    if (url !== '/blob' && req.headers.authorization !== 'Bearer token-1') return send(401, { message: 'no token' });
    if (url === app) return send(200, plan.pending ? { pendingApplicationSubmission: { id: '7' } } : {});
    if (url === `${app}/submissions/7/status`) return send(200, { status: plan.pending });
    if (req.method === 'POST' && url === `${app}/submissions`) {
      return send(201, {
        id: '8', targetPublishMode: 'Manual', fileUploadUrl: `http://127.0.0.1:${server.address().port}/blob?sig=a+b`, pricing: { priceId: 'Free' },
        listings: { 'en-us': { baseListing: { description: 'Kept', releaseNotes: 'old' } } },
        applicationPackages: [{ id: '1', fileName: 'old.msix', fileStatus: 'Uploaded' }]
      });
    }
    if (req.method === 'PUT' && url === `${app}/submissions/8`) return send(200, {});
    if (url === '/blob') return send(plan.badUpload ? 403 : 201);
    if (url === `${app}/submissions/8/commit`) return send(202, { status: 'CommitStarted' });
    if (url === `${app}/submissions/8/status`) return send(200, { status: ++polls < 2 ? 'CommitStarted' : plan.end ?? 'PreProcessing', statusDetails: { errors: plan.end ? [{ code: 'InvalidPackage', details: 'too old' }] : [] } });
    if (req.method === 'DELETE' && url === `${app}/submissions/8`) return send(204);
    return send(404, { message: `no ${url}` });
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${server.address().port}`;
  const keys = plan.noKeys ? { MSSTORE_TENANT_ID: '', MSSTORE_CLIENT_ID: '', MSSTORE_CLIENT_SECRET: '' } : { MSSTORE_TENANT_ID: 'tenant', MSSTORE_CLIENT_ID: 'client', MSSTORE_CLIENT_SECRET: 'top-secret' };
  const child = spawn(process.execPath, [script, ...(plan.args ?? ['submit', '9.9.9', msix, notes])], {
    env: { ...process.env, ...keys, MSSTORE_API_URL: base, MSSTORE_LOGIN_URL: base, MSSTORE_PUBLIC_URL: `${base}/products`, MSSTORE_POLL_MS: '5' }
  });
  let out = '';
  let err = '';
  child.stdout.on('data', (d) => (out += d));
  child.stderr.on('data', (d) => (err += d));
  await new Promise((r) => child.on('close', r));
  server.close();
  assert.ok(!/top-secret|token-1|sig=/.test(out + err), 'a secret was printed');
  await run({ out: out.trim(), err, seen, did: (key) => seen.filter((s) => s.key.endsWith(key)) });
}

const cases = {
  'sends the new package': [{}, ({ out, did }) => {
    assert.equal(out, 'submitted');
    const sent = JSON.parse(did('/submissions/8')[0].body);
    assert.deepEqual(sent.applicationPackages.map((p) => [p.fileName, p.fileStatus]), [['old.msix', 'PendingDelete'], [path.basename(msix), 'PendingUpload']]);
    assert.deepEqual([sent.listings['en-us'].baseListing.description, sent.listings['en-us'].baseListing.releaseNotes], ['Kept', '• Torrents are faster.\n• New button.']);
    assert.deepEqual([sent.targetPublishMode, sent.pricing.priceId], ['Immediate', 'Free']);
    const blob = did('PUT /blob')[0];
    assert.deepEqual([blob.url, blob.headers['x-ms-blob-type']], ['/blob?sig=a%2Bb', 'BlockBlob']);
    assert.deepEqual(blob.body, zipOf(path.basename(msix), fs.readFileSync(msix)));
    assert.equal(did('/submissions/8/commit').length, 1);
  }],
  'does nothing when the Store has it': [{ live: '9.9.9' }, ({ out, seen }) => assert.deepEqual([out, seen.length], ['published', 1])],
  'reports the Store version': [{ args: ['status', '9.9.9'] }, ({ out }) => assert.equal(out, 'missing 1.3.0')],
  'says that the keys are missing': [{ noKeys: true, args: ['status', '9.9.9'] }, ({ out }) => assert.equal(out, 'no-keys 1.3.0')],
  'waits while another one is in review': [{ pending: 'Certification' }, ({ out, did }) => assert.deepEqual([out, did('POST /v1.0/my/applications/9P9VVK151GXG/submissions').length], ['busy', 0])],
  'leaves a draft of the user alone': [{ pending: 'PendingCommit' }, ({ out, seen }) => assert.deepEqual([out, seen.some((s) => s.key.startsWith('DELETE'))], ['draft', false])],
  'names a refused key': [{ badKey: true }, ({ out, err }) => { assert.equal(out, 'auth-error'); assert.match(err, /MSSTORE_CLIENT_SECRET/); }],
  'removes its own draft when the upload fails': [{ badUpload: true }, ({ out, did }) => assert.deepEqual([out, did('PUT /blob').length, did('DELETE /v1.0/my/applications/9P9VVK151GXG/submissions/8').length, did('/commit').length], ['error', 3, 1, 0])],
  'shows why the Store refused it': [{ end: 'CommitFailed' }, ({ out, err }) => { assert.equal(out, 'rejected'); assert.match(err, /InvalidPackage: too old/); }],
  'refuses a package of another version': [{ args: ['submit', '9.9.8', msix] }, ({ out }) => assert.equal(out, 'error')]
};

let failed = 0;
for (const [name, [plan, run]] of Object.entries(cases)) {
  try {
    await store(plan, run);
    console.log(`ok    ${name}`);
  } catch (e) {
    failed++;
    console.log(`FAIL  ${name}: ${e.message}`);
  }
}
try {
  assert.ok(releaseNotes(Array.from({ length: 200 }, (_, i) => `- **Change number ${i}.** x`).join('\n')).length <= 1500);
  assert.equal(releaseNotes(''), 'Fixes and improvements.');
  console.log('ok    keeps the release notes short');
} catch (e) {
  failed++;
  console.log(`FAIL  keeps the release notes short: ${e.message}`);
}
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
