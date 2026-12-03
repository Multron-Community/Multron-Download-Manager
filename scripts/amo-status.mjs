// Prints the state of an add-on version on addons.mozilla.org:
//   public | waiting | rejected | missing | auth-error | error
// With AMO_JWT_ISSUER / AMO_JWT_SECRET set it asks as the add-on's owner, so versions that are
// still in review are found too; without them only public versions are visible.
// Usage: node scripts/amo-status.mjs <version>
import crypto from 'node:crypto';

const SLUG = 'multron-download-manager';
const version = process.argv[2];
if (!version) {
  console.error('usage: node scripts/amo-status.mjs <version>');
  process.exit(2);
}

const b64url = (data) => Buffer.from(data).toString('base64url');

function jwt(issuer, secret) {
  const now = Math.floor(Date.now() / 1000);
  const head = b64url(JSON.stringify({ alg: 'HS256', typ: 'JWT' }));
  const body = b64url(JSON.stringify({ iss: issuer, jti: crypto.randomUUID(), iat: now, exp: now + 60 }));
  const sig = crypto.createHmac('sha256', secret).update(`${head}.${body}`).digest('base64url');
  return `${head}.${body}.${sig}`;
}

const { AMO_JWT_ISSUER: issuer, AMO_JWT_SECRET: secret } = process.env;
const headers = issuer && secret ? { Authorization: `JWT ${jwt(issuer, secret)}` } : {};

async function main() {
  const res = await fetch(`https://addons.mozilla.org/api/v5/addons/addon/${SLUG}/versions/${encodeURIComponent(version)}/`, { headers });
  if (res.status === 401 || res.status === 403) {
    console.error(`addons.mozilla.org refused the API keys (HTTP ${res.status}); they must belong to an owner or developer of the add-on.`);
    return 'auth-error';
  }
  if (res.status === 404) return 'missing';
  if (!res.ok) {
    console.error(`addons.mozilla.org answered HTTP ${res.status}`);
    return 'error';
  }
  const data = await res.json();
  const status = data.file?.status;
  console.error(`addons.mozilla.org: version ${version}, file status "${status}"`);
  return status === 'public' ? 'public' : status === 'disabled' ? 'rejected' : 'waiting';
}

main()
  .then((state) => console.log(state))
  .catch((e) => {
    console.error(`addons.mozilla.org could not be reached: ${e.message}`);
    console.log('error');
  });
