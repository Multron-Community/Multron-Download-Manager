import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { frontend, root } from './sample-app.mjs';

function findBrowser() {
  const candidates = [process.env.CHROME, 'google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'microsoft-edge',
    'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean);
  for (const c of candidates) {
    if (c.includes('/') ? existsSync(c) : process.env.PATH?.split(process.platform === 'win32' ? ';' : ':').some((d) => existsSync(join(d, c)))) return c;
  }
  throw new Error('no Chrome, Chromium or Edge found; set CHROME to its path');
}

export async function startBrowser() {
  const profile = mkdtempSync(join(tmpdir(), 'multron-ui-smoke-'));
  const proc = spawn(findBrowser(), ['--headless=new', '--disable-gpu', ...(process.platform === 'linux' ? ['--no-sandbox', '--disable-dev-shm-usage'] : []), '--no-first-run', '--no-default-browser-check', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--window-size=1280,800', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((resolve, reject) => {
    let text = '';
    proc.stderr.on('data', (d) => {
      text += d;
      const m = text.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) resolve(m[1]);
    });
    proc.on('exit', (code) => reject(new Error(`the browser exited (${code}): ${text.slice(-500)}`)));
    setTimeout(() => reject(new Error('the browser did not start')), 30000);
  });
  const ws = new WebSocket(url);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let id = 0;
  const pending = new Map();
  const handlers = [];
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    } else for (const h of handlers) h(msg);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const n = ++id;
      pending.set(n, { resolve, reject });
      ws.send(JSON.stringify({ id: n, method, params, sessionId }));
    });
  const close = () => {
    try {
      ws.close();
    } catch {}
    proc.kill();
    process.once('exit', () => {
      try {
        rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      } catch {}
    });
  };
  return { send, on: (h) => handlers.push(h), close };
}

export async function startVite() {
  const require = createRequire(join(frontend, 'package.json'));
  const { createServer } = await import(pathToFileURL(require.resolve('vite')).href);
  const server = await createServer({ root: frontend, configFile: join(frontend, 'vite.config.ts'), logLevel: 'error', server: { port: 0, strictPort: false, hmr: false, headers: { 'Content-Security-Policy': JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8')).app.security.csp } } });
  await server.listen();
  const address = server.httpServer.address();
  return { server, url: `http://localhost:${address.port}/` };
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
