(() => {
  if (window.__multronMagnets) return;
  window.__multronMagnets = true;
  let enabled = true;
  chrome.storage.local
    .get({ interceptMagnets: true })
    .then((s) => (enabled = s.interceptMagnets !== false))
    .catch(() => {});
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.interceptMagnets) enabled = changes.interceptMagnets.newValue !== false;
  });
  const isMagnet = (u) => /^magnet:\?/i.test(u || '') && /[?&]xt=urn:bt(ih|mh):[a-z0-9]{32,}/i.test(u);
  const magnetName = (u) => {
    try {
      return new URLSearchParams(u.slice(u.indexOf('?') + 1)).get('dn') || null;
    } catch {
      return null;
    }
  };
  function fullMagnet(a) {
    const href = (a.getAttribute('href') || '').trim();
    if (isMagnet(href)) return href;
    let s = a.textContent || '';
    for (let n = a.nextSibling; n && s.length < 16000; n = n.nextSibling) {
      const t = n.textContent || '';
      const cut = t.search(/[\s"'<>]/);
      s += cut === -1 ? t : t.slice(0, cut);
      if (cut !== -1) break;
    }
    const m = s.match(/^magnet:\?[^\s"'<>]+/i);
    return m && isMagnet(m[0]) ? m[0] : null;
  }
  function pass(url, title) {
    chrome.runtime.sendMessage({ type: 'frame-magnet', payload: { url, kind: 'torrent', pageTitle: magnetName(url) || title || null } }).catch(() => {});
  }
  document.addEventListener('multron-magnet', (e) => {
    const url = typeof e.detail === 'string' ? e.detail : '';
    if (!enabled || !chrome.runtime?.id || !isMagnet(url) || navigator.userActivation?.isActive === false) return;
    e.preventDefault();
    pass(url, document.title);
  });
  if (window.top === window) return;
  const onClick = (e) => {
    if (!enabled || !chrome.runtime?.id || (!e.isTrusted && navigator.userActivation?.isActive === false) || (e.type === 'click' && e.button !== 0) || (e.type === 'auxclick' && e.button !== 1)) return;
    const a = e.composedPath().find((n) => n instanceof Element && n.matches('a[href], area[href]') && /^\s*magnet:/i.test(n.getAttribute('href')));
    const url = a ? fullMagnet(a) : null;
    if (!url) return;
    e.preventDefault();
    e.stopPropagation();
    pass(url, a.textContent?.trim());
  };
  document.addEventListener('click', onClick, true);
  document.addEventListener('auxclick', onClick, true);
})();
