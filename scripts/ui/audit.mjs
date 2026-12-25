export const MEANING = {
  words: 'a text is not in the language files',
  contrast: 'text is hard to read',
  unnamed: 'a control has no name for screen readers',
  cut: 'a text is cut and cannot be read anywhere',
  narrow: 'a field or a short text has too little room',
  outside: 'something leaves the window',
  covered: 'a control is covered by something else',
  overlap: 'two texts lie on top of each other',
  twice: 'an id is used twice',
  tiny: 'a control is too small to hit',
  native: 'a dropdown or checkbox looks different on Linux'
};

export function audit() {
  const out = { contrast: [], unnamed: [], cut: [], narrow: [], outside: [], covered: [], overlap: [], twice: [], tiny: [], native: [] };
  const parse = (c) => {
    const m = c.match(/[\d.]+(?:e-?\d+)?%?/g)?.map(Number);
    if (!m) return [0, 0, 0, 0];
    if (c.startsWith('color(srgb')) return [m[0] * 255, m[1] * 255, m[2] * 255, m[3] ?? 1];
    if (/^okl|^lab|^lch|^color/.test(c)) {
      const pen = (window.__auditPen ??= document.createElement('canvas').getContext('2d', { willReadFrequently: true }));
      pen.clearRect(0, 0, 1, 1);
      pen.fillStyle = c;
      pen.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data;
      return [r, g, b, a / 255];
    }
    return [m[0], m[1], m[2], m[3] ?? 1];
  };
  const over = (top, under) => {
    const a = top[3] + under[3] * (1 - top[3]);
    return a ? [0, 1, 2].map((i) => (top[i] * top[3] + under[i] * under[3] * (1 - top[3])) / a).concat(a) : [0, 0, 0, 0];
  };
  const light = ([r, g, b]) => {
    const [x, y, z] = [r, g, b].map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * x + 0.7152 * y + 0.0722 * z;
  };
  const ratio = (a, b) => {
    const [x, y] = [light(a), light(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const shown = (e) => {
    const r = e.getBoundingClientRect();
    return r.width > 1 && r.height > 1 && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  };
  const where = (e) => {
    const text = (e.getAttribute('aria-label') || e.innerText || e.value || '').trim().replace(/\s+/g, ' ').slice(0, 50);
    return `<${e.tagName.toLowerCase()} class="${String(e.className?.baseVal ?? e.className).slice(0, 70)}"> ${text}`;
  };
  const pen = (window.__auditWidth ??= document.createElement('canvas').getContext('2d'));
  const wide = (text, s) => {
    pen.font = `${s.fontStyle} ${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
    return pen.measureText(text).width + (parseFloat(s.letterSpacing) || 0) * text.length;
  };
  const room = (e, s) => e.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight) - (e.matches('input[type=number]') ? 14 : 0);
  const base = parse(getComputedStyle(document.documentElement).getPropertyValue('--color-bg-solid').trim() || getComputedStyle(document.body).backgroundColor);
  const behind = (e) => {
    const layers = [];
    let fade = 1;
    for (let n = e; n; n = n.parentElement) {
      const s = getComputedStyle(n);
      if (s.backgroundImage.includes('gradient') || s.backgroundImage.includes('url(')) return null;
      if (n !== e || true) layers.push(parse(s.backgroundColor));
      fade *= Number(s.opacity);
    }
    return { color: layers.reduceRight((under, top) => over(top, under), [...base.slice(0, 3), 1]), fade };
  };
  const visiblePart = (e, box) => {
    let { left, top, right, bottom } = box;
    for (let n = e.parentElement; n && n !== document.body; n = n.parentElement) {
      const s = getComputedStyle(n);
      if (s.overflowX !== 'visible' || s.overflowY !== 'visible') {
        const b = n.getBoundingClientRect();
        left = Math.max(left, b.left);
        top = Math.max(top, b.top);
        right = Math.min(right, b.right);
        bottom = Math.min(bottom, b.bottom);
      }
      if (s.position === 'fixed') break;
    }
    return { left: Math.max(0, left), top: Math.max(0, top), right: Math.min(innerWidth, right), bottom: Math.min(innerHeight, bottom) };
  };
  const covers = [...document.querySelectorAll('.fixed')].filter((e) => shown(e) && getComputedStyle(e).pointerEvents !== 'none');
  const front = covers.filter((e) => e.matches('.inset-0')).pop() ?? null;
  const floats = (e) => {
    for (let n = e; n && n !== document.body; n = n.parentElement) if (/fixed|absolute|sticky/.test(getComputedStyle(n).position)) return true;
    return false;
  };
  const texts = [];
  const root = document.getElementById('app');
  for (const e of document.querySelectorAll('.fixed:not(.inset-0), .fixed.inset-0 > *, [role=menu], .absolute.bg-menu')) {
    if (!shown(e) || e.closest('#splash')) continue;
    const b = e.getBoundingClientRect();
    if (b.top < -1 || b.left < -1 || b.right > innerWidth + 1 || b.bottom > innerHeight + 1) out.outside.push(`${Math.round(b.left)},${Math.round(b.top)} to ${Math.round(b.right)},${Math.round(b.bottom)} of ${innerWidth},${innerHeight}: <${e.tagName.toLowerCase()} class="${String(e.className).slice(0, 60)}">`);
  }
  for (const e of root.querySelectorAll('*')) {
    if (e.closest('[aria-hidden=true], svg, canvas, #splash')) continue;
    if (e.clientWidth < 6 && e.scrollWidth > e.clientWidth && !e.childElementCount && e.textContent.trim() && !e.matches('.sr-only') && getComputedStyle(e).position !== 'absolute' && getComputedStyle(e).visibility === 'visible' && getComputedStyle(e).overflowX !== 'visible') out.cut.push(`${where(e)} has no room at all`);
    if (!shown(e)) continue;
    const text = [...e.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim()).map((n) => n.textContent.trim()).join(' ');
    const s = getComputedStyle(e);
    if (text && !e.closest(':disabled, [disabled], [inert], .opacity-40, .opacity-45, .opacity-50, .pointer-events-none, option')) {
      const under = behind(e);
      if (under) {
        const ink = parse(s.color);
        ink[3] *= under.fade;
        const size = parseFloat(s.fontSize);
        const need = size >= 24 || (size >= 18.6 && Number(s.fontWeight) >= 700) ? 3 : 4.5;
        const r = ratio(over(ink, under.color), under.color);
        if (r < need - 0.05) out.contrast.push({ r: Math.round(r * 100) / 100, need, e: where(e) });
      }
    }
    if (e.matches('select, input[type=checkbox], input[type=radio]')) {
      const inner = e.clientHeight - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom);
      if (s.appearance !== 'none') out.native.push(`${where(e)} is drawn by the system`);
      else if (e.matches('select') && inner < parseFloat(s.fontSize) * 1.2) out.native.push(`${where(e)} has ${Math.round(inner)}px for ${s.fontSize} text`);
    }
    if (e.matches('select, input[type=number], input:not([type])[placeholder], input[type=text][placeholder], input[type=password][placeholder]')) {
      const said = e.matches('select') ? e.selectedOptions[0]?.text : e.matches('[type=number]') ? e.value : e.value ? '' : e.placeholder;
      const hint = said && said === e.placeholder && getComputedStyle(e, '::placeholder');
      const drawn = hint && hint.fontSize ? hint : s;
      if (e.matches('select') && !said) out.narrow.push(`${where(e)} shows no choice`);
      else if (said && wide(said, drawn) > room(e, s) + 1) out.narrow.push(`${where(e)} has ${Math.round(room(e, s))}px for ${Math.round(wide(said, drawn))}px of "${said.slice(0, 40)}"`);
    }
    if (text && text.length < 26 && s.textOverflow === 'ellipsis' && e.childElementCount === 0 && e.scrollWidth > e.clientWidth + 1) out.narrow.push(`${where(e)} has ${e.clientWidth}px for ${e.scrollWidth}px`);
    if (e.matches('button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=menuitem], [role=tab], [role=switch]')) {
      const label = e.getAttribute('aria-label') || (e.getAttribute('aria-labelledby') && document.getElementById(e.getAttribute('aria-labelledby'))?.innerText) || e.title || e.innerText?.trim() || (e.labels?.length && [...e.labels].map((l) => l.innerText).join(' ').trim()) || e.placeholder || (e.type === 'submit' && e.value);
      if (!label) out.unnamed.push(where(e) + ' in ' + (e.closest('[data-row], .row, label, section, form, div')?.innerText ?? '').trim().replace(/\s+/g, ' ').slice(0, 60));
      const b = e.getBoundingClientRect();
      if (!e.matches(':disabled') && s.pointerEvents !== 'none' && !e.closest('.pointer-events-none') && (!front || front.contains(e))) {
        const part = visiblePart(e, b);
        const middle = [(b.left + b.right) / 2, (b.top + b.bottom) / 2];
        if (middle[0] > part.left + 3 && middle[0] < part.right - 3 && middle[1] > part.top + 3 && middle[1] < part.bottom - 3) {
          const hit = document.elementFromPoint(...middle);
          if (hit && hit !== e && !e.contains(hit) && !hit.contains(e) && !hit.closest('label')?.contains(e) && !hit.closest('.sticky, thead th, .fixed:not(.inset-0), [role=menu], .absolute.bg-menu')) out.covered.push(`${where(e)} is under ${where(hit)}`);
        }
      }
      if (!e.matches('input[type=checkbox], input[type=radio], [role=separator]') && (b.width < 14 || b.height < 14)) out.tiny.push(`${Math.round(b.width)}×${Math.round(b.height)} ${where(e)}`);
    }
    if (text && s.overflowX !== 'visible' && s.overflowX !== 'auto' && s.overflowX !== 'scroll' && e.scrollWidth > e.clientWidth + 1 && !e.closest('[title]') && !e.querySelector('[title]')) out.cut.push(where(e));
    if (text && s.overflowY === 'hidden' && s.webkitLineClamp === 'none' && e.scrollHeight > e.clientHeight + parseFloat(s.fontSize) * 0.45) out.cut.push(`${where(e)} is ${e.scrollHeight}px high in ${e.clientHeight}px`);
    if (text) {
      const r = document.createRange();
      r.selectNodeContents(e);
      const b = r.getBoundingClientRect();
      const part = visiblePart(e, b);
      const own = s.overflowX !== 'visible' ? e.getBoundingClientRect() : null;
      if (own) part.right = Math.min(part.right, own.right);
      if (own) part.left = Math.max(part.left, own.left);
      if (part.right - part.left > 2 && part.bottom - part.top > 2 && (!front || front.contains(e)) && !floats(e)) texts.push({ e, ...part });
      if ((b.right > innerWidth + 1 || b.left < -1) && !e.closest('.overflow-auto, .overflow-x-auto, .overflow-hidden, .truncate, table')) out.outside.push(`${Math.round(b.left)}..${Math.round(b.right)} of ${innerWidth}: ${where(e)}`);
    }
  }
  for (let i = 0; i < texts.length; i++) {
    for (let j = i + 1; j < texts.length; j++) {
      const [a, b] = [texts[i], texts[j]];
      const wide = Math.min(a.right, b.right) - Math.max(a.left, b.left);
      const high = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
      if (wide > 3 && high > 5 && !a.e.contains(b.e) && !b.e.contains(a.e)) out.overlap.push(`${where(a.e)} and ${where(b.e)}`);
    }
  }
  const ids = new Map();
  for (const e of root.querySelectorAll('[id]')) ids.set(e.id, (ids.get(e.id) ?? 0) + 1);
  for (const [id, n] of ids) if (n > 1) out.twice.push(`${id} ×${n}`);
  if (document.documentElement.scrollWidth > innerWidth + 1) out.outside.push(`the page is ${document.documentElement.scrollWidth} wide in a window of ${innerWidth}`);
  return out;
}
