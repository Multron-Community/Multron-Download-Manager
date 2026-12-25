export type Point = { x: number; y: number };

const EDGE = 8;

export function placed(at: Point, width: number, height: number, across: number, down: number): Point {
  return {
    x: Math.max(4, Math.min(at.x, across - width - EDGE)),
    y: Math.max(4, Math.min(at.y, down - height - EDGE))
  };
}

export function place(node: HTMLElement, start: Point) {
  let at = start;
  const fit = () => {
    const { x, y } = placed(at, node.offsetWidth, node.offsetHeight, window.innerWidth, window.innerHeight);
    node.style.left = `${x}px`;
    node.style.top = `${y}px`;
  };
  const watch = new ResizeObserver(fit);
  watch.observe(node);
  fit();
  return {
    update(next: Point) {
      at = next;
      fit();
    },
    destroy() {
      watch.disconnect();
    }
  };
}
