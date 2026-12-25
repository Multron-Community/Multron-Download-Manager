const [start, count] = arguments;
const done = arguments[arguments.length - 1];
const random = (() => {
  let a = start >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), a | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
})();
const pick = (list) => list[Math.floor(random() * list.length)];
const WORDS = ['', ' ', '0', '1', '8', '100', '-1', '1e400', 'NaN', 'ğüşıöç', '日本語', '😀'.repeat(40), 'a'.repeat(3000), '<img src=x onerror=window.__hit=1>', '..\\..\\x', '/tmp/other', 'http://127.0.0.1:8098/ok/200000/typed.bin', 'magnet:?xt=urn:btih:' + 'a'.repeat(40), 'one\ntwo', '25:99', '2026-02-31', '(', '*', '#zzzzzz'];
const KEYS = ['Escape', 'Enter', 'Tab', ' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageDown', 'Delete', 'F2', 'F5', 'a', 'k', 'f', 'n', ',', '?'];
const NOT = /quit|exit|beenden|terminate|çık|終了|إنهاء|خروج/i;
const story = (window.__story = []);
const met = new Set();
const seen = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && e.getBoundingClientRect().width > 0;
const named = (e) => `${e.tagName.toLowerCase()} "${(e.getAttribute('aria-label') ?? e.title ?? e.placeholder ?? '').slice(0, 40) || e.textContent.trim().slice(0, 40)}"`;
const next = () => new Promise((r) => setTimeout(r, 4 + random() * 30));
if (!window.__wrong) {
  window.__wrong = [];
  window.__sizes = 0;
  const keep = (text) => {
    if (String(text).startsWith('ResizeObserver loop')) window.__sizes++;
    else if (window.__wrong.length < 50) window.__wrong.push(String(text).slice(0, 700));
  };
  window.addEventListener('error', (e) => keep(`${e.message} ${e.error?.stack ?? ''}`));
  window.addEventListener('unhandledrejection', (e) => keep(`not handled: ${e.reason?.message ?? e.reason} ${e.reason?.stack ?? ''}`));
  const old = console.error;
  console.error = (...all) => (keep(`console: ${all.map((x) => x?.stack ?? x).join(' ')}`), old(...all));
}
const at = (e) => {
  const r = e.getBoundingClientRect();
  return { bubbles: true, cancelable: true, clientX: r.x + r.width * random(), clientY: r.y + r.height * random(), pointerId: 1 };
};
const press = (e, more = {}) => {
  if (!e.isConnected || e.disabled) return;
  const where = { ...at(e), ...more };
  e.dispatchEvent(new PointerEvent('pointerdown', { ...where, button: 0, buttons: 1 }));
  e.dispatchEvent(new MouseEvent('mousedown', where));
  e.focus?.({ preventScroll: true });
  e.dispatchEvent(new PointerEvent('pointerup', where));
  e.dispatchEvent(new MouseEvent('mouseup', where));
  e.dispatchEvent(new MouseEvent('click', where));
};
const things = () => [...document.querySelectorAll('#app button, #app input, #app select, #app textarea, #app a, #app [role], #app tr, #app th, #app .download-card, #app label')].filter((e) => seen(e) && !NOT.test(named(e)));
const one = async () => {
  let all = things();
  for (let k = 0; !all.length && k < 200; k++) {
    await new Promise((r) => setTimeout(r, 100));
    all = things();
  }
  if (!all.length) return 'nothing to press on the page';
  const top = [...document.querySelectorAll('[role=dialog], [role=menu], .download-menu, .torrent-menu')].filter(seen).pop();
  const inside = top && random() < 0.7 ? all.filter((e) => top.contains(e)) : all;
  const e = pick(inside.length ? inside : all);
  const [way, was, tag] = [random(), named(e), e.tagName];
  met.add(was);
  if (['INPUT', 'TEXTAREA', 'SELECT'].includes(tag) && !e.disabled && way < 0.75) {
    if (['checkbox', 'radio'].includes(e.type)) {
      story.push(`press ${was}`);
      press(e);
    } else {
      if (tag === 'SELECT') e.value = pick([...e.options].map((o) => o.value).filter((v) => !['quit', 'shutdown', 'sleep'].includes(v)));
      else e.value = pick(WORDS);
      story.push(`put "${String(e.value).slice(0, 24)}" in ${was}`);
      e.dispatchEvent(new Event('input', { bubbles: true }));
      e.dispatchEvent(new Event('change', { bubbles: true }));
    }
  } else if (way < 0.68) {
    story.push(`press ${was}`);
    press(e, random() < 0.1 ? { ctrlKey: true } : random() < 0.1 ? { shiftKey: true } : {});
  } else if (way < 0.8) {
    story.push(`right press ${was}`);
    e.dispatchEvent(new MouseEvent('contextmenu', { ...at(e), button: 2 }));
  } else if (way < 0.94) {
    const key = pick(KEYS);
    const more = { ctrlKey: random() < 0.2, shiftKey: random() < 0.15 };
    const on = document.activeElement && random() < 0.6 ? document.activeElement : document.body;
    story.push(`key ${more.ctrlKey ? 'Ctrl+' : ''}${more.shiftKey ? 'Shift+' : ''}${key}`);
    for (const type of ['keydown', 'keyup']) on.dispatchEvent(new KeyboardEvent(type, { key, bubbles: true, cancelable: true, ...more }));
  } else {
    const pane = pick([...document.querySelectorAll('#app *')].filter((x) => x.scrollHeight > x.clientHeight + 40 && /auto|scroll/.test(getComputedStyle(x).overflowY)));
    story.push('scroll');
    if (pane) pane.scrollTop = random() * pane.scrollHeight;
  }
  await next();
  if (window.__hit) return 'typed text ran as code';
  if (!document.querySelector('#app button, #app input')) return 'the page is blank';
  return null;
};
(async () => {
  let why = null;
  for (let i = 0; i < count && !why; i++) {
    try {
      why = await one();
    } catch (e) {
      why = `the test stopped: ${e.message} ${e.stack}`;
    }
  }
  await new Promise((r) => setTimeout(r, 150));
  const before = window.__sizes;
  await new Promise((r) => setTimeout(r, 300));
  if (window.__sizes > before + 5) window.__wrong.push(`the page is laid out again without end: ${window.__sizes - before} times in 0.3 s`);
  done({ why, wrong: window.__wrong.splice(0), story: story.slice(-14), met: [...met] });
})();
