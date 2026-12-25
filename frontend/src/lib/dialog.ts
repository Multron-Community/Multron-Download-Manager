const COVER = '.fixed.inset-0:not(.pointer-events-none)';
const REACHABLE = 'button, a[href], input, select, textarea, [tabindex]:not([tabindex="-1"])';
const FIELD = 'input:not([type="checkbox"]):not([type="radio"]):not([type="range"]), textarea';

export function covered(): boolean {
  return !!document.querySelector(COVER);
}

function open(el: HTMLElement): boolean {
  return !(el as HTMLButtonElement).disabled && el.getClientRects().length > 0;
}

const stack: HTMLElement[] = [];

export function dialog(node: HTMLElement, cancel?: () => unknown) {
  const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const first = (what: string) => [...node.querySelectorAll<HTMLElement>(what)].find(open);
  let parked = true;
  const settle = () => {
    const now = document.activeElement;
    if (!node.isConnected || (now === node && !parked) || (now !== node && node.contains(now))) return;
    if ([...document.querySelectorAll(COVER)].some((c) => c !== node && !c.contains(node) && c.contains(now))) return;
    const goal = first('[data-default]') ?? first(FIELD) ?? node;
    parked = goal === node;
    goal.focus({ preventScroll: true, focusVisible: true } as FocusOptions);
  };
  const touched = () => (parked = false);
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== 'Tab' || e.defaultPrevented) return;
    const stops = [...node.querySelectorAll<HTMLElement>(REACHABLE)].filter(open);
    if (!stops.length) return;
    const last = stops[stops.length - 1];
    const now = document.activeElement;
    if (e.shiftKey ? now === stops[0] || now === node : now === last) {
      e.preventDefault();
      (e.shiftKey ? last : stops[0]).focus();
    }
  };
  const onEscape = (e: KeyboardEvent) => {
    if (e.key !== 'Escape' || e.defaultPrevented || e.isComposing || !cancel) return;
    if (stack[stack.length - 1] !== node || document.querySelector('[data-lock-screen]')) return;
    e.preventDefault();
    cancel();
  };
  stack.push(node);
  window.addEventListener('keydown', onEscape);
  if (!node.hasAttribute('tabindex')) node.tabIndex = -1;
  node.style.outline = 'none';
  node.addEventListener('keydown', onKey);
  node.addEventListener('pointerdown', touched);
  let frame = requestAnimationFrame(settle);
  const watch = new MutationObserver(() => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(settle);
  });
  watch.observe(node, { childList: true, subtree: true });
  return {
    destroy() {
      cancelAnimationFrame(frame);
      watch.disconnect();
      stack.splice(stack.indexOf(node), 1);
      window.removeEventListener('keydown', onEscape);
      node.removeEventListener('keydown', onKey);
      node.removeEventListener('pointerdown', touched);
      requestAnimationFrame(() => {
        const now = document.activeElement;
        if (before?.isConnected && (!now || now === document.body) && !covered()) before.focus({ preventScroll: true });
      });
    }
  };
}
