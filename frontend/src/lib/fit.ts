export const TIGHTEST = 4;

export function looseEnough(cut: (level: number) => boolean, tightest = TIGHTEST): number {
  let level = 0;
  while (level < tightest && cut(level)) level++;
  return level;
}

function widths(label: HTMLElement): [number, number] {
  const words = document.createRange();
  words.selectNodeContents(label);
  return [words.getBoundingClientRect().width, label.getBoundingClientRect().width];
}

export const isCut = (words: number, room: number) => words > room + 0.05;

export function fitLabels(node: HTMLElement) {
  const labels = () => [...node.querySelectorAll<HTMLElement>('[data-fit]')];
  const shape = () => [node.clientWidth, ...labels().flatMap(widths)].join();
  let settled = '';
  let waiting = 0;
  const choose = () => {
    node.dataset.tight = String(
      looseEnough((level) => {
        node.dataset.tight = String(level);
        return labels().some((e) => isCut(...widths(e)));
      })
    );
    settled = shape();
  };
  const sizes = new ResizeObserver(() => {
    cancelAnimationFrame(waiting);
    waiting = requestAnimationFrame(() => shape() !== settled && choose());
  });
  const words = new MutationObserver(choose);
  sizes.observe(node);
  for (const label of labels()) sizes.observe(label);
  words.observe(node, { subtree: true, childList: true, characterData: true });
  choose();
  return {
    destroy() {
      cancelAnimationFrame(waiting);
      sizes.disconnect();
      words.disconnect();
    }
  };
}
