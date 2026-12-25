import { Heights, offsetOf, scrollToShow, sliceOf, type Slice } from './windowed';

type Anchor = { id: string; delta: number };

export class VirtualList {
  scrollTop = $state(0);
  viewport = $state(800);
  measured = $state(0);
  private heights: Heights;
  private scroller: HTMLElement | null = null;
  private list: HTMLElement | null = null;
  private ids: string[] = [];
  private anchor: Anchor | null = null;
  private frame = 0;
  private settling = false;
  private pending = 0;
  private atEnd = false;

  private gap: number;
  private overscan: number;
  private sticky: () => number;

  constructor(fallback: number, gap = 0, overscan = 8, sticky: () => number = () => 0) {
    this.heights = new Heights(fallback);
    this.gap = gap;
    this.overscan = overscan;
    this.sticky = sticky;
  }

  private size = (i: number) => this.heights.get(this.ids[i]) + this.gap;

  private offset() {
    if (!this.list || !this.scroller) return 0;
    return this.list.getBoundingClientRect().top - this.scroller.getBoundingClientRect().top + this.scroller.scrollTop;
  }

  slice(ids: string[]): Slice {
    void this.measured;
    this.ids = ids;
    return sliceOf(ids.length, this.size, this.scrollTop - this.offset(), this.viewport, this.overscan);
  }

  forget(ids: string[]) {
    this.heights.keep(ids);
  }

  scroll = (node: HTMLElement) => {
    this.scroller = node;
    node.style.setProperty('overflow-anchor', 'none');
    const ro = new ResizeObserver(() => {
      this.viewport = node.clientHeight;
    });
    ro.observe(node);
    this.viewport = node.clientHeight;
    const onScroll = () => {
      if (this.frame) return;
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        const moved = node.scrollTop - this.scrollTop;
        this.scrollTop = node.scrollTop;
        if (this.settling) this.shift(moved);
        else {
          this.anchor = this.findAnchor();
          this.atEnd = node.scrollTop > 0 && node.scrollTop + node.clientHeight >= node.scrollHeight - 2;
        }
      });
    };
    node.addEventListener('scroll', onScroll, { passive: true });
    return {
      destroy: () => {
        ro.disconnect();
        node.removeEventListener('scroll', onScroll);
        if (this.frame) cancelAnimationFrame(this.frame);
        if (this.pending) cancelAnimationFrame(this.pending);
        this.pending = 0;
        this.scroller = null;
      }
    };
  };

  within = (node: HTMLElement) => {
    let box: HTMLElement | null = node.parentElement;
    while (box && box !== document.body) {
      const y = getComputedStyle(box).overflowY;
      if (y === 'auto' || y === 'scroll') break;
      box = box.parentElement;
    }
    const outer = box && box !== document.body ? this.scroll(box) : null;
    const inner = this.body(node);
    return {
      destroy: () => {
        inner.destroy();
        outer?.destroy();
      }
    };
  };

  body = (node: HTMLElement) => {
    this.list = node;
    return {
      destroy: () => {
        if (this.list === node) this.list = null;
      }
    };
  };

  measure = (node: HTMLElement, id: string) => {
    let current = id;
    let exact = 0;
    const take = () => {
      const whole = node.offsetHeight;
      if (!exact && Math.abs(this.heights.get(current) - whole) <= 1) return;
      if (this.heights.set(current, Math.abs(exact - whole) <= 1 ? exact : whole)) this.soon();
    };
    const ro = new ResizeObserver((entries) => {
      exact = entries[entries.length - 1].borderBoxSize?.[0]?.blockSize ?? 0;
      take();
    });
    ro.observe(node);
    take();
    return {
      update: (next: string) => {
        if (next === current) return;
        current = next;
        take();
      },
      destroy: () => ro.disconnect()
    };
  };

  private findAnchor(): Anchor | null {
    const top = this.scrollTop - this.offset();
    if (top <= 0 || !this.ids.length) return null;
    let at = 0;
    for (let i = 0; i < this.ids.length; i++) {
      const next = at + this.size(i);
      if (next > top) return { id: this.ids[i], delta: top - at };
      at = next;
    }
    return null;
  }

  private shift(moved: number) {
    if (this.anchor && moved) this.anchor = { id: this.anchor.id, delta: this.anchor.delta + moved };
  }

  private soon() {
    if (this.pending) return;
    this.pending = requestAnimationFrame(() => {
      this.pending = 0;
      this.changed();
    });
  }

  private changed() {
    this.measured++;
    const el = this.scroller;
    const moved = el ? el.scrollTop - this.scrollTop : 0;
    if (moved < -2) this.atEnd = false;
    if (el && this.atEnd) {
      requestAnimationFrame(() => {
        if (!this.atEnd || this.scroller !== el) return;
        this.settling = true;
        el.scrollTop = el.scrollHeight;
        this.scrollTop = el.scrollTop;
        requestAnimationFrame(() => {
          this.settling = false;
        });
      });
      return;
    }
    const anchor = this.anchor;
    if (!el || !anchor) return;
    const index = this.ids.indexOf(anchor.id);
    if (index < 0) return;
    const want = Math.round(offsetOf(index, this.size) + anchor.delta + moved + this.offset());
    if (Math.abs(el.scrollTop - want) < 1) return;
    this.shift(moved);
    this.settling = true;
    el.scrollTop = want;
    this.scrollTop = el.scrollTop;
    requestAnimationFrame(() => {
      this.settling = false;
    });
  }

  reveal(id: string) {
    const el = this.scroller;
    const index = this.ids.indexOf(id);
    if (!el || index < 0) return;
    const cover = Math.max(0, this.sticky());
    const base = this.offset();
    const top = el.scrollTop - base + cover;
    const next = scrollToShow(index, this.size, top, el.clientHeight - cover);
    if (Math.abs(next - top) >= 1) {
      el.scrollTop = next + base - cover;
      this.scrollTop = el.scrollTop;
      this.anchor = this.findAnchor();
    }
  }
}
