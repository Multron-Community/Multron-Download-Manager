import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { appVersion, root } from './lib.mjs';

const version = appVersion();
const name = `multron-download-manager-${version}`;
const work = path.join(root, 'dist', 'source');
const tree = path.join(work, name);
const out = path.join(root, 'dist', `${name}-source.tar.xz`);
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { cwd: root, stdio: 'inherit', ...opts });

if (process.platform !== 'linux') {
  console.error('source-tarball.mjs needs Linux (GNU tar)');
  process.exit(1);
}

run(process.execPath, [path.join(root, 'scripts', 'extension-builds.mjs')]);
run(process.execPath, [path.join(root, 'scripts', 'build-frontend.mjs')]);

fs.rmSync(work, { recursive: true, force: true });
fs.mkdirSync(work, { recursive: true });
const archive = execFileSync('git', ['archive', '--format=tar', `--prefix=${name}/`, 'HEAD'], { cwd: root, maxBuffer: 1 << 30 });
execFileSync('tar', ['-x', '-C', work], { input: archive });

for (const rel of ['frontend/dist', 'extension-build', 'extension/build.json', 'extension/LICENSE']) {
  const from = path.join(root, rel);
  if (fs.existsSync(from)) fs.cpSync(from, path.join(tree, rel), { recursive: true });
}

const crate = path.join(tree, 'src-tauri');
const config = execFileSync('cargo', ['vendor', '--locked', 'vendor'], { cwd: crate, maxBuffer: 1 << 26 }).toString();
const cargoConfig = path.join(crate, '.cargo', 'config.toml');
fs.mkdirSync(path.dirname(cargoConfig), { recursive: true });
const kept = fs.existsSync(cargoConfig) ? fs.readFileSync(cargoConfig, 'utf8').trimEnd() + '\n\n' : '';
fs.writeFileSync(cargoConfig, kept + config);

const stamp = execFileSync('git', ['log', '-1', '--format=%ct'], { cwd: root }).toString().trim();
fs.rmSync(out, { force: true });
run('tar', [
  '--sort=name',
  `--mtime=@${stamp}`,
  '--owner=0',
  '--group=0',
  '--numeric-owner',
  '-cJf',
  out,
  '-C',
  work,
  name,
], { env: { ...process.env, XZ_OPT: '-6 -T0' } });
fs.rmSync(work, { recursive: true, force: true });
console.log(`${path.relative(root, out)} (${(fs.statSync(out).size / 1048576).toFixed(1)} MB)`);
