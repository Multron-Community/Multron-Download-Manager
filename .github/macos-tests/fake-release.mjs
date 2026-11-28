import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

const [dir, version, port] = process.argv.slice(2);
const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
fs.writeFileSync(path.join(dir, 'pubkey.txt'), publicKey.export({ format: 'der', type: 'spki' }).subarray(-32).toString('base64'));
const files = fs.readdirSync(dir).filter((n) => !n.endsWith('.txt') && !n.startsWith('update.json'));
const hashes = Object.fromEntries(files.map((n) => [n, crypto.createHash('sha256').update(fs.readFileSync(path.join(dir, n))).digest('hex')]));
const manifest = JSON.stringify({ name: 'multron-download-manager', version, files: hashes });
fs.writeFileSync(path.join(dir, 'update.json'), manifest);
fs.writeFileSync(path.join(dir, 'update.json.sig'), crypto.sign(null, Buffer.from(manifest), privateKey).toString('base64'));
const base = `http://127.0.0.1:${port}`;
const assets = [...files, 'update.json', 'update.json.sig'].map((n) => ({
  name: n,
  browser_download_url: `${base}/${n}`,
  size: fs.statSync(path.join(dir, n)).size
}));

http
  .createServer((req, res) => {
    console.log(`GET ${req.url}`);
    if (req.url === '/api') {
      res.setHeader('Content-Type', 'application/json');
      res.end(JSON.stringify({ tag_name: `v${version}`, html_url: `${base}/release`, body: 'Test release', published_at: new Date().toISOString(), assets }));
      return;
    }
    const file = path.join(dir, path.basename(decodeURIComponent(req.url)));
    if (!fs.existsSync(file)) {
      res.statusCode = 404;
      res.end();
      return;
    }
    res.setHeader('Content-Length', fs.statSync(file).size);
    fs.createReadStream(file).pipe(res);
  })
  .listen(Number(port), '127.0.0.1');
