import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function waitFor(what, test, ms = 10000) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const v = await test();
    if (v) return v;
    await sleep(100);
  }
  throw new Error(`timed out waiting for ${what}`);
}

export function onPath(name) {
  return process.env.PATH?.split(process.platform === 'win32' ? ';' : ':').some((d) => existsSync(join(d, name)) || existsSync(join(d, `${name}.exe`)));
}

export function chromeDriver({ work, fail, site = '', profileReady = () => {} }) {
  let browserLog = '';
  const candidates = [process.env.CHROME, 'google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'microsoft-edge',
    'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].filter(Boolean);
  const path = candidates.find((c) => (c.includes('/') ? existsSync(c) : onPath(c)));
  if (!path) throw new Error('no Chrome, Chromium or Edge found; set CHROME to its path');
  let proc;
  let toBrowser;
  let nextId = 0;
  const pending = new Map();
  const sessions = new Map();
  const contexts = new Map();
  let extensionId = '';
  const expected = [];
  const workers = new Map();

  function cdp(method, params = {}, sessionId, timeout = 20000) {
    const id = ++nextId;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`${method} timed out`));
      }, timeout);
      pending.set(id, {
        method,
        resolve: (v) => (clearTimeout(timer), resolve(v)),
        reject: (e) => (clearTimeout(timer), reject(e))
      });
      toBrowser.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
    });
  }

  function onMessage(msg) {
    const s = msg.sessionId ? sessions.get(msg.sessionId) : null;
    const where = s ? `${s.type} ${(site ? s.url.replace(site, '') : s.url).replace(/chrome-extension:\/\/\w+/, 'extension')}` : 'browser';
    if (msg.method === 'Target.attachedToTarget') {
      const { sessionId, targetInfo, waitingForDebugger } = msg.params;
      sessions.set(sessionId, { type: targetInfo.type, url: targetInfo.url, targetId: targetInfo.targetId });
      (async () => {
        await cdp('Runtime.enable', {}, sessionId).catch(() => {});
        await cdp('Log.enable', {}, sessionId).catch(() => {});
        if (targetInfo.type === 'page') await cdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sessionId).catch(() => {});
        if (waitingForDebugger) await cdp('Runtime.runIfWaitingForDebugger', {}, sessionId).catch(() => {});
      })();
    } else if (msg.method === 'Target.targetInfoChanged' || msg.method === 'Target.targetCreated') {
      for (const s2 of sessions.values()) if (s2.targetId === msg.params.targetInfo.targetId) s2.url = msg.params.targetInfo.url;
    } else if (msg.method === 'ServiceWorker.workerVersionUpdated') {
      for (const v of msg.params.versions) workers.set(v.versionId, v);
    } else if (msg.method === 'Runtime.executionContextCreated') {
      const list = contexts.get(msg.sessionId) ?? [];
      list.push(msg.params.context);
      contexts.set(msg.sessionId, list);
    } else if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails;
      fail(where, `exception: ${d.exception?.description?.split('\n')[0] ?? d.text}`);
    } else if (msg.method === 'Runtime.consoleAPICalled' && ['error', 'assert'].includes(msg.params.type)) {
      fail(where, `console.${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 300)}`);
    } else if (msg.method === 'Log.entryAdded' && msg.params.entry.level === 'error') {
      const e = msg.params.entry;
      if (/favicon\.ico/.test(e.url ?? '') || expected.some((x) => x.test(e.text))) return;
      fail(where, `log error: ${e.text}${e.url ? ` (${e.url})` : ''}`);
    }
  }

  const sessionOf = (targetId) => [...sessions.entries()].find(([, s]) => s.targetId === targetId)?.[0];

  return {
    name: path.split(/[\\/]/).pop(),
    key: '',
    log: () => browserLog,
    expect: (pattern) => expected.push(pattern),
    async start() {
      const settings = join(work, 'profile', 'Default');
      const downloads = join(work, 'downloads');
      mkdirSync(settings, { recursive: true });
      mkdirSync(downloads, { recursive: true });
      writeFileSync(join(settings, 'Preferences'), JSON.stringify({ download: { default_directory: downloads, prompt_for_download: false } }));
      await profileReady(join(work, 'profile'));
      proc = spawn(path, [
        '--headless=new', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging', `--user-data-dir=${join(work, 'profile')}`,
        '--no-first-run', '--no-default-browser-check', '--disable-gpu', '--disable-sync', '--disable-background-networking',
        '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1',
        ...(process.platform === 'linux' ? ['--no-sandbox', '--disable-dev-shm-usage'] : []),
        'about:blank'
      ], { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
      proc.stderr.on('data', (c) => (browserLog += c));
      toBrowser = proc.stdio[3];
      let buffer = '';
      proc.stdio[4].on('data', (chunk) => {
        buffer += chunk.toString('utf8');
        let at;
        while ((at = buffer.indexOf('\0')) >= 0) {
          const msg = JSON.parse(buffer.slice(0, at));
          buffer = buffer.slice(at + 1);
          if (msg.id && pending.has(msg.id)) {
            const { resolve, reject, method } = pending.get(msg.id);
            pending.delete(msg.id);
            if (msg.error) reject(new Error(`${method}: ${msg.error.message}`));
            else resolve(msg.result);
          } else onMessage(msg);
        }
      });
      await waitFor('the browser', async () => (await cdp('Browser.getVersion', {}, undefined, 3000).catch(() => null)) !== null, 20000);
      await cdp('Target.setDiscoverTargets', { discover: true });
      await cdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });
    },
    async install(dir) {
      extensionId = (await cdp('Extensions.loadUnpacked', { path: dir })).id;
      await waitFor('the service worker', async () => [...sessions.values()].find((s) => s.type === 'service_worker' && s.url.startsWith(`chrome-extension://${extensionId}/`)));
      return `chrome-extension://${extensionId}`;
    },
    async open(url, { download = false } = {}) {
      const { targetId } = await cdp('Target.createTarget', { url });
      if (download) return { targetId };
      const sessionId = await waitFor('the tab', async () => sessionOf(targetId));
      const tab = { targetId, sessionId };
      await waitFor(`${url} to load`, async () => {
        const r = await cdp('Runtime.evaluate', { expression: '[location.href, document.readyState]', returnByValue: true }, sessionId).catch(() => null);
        const [href, state] = r?.result?.value ?? [];
        return href === url && state === 'complete';
      }, 15000);
      return tab;
    },
    async eval(tab, expression, { gesture = false } = {}) {
      const r = await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: gesture }, tab.sessionId);
      if (r.exceptionDetails) throw new Error(`${expression.slice(0, 60)}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      return r.result.value;
    },
    async contentScript(tab) {
      return (contexts.get(tab.sessionId) ?? []).some((c) => c.auxData?.type === 'isolated' && /Multron/i.test(c.name));
    },
    async close(tab) {
      await cdp('Target.closeTarget', { targetId: tab.targetId }).catch(() => {});
    },
    async stopWorker() {
      const popup = await this.open(`chrome-extension://${extensionId}/popup.html`);
      workers.clear();
      await cdp('ServiceWorker.enable', {}, popup.sessionId);
      await cdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
      for (const [id, s] of [...sessions]) {
        if (s.type !== 'service_worker' || !s.url.startsWith(`chrome-extension://${extensionId}/`)) continue;
        await cdp('Target.detachFromTarget', { sessionId: id }).catch(() => {});
        sessions.delete(id);
      }
      const running = await waitFor('the running worker', async () => [...workers.values()].find((w) => w.runningStatus === 'running' && w.scriptURL.includes(extensionId)));
      await cdp('ServiceWorker.stopWorker', { versionId: running.versionId }, popup.sessionId);
      await waitFor('the worker to stop', async () => workers.get(running.versionId)?.runningStatus === 'stopped');
      await this.close(popup);
    },
    async reload() {
      const popup = await this.open(`chrome-extension://${extensionId}/popup.html`);
      await this.eval(popup, '(setTimeout(() => chrome.runtime.reload(), 50), true)');
    },
    async stop() {
      proc?.kill();
    }
  };
}

export function firefoxDriver({ work, extDir, fail, site = '', uuid = randomUUID() }) {
  let browserLog = '';
  const candidates = [process.env.FIREFOX, 'firefox', 'C:/Program Files/Mozilla Firefox/firefox.exe', 'C:/Program Files (x86)/Mozilla Firefox/firefox.exe',
    '/Applications/Firefox.app/Contents/MacOS/firefox'].filter(Boolean);
  const path = candidates.find((c) => (c.includes('/') ? existsSync(c) : onPath(c)));
  if (!path) throw new Error('no Firefox found; set FIREFOX to its path');
  const manifest = JSON.parse(readFileSync(join(extDir, 'manifest.json'), 'utf8'));
  const addonId = manifest.browser_specific_settings?.gecko?.id;
  if (!addonId) throw new Error('the Firefox build has no add-on id');
  let proc;
  let socket;
  let nextId = 0;
  const pending = new Map();
  const expected = [];

  function bidi(method, params = {}, timeout = 20000) {
    const id = ++nextId;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`${method} timed out`));
      }, timeout);
      pending.set(id, {
        method,
        resolve: (v) => (clearTimeout(timer), resolve(v)),
        reject: (e) => (clearTimeout(timer), reject(e))
      });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  function onMessage(msg) {
    if (msg.type === 'event' && msg.method === 'log.entryAdded') {
      const e = msg.params;
      if (e.level !== 'error') return;
      const where = (e.source?.context ? 'page' : 'browser') + (e.stackTrace?.callFrames?.[0]?.url ? ` ${(site ? e.stackTrace.callFrames[0].url.replace(site, '') : e.stackTrace.callFrames[0].url).replace(/moz-extension:\/\/[\w-]+/, 'extension')}` : '');
      if (/favicon\.ico/.test(e.text ?? '')) return;
      if (expected.some((x) => x.test(e.text ?? ''))) return;
      fail(where, `${e.type === 'javascript' ? 'exception' : 'console.error'}: ${(e.text ?? '').slice(0, 300)}`);
    }
  }

  return {
    name: 'firefox',
    key: 'firefox ',
    log: () => browserLog,
    expect: (pattern) => expected.push(pattern),
    async start() {
      const profile = join(work, 'profile');
      mkdirSync(join(work, 'downloads'), { recursive: true });
      mkdirSync(profile, { recursive: true });
      const prefs = {
        'browser.shell.checkDefaultBrowser': false,
        'browser.startup.homepage_override.mstone': 'ignore',
        'browser.aboutwelcome.enabled': false,
        'datareporting.policy.dataSubmissionEnabled': false,
        'toolkit.telemetry.reportingpolicy.firstRun': false,
        'app.update.disabledForTesting': true,
        'browser.download.folderList': 2,
        'browser.download.dir': join(work, 'downloads'),
        'browser.download.useDownloadDir': true,
        'browser.download.always_ask_before_handling_new_types': false,
        'browser.download.manager.showWhenStarting': false,
        'browser.download.alwaysOpenPanel': false,
        'browser.helperApps.neverAsk.saveToDisk': 'application/octet-stream',
        'extensions.webextensions.uuids': JSON.stringify({ [addonId]: uuid }),
        'extensions.update.enabled': false,
        'extensions.getAddons.cache.enabled': false,
        'network.captive-portal-service.enabled': false,
        'network.connectivity-service.enabled': false,
        'browser.safebrowsing.malware.enabled': false,
        'browser.safebrowsing.phishing.enabled': false,
        'browser.safebrowsing.downloads.enabled': false
      };
      writeFileSync(join(profile, 'user.js'), Object.entries(prefs).map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});`).join('\n') + '\n');
      proc = spawn(path, ['--headless', '--no-remote', '--wait-for-browser', '--remote-allow-system-access', '--profile', profile, '--remote-debugging-port', '0', 'about:blank'], {
        stdio: ['ignore', 'pipe', 'pipe'],
        env: { ...process.env, MOZ_CRASHREPORTER_DISABLE: '1', MOZ_DISABLE_AUTO_SAFE_MODE: '1', MOZ_REMOTE_ALLOW_SYSTEM_ACCESS: '1' }
      });
      const address = await new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error(`Firefox did not open WebDriver BiDi: ${browserLog.slice(-400)}`)), 30000);
        const read = (c) => {
          browserLog += c;
          const m = browserLog.match(/WebDriver BiDi listening on (ws:\/\/\S+)/);
          if (m) {
            clearTimeout(timer);
            resolve(m[1]);
          }
        };
        proc.stdout.on('data', read);
        proc.stderr.on('data', read);
        proc.on('exit', (code) => reject(new Error(`Firefox exited (${code}): ${browserLog.slice(-400)}`)));
      });
      socket = new WebSocket(`${address}/session`);
      await new Promise((resolve, reject) => {
        socket.onopen = resolve;
        socket.onerror = () => reject(new Error(`could not connect to ${address}`));
      });
      socket.onmessage = (ev) => {
        const msg = JSON.parse(ev.data);
        if (msg.id && pending.has(msg.id)) {
          const { resolve, reject, method } = pending.get(msg.id);
          pending.delete(msg.id);
          if (msg.type === 'error') reject(new Error(`${method}: ${msg.error}: ${msg.message}`));
          else resolve(msg.result);
        } else onMessage(msg);
      };
      const session = await bidi('session.new', { capabilities: { alwaysMatch: { acceptInsecureCerts: true, unhandledPromptBehavior: { default: 'ignore' } } } });
      await bidi('session.subscribe', { events: ['log.entryAdded'] });
      this.name = `Firefox ${session.capabilities?.browserVersion ?? ''}`.trim();
    },
    async install(dir) {
      await bidi('webExtension.install', { extensionData: { type: 'path', path: dir } });
      const window = (await bidi('browsingContext.getTree', { 'moz:scope': 'chrome' })).contexts.find((c) => c.url.startsWith('chrome://browser/'));
      if (window) {
        const ready = `(() => { const p = WebExtensionPolicy.getByID(${JSON.stringify(addonId)}); return !!p && p.active && p.mozExtensionHostname === ${JSON.stringify(uuid)}; })()`;
        await waitFor('the add-on to start', async () => (await bidi('script.evaluate', { expression: ready, target: { context: window.context }, awaitPromise: false }).catch(() => null))?.result?.value === true, 15000);
      }
      return `moz-extension://${uuid}`;
    },
    async open(url, { download = false } = {}) {
      if (url.startsWith('moz-extension:')) {
        const before = new Set((await bidi('browsingContext.getTree', {})).contexts.map((c) => c.context));
        const window = (await bidi('browsingContext.getTree', { 'moz:scope': 'chrome' })).contexts.find((c) => c.url.startsWith('chrome://browser/'));
        if (!window) throw new Error('the browser window was not found');
        const opened = await bidi('script.evaluate', {
          expression: `(() => { gBrowser.selectedTab = gBrowser.addTab(${JSON.stringify(url)}, { triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal() }); return true; })()`,
          target: { context: window.context },
          awaitPromise: false
        });
        if (opened.type === 'exception') throw new Error(`opening ${url}: ${opened.exceptionDetails?.text}`);
        let seen = [];
        const context = await waitFor(`the tab of ${url}`, async () => {
          const fresh = (await bidi('browsingContext.getTree', {})).contexts.filter((c) => !before.has(c.context));
          seen = fresh.map((c) => c.url);
          return fresh.find((c) => c.url === url)?.context;
        }, 15000).catch((e) => {
          throw new Error(`${e.message}; the new tab shows ${seen.join(', ') || 'nothing'}`);
        });
        const tab = { context };
        await waitFor(`${url} to load`, async () => (await this.eval(tab, 'document.readyState').catch(() => '')) === 'complete');
        return tab;
      }
      const { context } = await bidi('browsingContext.create', { type: 'tab' });
      const go = bidi('browsingContext.navigate', { context, url, wait: download ? 'none' : 'complete' }, 30000);
      if (download) go.catch(() => {});
      else await go;
      return { context };
    },
    async eval(tab, expression, { gesture = false } = {}) {
      const r = await bidi('script.evaluate', {
        expression: `(async () => { const v = await (${expression}); return v === undefined ? undefined : JSON.stringify(v); })()`,
        target: { context: tab.context },
        awaitPromise: true,
        userActivation: gesture,
        resultOwnership: 'none'
      });
      if (r.type === 'exception') throw new Error(`${expression.slice(0, 60)}: ${r.exceptionDetails?.text}`);
      return r.result?.type === 'string' ? JSON.parse(r.result.value) : undefined;
    },
    async contentScript(tab) {
      return this.eval(tab, `document.documentElement.hasAttribute('data-multron-theme')`);
    },
    async close(tab) {
      await bidi('browsingContext.close', { context: tab.context }).catch(() => {});
    },
    async stop() {
      const exited = proc ? new Promise((r) => (proc.exitCode !== null ? r() : proc.once('exit', r))) : Promise.resolve();
      if (socket) await bidi('browser.close', {}, 5000).catch(() => {});
      await Promise.race([exited, sleep(8000)]);
      try {
        socket?.close();
      } catch {
      }
      proc?.kill();
    }
  };
}

