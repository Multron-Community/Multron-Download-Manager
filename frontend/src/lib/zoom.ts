import { getCurrentWebview } from '@tauri-apps/api/webview';

const STEPS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
const KEY = 'multron-zoom';
let level = 1;
let hint: HTMLDivElement | null = null;
let hintTimer = 0;

function stored(): number {
  const v = Number(localStorage.getItem(KEY));
  return STEPS.includes(v) ? v : 1;
}

function showHint() {
  if (!hint) {
    hint = document.createElement('div');
    hint.setAttribute('role', 'status');
    hint.style.cssText =
      'position:fixed;top:14px;left:50%;transform:translateX(-50%);z-index:9999;padding:5px 12px;border-radius:999px;font:600 12px/1.4 system-ui,sans-serif;background:var(--color-menu,#1d2433);color:var(--color-fg,#e6edf7);border:1px solid var(--color-line,#2c3546);box-shadow:0 6px 20px rgba(0,0,0,.3);pointer-events:none;transition:opacity .2s';
    document.body.appendChild(hint);
  }
  hint.textContent = `${Math.round(level * 100)}%`;
  hint.style.opacity = '1';
  clearTimeout(hintTimer);
  hintTimer = window.setTimeout(() => hint && (hint.style.opacity = '0'), 1200);
}

async function apply(v: number, show: boolean) {
  level = v;
  localStorage.setItem(KEY, String(v));
  try {
    await getCurrentWebview().setZoom(v);
    document.documentElement.style.removeProperty('zoom');
  } catch {
    document.documentElement.style.setProperty('zoom', String(v));
  }
  if (show) showHint();
}

function step(dir: -1 | 0 | 1) {
  const i = STEPS.indexOf(level);
  const next = dir === 0 ? 1 : STEPS[Math.min(STEPS.length - 1, Math.max(0, (i < 0 ? STEPS.indexOf(1) : i) + dir))];
  if (next !== level || dir === 0) apply(next, true);
  else showHint();
}

export function startZoom(): () => void {
  level = stored();
  if (level !== 1) apply(level, false);
  let wheelSum = 0;
  let wheelReset = 0;
  const onWheel = (e: WheelEvent) => {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const delta = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaMode === 2 ? e.deltaY * 400 : e.deltaY;
    wheelSum += delta;
    clearTimeout(wheelReset);
    wheelReset = window.setTimeout(() => (wheelSum = 0), 250);
    if (Math.abs(wheelSum) < 50) return;
    step(wheelSum < 0 ? 1 : -1);
    wheelSum = 0;
  };
  const onKey = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (e.key === '+' || e.key === '=' || e.code === 'NumpadAdd') step(1);
    else if (e.key === '-' || e.key === '_' || e.code === 'NumpadSubtract') step(-1);
    else if (e.key === '0' || e.code === 'Numpad0') step(0);
    else return;
    e.preventDefault();
  };
  window.addEventListener('wheel', onWheel, { passive: false, capture: true });
  window.addEventListener('keydown', onKey, true);
  return () => {
    window.removeEventListener('wheel', onWheel, true);
    window.removeEventListener('keydown', onKey, true);
    clearTimeout(hintTimer);
    hint?.remove();
    hint = null;
  };
}
