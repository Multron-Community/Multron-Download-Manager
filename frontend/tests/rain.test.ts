import { test } from 'node:test';
import assert from 'node:assert/strict';
import { dropAt, rain, setPace, type Drop } from '../src/lib/rain.ts';

const drop: Drop = { x: 5, from: 10, to: 60, seconds: 2, delay: -0.5, falls: 0.5, splash: true };
const at = (seconds: number, change: Partial<Drop> = {}) => dropAt({ ...drop, ...change }, (seconds - 0.5) * 1000);

test('a drop falls ever faster from the cloud to where it stops', () => {
  const heights = [0, 0.2, 0.4, 0.6, 0.8, 0.99].map((s) => at(s).y);
  assert.equal(heights[0], 10);
  const steps = heights.slice(1).map((y, i) => y - heights[i]);
  assert.ok(steps.every((step, i) => step > 0 && (i === 0 || i === steps.length - 1 || step > steps[i - 1])));
  assert.ok(heights.every((y) => y >= 10 && y <= 60));
});

test('it splashes once where it lands, and never while it falls', () => {
  assert.equal(at(0.5).splash, 0);
  assert.ok(at(1.05).splash > 0.5 && at(1.05).alpha === 0 && at(1.05).y === 60);
  assert.equal(at(1.6).splash, 0);
  assert.equal(at(1.05, { splash: false }).splash, 0);
});

test('every moment gives a value that can be drawn', () => {
  for (const falls of [0.5, 0.88, 1]) {
    for (let s = -5; s < 5; s += 0.037) {
      const now = at(s, { falls });
      assert.ok(Number.isFinite(now.y) && now.alpha >= 0 && now.alpha <= 1 && now.splash >= 0 && now.splash <= 1, JSON.stringify(now));
    }
  }
});

test('nothing is drawn while the window is hidden, and only the small rain while it is idle', () => {
  let frames: ((now: number) => void)[] = [];
  let clock = 0;
  const painted = { page: 0, bar: 0 };
  const canvas = (key: 'page' | 'bar') => {
    const pen = new Proxy({}, { get: (_, name) => () => name === 'clearRect' && painted[key]++, set: () => true });
    return { width: 0, height: 0, clientWidth: 50, clientHeight: 50, getContext: () => pen } as unknown as HTMLCanvasElement;
  };
  Object.assign(globalThis, {
    document: { documentElement: { classList: { contains: () => false } } },
    window: { devicePixelRatio: 1, setTimeout },
    requestAnimationFrame: (f: (now: number) => void) => frames.push(f),
    cancelAnimationFrame: () => (frames = [])
  });
  const play = (n: number) => {
    painted.page = painted.bar = 0;
    for (let i = 0; i < n; i++) {
      const due = frames;
      frames = [];
      clock += 1000 / 60;
      due.forEach((f) => f(clock));
    }
    return { ...painted };
  };
  setPace(false, true);
  const page = rain(canvas('page'), { drops: [drop], size: 4 });
  assert.equal(play(30).page, 1, 'rain that starts in an idle window stays empty');
  page.update({ drops: [{ ...drop, to: 90 }], size: 4 });
  assert.equal(play(30).page, 1, 'a change in an idle window is not drawn');
  setPace(false, false);
  rain(canvas('bar'), { drops: [drop], size: 1, whileIdle: true });
  assert.deepEqual(play(30), { page: 30, bar: 30 });
  setPace(false, true);
  assert.deepEqual(play(30), { page: 0, bar: 30 });
  setPace(true, true);
  assert.deepEqual(play(30), { page: 0, bar: 0 });
  assert.equal(frames.length, 0, 'the window still asks for pictures while it is hidden');
  setPace(false, false);
  assert.deepEqual(play(30), { page: 30, bar: 30 });
  page.destroy();
  setPace(true, false);
  setPace(false, false);
});

test('on weak graphics the small rain asks for a picture only a few times a second', () => {
  const waits: number[] = [];
  let calls: (() => void)[] = [];
  let frames: ((now: number) => void)[] = [];
  const pen = new Proxy({}, { get: () => () => {}, set: () => true });
  Object.assign(globalThis, {
    document: { documentElement: { classList: { contains: (name: string) => name === 'dq-still' } } },
    window: { devicePixelRatio: 1, setTimeout: (f: () => void, ms: number) => { waits.push(ms); return calls.push(f); } },
    requestAnimationFrame: (f: (now: number) => void) => frames.push(f)
  });
  setPace(false, false);
  rain({ width: 0, height: 0, clientWidth: 20, clientHeight: 20, getContext: () => pen } as unknown as HTMLCanvasElement, { drops: [drop], size: 1, whileIdle: true });
  for (let i = 1; i <= 10; i++) {
    calls.splice(0).forEach((f) => f());
    assert.equal(frames.length, 1);
    frames.splice(0).forEach((f) => f(i * 100));
  }
  assert.equal(waits.length, 11);
  assert.ok(waits.every((ms) => ms >= 60 && ms <= 120));
});
