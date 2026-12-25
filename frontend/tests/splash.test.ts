import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';

const source = fs.readFileSync(new URL('../public/splash.js', import.meta.url), 'utf8');
const store: Record<string, string> = {};

function start(theme: string, motion = 'on', reduced = false, leaves = '') {
  store['mdm-splash'] = JSON.stringify({ theme, motion });
  let html = '';
  const scene: any = element(null);
  const host: any = element(scene);
  scene.insertAdjacentHTML = (_: string, more: string) => (html += more);
  Object.defineProperty(host, 'innerHTML', { set: (v) => (html = v) });
  const splash: any = element(host);
  const waiting: { run: () => void; after: number }[] = [];
  vm.runInNewContext(source, {
    window: {},
    document: { documentElement: element(null), getElementById: () => splash, createElement: () => element(null) },
    location: { hash: '' },
    localStorage: { getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => (store[k] = v) },
    matchMedia: () => ({ matches: reduced }),
    performance,
    setTimeout: (run: () => void, after: number) => waiting.push({ run, after })
  });
  const early = html;
  scene.closest = () => (leaves === 'gone' ? splash : null);
  scene.isConnected = leaves !== 'removed';
  waiting.forEach((w) => w.run());
  return { html, early, waits: waiting.map((w) => w.after), name: splash.className as string };
}

function element(host: unknown) {
  return { classList: { add() {}, contains: () => false }, dataset: {}, style: { setProperty() {} }, append() {}, querySelector: () => host, querySelectorAll: () => [], remove() {} };
}

const count = (html: string, name: string) => (html.match(new RegExp(`class="${name}`, 'g')) ?? []).length;
const sound = (html: string) => assert.doesNotMatch(html, /NaN|undefined|Infinity|\de-\d/);

test('every start draws another graveyard and no stone comes back too early', () => {
  const seen: string[][] = [];
  for (let n = 0; n < 200; n++) {
    const { html, name } = start('dark');
    sound(html);
    assert.equal(name, 'splash moves');
    assert.equal(count(html, 'grave"'), 24);
    assert.equal(count(html, 'float moon'), 1);
    assert.equal(count(html, 'man'), 0);
    const now: string[] = JSON.parse(store['mdm-graves']).slice(0, 5);
    for (const earlier of seen.slice(-4)) assert.ok(!earlier.some((w) => now.includes(w)));
    seen.push(now);
  }
  assert.ok(new Set(seen.map((s) => [...s].sort().join())).size > 150);
});

test('the light theme draws a lonely sea with nobody dancing', () => {
  for (let n = 0; n < 200; n++) {
    const { html, name } = start('light');
    sound(html);
    assert.equal(name, 'splash light moves');
    assert.equal(count(html, 'wave'), 6);
    assert.equal(count(html, 'float sun'), 1);
    assert.equal(count(html, 'float man'), 1);
    assert.equal(count(html, 'grave"') + count(html, 'spot') + count(html, 'j '), 0);
  }
});

test('damaged notes about earlier stones do not stop the start', () => {
  for (const bad of ['5', '"x"', '{}', 'nonsense', '[1,2]', JSON.stringify(Array(500).fill('BRB'))]) {
    store['mdm-graves'] = bad;
    assert.equal(count(start('dark').html, 'grave"'), 24);
  }
});

test('the graveyard is there at once, the dancers come only when loading takes longer than 5 seconds', () => {
  const dancers = (html: string) => count(html, 'spot');
  const { html, early, waits } = start('dark');
  assert.deepEqual(waits, [5000]);
  assert.equal(count(early, 'grave"'), 24);
  assert.equal(dancers(early), 0);
  assert.equal(dancers(html), 5);
  assert.ok(html.startsWith(early));
  for (const leaves of ['gone', 'removed']) assert.equal(dancers(start('dark', 'on', false, leaves).html), 0);
  for (const [theme, motion] of [['light', 'on'], ['light', 'off'], ['dark', 'off']]) assert.deepEqual(start(theme, motion).waits, []);
});

test('without animations only the progress bar is shown', () => {
  for (const theme of ['dark', 'light']) {
    assert.equal(start(theme, 'off').html, '');
    assert.equal(start(theme, '', true).html, '');
    assert.notEqual(start(theme, '', false).html, '');
    assert.notEqual(start(theme, 'on', true).html, '');
  }
});

const styles = fs.readFileSync(new URL('../public/splash.css', import.meta.url), 'utf8');

test('the graves stand still', () => {
  const { html } = start('dark');
  const graves = html.match(/<div class="grave".*?<\/div>/g) ?? [];
  assert.equal(graves.length, 24);
  for (const grave of graves) assert.doesNotMatch(grave, /class="j/);
  assert.doesNotMatch(styles, /\.splash\.moves \.(layer|rock|grave|fog)/);
});

test('the dancer always glides backwards and never walks', () => {
  const moves = styles.match(/@keyframes lead-x-l\{(.*?\})\}/)?.[1] ?? '';
  const stops = [...moves.matchAll(/([\d.]+)%\{transform:translate\((-?[\d.]+)px\) scaleX\((-?1)\)\}/g)].map((m) => m.slice(1).map(Number));
  assert.ok(stops.length >= 6, moves);
  let [left, right] = [0, 0];
  stops.slice(1).forEach(([, x, facing], i) => {
    const step = x - stops[i][1];
    if (Math.abs(step) < 1) return;
    assert.equal(facing, -Math.sign(step), `at ${stops[i][0]}% he moves ${step} while facing ${facing}`);
    if (step < 0) left -= step;
    else right += step;
  });
  assert.ok(left > 100 && Math.abs(left - right) < 2);
});

test('one zombie shuffles to the right and back to the left', () => {
  const { html } = start('dark');
  assert.equal(count(html, 'spot crew zombie"'), 1);
  const moves = styles.match(/@keyframes zombie-x-l\{(.*?\})\}/)?.[1] ?? '';
  const across = [...moves.matchAll(/translate\((-?[\d.]+)px,0px\)/g)].map((m) => Number(m[1]));
  assert.ok(Math.max(...across) > 15 && Math.min(...across) < -15, moves);
  assert.equal(across[0], across.at(-1));
});
