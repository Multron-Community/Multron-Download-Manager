export const SCROLL_MEANING = {
  lost: 'a part cannot be reached, not even by scrolling',
  bar: 'a part scrolls but its scrollbar cannot be seen',
  drift: 'a page can be pushed sideways by mistake'
};

export function scrollAudit() {
  const out = { lost: [], bar: [], drift: [] };
  const root = document.getElementById('app');
  const where = (e) => {
    const text = (e.getAttribute('aria-label') || e.innerText || e.value || '').trim().replace(/\s+/g, ' ').slice(0, 50);
    return `<${e.tagName.toLowerCase()} class="${String(e.className?.baseVal ?? e.className).slice(0, 70)}"> ${text}`;
  };
  const styles = new Map();
  const styleOf = (e) => {
    if (!styles.has(e)) styles.set(e, getComputedStyle(e));
    return styles.get(e);
  };
  const scrolls = (value) => value === 'auto' || value === 'scroll';
  const clips = (value) => value === 'hidden' || value === 'clip';
  const pen = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const colour = (layers) => {
    pen.clearRect(0, 0, 1, 1);
    for (const c of layers) {
      pen.fillStyle = c;
      pen.fillRect(0, 0, 1, 1);
    }
    return [...pen.getImageData(0, 0, 1, 1).data].slice(0, 3);
  };
  const light = (rgb) => {
    const [x, y, z] = rgb.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * x + 0.7152 * y + 0.0722 * z;
  };
  const contrast = (a, b) => {
    const [x, y] = [light(a), light(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const base = styleOf(document.documentElement).getPropertyValue('--color-bg-solid').trim() || '#101010';
  const under = (e) => {
    const layers = [];
    for (let n = e; n; n = n.parentElement) layers.unshift(styleOf(n).backgroundColor);
    return [base, ...layers];
  };
  const visible = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true });

  for (const e of root.querySelectorAll('*')) {
    if (e.clientWidth < 24 || e.clientHeight < 12 || !visible(e)) continue;
    const s = styleOf(e);
    if (e.matches('textarea, input, select')) continue;
    const overX = e.scrollWidth - e.clientWidth;
    const overY = e.scrollHeight - e.clientHeight;
    const barHigh = e.offsetHeight - e.clientHeight - parseFloat(s.borderTopWidth) - parseFloat(s.borderBottomWidth);
    const barWide = e.offsetWidth - e.clientWidth - parseFloat(s.borderLeftWidth) - parseFloat(s.borderRightWidth);
    if (scrolls(s.overflowX) && overX > 1) {
      if (!e.matches('[data-scroll-wide]')) out.drift.push(`${Math.round(overX)} px: ${where(e)}`);
      else if (barHigh < 12) out.bar.push(`only ${Math.round(barHigh)} px high: ${where(e)}`);
    }
    if (scrolls(s.overflowY) && overY > 1 && barWide < 10) out.bar.push(`only ${Math.round(barWide)} px wide: ${where(e)}`);
    if ((scrolls(s.overflowY) && overY > 1) || (scrolls(s.overflowX) && overX > 1)) {
      const thumb = getComputedStyle(e, '::-webkit-scrollbar-thumb').backgroundColor;
      const layers = under(e);
      const r = contrast(colour([...layers, thumb]), colour(layers));
      if (r < 2.95) out.bar.push(`contrast ${Math.round(r * 100) / 100} instead of 3: ${where(e)}`);
    }
  }

  const wanted = 'button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=menuitem], [role=tab], [role=switch]';
  for (const e of root.querySelectorAll('*')) {
    const text = [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
    if (!text && !e.matches(wanted)) continue;
    if (e.closest('[aria-hidden=true], svg, #splash, .sr-only, option, [inert]') || !visible(e)) continue;
    const b = e.getBoundingClientRect();
    if (b.width < 2 || b.height < 2) continue;
    let [x, y] = [(b.left + b.right) / 2, (b.top + b.bottom) / 2];
    let [freeX, freeY] = [false, false];
    let fixed = false;
    let why = '';
    for (let n = e; n && n !== document.documentElement; n = n.parentElement) {
      if (n !== e) {
        const s = styleOf(n);
        const box = n.getBoundingClientRect();
        if (box.width < 2 || box.height < 2) {
          freeX = freeY = true;
          break;
        }
        const beside = x < box.left - 1 || x > box.right + 1;
        const beyond = y < box.top - 1 || y > box.bottom + 1;
        if (!freeX && clips(s.overflowX) && beside) why = `it lies ${Math.round(x < box.left ? box.left - x : x - box.right)} px beside ${where(n).slice(0, 90)}`;
        if (!freeY && clips(s.overflowY) && beyond) why = `it lies ${Math.round(y < box.top ? box.top - y : y - box.bottom)} px above or below ${where(n).slice(0, 90)}`;
        if (why) break;
        const rtl = s.direction === 'rtl';
        if (scrolls(s.overflowX) && n.scrollWidth > n.clientWidth + 1) {
          const from = x - box.left + n.scrollLeft;
          if (!freeX && (rtl ? from > n.clientWidth + 2 : from < -2)) why = 'it lies before the start of a scrolling part';
          freeX = true;
        }
        if (scrolls(s.overflowY) && n.scrollHeight > n.clientHeight + 1) {
          if (!freeY && y - box.top + n.scrollTop < -2) why = 'it lies above the start of a scrolling part';
          freeY = true;
        }
        if (why) break;
      }
      if (styleOf(n).position === 'fixed') {
        fixed = true;
        break;
      }
    }
    if (!why && !freeX && (x < 0 || x > innerWidth)) why = `it lies ${Math.round(x)} px across in a window of ${innerWidth}`;
    if (!why && !freeY && (y < 0 || y > innerHeight)) why = `it lies ${Math.round(y)} px down in a window of ${innerHeight}${fixed ? ' (a floating part)' : ''}`;
    if (why) out.lost.push(`${where(e)}: ${why}`);
  }
  return out;
}
