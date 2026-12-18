(() => {
  if (window.__multronMagnetMain) return;
  window.__multronMagnetMain = true;
  const isMagnet = (u) => typeof u === 'string' && /^\s*magnet:\?/i.test(u);
  const ask = (url) => !document.dispatchEvent(new CustomEvent('multron-magnet', { detail: String(url).trim(), cancelable: true }));
  const anchorClick = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (!this.isConnected && isMagnet(this.getAttribute('href')) && ask(this.getAttribute('href'))) return;
    return anchorClick.call(this);
  };
  const windowOpen = window.open;
  window.open = function (url, ...rest) {
    if (url != null && isMagnet(String(url)) && ask(url)) return null;
    return windowOpen.call(this, url, ...rest);
  };
  window.navigation?.addEventListener('navigate', (e) => {
    const url = e.destination?.url;
    if (e.cancelable && isMagnet(url) && ask(url)) e.preventDefault();
  });
})();
