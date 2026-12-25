const TRACKERS = {
  rutracker: { origin: 'https://rutracker.org', torrent: '/forum/dl.php', torrentKey: 't' },
  nnmclub: { origin: 'https://nnmclub.to', torrent: '/forum/download.php', torrentKey: 'id' }
};
let jobsPolling = false;
let jobsWanted = false;
const ownTrackerTabs = new Map();

function jobAllowed(job) {
  const t = TRACKERS[job?.provider];
  if (!t || job.version !== 1) return false;
  let u;
  try {
    u = new URL(job.url);
  } catch {
    return false;
  }
  if (u.origin !== t.origin) return false;
  if (job.op === 'search') return u.pathname === '/forum/tracker.php';
  if (job.op === 'check') return u.pathname === '/forum/index.php';
  if (job.op === 'torrent') return u.pathname === t.torrent && u.searchParams.has(t.torrentKey);
  return false;
}

function toBase64(buf) {
  const bytes = new Uint8Array(buf);
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

async function workerFetch(url) {
  const res = await fetch(url, { credentials: 'include', redirect: 'follow', signal: AbortSignal.timeout(30000) });
  const buf = await res.arrayBuffer();
  if (buf.byteLength > 12 * 1024 * 1024) return { error: 'the answer from the site is too large' };
  return {
    status: res.status,
    finalUrl: res.url,
    contentType: res.headers.get('content-type'),
    cfMitigated: res.headers.get('cf-mitigated'),
    retryAfter: res.headers.get('retry-after'),
    body: toBase64(buf)
  };
}

function waitForTab(tabId, timeoutMs) {
  return new Promise((resolve) => {
    const done = (ok) => {
      clearTimeout(timer);
      chrome.tabs.onUpdated.removeListener(listener);
      chrome.tabs.onRemoved.removeListener(removed);
      resolve(ok);
    };
    const listener = (id, info) => id === tabId && info.status === 'complete' && done(true);
    const removed = (id) => id === tabId && done(false);
    const timer = setTimeout(() => done(false), timeoutMs);
    chrome.tabs.onUpdated.addListener(listener);
    chrome.tabs.onRemoved.addListener(removed);
  });
}

async function siteTab(origin, open) {
  const tabs = await chrome.tabs.query({ url: `${origin}/*` }).catch(() => []);
  const tab = tabs.find((t) => t.status === 'complete') || tabs[0];
  if (tab) return tab.id;
  if (!open) return null;
  const own = ownTrackerTabs.get(origin);
  if (own !== undefined) {
    const still = await chrome.tabs.get(own).catch(() => null);
    if (still) return own;
  }
  const created = await chrome.tabs.create({ url: `${origin}/forum/index.php`, active: false });
  ownTrackerTabs.set(origin, created.id);
  await waitForTab(created.id, 25000);
  return created.id;
}

async function askTab(tabId, job) {
  try {
    return await chrome.tabs.sendMessage(tabId, { type: 'multron-fetch', url: job.url });
  } catch {
    return null;
  }
}

const challenged = (r) => r && !r.error && ((r.cfMitigated || '').toLowerCase() === 'challenge' || r.status === 403 || r.status === 503);

async function runJob(job) {
  const origin = TRACKERS[job.provider].origin;
  const existing = await siteTab(origin, false);
  let r = existing !== null ? await askTab(existing, job) : null;
  if (!r) r = await workerFetch(job.url).catch(() => null);
  if (!r || challenged(r)) {
    const tabId = await siteTab(origin, true);
    const fromTab = tabId !== null ? await askTab(tabId, job) : null;
    if (fromTab) r = fromTab;
  }
  if (!r) return { error: 'network error' };
  return r;
}

async function handleJob(job, port) {
  const result = { id: job.id, ok: false };
  try {
    if (!jobAllowed(job)) throw new Error('not_allowed');
    const r = await runJob(job);
    if (r.error) throw new Error(r.error);
    Object.assign(result, r, { ok: true });
  } catch (e) {
    result.error = e?.message || 'network error';
  }
  await fetch(`http://127.0.0.1:${port}/api/jobs/result`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(result)
  }).catch(() => {});
}

async function pollJobs() {
  if (jobsPolling) return;
  jobsPolling = true;
  try {
    while (jobsWanted) {
      const { port } = await settings();
      let res;
      try {
        res = await fetch(`http://127.0.0.1:${port}/api/jobs/next`, { signal: AbortSignal.timeout(35000) });
      } catch {
        await sleep(15000);
        continue;
      }
      if (res.status === 204) continue;
      if (!res.ok) {
        await sleep(res.status === 401 ? 30000 : 10000);
        continue;
      }
      const job = await res.json().catch(() => null);
      if (job?.id) handleJob(job, port);
    }
  } finally {
    jobsPolling = false;
  }
}

function syncBrowserJobs(value) {
  const wanted = !!value?.browserJobs && !!value?.paired;
  if (wanted === jobsWanted && (!wanted || jobsPolling)) return;
  jobsWanted = wanted;
  if (jobsWanted) {
    chrome.alarms?.create('multron-jobs', { periodInMinutes: 1 });
    pollJobs();
  } else {
    chrome.alarms?.clear('multron-jobs');
  }
}

chrome.alarms?.onAlarm.addListener((alarm) => {
  if (alarm.name === 'multron-jobs') ping(true).catch(() => {});
});
