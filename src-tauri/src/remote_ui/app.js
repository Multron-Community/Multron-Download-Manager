(() => {
  const $ = (id) => document.getElementById(id);
  let token = sessionStorage.getItem('multron-remote') || '';
  let state = null;
  let filter = 'all';
  let query = '';
  const selected = new Set();
  let timer = null;
  let busy = false;

  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const size = (n) => {
    if (n == null) return '?';
    let v = n, i = 0;
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
    return `${v.toFixed(i ? 1 : 0)} ${units[i]}`;
  };
  const speed = (n) => (n ? `${size(n)}/s` : '0 KB/s');
  const eta = (s) => {
    if (s == null) return '';
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    return h ? `${h}h ${m}m` : m ? `${m}m ${r}s` : `${r}s`;
  };
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

  function toast(text) {
    const t = $('toast');
    t.textContent = text;
    t.classList.remove('hidden');
    clearTimeout(toast.timer);
    toast.timer = setTimeout(() => t.classList.add('hidden'), 3200);
  }

  async function api(path, body) {
    const res = await fetch(path, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (res.status === 401 && path !== '/api/login') {
      showLogin();
      throw new Error('Log in again');
    }
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
    return data;
  }

  function showLogin() {
    token = '';
    sessionStorage.removeItem('multron-remote');
    clearInterval(timer);
    timer = null;
    $('app').classList.add('hidden');
    $('login').classList.remove('hidden');
    $('password').focus();
  }

  function showApp() {
    $('login').classList.add('hidden');
    $('app').classList.remove('hidden');
    refresh();
    clearInterval(timer);
    timer = setInterval(() => { if (!document.hidden) refresh(); }, 1500);
  }

  $('loginForm').addEventListener('submit', async (e) => {
    e.preventDefault();
    $('loginError').textContent = '';
    try {
      const r = await api('/api/login', { password: $('password').value });
      token = r.token;
      sessionStorage.setItem('multron-remote', token);
      $('password').value = '';
      showApp();
    } catch (err) {
      $('loginError').textContent = err.message;
    }
  });

  $('logout').addEventListener('click', async () => {
    try { await api('/api/logout', {}); } catch (_) {}
    showLogin();
  });

  async function refresh() {
    if (busy) return;
    busy = true;
    try {
      state = await api('/api/state');
      render();
    } catch (_) {
    } finally {
      busy = false;
    }
  }

  const TABS = [
    ['all', 'All'], ['active', 'Downloading'], ['queued', 'Waiting'], ['paused', 'Paused'], ['completed', 'Finished'], ['failed', 'Failed'],
  ];

  function render() {
    if (!state) return;
    $('version').textContent = `Multron Download Manager ${state.version}`;
    $('sSpeed').textContent = speed(state.speed);
    $('sActive').textContent = state.active;
    $('sQueued').textContent = state.queued;
    if (document.activeElement !== $('limit')) $('limit').value = state.limitKb;
    $('addCard').classList.toggle('hidden', !state.canAdd);
    document.querySelectorAll('[data-bulk="remove"],[data-bulk="delete"]').forEach((b) => b.classList.toggle('hidden', !state.canDelete));

    const counts = { all: state.downloads.length };
    for (const d of state.downloads) counts[d.status] = (counts[d.status] || 0) + 1;
    $('tabs').innerHTML = TABS.map(([id, label]) => `<button class="tab ${filter === id ? 'on' : ''}" data-tab="${id}">${label}<b>${counts[id] || 0}</b></button>`).join('');

    const q = query.toLowerCase();
    const shown = state.downloads.filter((d) => (filter === 'all' || d.status === filter) && (!q || d.name.toLowerCase().includes(q) || (d.host || '').includes(q)));
    for (const id of [...selected]) if (!state.downloads.some((d) => d.id === id)) selected.delete(id);

    if (!shown.length) {
      $('list').innerHTML = `<div class="empty">${state.downloads.length ? 'Nothing here.' : 'No downloads yet.'}</div>`;
    } else {
      $('list').innerHTML = shown.map((d) => {
        const pct = d.total ? Math.min(100, (d.downloaded / d.total) * 100) : d.status === 'completed' ? 100 : 0;
        const meta = [
          `<span class="badge b-${d.status}">${esc(d.phase && d.status === 'active' ? d.phase : d.status)}</span>`,
          d.total ? `<span>${size(d.downloaded)} / ${size(d.total)} (${pct.toFixed(0)}%)</span>` : `<span>${size(d.downloaded)}</span>`,
          d.status === 'active' ? `<span>${speed(d.speed)}</span>` : '',
          d.status === 'active' && d.eta != null ? `<span>${eta(d.eta)} left</span>` : '',
          d.status === 'active' && d.connections ? `<span class="hide-sm">${d.connections} connections</span>` : '',
          d.host ? `<span class="hide-sm">${esc(d.host)}</span>` : '',
        ].join('');
        const canPause = d.status === 'active' || d.status === 'queued';
        const canResume = d.status === 'paused' || d.status === 'failed';
        return `<div class="item st-${d.status} ${selected.has(d.id) ? 'sel' : ''}">
          <input type="checkbox" data-sel="${esc(d.id)}" ${selected.has(d.id) ? 'checked' : ''}>
          <div style="min-width:0">
            <div class="name" title="${esc(d.name)}">${esc(d.name)}</div>
            <div class="meta">${meta}</div>
            ${d.status === 'failed' && d.error ? `<div class="meta" style="color:var(--bad)">${esc(d.error).slice(0, 220)}</div>` : ''}
            <div class="prog"><i style="width:${pct}%"></i></div>
          </div>
          <div class="acts">
            ${canPause ? `<button class="btn small" data-act="pause" data-id="${esc(d.id)}">Pause</button>` : ''}
            ${canResume ? `<button class="btn small" data-act="resume" data-id="${esc(d.id)}">${d.status === 'failed' ? 'Retry' : 'Resume'}</button>` : ''}
            ${state.canDelete ? `<button class="btn small danger" data-act="remove" data-id="${esc(d.id)}">Remove</button>` : ''}
          </div>
        </div>`;
      }).join('');
    }
    $('selbar').classList.toggle('hidden', selected.size === 0);
    $('selCount').textContent = `${selected.size} selected`;
  }

  $('tabs').addEventListener('click', (e) => {
    const b = e.target.closest('[data-tab]');
    if (!b) return;
    filter = b.dataset.tab;
    render();
  });
  $('search').addEventListener('input', (e) => { query = e.target.value.trim(); render(); });

  $('list').addEventListener('change', (e) => {
    const id = e.target.dataset.sel;
    if (!id) return;
    if (e.target.checked) selected.add(id); else selected.delete(id);
    render();
  });

  async function act(action, ids) {
    if ((action === 'remove' || action === 'delete') && !confirm(action === 'delete'
      ? `Remove ${ids.length} download(s) and delete their files from the computer?`
      : `Remove ${ids.length} download(s) from the list? The files stay on the computer.`)) return;
    try {
      const r = await api('/api/action', { ids, action });
      if (r.errors && r.errors.length) toast(r.errors[0]);
      if (action === 'remove' || action === 'delete') ids.forEach((id) => selected.delete(id));
      refresh();
    } catch (err) {
      toast(err.message);
    }
  }

  $('list').addEventListener('click', (e) => {
    const b = e.target.closest('[data-act]');
    if (b) act(b.dataset.act, [b.dataset.id]);
  });
  document.querySelectorAll('[data-bulk]').forEach((b) => b.addEventListener('click', () => act(b.dataset.bulk, [...selected])));
  $('selClear').addEventListener('click', () => { selected.clear(); render(); });

  $('pauseAll').addEventListener('click', async () => { try { await api('/api/all', { action: 'pause' }); refresh(); } catch (err) { toast(err.message); } });
  $('resumeAll').addEventListener('click', async () => { try { await api('/api/all', { action: 'resume' }); refresh(); } catch (err) { toast(err.message); } });

  $('setLimit').addEventListener('click', async () => {
    const kb = Math.max(0, Math.round(Number($('limit').value) || 0));
    try {
      const r = await api('/api/limit', { kb });
      toast(r.limitKb ? `Speed limit set to ${r.limitKb} KB/s` : 'Speed limit removed');
      refresh();
    } catch (err) {
      toast(err.message);
    }
  });

  $('addBtn').addEventListener('click', async () => {
    const links = $('links').value.trim();
    if (!links) return;
    $('addBtn').disabled = true;
    $('addMsg').textContent = '';
    try {
      const r = await api('/api/add', { links, paused: $('addPaused').checked });
      $('links').value = r.failed.length ? r.failed.map((f) => f.url).join('\n') : '';
      if (r.failed.length) $('addMsg').textContent = `${r.failed.length} could not be added: ${r.failed[0].error}`;
      toast(`${r.added} download(s) added`);
      refresh();
    } catch (err) {
      $('addMsg').textContent = err.message;
    } finally {
      $('addBtn').disabled = false;
    }
  });

  if (token) showApp(); else showLogin();
})();
