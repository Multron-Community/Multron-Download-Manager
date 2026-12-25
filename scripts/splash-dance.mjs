import fs from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const target = path.join(root, 'frontend', 'public', 'splash.css');
const THIGH = 37;
const SHIN = 37;
const HIP = 77;
const BEAT = 0.475;
const STEP = 0.42;
const STRIDE = 18;
const WALK = 4;
const T = {
  arrive: WALK * STEP,
  up: WALK * STEP + 0.5,
  dance: WALK * STEP + 1.4
};
T.open = T.dance + 0.4;
const LOOP = 16 * BEAT;
const SOLO = 7 * BEAT;
const GLIDE = WALK * STEP;
const TURN = (LOOP - SOLO - 2 * GLIDE) / 3;
const BACK = SOLO + TURN;
const FORTH = BACK + GLIDE + TURN;
const RATE = 48;

const rad = (d) => (d * Math.PI) / 180;
const deg = (r) => (r * 180) / Math.PI;
const mix = (a, b, k) => a + (b - a) * k;
const ease = (k) => (k <= 0 ? 0 : k >= 1 ? 1 : k * k * (3 - 2 * k));

const REST = { px: 0, py: 2, lean: 0, head: 0, turn: 1, u1: -12, f1: -12, u2: 12, f2: 12, x1: 13, y1: 0, t1: 0, x2: -13, y2: 0, t2: 0 };
const flip = (p) => ({
  ...p,
  px: -p.px,
  lean: -p.lean,
  head: -p.head,
  u1: -p.u2,
  f1: -p.f2,
  u2: -p.u1,
  f2: -p.f1,
  x1: -p.x2,
  y1: p.y2,
  t1: p.t2,
  x2: -p.x1,
  y2: p.y1,
  t2: p.t1
});
const LURCH = { ...REST, px: 8, py: 7, lean: 11, head: 19, u1: -84, f1: 66, u2: 68, f2: -52, t2: 36, x2: -19, x1: 15 };
const CLAW = { ...REST, px: 7, py: 5, lean: 9, head: 10, u1: -122, f1: -38, u2: -158, f2: -30, t2: 30, x2: -18 };
const KICK = { ...REST, px: -6, py: 4, lean: -7, head: 5, u1: -28, f1: -30, u2: 82, f2: 30, x1: 38, y1: 27, t1: -24 };
const DIP = { ...REST, px: 0, py: 17, lean: 0, head: 0, u1: -58, f1: 46, u2: 58, f2: -46, x1: 21, x2: -21 };
const OPEN = { ...REST, px: 0, py: -3, u1: -148, f1: -12, u2: 148, f2: 12, x1: 17, x2: -17, t1: 22, t2: 22 };
const RAISE = { ...REST, px: -1, py: 1, lean: -3, head: 12, u1: -168, f1: -8, u2: 30, f2: -62, x1: 17, x2: -14, t2: 26 };
const LOWER = { ...REST, px: 0, py: 5, head: 8, u1: -34, f1: -6, u2: 34, f2: -40 };
const SWAY = { ...REST, px: 9, py: 6, lean: 7, head: -9, u1: -62, f1: -62, u2: -18, f2: -78, t2: 34, x2: -17 };
const SHRUG = { ...REST, py: 9, head: 12, u1: -38, f1: -96, u2: 38, f2: 96, x1: 17, x2: -17 };
const DANCE = [CLAW, flip(CLAW), LURCH, flip(LURCH), KICK, flip(KICK), DIP, OPEN];
const CROWD = [...DANCE, SWAY, flip(SWAY), SHRUG, DIP, flip(LURCH), LURCH, SHRUG, OPEN];
const WAKE = { ...REST, py: 3, lean: 5, head: 17, u1: -152, f1: -14, u2: 46, f2: -28, t2: 20 };
const STIFF = { ...REST, py: 4, lean: -4, head: -15, u1: -58, f1: 44, u2: 58, f2: -44 };
const SPIN = { ...REST, py: -4, u1: -16, f1: 58, u2: 16, f2: -58, x1: 5, x2: -5, t1: 24, t2: 24 };
const REACH = { ...REST, px: 9, py: 5, lean: 13, head: 17, u1: -112, f1: -46, u2: -146, f2: -40, x1: 21, x2: -13, t2: 32 };
const SAG = { ...REACH, px: 3, py: 12, lean: 6, head: -6, u1: -88, f1: -74, u2: -118, f2: -70, t2: 12 };
const SHAMBLE = [REACH, SAG, REACH, SAG, flip(REACH), flip(SAG), flip(REACH), flip(SAG)];
const DRAG = 11;

const nearest = (from, to) => from + ((((to - from + 180) % 360) + 360) % 360) - 180;
const between = (a, b, k) => Object.fromEntries(Object.keys(a).map((key) => [key, mix(a[key], key[0] === 'u' ? nearest(a[key], b[key]) : b[key], ease(k))]));

function heel(toe, pitch) {
  const s = Math.sin(rad(pitch));
  const c = Math.cos(rad(pitch));
  return { x: toe - 14 * c + 5 * s + 14, y: 14 * s + 5 * c - 5 };
}

function moonwalk(time) {
  const steps = time / STEP;
  const n = Math.min(Math.floor(steps), WALK - 1);
  const u = steps - n;
  const lift = ease(u / 0.22) * (1 - ease((u - 0.8) / 0.2)) * 44;
  const slide = mix(STRIDE, -STRIDE, u);
  const hold = heel(mix(-STRIDE, STRIDE, u), lift);
  const flat = { x: slide, y: 0, t: 0 };
  const toe = { x: hold.x, y: hold.y, t: lift };
  const [one, two] = n % 2 ? [toe, flat] : [flat, toe];
  const bob = Math.sin(u * Math.PI);
  return {
    px: 0, py: 4 + bob * 1.5, lean: 6 - bob * 2, head: 9 + bob * 5, turn: 0,
    u1: -128, f1: -72, u2: 16 + (n % 2 ? -1 : 1) * 7 * Math.cos(u * Math.PI), f2: -22,
    x1: one.x, y1: one.y, t1: one.t, x2: two.x, y2: two.y, t2: two.t
  };
}

function whirl(from, to, k) {
  return k < 0.5 ? between(from, SPIN, k * 2) : between(SPIN, to, k * 2 - 1);
}

function dance(time, first, moves = DANCE) {
  const beat = time / BEAT;
  const n = Math.min(Math.floor(beat), moves.length - 1);
  return between(n ? moves[n - 1] : first, moves[n], (beat - n) / 0.62);
}

function lead(time) {
  if (time < T.arrive) return moonwalk(time);
  if (time < T.up) return between(moonwalk(T.arrive), REST, (time - T.arrive) / 0.3);
  if (time < T.dance) return between(REST, RAISE, (time - T.up) / 0.24);
  if (time < T.open) return between(RAISE, OPEN, (time - T.dance) / 0.3);
  const t = time - T.open;
  if (t < SOLO) return dance(t, OPEN);
  if (t < BACK) return between(DANCE[6], moonwalk(0), (t - SOLO) / TURN);
  if (t < BACK + GLIDE) return moonwalk(t - BACK);
  if (t < FORTH) return whirl(moonwalk(GLIDE), moonwalk(0), (t - BACK - GLIDE) / TURN);
  if (t < FORTH + GLIDE) return moonwalk(t - FORTH);
  return whirl(moonwalk(GLIDE), OPEN, (t - FORTH - GLIDE) / TURN);
}

function place(time) {
  const far = WALK * STRIDE * 2;
  if (time < T.arrive) return ['face', mix(far, 0, time / T.arrive), 1];
  const t = time - T.open;
  if (t < BACK) return ['face', 0, 1];
  const away = Math.min(1, (t - BACK) / GLIDE) - Math.min(1, Math.max(0, (t - FORTH) / GLIDE));
  const turned = t > BACK + GLIDE + TURN / 2 && t < LOOP - TURN / 2;
  return ['face', -far * away, turned ? -1 : 1];
}

function crew(time) {
  if (time < T.dance) return between(WAKE, STIFF, (time - T.up - 0.55) / 0.3);
  if (time < T.open) return between(STIFF, OPEN, (time - T.dance) / 0.3);
  return dance(time - T.open, OPEN, CROWD);
}

function zombie(time) {
  const ready = SHAMBLE.at(-1);
  if (time < T.dance) return between(WAKE, STIFF, (time - T.up - 0.55) / 0.3);
  if (time < T.open) return between(STIFF, ready, (time - T.dance) / 0.3);
  return dance(time - T.open, ready, [...SHAMBLE, ...SHAMBLE]);
}

function shamble(time) {
  const half = SHAMBLE.length / 2;
  const beat = Math.max(0, time - T.open) / BEAT;
  const n = Math.floor(beat);
  const steps = (n % half) + ease((beat - n) / 0.62);
  const across = (Math.floor(n / half) % 2 ? half - steps : steps) - half / 2;
  return ['move', across * DRAG * ease((time - T.dance) / 0.3), rise(time)];
}

const RISE = 200;
function rise(time) {
  const from = T.up + 0.12;
  if (time < from) return RISE;
  const k = Math.min(1, (time - from) / 0.6);
  return RISE * (1 - k) ** 3 - Math.sin(k * Math.PI) * 9 * k;
}

function leg(hip, foot, bend) {
  const dx = foot.x - hip.x;
  const dy = foot.y - hip.y;
  const d = Math.min(Math.hypot(dx, dy), THIGH + SHIN - 0.05);
  const line = Math.atan2(-dx, dy);
  const knee = Math.acos((THIGH ** 2 + d ** 2 - SHIN ** 2) / (2 * THIGH * d));
  const thigh = deg(line - bend * knee);
  const shin = deg(line + bend * knee);
  return { thigh, shin: shin - thigh, whole: shin };
}

function joints(p) {
  const side = 1 - p.turn;
  const hips = mix(1, 6, p.turn);
  const pelvis = { x: p.px, y: -HIP + p.py };
  const one = leg({ x: pelvis.x + hips, y: pelvis.y }, { x: p.x1, y: -5 - p.y1 }, mix(1, 1, side));
  const two = leg({ x: pelvis.x - hips, y: pelvis.y }, { x: p.x2, y: -5 - p.y2 }, mix(-1, 1, side));
  const wide = mix(3, 13, p.turn);
  const toes = mix(-0.8, 1, side);
  return {
    p: ['move', pelvis.x, pelvis.y],
    t: ['turn', p.lean],
    b: ['wide', mix(0.7, 1, p.turn)],
    h: ['turn', p.head - p.lean / 2],
    a: ['at', wide, -43, p.u1],
    c: ['turn', p.f1],
    d: ['at', -wide, -43, p.u2],
    e: ['turn', p.f2],
    k: ['at', hips, 0, one.thigh],
    l: ['turn', one.shin],
    m: ['foot', p.t1 - one.whole, mix(0.8, 1, side)],
    n: ['at', -hips, 0, two.thigh],
    o: ['turn', two.shin],
    q: ['foot', p.t2 * Math.sign(toes || 1) - two.whole, toes]
  };
}

const num = (v) => String(Math.round(v * 10) / 10).replace('-0.', '-.').replace(/^0\./, '.').replace(/^-0$/, '0');
const css = ([kind, a, b, c]) =>
  ({
    move: () => `translate(${num(a)}px,${num(b)}px)`,
    face: () => `translate(${num(a)}px) scaleX(${b < 0 ? -1 : 1})`,
    turn: () => `rotate(${num(a)}deg)`,
    wide: () => `scaleX(${Math.round(a * 100) / 100})`,
    at: () => `translate(${num(a)}px,${num(b)}px) rotate(${num(c)}deg)`,
    foot: () => `rotate(${num(a)}deg) scaleX(${Math.round(b * 100) / 100})`
  })[kind]();

function thin(samples, slack) {
  const keep = new Set([0, samples.length - 1]);
  const work = [[0, samples.length - 1]];
  while (work.length) {
    const [from, to] = work.pop();
    let worst = 0;
    let at = -1;
    for (let i = from + 1; i < to; i++) {
      const k = (i - from) / (to - from);
      samples[i].forEach((v, j) => {
        const scale = Math.abs(samples[i][j]) <= 1.01 && Math.abs(samples[from][j]) <= 1.01 && Math.abs(samples[to][j]) <= 1.01 ? 20 : 1;
        const off = Math.abs(v - mix(samples[from][j], samples[to][j], k)) * scale;
        if (off > worst) [worst, at] = [off, i];
      });
    }
    if (worst > slack) {
      keep.add(at);
      work.push([from, at], [at, to]);
    }
  }
  return [...keep].sort((a, b) => a - b);
}

const moments = (from, length) => {
  const count = Math.round(length * RATE);
  return Array.from({ length: count + 1 }, (_, i) => from + Math.min((i / count) * length, length - 1e-6));
};
const PARTS = [['i', moments(0, T.open)], ['l', moments(T.open, LOOP)]];

function track(name, who, value, slack = 1.3) {
  const parts = PARTS.map(([tag, times]) => {
    const values = times.map(value);
    values.forEach((v, i) => {
      if (i && v[0] === 'at') v[3] = nearest(values[i - 1][3], v[3]);
    });
    const keep = thin(values.map((v) => v.slice(1)), slack);
    const body = keep.map((i) => `${Math.round((i / (values.length - 1)) * 10000) / 100}%{transform:${css(values[i])}}`).join('');
    return { tag, body, values };
  });
  const first = css(parts[0].values[0]);
  if (parts.every(({ values }) => values.every((v) => css(v) === first))) return `${who}{animation-name:none;transform:${first}}`;
  return [...parts.map(({ tag, body }) => `@keyframes ${name}-${tag}{${body}}`), `${who}{animation-name:${parts.map(({ tag }) => `${name}-${tag}`)}}`].join('\n');
}

function figure(prefix, pose, slack) {
  return Object.keys(joints(pose(0))).map((part) => track(`${prefix}-${part}`, `.splash.moves .${prefix} .j-${part}`, (t) => joints(pose(t))[part], slack));
}

for (const pose of [lead, crew, zombie]) {
  const [a, b] = [joints(pose(T.open)), joints(pose(T.open + LOOP - 1e-6))];
  for (const part of Object.keys(a)) a[part].slice(1).forEach((v, i) => {
    if (Math.abs((a[part][0] === 'at' && i === 2 ? nearest(b[part][3], v) : v) - b[part][i + 1]) > 1.5) throw new Error(`${pose.name}: ${part} jumps when the dance starts again (${v} and ${b[part][i + 1]})`);
  });
}

const still = joints(RAISE);
const quiet = joints(WAKE);
const seconds = (v) => `${Math.round(v * 1000) / 1000}s`;
const lines = [
  fs.readFileSync(path.join(root, 'scripts', 'splash-base.css'), 'utf8').trim().replaceAll('INTRO', seconds(T.open)).replaceAll('LOOP', seconds(LOOP)),
  ...Object.entries(still).map(([part, v]) => `.lead .j-${part}{transform:${css(v)}}`),
  ...Object.entries(quiet).map(([part, v]) => `.crew .j-${part}{transform:${css(v)}}`),
  track('lead-x', '.splash.moves .lead.spot', place, 0.6),
  track('crew-y', '.splash.moves .crew.spot', (t) => ['move', 0, rise(t)]),
  ...figure('lead', lead, 1.6),
  ...figure('crew', crew, 3),
  track('zombie-x', '.splash.moves .zombie.spot', shamble),
  ...figure('zombie', zombie, 3)
].filter(Boolean);
const text = lines.join('\n') + '\n';
if (process.argv.includes('--check')) {
  if (fs.readFileSync(target, 'utf8').replaceAll('\r\n', '\n') !== text) {
    console.error('frontend/public/splash.css is not what scripts/splash-dance.mjs makes. Run: node scripts/splash-dance.mjs');
    process.exit(1);
  }
  console.log('The loading screen matches its script');
} else {
  fs.writeFileSync(target, text);
  console.log(`splash.css: ${Math.round(text.length / 1024)} KB, the opening takes ${T.open.toFixed(2)} s, the dance ${LOOP.toFixed(2)} s`);
}
