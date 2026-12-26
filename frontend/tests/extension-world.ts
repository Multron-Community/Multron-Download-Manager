import fs from 'node:fs';
import vm from 'node:vm';

const read = (name: string) => fs.readFileSync(new URL(`../../extension/${name}`, import.meta.url), 'utf8');
const source = read('background.js');
const loaded = [...source.matchAll(/importScripts\('([^']+)'\)/g)].map((m) => read(m[1]));
const FASTER = 40;

type Json = Record<string, any>;
export type Answer = { status?: number; data?: any; fail?: boolean; wait?: number };

function events() {
  const listeners: ((...a: any[]) => any)[] = [];
  return {
    addListener: (f: any) => listeners.push(f),
    removeListener: (f: any) => listeners.splice(listeners.indexOf(f) >>> 0, 1),
    fire: (...a: any[]) => listeners.map((f) => f(...a))
  };
}

function store(content: Json) {
  return {
    content,
    get: async (ask: any) => {
      const plain = structuredClone(content);
      if (typeof ask === 'string') return ask in plain ? { [ask]: plain[ask] } : {};
      if (Array.isArray(ask)) return Object.fromEntries(ask.filter((k) => k in plain).map((k) => [k, plain[k]]));
      return { ...structuredClone(ask ?? {}), ...Object.fromEntries(Object.entries(plain).filter(([k]) => !ask || k in ask)) };
    },
    set: async (more: Json) => void Object.assign(content, structuredClone(more))
  };
}

export type Options = {
  app?: (path: string, body: any) => Answer | undefined;
  web?: (url: string, options: any) => { status?: number; text?: string; size?: number } | undefined;
  local?: Json;
  session?: Json;
  cookies?: { url: string; store?: string; name: string }[];
  stores?: { id: string; tabIds: number[] }[];
  native?: (message: any) => any;
  firefox?: boolean;
  id?: string;
  language?: string;
  sizeLater?: number;
  tabs?: Json[];
};

export const PING = { name: 'multron', version: '0.0.0', paired: true, language: null, canStart: true };

export function world(options: Options = {}) {
  const requests: { path: string; body: any }[] = [];
  const said: { title: string; message: string }[] = [];
  const opened: string[] = [];
  const browser: { id: number; did: string }[] = [];
  const menus: Json[] = [];
  const menuErrors: string[] = [];
  const sentToTabs: { tab: number; message: any }[] = [];
  const badge = { text: '' };
  const local = store({ ...options.local });
  const session = store(options.session ?? {});
  const changed = events();
  const setLocal = local.set;
  local.set = async (more: Json) => {
    const changes = Object.fromEntries(Object.entries(more).map(([k, v]) => [k, { oldValue: local.content[k], newValue: v }]));
    await setLocal(more);
    changed.fire(changes, 'local');
  };
  const on = {
    changed, message: events(), external: events(), installed: events(), startup: events(), menu: events(), alarm: events(),
    filename: events(), created: events(), tabUpdated: events(), tabRemoved: events(), headers: events(), request: events()
  };
  const begin = Date.now();
  const clock = () => begin + (Date.now() - begin) * FASTER;
  class FastDate extends Date {
    static now() {
      return clock();
    }
  }
  const context: any = vm.createContext({
    URL, URLSearchParams, AbortController, structuredClone, btoa, console, crypto: globalThis.crypto, Date: FastDate,
    AbortSignal: { timeout: () => undefined },
    navigator: { userAgent: 'Test Browser' },
    setTimeout: (f: any, ms = 0) => setTimeout(f, ms / FASTER),
    clearTimeout,
    importScripts: options.firefox ? undefined : (name: string) => vm.runInContext(read(name), context),
    fetch: async (address: unknown, init: any = {}) => {
      const url = String(address);
      if (url.startsWith('extension://')) {
        const name = url.replace(/^extension:\/\/[^/]+\//, '');
        return { ok: true, status: 200, json: async () => JSON.parse(name === 'build.json' ? '{"build":"one"}' : read(name)) };
      }
      const own = /^http:\/\/127\.0\.0\.1:(\d+)\/api\/(.+)$/.exec(url);
      if (!own) {
        const found = options.web?.(url, init);
        if (!found) throw new TypeError('Failed to fetch');
        const status = found.status ?? 200;
        return { ok: status < 400, status, headers: new Headers(found.size ? { 'content-length': String(found.size) } : {}), text: async () => found.text ?? '', json: async () => JSON.parse(found.text ?? 'null') };
      }
      const body = init.body ? JSON.parse(init.body) : null;
      requests.push({ path: own[2], body });
      const answer = options.app?.(own[2], body) ?? (own[2] === 'ping' ? { data: PING } : { data: { ok: true, id: 'x' } });
      if (answer.wait) await new Promise((r) => setTimeout(r, answer.wait! / FASTER));
      if (init.signal?.aborted) throw Object.assign(new Error('aborted'), { name: 'AbortError' });
      if (answer.fail) throw new TypeError('Failed to fetch');
      const status = answer.status ?? 200;
      return { ok: status < 400, status, json: async () => structuredClone(answer.data) };
    },
    chrome: {
      runtime: {
        id: options.id ?? 'test',
        getURL: (p: string) => `extension://test/${p}`,
        getManifest: () => ({ version: '1.4.0' }),
        reload: () => opened.push('reload'),
        sendMessage: async () => null,
        sendNativeMessage: options.native ? async (_: string, message: any) => options.native!(message) : undefined,
        onMessage: on.message, onMessageExternal: on.external, onInstalled: on.installed, onStartup: on.startup
      },
      storage: { local, session, onChanged: changed },
      action: { setBadgeText: async ({ text }: any) => void (badge.text = text), setBadgeBackgroundColor: async () => {} },
      i18n: { getUILanguage: () => options.language ?? 'en', getMessage: () => '' },
      notifications: { create: async (n: any) => void said.push({ title: n.title, message: n.message }) },
      alarms: { create: () => {}, clear: () => {}, onAlarm: on.alarm },
      permissions: { contains: async () => true },
      management: { uninstallSelf: async () => void opened.push('uninstall') },
      windows: { create: async ({ url }: any) => void opened.push(url) },
      cookies: {
        getAllCookieStores: async () => options.stores ?? [{ id: '0', tabIds: [] }],
        getAll: async ({ url, storeId = '0' }: any) =>
          (options.cookies ?? [])
            .filter((c) => (c.store ?? '0') === storeId && new URL(url).hostname === new URL(c.url).hostname)
            .map((c) => ({ name: c.name, value: 'v', domain: new URL(c.url).hostname, path: '/', secure: false, httpOnly: true }))
      },
      contextMenus: {
        onClicked: on.menu,
        removeAll: (done: any) => setTimeout(() => (menus.splice(0), done()), 2),
        create: (item: any, done: any) => {
          if (menus.some((m) => m.id === item.id)) menuErrors.push(item.id);
          menus.push(item);
          done?.();
        }
      },
      downloads: {
        ...(options.firefox ? {} : { onDeterminingFilename: on.filename }),
        onCreated: on.created,
        cancel: async (id: number) => void browser.push({ id, did: 'cancel' }),
        erase: async ({ id }: any) => void browser.push({ id, did: 'erase' }),
        pause: async (id: number) => void browser.push({ id, did: 'pause' }),
        resume: async (id: number) => void browser.push({ id, did: 'resume' }),
        search: async ({ id }: any) => [{ id, totalBytes: options.sizeLater ?? -1, fileSize: -1 }],
        download: async ({ url }: any) => void browser.push({ id: 0, did: `download ${url}` })
      },
      tabs: {
        onUpdated: on.tabUpdated, onRemoved: on.tabRemoved,
        create: async ({ url }: any) => (opened.push(url), { id: 99 }),
        get: async (id: number) => options.tabs?.find((t) => t.id === id) ?? Promise.reject(new Error('no tab')),
        query: async () => options.tabs ?? [],
        sendMessage: async (tab: number, message: any) => {
          sentToTabs.push({ tab, message });
          if (message.type === 'grab') return options.tabs?.find((t) => t.id === tab)?.grab ?? Promise.reject(new Error('no receiver'));
          return null;
        }
      },
      webRequest: { onHeadersReceived: on.headers, onBeforeRequest: on.request }
    }
  });
  if (options.firefox) for (const script of loaded) vm.runInContext(script, context);
  vm.runInContext(source, context);

  const to = (path: string) => requests.filter((r) => r.path === path).map((r) => r.body);
  const settle = (ms = 30) => new Promise((r) => setTimeout(r, ms));
  const until = async (what: string, ready: () => any) => {
    for (let i = 0; i < 400; i++) {
      const got = ready();
      if (got) return got;
      await settle(5);
    }
    throw new Error(`timed out waiting for ${what}`);
  };
  const ask = (message: any, sender: any = {}) =>
    new Promise<any>((resolve) => {
      if (!on.message.fire(message, sender, resolve).includes(true)) resolve(undefined);
    });
  let next = 0;
  const download = async (item: Json) => {
    const id = ++next;
    const full = { id, filename: '', totalBytes: 0, fileSize: 0, referrer: '', incognito: false, ...item };
    let suggested = false;
    if (options.firefox) on.created.fire(full);
    else on.filename.fire(full, () => (suggested = true));
    const mine = () => browser.filter((b) => b.id === id).map((b) => b.did);
    await until('a decision about the download', () => suggested || mine().some((d) => d === 'erase' || d === 'resume') || (options.firefox && !/^https?:/.test(full.url)));
    await settle(10);
    return mine().includes('erase') ? 'app' : 'browser';
  };
  return { context, on, requests, to, said, opened, browser, menus, menuErrors, sentToTabs, badge, local, session, settle, until, ask, download };
}
