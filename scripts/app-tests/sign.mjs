import crypto from 'node:crypto';
import fs from 'node:fs';

const [dir, base, version, file, mode] = process.argv.slice(2);
const seed = Buffer.alloc(32, mode === 'badkey' ? 9 : 7);
const key = (s) => crypto.createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), s]), format: 'der', type: 'pkcs8' });
const name = `Multron-Download-Manager_${version}_fedora_x86_64.rpm`;
fs.copyFileSync(file, `${dir}/${name}`);
const hash = crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const manifest = JSON.stringify({ name: 'multron-download-manager', version, files: { [name]: hash } });
fs.writeFileSync(`${dir}/update.json`, manifest);
fs.writeFileSync(`${dir}/update.json.sig`, crypto.sign(null, Buffer.from(manifest), key(seed)).toString('base64'));
const pub = crypto.createPublicKey(key(Buffer.alloc(32, 7))).export({ format: 'der', type: 'spki' }).subarray(-32).toString('base64');
fs.writeFileSync(`${dir}/key.pub`, pub);
fs.writeFileSync(`${dir}/latest`, JSON.stringify({ tag_name: 'v' + version, html_url: base, body: 'notes', published_at: '2026-12-23T00:00:00Z', assets: [name, 'update.json', 'update.json.sig'].map((n) => ({ name: n, browser_download_url: `${base}/static/${n}`, size: 0 })) }));
