import { api } from './api';

export type DrawQuality = 'auto' | 'full' | 'balanced' | 'light' | 'custom';
export type DrawPart = 'blur' | 'rows' | 'controls' | 'idle' | 'glow';

export const DRAW_PARTS: DrawPart[] = ['blur', 'rows', 'controls', 'idle', 'glow'];

export const PRESETS: Record<Exclude<DrawQuality, 'auto' | 'custom'>, DrawPart[]> = {
  full: [],
  balanced: ['blur', 'rows'],
  light: ['blur', 'rows', 'controls', 'idle', 'glow']
};

export interface DisplayEnvironment {
  os: string;
  desktop: string;
  session: string;
  gpuVendor: string;
  gpuDriver: string;
  renderNode: boolean;
  virtualMachine: string;
  sandbox: string;
}

export interface DisplayPlan {
  dmabuf: boolean;
  compositing: boolean;
  backend: string;
  nvidiaSync: boolean;
  gpu: boolean;
  gpuRaster: string;
  smoothScrolling: boolean;
  reasons: string[];
}

export interface DisplayChoices {
  linuxDmabuf: string;
  linuxCompositing: string;
  linuxBackend: string;
  linuxNvidiaSync: string;
  windowsGpu: string;
  windowsGpuRaster: string;
  windowsSmoothScrolling: string;
}

export interface DisplayInfo {
  environment: DisplayEnvironment;
  plan: DisplayPlan;
  chosen: DisplayChoices;
  external: string[];
  fellBack: boolean;
  canRestart: boolean;
  engine: string;
  engineVersion: string;
}

export const CHOICE_KEYS: (keyof DisplayChoices)[] = [
  'linuxDmabuf',
  'linuxCompositing',
  'linuxBackend',
  'linuxNvidiaSync',
  'windowsGpu',
  'windowsGpuRaster',
  'windowsSmoothScrolling'
];

let graphics: { renderer: string; software: boolean } | null = null;

export function graphicsInfo(): { renderer: string; software: boolean } {
  if (graphics) return graphics;
  let renderer = '';
  try {
    const canvas = document.createElement('canvas');
    const gl = (canvas.getContext('webgl') ?? canvas.getContext('experimental-webgl')) as WebGLRenderingContext | null;
    if (gl) {
      const ext = gl.getExtension('WEBGL_debug_renderer_info');
      renderer = String(ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER)) || '';
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    }
  } catch {
    renderer = '';
  }
  const software = !renderer || /llvmpipe|softpipe|swiftshader|basic render|software|swrast|lavapipe/i.test(renderer);
  graphics = { renderer, software };
  return graphics;
}

export function autoQuality(platform: string, software: boolean): Exclude<DrawQuality, 'auto' | 'custom'> {
  if (platform === 'linux') return software ? 'light' : 'balanced';
  return software ? 'balanced' : 'full';
}

export function drawParts(quality: string | undefined, customOff: string[] | undefined, platform: string): DrawPart[] {
  const q = (quality ?? 'auto') as DrawQuality;
  if (q === 'custom') return DRAW_PARTS.filter((p) => (customOff ?? []).includes(p));
  if (q === 'full' || q === 'balanced' || q === 'light') return PRESETS[q];
  if (!platform) return [];
  return PRESETS[autoQuality(platform, graphicsInfo().software)];
}

export function reportReady() {
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      api.displayReady().catch(() => {});
    })
  );
}

export interface SmoothnessResult {
  quality: Exclude<DrawQuality, 'auto' | 'custom'>;
  fps: number;
  slow: number;
}

function scrollerIn(root: ParentNode): HTMLElement | null {
  if (root instanceof HTMLElement && root.scrollHeight > root.clientHeight + 40 && /(auto|scroll)/.test(getComputedStyle(root).overflowY)) return root;
  let best: HTMLElement | null = null;
  for (const el of root.querySelectorAll<HTMLElement>('*')) {
    const s = getComputedStyle(el);
    if (!/(auto|scroll)/.test(s.overflowY) || el.scrollHeight <= el.clientHeight + 40) continue;
    if (!best || el.clientHeight * el.clientWidth > best.clientHeight * best.clientWidth) best = el;
  }
  return best;
}

export async function measure(ms: number, target: HTMLElement | null): Promise<{ fps: number; slow: number }> {
  const start = target?.scrollTop ?? 0;
  const range = target ? Math.max(0, target.scrollHeight - target.clientHeight) : 0;
  const frames: number[] = [];
  await new Promise<void>((done) => {
    let last = performance.now();
    const begin = last;
    const tick = (now: number) => {
      frames.push(now - last);
      last = now;
      if (target && range > 0) {
        const t = ((now - begin) / 1600) % 2;
        target.scrollTop = range * (t < 1 ? t : 2 - t);
      }
      if (now - begin < ms) requestAnimationFrame(tick);
      else done();
    };
    requestAnimationFrame(tick);
  });
  if (target) target.scrollTop = start;
  const used = frames.slice(2);
  if (!used.length) return { fps: 0, slow: 100 };
  const mean = used.reduce((a, b) => a + b, 0) / used.length;
  return { fps: Math.round(10000 / mean) / 10, slow: Math.round((1000 * used.filter((x) => x > 25).length) / used.length) / 10 };
}

export async function smoothnessTest(apply: (parts: DrawPart[]) => void, area: ParentNode, ms = 2200): Promise<SmoothnessResult[]> {
  const out: SmoothnessResult[] = [];
  const target = scrollerIn(area);
  for (const quality of ['full', 'balanced', 'light'] as const) {
    apply(PRESETS[quality]);
    await new Promise((r) => setTimeout(r, 350));
    const r = await measure(ms, target);
    out.push({ quality, ...r });
  }
  return out;
}

export function bestQuality(results: SmoothnessResult[]): Exclude<DrawQuality, 'auto' | 'custom'> {
  const refresh = Math.max(...results.map((r) => r.fps), 1);
  const good = results.find((r) => r.fps >= Math.min(55, refresh * 0.9) && r.slow <= 10);
  return good?.quality ?? 'light';
}
