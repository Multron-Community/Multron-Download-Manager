import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { tagHue, tagStyle } from '../src/lib/tags.ts';

type RGB = number[];
const channel = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const light = ([r, g, b]: RGB) => 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
const hex = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
const hsl = (h: number, s: number, l: number) => [0, 8, 4].map((n) => {
  const k = (n + h / 30) % 12;
  return l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1));
});

const css = fs.readFileSync(new URL('../src/styles/controls.css', import.meta.url), 'utf8');
const theme = fs.readFileSync(new URL('../src/lib/theme.ts', import.meta.url), 'utf8');
const grounds = (name: string) => {
  const part = theme.slice(theme.indexOf(`  ${name}: {`));
  return ['bg', 'panel', 'raised', 'menu'].map((key) => hex(part.match(new RegExp(`\\b${key}: '(#[0-9a-f]{6})'`))![1]));
};

test('every tag colour can be read in both themes', () => {
  const names = Array.from({ length: 4000 }, (_, i) => `tag ${i}`);
  assert.equal(new Set(names.map(tagHue)).size, 360);
  const dark = Number(tagStyle('linux').match(/--tag-light, (\d+)%/)![1]) / 100;
  const pale = Number(css.match(/data-theme='light'\] \{\s*--tag-light: (\d+)%/)![1]) / 100;
  for (const [name, level] of [['dark', dark], ['light', pale]] as const) {
    for (const ground of grounds(name)) {
      for (let hue = 0; hue < 360; hue++) {
        const tint = hsl(hue, 0.7, 0.5);
        const behind = ground.map((v, i) => v * 0.84 + tint[i] * 0.16);
        const [a, b] = [light(hsl(hue, 0.8, level)), light(behind)].sort((x, y) => y - x);
        assert.ok((a + 0.05) / (b + 0.05) >= 4.5, `${name}, hue ${hue}: ${((a + 0.05) / (b + 0.05)).toFixed(2)}`);
      }
    }
  }
});
