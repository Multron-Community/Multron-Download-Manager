import test from 'node:test';
import assert from 'node:assert/strict';

let opened = 0;
let closed = 0;
let tones = 0;

class FakeSpeaker {
  state = 'running';
  currentTime = 0;
  destination = {};
  constructor() {
    opened += 1;
  }
  createOscillator() {
    tones += 1;
    return { type: '', frequency: { value: 0 }, connect: (x: unknown) => x, start() {}, stop() {} };
  }
  createGain() {
    return { gain: { setValueAtTime() {}, exponentialRampToValueAtTime() {} }, connect: (x: unknown) => x };
  }
  async close() {
    closed += 1;
  }
}

test('five hundred finished files make one sound with one speaker', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  (globalThis as Record<string, unknown>).AudioContext = FakeSpeaker;
  const { play, PAUSE_MS } = await import('../src/lib/sounds.ts');
  const start = 1_000_000;
  const heard = Array.from({ length: 500 }, (_, i) => play('done', start + i)).filter(Boolean).length;
  assert.deepEqual([heard, opened, tones], [1, 1, 3]);
  assert.equal(play('alarm', start + 1), true);
  assert.equal(play('done', start + PAUSE_MS), true);
  assert.deepEqual([opened, closed], [1, 0]);
  t.mock.timers.tick(10_000);
  assert.equal(closed, 1);
  assert.equal(play('failed', start + 20_000), true);
  assert.equal(opened, 2);
  t.mock.timers.tick(10_000);
});

test('a computer without sound breaks nothing', async () => {
  (globalThis as Record<string, unknown>).AudioContext = class {
    constructor() {
      throw new Error('no sound');
    }
  };
  const { play } = await import('../src/lib/sounds.ts');
  assert.equal(play('captcha', 9_000_000), false);
});
