export interface Drop {
  x: number;
  from: number;
  to: number;
  seconds: number;
  delay: number;
  falls: number;
  splash: boolean;
}

export interface Rain {
  drops: Drop[];
  size: number;
  left?: number;
  top?: number;
  whileIdle?: boolean;
}

export interface DropState {
  y: number;
  alpha: number;
  splash: number;
}

const SPLASH_LASTS = 0.16;
const STILL_CHECK_MS = 1000;
const FRAME_MS = 15;
const CALM_FRAME_MS = 70;

const pace = { hidden: false, idle: false };
const waiting = new Set<() => void>();

export function setPace(hidden: boolean, idle: boolean) {
  pace.hidden = hidden;
  pace.idle = idle;
  const starts = [...waiting];
  waiting.clear();
  for (const start of starts) start();
}

export function pausedNow(whileIdle: boolean) {
  return pace.hidden || (pace.idle && !whileIdle);
}

export function dropAt(drop: Drop, now: number): DropState {
  const turn = (((now / 1000 - drop.delay) / drop.seconds) % 1 + 1) % 1;
  if (turn >= drop.falls) {
    const lasts = Math.min(SPLASH_LASTS, 1 - drop.falls);
    return { y: drop.to, alpha: 0, splash: drop.splash ? Math.max(0, 1 - (turn - drop.falls) / lasts) * 0.9 : 0 };
  }
  const part = turn / drop.falls;
  return { y: drop.from + (drop.to - drop.from) * part ** 1.8, alpha: Math.min(1, part / 0.2, (1 - part) / 0.06), splash: 0 };
}

function drawDrop(ctx: CanvasRenderingContext2D, x: number, y: number, size: number) {
  if (size <= 1) {
    ctx.fillRect(x, y, size, 3.5);
    return;
  }
  const r = size / 2;
  ctx.beginPath();
  ctx.moveTo(x, y);
  ctx.bezierCurveTo(x - r * 0.8, y + r * 1.3, x - r, y + r * 1.75, x - r, y + r * 2.3);
  ctx.arc(x, y + r * 2.3, r, Math.PI, 0, true);
  ctx.bezierCurveTo(x + r, y + r * 1.75, x + r * 0.8, y + r * 1.3, x, y);
  ctx.fill();
}

function drawSplash(ctx: CanvasRenderingContext2D, x: number, y: number, size: number) {
  if (size <= 1) {
    ctx.fillRect(x - 1, y + 2.5, 3, 1);
    return;
  }
  ctx.beginPath();
  for (const [dx, dy, tx, ty] of [[-2, 0, -5, -3.2], [0, -1, 0, -5], [2, 0, 5, -3.2]]) {
    ctx.moveTo(x + dx, y + size * 1.4 + dy);
    ctx.lineTo(x + tx, y + size * 1.4 + ty);
  }
  ctx.stroke();
}

export function rain(canvas: HTMLCanvasElement, options: Rain) {
  let current = options;
  let frame = 0;
  let timer = 0;
  let last = 0;
  let stale = true;
  const ctx = canvas.getContext('2d');

  const draw = (now: number) => {
    if (!ctx) return;
    if (pausedNow(!!current.whileIdle) && !stale) {
      waiting.add(next);
      return;
    }
    if (now - last < FRAME_MS && !stale) {
      next();
      return;
    }
    last = now;
    stale = false;
    const still = document.documentElement.classList.contains('motion-off');
    const scale = window.devicePixelRatio || 1;
    const width = Math.round(canvas.clientWidth * scale);
    const height = Math.round(canvas.clientHeight * scale);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, canvas.clientWidth, canvas.clientHeight);
    if (still) {
      timer = window.setTimeout(next, STILL_CHECK_MS);
      return;
    }
    ctx.translate(-(current.left ?? 0), -(current.top ?? 0));
    ctx.fillStyle = ctx.strokeStyle = 'currentcolor';
    ctx.lineWidth = 1.3;
    ctx.lineCap = 'round';
    for (const drop of current.drops) {
      const at = dropAt(drop, now);
      ctx.globalAlpha = Math.max(at.alpha, at.splash);
      if (at.alpha > 0) drawDrop(ctx, drop.x, at.y, current.size);
      else if (at.splash > 0) drawSplash(ctx, drop.x, at.y, current.size);
    }
    ctx.globalAlpha = 1;
    next();
  };
  const next = () => {
    if (document.documentElement.classList.contains('dq-still')) timer = window.setTimeout(() => (frame = requestAnimationFrame(draw)), CALM_FRAME_MS);
    else frame = requestAnimationFrame(draw);
  };
  next();

  return {
    update(options: Rain) {
      current = options;
      stale = true;
      if (waiting.delete(next)) next();
    },
    destroy() {
      waiting.delete(next);
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    }
  };
}
