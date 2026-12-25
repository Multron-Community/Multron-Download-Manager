#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { accessSync, chmodSync, closeSync, constants, cpSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, readlinkSync, renameSync, rmdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer, request } from 'node:http';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromeDriver, firefoxDriver, onPath, sleep, waitFor } from './browser-drivers.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const verbose = args.includes('--verbose');
const keep = args.includes('--keep');
const kind = args.includes('--flatpak') ? 'flatpak' : args.includes('--snap') ? 'snap' : '';
const installFrom = option('--install');
const browserChoice = option('--browser') ?? 'firefox';
const browsers = browserChoice === 'both' ? ['firefox', 'chrome'] : [browserChoice];
const extensionSource = option('--extension') ?? 'bundled';

const usage = `Tests the browser extension with Multron installed from Flathub or the Snap Store.

  node scripts/sandbox-extension-test.mjs --flatpak|--snap [--install store|<file>] [--browser firefox|chrome|both] [--extension bundled|repo] [--keep] [--verbose]

  --install store    install the app from Flathub or the Snap Store first
  --install <file>   install a .flatpak bundle or a .snap file first
  --extension        bundled (default): the extension that comes with the installed app
                     repo: the extension in this folder; it reloads itself once when it meets an app of another build
  --keep             keep the test folders for a look afterwards

The app's own settings and data are moved aside during the test and put back afterwards.
The app must be closed before the test starts.`;

if (!kind || args.includes('--help') || !browsers.every((b) => b === 'firefox' || b === 'chrome') || !['bundled', 'repo'].includes(extensionSource)) {
  console.log(usage);
  process.exit(args.includes('--help') ? 0 : 2);
}
if (process.platform !== 'linux') {
  console.error('Flatpak and Snap exist only on Linux.');
  process.exit(2);
}

const home = homedir();
const nativeRs = readFileSync(join(root, 'src-tauri', 'src', 'nativehost.rs'), 'utf8');
const constant = (name) => {
  const m = nativeRs.match(new RegExp(`pub const ${name}: &str = "([^"]+)"`));
  if (!m) throw new Error(`src-tauri/src/nativehost.rs has no ${name}; update this test`);
  return m[1];
};
const HOST_NAME = constant('HOST_NAME');
const FIREFOX_ID = constant('FIREFOX_ID');
const CHROMIUM_ID = constant('CHROMIUM_ID');
const hostFile = `${HOST_NAME}.json`;
const appId = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8')).identifier;
const flatpakId = readdirSync(join(root, 'flatpak')).find((f) => f.endsWith('.yml')).replace(/\.yml$/, '');
const snapcraft = readFileSync(join(root, 'snap', 'snapcraft.yaml'), 'utf8');
const snapName = snapcraft.match(/^name:\s*(\S+)/m)[1];
const snapPlug = snapcraft.match(/^ {2}([\w-]+):\s*\n {4}interface: personal-files\s*$/m)?.[1] ?? '';
const settingsVersion = Number(readFileSync(join(root, 'src-tauri', 'src', 'settings', 'normalize.rs'), 'utf8').match(/pub const SETTINGS_VERSION: u32 = (\d+);/)[1]);
const chromiumVendors = ['google-chrome', 'chromium', 'microsoft-edge', 'BraveSoftware/Brave-Browser', 'vivaldi'];
const flatpakRs = readFileSync(join(root, 'src-tauri', 'src', 'flatpak.rs'), 'utf8');
const wrapperDir = flatpakRs.match(/\.join\("data\/([^"]+)"\)/)?.[1] ?? 'multron-download-manager';
const flatpakBrowsers = [...flatpakRs.matchAll(/id: "([^"]+)",[\s\S]*?hosts: Hosts::(Chromium|Firefox)\(([^)]*)\)/g)]
  .map(([, id, type, list]) => ({ id, type, dirs: [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]) }));
const firefoxHost = join(home, '.mozilla', 'native-messaging-hosts', hostFile);

function run(cmd, argv, { inherit = false, timeout = 60000, env = process.env } = {}) {
  const r = spawnSync(cmd, argv, { encoding: 'utf8', timeout, env, stdio: inherit ? 'inherit' : 'pipe' });
  return { status: r.error ? -1 : r.status, stdout: r.stdout ?? '', stderr: r.stderr ?? '', error: r.error };
}

function asRoot(argv, then = 'start this test without --install') {
  if (process.getuid() === 0) return run(argv[0], argv.slice(1), { inherit: true, timeout: 1800000 });
  const r = run('sudo', ['-n', ...argv], { inherit: true, timeout: 1800000 });
  if (r.status !== 0) console.error(`Could not run "sudo ${argv.join(' ')}" without a password. Run it yourself, then ${then}.`);
  return r;
}

function processes(match) {
  const out = [];
  for (const pid of readdirSync('/proc')) {
    if (!/^\d+$/.test(pid)) continue;
    try {
      if (match(readlinkSync(`/proc/${pid}/exe`))) out.push(Number(pid));
    } catch {
    }
  }
  return out;
}

function find(dir, test, depth) {
  const out = [];
  let entries = [];
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return out;
  }
  for (const e of entries) {
    const full = join(dir, e.name);
    if (e.isDirectory() && depth > 0) out.push(...find(full, test, depth - 1));
    else if (e.isFile() && test(e.name)) out.push(full);
  }
  return out;
}

const snapLine = () => run('snap', ['list', snapName]).stdout.split('\n')[1]?.trim().split(/\s+/) ?? [];
const snapProcesses = () => processes((exe) => exe.startsWith(`/snap/${snapName}/`));
const plugName = `${snapName}:${snapPlug}`;
function plugState() {
  if (!snapPlug) return 'connected';
  const row = run('snap', ['connections', snapName]).stdout.split('\n').map((l) => l.trim().split(/\s+/)).find((c) => c[1] === plugName);
  if (!row) return 'missing';
  return row[2] === '-' ? 'disconnected' : 'connected';
}

const targets = {
  flatpak: {
    label: 'Flatpak',
    installHint: `flatpak install flathub ${flatpakId}`,
    installed: () => run('flatpak', ['info', flatpakId]).status === 0,
    version: () => run('flatpak', ['info', flatpakId]).stdout.match(/Version:\s*(\S+)/)?.[1] ?? '?',
    install(source) {
      run('flatpak', ['remote-add', '--user', '--if-not-exists', 'flathub', 'https://dl.flathub.org/repo/flathub.flatpakrepo'], { inherit: true });
      const argv = source === 'store' ? ['flathub', flatpakId] : ['--bundle', resolve(source)];
      return run('flatpak', ['install', '--user', '-y', '--noninteractive', ...argv], { inherit: true, timeout: 1800000 }).status === 0;
    },
    appHome: () => join(home, '.var', 'app', flatpakId),
    files: () => {
      const location = run('flatpak', ['info', '--show-location', flatpakId]).stdout.trim();
      return location ? join(location, 'files') : '';
    },
    dirs: () => [join(home, '.var', 'app', flatpakId, 'config', appId), join(home, '.var', 'app', flatpakId, 'data', appId)],
    privateHome: () => null,
    running: () => run('flatpak', ['ps', '--columns=application']).stdout.split('\n').some((l) => l.trim() === flatpakId),
    start: ['flatpak', ['run', flatpakId, '--minimized']],
    stop(force) {
      run('flatpak', ['kill', flatpakId]);
      if (force) for (const pid of processes((exe) => exe === '/app/bin/multron-download-manager')) process.kill(pid, 'SIGKILL');
    }
  },
  snap: {
    label: 'Snap',
    installHint: `sudo snap install ${snapName}`,
    installed: () => run('snap', ['list', snapName]).status === 0,
    version: () => snapLine()[1] ?? '?',
    install(source) {
      return asRoot(source === 'store' ? ['snap', 'install', snapName] : ['snap', 'install', '--dangerous', resolve(source)]).status === 0;
    },
    appHome: () => join(home, 'snap', snapName),
    files: () => join('/snap', snapName, 'current'),
    dirs: () => {
      const data = join(home, 'snap', snapName, snapLine()[2]);
      return [join(data, '.config', appId), join(data, '.local', 'share', appId)];
    },
    privateHome: () => join(home, 'snap', snapName, snapLine()[2]),
    running: () => snapProcesses().length > 0,
    start: ['snap', ['run', snapName, '--minimized']],
    stop(force) {
      for (const pid of snapProcesses()) {
        try {
          process.kill(pid, force ? 'SIGKILL' : 'SIGTERM');
        } catch {
        }
      }
    }
  }
};
const target = targets[kind];

const problems = [];
const results = [];
async function step(name, fn) {
  const before = problems.length;
  try {
    await fn();
  } catch (e) {
    problems.push(`${name}: ${e.message}`);
  }
  const ok = problems.length === before;
  results.push({ name, ok });
  console.log(`  ${ok ? 'ok  ' : 'FAIL'} ${name}`);
  if (!ok) for (const p of problems.slice(before)) console.log(`       ${p.slice(name.length + 2)}`);
  return ok;
}

function freePort() {
  return new Promise((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => done(port));
    });
  });
}

const sha256 = (b) => createHash('sha256').update(b).digest('hex');
const bodies = new Map();
function body(name) {
  if (!bodies.has(name)) {
    const parts = [];
    let block = createHash('sha256').update(name).digest();
    for (let n = 0; n < 1536 * 1024; n += block.length) {
      parts.push(block);
      block = createHash('sha256').update(block).digest();
    }
    bodies.set(name, Buffer.concat(parts));
  }
  return bodies.get(name);
}

const cookie = randomBytes(8).toString('hex');
const served = [];
const pageHtml = (browser) => `<!doctype html><html><head><meta charset="utf-8"><title>Multron sandbox test</title></head><body>
<h1>Multron sandbox test</h1>
<p><a id="link" href="/files/${browser}-link.zip">${browser}-link.zip</a></p>
<p><a id="later" href="/files/${browser}-started.zip">${browser}-started.zip</a></p>
</body></html>`;
const site = createServer((req, res) => {
  const url = new URL(req.url, 'http://localhost');
  served.push({ method: req.method, path: url.pathname, cookie: req.headers.cookie ?? '', range: req.headers.range ?? '' });
  const page = url.pathname.match(/^\/page\/(\w+)\.html$/);
  if (page) {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'set-cookie': `session=${cookie}; Path=/` });
    res.end(pageHtml(page[1]));
    return;
  }
  const file = url.pathname.match(/^\/files\/([\w.-]+)$/);
  if (!file) {
    res.writeHead(404);
    res.end();
    return;
  }
  const data = body(file[1]);
  const headers = {
    'content-type': file[1].endsWith('.zip') ? 'application/zip' : 'application/octet-stream',
    'accept-ranges': 'bytes',
    'content-disposition': `attachment; filename="${file[1]}"`,
    'last-modified': 'Wed, 16 Dec 2026 10:00:00 GMT',
    etag: `"${sha256(data).slice(0, 16)}"`
  };
  let start = 0;
  let end = data.length - 1;
  let status = 200;
  const range = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
  if (range) {
    if (range[1] === '') start = Math.max(0, data.length - Number(range[2]));
    else {
      start = Number(range[1]);
      if (range[2] !== '') end = Math.min(Number(range[2]), end);
    }
    if (start > end) {
      res.writeHead(416, { 'content-range': `bytes */${data.length}` });
      res.end();
      return;
    }
    status = 206;
    headers['content-range'] = `bytes ${start}-${end}/${data.length}`;
  }
  headers['content-length'] = end - start + 1;
  res.writeHead(status, headers);
  res.end(req.method === 'HEAD' ? undefined : data.subarray(start, end + 1));
});

const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 14);
const workRoot = mkdtempSync(join(tmpdir(), 'multron-sandbox-'));
const downloads = join(home, `multron-sandbox-test-${stamp}`);
const appLog = join(workRoot, 'app.log');
const uuid = randomUUID();
const origins = { firefox: `moz-extension://${uuid}`, chrome: `chrome-extension://${CHROMIUM_ID}` };
let bridgePort = 0;
const helpers = [];
const created = [];
const moved = [];
let savedHosts = new Map();
let appHomeExisted = true;
let appStarted = false;
let cleaned = false;
let plugConnected = false;

function ping(origin) {
  return new Promise((done) => {
    const req = request({ host: '127.0.0.1', port: bridgePort, path: '/api/ping', headers: { origin }, timeout: 2000 }, (res) => {
      let text = '';
      res.on('data', (c) => (text += c));
      res.on('end', () => {
        try {
          done(JSON.parse(text));
        } catch {
          done(null);
        }
      });
    });
    req.on('error', () => done(null));
    req.on('timeout', () => {
      req.destroy();
      done(null);
    });
    req.end();
  });
}

function hostFiles() {
  const files = [firefoxHost, ...chromiumVendors.map((v) => join(home, '.config', v, 'NativeMessagingHosts', hostFile))];
  for (const app of flatpakBrowsers) {
    const base = join(home, '.var', 'app', app.id);
    files.push(join(base, 'data', wrapperDir, 'native-host.sh'));
    if (app.type === 'Chromium') files.push(join(base, 'config', app.dirs[0], 'NativeMessagingHosts', hostFile));
    else for (const d of app.dirs) files.push(join(base, d, 'native-messaging-hosts', hostFile));
  }
  return files;
}

function saveHosts() {
  savedHosts = new Map(hostFiles().map((f) => [f, existsSync(f) ? { data: readFileSync(f), mode: statSync(f).mode } : null]));
}

function restoreHosts() {
  for (const f of new Set([...savedHosts.keys(), ...hostFiles()])) {
    const before = savedHosts.get(f);
    if (before) {
      if (existsSync(f) && readFileSync(f).equals(before.data)) continue;
      mkdirSync(dirname(f), { recursive: true });
      writeFileSync(f, before.data);
      chmodSync(f, before.mode & 0o7777);
    } else if (existsSync(f)) {
      rmSync(f, { force: true });
      let dir = dirname(f);
      for (let i = 0; i < 3 && dir.startsWith(`${home}/`); i++, dir = dirname(dir)) {
        try {
          rmdirSync(dir);
        } catch {
          break;
        }
      }
    }
  }
}

function prepareData() {
  const dirs = target.dirs();
  for (const dir of dirs) {
    if (existsSync(`${dir}.sandbox-test-backup`)) throw new Error(`${dir}.sandbox-test-backup is left from an earlier run; move it back to ${dir} first`);
  }
  appHomeExisted = existsSync(target.appHome());
  for (const dir of dirs) {
    if (existsSync(dir)) {
      renameSync(dir, `${dir}.sandbox-test-backup`);
      moved.push([dir, `${dir}.sandbox-test-backup`]);
    } else moved.push([dir, null]);
  }
  mkdirSync(dirs[0], { recursive: true });
  mkdirSync(dirs[1], { recursive: true });
  mkdirSync(downloads, { recursive: true });
  const settings = {
    settingsVersion,
    language: 'en',
    downloadDir: downloads,
    bridgeEnabled: true,
    bridgePort,
    bridgeRequirePairing: true,
    trustedExtensions: browsers.map((b) => origins[b]),
    extensionSetupDone: true,
    confirmBrowserDownloads: false,
    askSha256: false,
    askForPrograms: false,
    progressWindow: false,
    blockPrivateLinks: false,
    checkUpdatesOnStartup: false,
    autoUpdate: false,
    ytdlpAutoUpdate: false,
    ffmpegAutoUpdate: false,
    denoAutoUpdate: false,
    cloudScan: false,
    notifications: false,
    soundOnComplete: false,
    soundOnFail: false,
    startMinimized: true,
    resumeOnStartup: false,
    clipboardMonitor: false,
    launchAtStartup: false,
    torrentEnabled: false,
    autoExtract: false
  };
  writeFileSync(join(dirs[0], 'settings.json'), JSON.stringify(settings, null, 2));
}

function restoreData() {
  for (const [dir, backup] of moved.splice(0)) {
    rmSync(dir, { recursive: true, force: true });
    if (backup) renameSync(backup, dir);
  }
  if (!appHomeExisted) rmSync(target.appHome(), { recursive: true, force: true });
}

async function startHelpers() {
  const env = process.env;
  if (onPath('Xvfb')) {
    let n = 90;
    while (existsSync(`/tmp/.X11-unix/X${n}`) || existsSync(`/tmp/.X${n}-lock`)) n++;
    const xvfb = spawn('Xvfb', [`:${n}`, '-screen', '0', '1280x800x24', '-nolisten', 'tcp'], { stdio: 'ignore' });
    helpers.push(xvfb);
    await waitFor('Xvfb', async () => existsSync(`/tmp/.X11-unix/X${n}`), 15000);
    env.DISPLAY = `:${n}`;
    delete env.WAYLAND_DISPLAY;
  } else if (!env.DISPLAY && !env.WAYLAND_DISPLAY) throw new Error('there is no display; install Xvfb (xorg-x11-server-Xvfb or xvfb)');
  else console.log('  Xvfb was not found, so the app runs on your own display');
  const standardBus = env.XDG_RUNTIME_DIR ? join(env.XDG_RUNTIME_DIR, 'bus') : '';
  if (!env.DBUS_SESSION_BUS_ADDRESS && standardBus && existsSync(standardBus)) env.DBUS_SESSION_BUS_ADDRESS = `unix:path=${standardBus}`;
  else if (!env.DBUS_SESSION_BUS_ADDRESS && onPath('dbus-daemon')) {
    const socket = standardBus || join(workRoot, 'bus');
    const bus = spawn('dbus-daemon', ['--session', '--nofork', `--address=unix:path=${socket}`], { stdio: 'ignore' });
    helpers.push(bus);
    created.push(socket);
    await waitFor('the session bus', async () => existsSync(socket), 10000);
    env.DBUS_SESSION_BUS_ADDRESS = `unix:path=${socket}`;
  }
}

function startApp() {
  const fd = openSync(appLog, 'a');
  const [cmd, argv] = target.start;
  const child = spawn(cmd, argv, { stdio: ['ignore', fd, fd], detached: true, env: process.env });
  child.unref();
  closeSync(fd);
  appStarted = true;
}

async function stopApp() {
  target.stop(false);
  const closed = await waitFor('the app to close', async () => !target.running(), 15000).then(() => true, () => false);
  if (!closed) {
    target.stop(true);
    await waitFor('the app to close', async () => !target.running(), 10000);
  }
  await waitFor('the bridge to stop', async () => !(await ping(origins.firefox)), 10000);
}

function appLogTail(lines = 25) {
  try {
    return readFileSync(appLog, 'utf8').trim().split('\n').slice(-lines).map((l) => `       | ${l}`).join('\n');
  } catch {
    return '';
  }
}

function findDownload(name) {
  return find(downloads, (n) => n === name, 4)[0];
}

async function arrived(name, ms = 90000) {
  const want = sha256(body(name));
  return waitFor(`${name} to be downloaded into ${downloads}`, async () => {
    const f = findDownload(name);
    if (!f) return null;
    const data = readFileSync(f);
    return data.length === body(name).length && sha256(data) === want ? f : null;
  }, ms);
}

function nativeCall(path, argv) {
  return new Promise((done) => {
    const child = spawn(path, argv, { stdio: ['pipe', 'pipe', 'pipe'], env: process.env });
    let out = Buffer.alloc(0);
    let err = '';
    const timer = setTimeout(() => {
      child.kill('SIGKILL');
      done(`no answer in 20 s${err ? `; it printed: ${err.trim().slice(-300)}` : ''}`);
    }, 20000);
    child.stdout.on('data', (c) => (out = Buffer.concat([out, c])));
    child.stderr.on('data', (c) => (err += c));
    child.on('error', (e) => {
      clearTimeout(timer);
      done(`it could not run: ${e.message}`);
    });
    child.on('exit', (code) => {
      clearTimeout(timer);
      const len = out.length >= 4 ? out.readUInt32LE(0) : 0;
      const reply = out.length >= 4 + len ? out.subarray(4, 4 + len).toString() : out.toString();
      done(`exit ${code}, reply ${reply || 'none'}${err ? `, it printed: ${err.trim().slice(-300)}` : ''}`);
    });
    const message = Buffer.from(JSON.stringify({ action: 'launch' }));
    const len = Buffer.alloc(4);
    len.writeUInt32LE(message.length);
    child.stdin.end(Buffer.concat([len, message]));
  });
}

function missingHostReason(file) {
  if (kind === 'snap' && snapPlug) {
    const state = plugState();
    if (state === 'missing') return `the app did not write ${file}: this Snap has no ${snapPlug} plug yet (it came with a later version), so it may not write to the browser folders in ${home}`;
    if (state === 'disconnected') return `the app did not write ${file}: the ${snapPlug} plug is not connected; run "sudo snap connect ${plugName}"`;
  }
  const inside = target.privateHome() ? find(target.privateHome(), (n) => n === hostFile, 7) : [];
  if (inside.length) return `the app wrote ${inside[0]} inside the ${target.label} home folder, where browsers do not look, instead of ${file}`;
  if (target.privateHome()) return `the app did not write ${file}: inside the ${target.label} its home folder is ${target.privateHome()}, so it looks for the browser folders there instead of in ${home}`;
  return `the app did not write ${file}`;
}

async function diagnose(browser, manifest) {
  if (!existsSync(manifest)) return missingHostReason(manifest);
  const host = JSON.parse(readFileSync(manifest, 'utf8'));
  if (!existsSync(host.path)) return `${manifest} points to ${host.path}, which does not exist`;
  try {
    accessSync(host.path, constants.X_OK);
  } catch {
    return `${host.path} cannot be run`;
  }
  if (await ping(origins[browser])) return 'the app is running, but the download did not arrive';
  const reply = await nativeCall(host.path, browser === 'firefox' ? [manifest, FIREFOX_ID] : [`chrome-extension://${CHROMIUM_ID}/`]);
  const up = await waitFor('the app', async () => (await ping(origins[browser]))?.paired, 30000).then(() => true, () => false);
  const stays = up && (await sleep(5000).then(() => ping(origins[browser])));
  return `running ${host.path} by hand: ${reply}; after that the app ${up ? (stays ? 'started and kept running' : 'started but closed again') : 'did not start'}`;
}

function chromiumHost() {
  return chromiumVendors.map((v) => join(home, '.config', v, 'NativeMessagingHosts', hostFile)).find((f) => existsSync(f));
}

function bundledExtension(browser) {
  const folder = browser === 'firefox' ? 'browser-extension-firefox' : 'browser-extension';
  const files = target.files();
  if (!files || !existsSync(files)) return null;
  const found = find(files, (n) => n === 'manifest.json', 5).find((f) => dirname(f).endsWith(`/${folder}`));
  return found ? dirname(found) : null;
}

async function browserRun(browser) {
  const work = join(workRoot, browser);
  mkdirSync(work, { recursive: true });
  const extDir = join(work, 'extension');
  let source = extensionSource === 'bundled' ? bundledExtension(browser) : null;
  if (extensionSource === 'bundled' && !source) console.log(`  the installed app has no ${browser} extension folder, so the one in this folder is used`);
  source ??= join(root, browser === 'firefox' ? join('extension-build', 'firefox') : 'extension');
  if (verbose) console.log(`  ${browser} extension: ${source}`);
  cpSync(source, extDir, { recursive: true });
  const bgPath = join(extDir, 'background.js');
  const bg = readFileSync(bgPath, 'utf8');
  if (!bg.includes('port: 6801,')) throw new Error('background.js no longer has "port: 6801," in DEFAULTS; update this test');
  writeFileSync(bgPath, bg.replace('port: 6801,', `port: ${bridgePort},`));
  const origin = origins[browser];
  const browserProblems = [];
  const note = (where, message) => browserProblems.push(`${where}: ${message}`);
  let manifest = firefoxHost;
  const driver = browser === 'firefox'
    ? firefoxDriver({ work, extDir, fail: note, uuid })
    : chromeDriver({
      work,
      fail: note,
      profileReady(profile) {
        const source = chromiumHost();
        if (!source) return;
        manifest = join(profile, 'NativeMessagingHosts', hostFile);
        mkdirSync(dirname(manifest), { recursive: true });
        cpSync(source, manifest);
      }
    });
  const siteUrl = `http://localhost:${site.address().port}`;
  let page = null;
  try {
    await driver.start();
    const connected = await step(`${browser}: the extension connects to the app`, async () => {
      const base = await driver.install(extDir);
      if (base !== origin) throw new Error(`the extension origin is ${base}, expected ${origin}`);
      let last = '';
      for (let attempt = 1; ; attempt++) {
        try {
          const tab = await driver.open(`${base}/popup.html`);
          await waitFor('the popup to say Connected', async () => {
            last = await driver.eval(tab, `document.getElementById('status-text')?.textContent ?? ''`).catch(() => last);
            return /Connected/.test(last);
          }, 20000);
          await driver.close(tab).catch(() => {});
          break;
        } catch (e) {
          if (attempt === 2) throw new Error(last ? `the popup says "${last}"` : e.message);
          await sleep(3000);
        }
      }
    });
    if (!connected) return;
    await step(`${browser}: a clicked link is downloaded by the app`, async () => {
      page = await driver.open(`${siteUrl}/page/${browser}.html`);
      await waitFor('the content script', async () => driver.contentScript(page).catch(() => false), 15000);
      await sleep(500);
      await driver.eval(page, `document.getElementById('link').click()`);
      await arrived(`${browser}-link.zip`);
    });
    await step(`${browser}: the app sends the browser's cookies`, async () => {
      const gets = served.filter((r) => r.path === `/files/${browser}-link.zip` && r.method === 'GET');
      if (!gets.length) throw new Error('the app never asked the test site for the file');
      if (!gets.some((r) => r.cookie.includes(`session=${cookie}`))) throw new Error(`the app sent the cookies "${gets.map((r) => r.cookie).join('", "')}"`);
    });
    await step(`${browser}: a browser download is handed to the app`, async () => {
      const tab = await driver.open(`${siteUrl}/files/${browser}-browser.bin`, { download: true });
      await arrived(`${browser}-browser.bin`);
      await driver.close(tab).catch(() => {});
    });
    const started = await step(`${browser}: the extension starts the app when it is closed`, async () => {
      if (!page) throw new Error('the test page did not open');
      await stopApp();
      await driver.eval(page, `document.getElementById('later').click()`);
      try {
        await arrived(`${browser}-started.zip`, 60000);
      } catch (e) {
        throw new Error(`${e.message}; ${await diagnose(browser, manifest)}`);
      }
    });
    if (started) {
      await step(`${browser}: the app keeps running after the extension started it`, async () => {
        await sleep(5000);
        if (!(await ping(origin))?.paired) throw new Error('the app closed again');
      });
    }
  } finally {
    await driver.stop().catch(() => {});
    if (!(await ping(origin))) {
      startApp();
      await waitFor('the app to start again', async () => (await ping(origin))?.paired, 60000).catch(() => {});
    }
    for (const p of browserProblems) {
      if (verbose || /exception/.test(p)) console.log(`       ${browser} said: ${p}`);
    }
  }
}

async function cleanup() {
  if (cleaned) return;
  cleaned = true;
  if (appStarted) {
    try {
      target.stop(false);
      await waitFor('the app to close', async () => !target.running(), 15000).catch(() => target.stop(true));
      await sleep(500);
    } catch {
    }
  }
  try {
    restoreHosts();
  } catch (e) {
    console.log(`  could not restore the browser host files: ${e.message}`);
  }
  try {
    restoreData();
  } catch (e) {
    console.log(`  could not put the app's data back: ${e.message}`);
  }
  if (plugConnected) asRoot(['snap', 'disconnect', plugName], 'run it again');
  for (const h of helpers) h.kill();
  for (const c of created.reverse()) rmSync(c, { recursive: true, force: true });
  site.close();
  if (keep) console.log(`  kept ${workRoot} and ${downloads}`);
  else {
    rmSync(workRoot, { recursive: true, force: true });
    rmSync(downloads, { recursive: true, force: true });
  }
}

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    cleanup().finally(() => process.exit(130));
  });
}

console.log(`Sandbox extension test: ${target.label}, ${browsers.join(' and ')}`);
try {
  if (installFrom) {
    console.log(`  installing ${installFrom === 'store' ? `from ${kind === 'flatpak' ? 'Flathub' : 'the Snap Store'}` : installFrom}`);
    if (!target.install(installFrom)) throw new Error('the install failed');
  }
  if (!target.installed()) throw new Error(`Multron is not installed as a ${target.label}; install it with "${target.installHint}" or pass --install store`);
  console.log(`  Multron ${target.version()} from ${target.label}`);
  if (target.running()) throw new Error(`Multron (${target.label}) is running; close it first, this test moves its settings aside`);
  if (kind === 'snap') {
    const state = plugState();
    if (state === 'disconnected') {
      console.log(`  connecting ${plugName} for the test`);
      plugConnected = asRoot(['snap', 'connect', plugName], 'start this test again').status === 0;
    } else if (state === 'missing') console.log(`  this Snap has no ${snapPlug} plug, so the app cannot register itself for the browsers`);
  }
  if (browsers.includes('firefox')) {
    const built = spawnSync(process.execPath, [join(root, 'scripts', 'extension-builds.mjs')], { cwd: root, encoding: 'utf8' });
    if (built.status !== 0) throw new Error(`scripts/extension-builds.mjs failed: ${built.stderr || built.stdout}`);
  }
  await new Promise((done) => site.listen(0, done));
  bridgePort = await freePort();
  if (browsers.includes('firefox') && !existsSync(join(home, '.mozilla'))) {
    mkdirSync(join(home, '.mozilla'));
    created.push(join(home, '.mozilla'));
  }
  if (browsers.includes('chrome') && !chromiumVendors.some((v) => existsSync(join(home, '.config', v)))) {
    mkdirSync(join(home, '.config', 'google-chrome'), { recursive: true });
    created.push(join(home, '.config', 'google-chrome'));
  }
  saveHosts();
  prepareData();
  await startHelpers();
  startApp();

  const up = await step(`the app starts inside the ${target.label} sandbox`, async () => {
    await waitFor(`the app to answer on 127.0.0.1:${bridgePort}`, async () => ping(origins[browsers[0]]), 120000).catch((e) => {
      throw new Error(`${e.message}\n${appLogTail()}`);
    });
  });
  if (up) {
    await step('the app reads the test settings', async () => {
      const info = await ping(origins[browsers[0]]);
      if (!info?.paired) throw new Error(`the app does not trust the test extension, so it did not read ${join(target.dirs()[0], 'settings.json')}`);
    });
    if (browsers.includes('firefox')) {
      await step('the app registers itself for Firefox', async () => {
        await waitFor(firefoxHost, async () => existsSync(firefoxHost), 15000).catch(() => {
          throw new Error(missingHostReason(firefoxHost));
        });
        const host = JSON.parse(readFileSync(firefoxHost, 'utf8'));
        if (!host.allowed_extensions?.includes(FIREFOX_ID)) throw new Error(`${firefoxHost} does not allow ${FIREFOX_ID}`);
        if (!existsSync(host.path)) throw new Error(`${firefoxHost} points to ${host.path}, which does not exist`);
        accessSync(host.path, constants.X_OK);
      });
    }
    if (browsers.includes('chrome')) {
      await step('the app registers itself for Chrome', async () => {
        const file = await waitFor('a Chrome host file', async () => chromiumHost(), 15000).catch(() => {
          throw new Error(missingHostReason(join(home, '.config', 'google-chrome', 'NativeMessagingHosts', hostFile)));
        });
        const host = JSON.parse(readFileSync(file, 'utf8'));
        if (!host.allowed_origins?.includes(`chrome-extension://${CHROMIUM_ID}/`)) throw new Error(`${file} does not allow chrome-extension://${CHROMIUM_ID}/`);
        if (!existsSync(host.path)) throw new Error(`${file} points to ${host.path}, which does not exist`);
      });
    }
    for (const browser of browsers) await browserRun(browser);
  }
} catch (e) {
  problems.push(e.message);
  console.log(`  FAIL ${e.message}`);
}
if (problems.length && verbose) console.log(`  app output:\n${appLogTail(60)}`);
await cleanup();
const failed = results.filter((r) => !r.ok).length + (problems.length && !results.some((r) => !r.ok) ? 1 : 0);
console.log(`${results.length} steps, ${failed} problem(s)`);
console.log(failed ? 'Sandbox extension test failed' : 'Sandbox extension test passed');
process.exit(failed ? 1 : 0);
