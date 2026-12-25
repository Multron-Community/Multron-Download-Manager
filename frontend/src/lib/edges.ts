const ROOM = 2;

export type Hidden = { start: boolean; end: boolean };

export function hiddenSides(at: number, seen: number, whole: number): Hidden {
  const far = Math.abs(at);
  return { start: far > ROOM, end: whole - seen - far > ROOM };
}

export function sideways(e: { deltaX: number; deltaY: number; shiftKey: boolean; ctrlKey: boolean }, taller: boolean, wider: boolean): number {
  if (e.shiftKey || e.ctrlKey || e.deltaX || taller || !wider) return 0;
  return e.deltaY;
}

export function edges(node: HTMLElement) {
  const marks = (['start', 'end'] as const).map((side) => {
    const mark = document.createElement('div');
    mark.className = 'scroll-edge';
    mark.dataset.scrollEdge = side;
    mark.setAttribute('aria-hidden', 'true');
    return mark;
  });
  node.dataset.scrollWide = '';
  node.after(...marks);
  let frame = 0;
  const look = () => {
    frame = 0;
    const hidden = hiddenSides(node.scrollLeft, node.clientWidth, node.scrollWidth);
    const rtl = getComputedStyle(node).direction === 'rtl';
    for (const mark of marks) {
      const side = mark.dataset.scrollEdge as keyof Hidden;
      mark.hidden = !hidden[side];
      if (mark.hidden) continue;
      const left = (side === 'start') !== rtl;
      mark.dataset.left = String(left);
      mark.style.top = `${node.offsetTop + node.clientTop}px`;
      mark.style.height = `${node.clientHeight}px`;
      mark.style.left = left ? `${node.offsetLeft + node.clientLeft}px` : `${node.offsetLeft + node.clientLeft + node.clientWidth - mark.offsetWidth}px`;
    }
  };
  const soon = () => {
    if (!frame) frame = requestAnimationFrame(look);
  };
  const wheel = (e: WheelEvent) => {
    const by = sideways(e, node.scrollHeight > node.clientHeight + 1, node.scrollWidth > node.clientWidth + 1);
    if (!by) return;
    const from = node.scrollLeft;
    node.scrollLeft += getComputedStyle(node).direction === 'rtl' ? -by : by;
    if (node.scrollLeft !== from) e.preventDefault();
  };
  const sizes = new ResizeObserver(soon);
  const watched = new Set<Element>();
  const watch = () => {
    for (const child of node.children) {
      if (watched.has(child)) continue;
      watched.add(child);
      sizes.observe(child);
    }
    for (const child of watched) {
      if (child.parentElement === node) continue;
      watched.delete(child);
      sizes.unobserve(child);
    }
    soon();
  };
  const content = new MutationObserver(watch);
  sizes.observe(node);
  content.observe(node, { childList: true });
  node.addEventListener('scroll', soon, { passive: true });
  node.addEventListener('wheel', wheel, { passive: false });
  watch();
  return {
    destroy: () => {
      if (frame) cancelAnimationFrame(frame);
      sizes.disconnect();
      content.disconnect();
      node.removeEventListener('scroll', soon);
      node.removeEventListener('wheel', wheel);
      for (const mark of marks) mark.remove();
    }
  };
}
