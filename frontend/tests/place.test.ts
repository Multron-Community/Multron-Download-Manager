import { test } from 'node:test';
import assert from 'node:assert/strict';
import { placed } from '../src/lib/place.ts';

test('a menu opens at the mouse when there is room', () => {
  assert.deepEqual(placed({ x: 300, y: 200 }, 240, 400, 1180, 760), { x: 300, y: 200 });
});

test('a menu stays inside the window at every edge, size and height', () => {
  for (const [across, down] of [[1180, 760], [900, 600], [640, 480], [3840, 2160]]) {
    for (const [width, height] of [[240, 90], [380, 470], [240, 744], [380, down - 16]]) {
      for (let x = 0; x <= across; x += 37) {
        for (let y = 0; y <= down; y += 31) {
          const at = placed({ x, y }, width, height, across, down);
          assert.ok(at.x >= 4 && at.y >= 4, `${at.x}, ${at.y}`);
          if (width + 12 <= across) assert.ok(at.x + width <= across - 8);
          if (height + 12 <= down) assert.ok(at.y + height <= down - 8);
        }
      }
    }
  }
});
