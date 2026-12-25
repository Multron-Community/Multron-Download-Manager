import assert from 'node:assert/strict';
import { test } from 'node:test';
import { answered, asked, isOver, linkReady, QUIET_FOR, refused } from '../src/lib/new-links.ts';

const none = { waiting: [], quietUntil: 0 };

test('failed downloads wait in line for a new link, each once', () => {
  let now = asked(none, 'a', false, 1000);
  now = asked(now, 'b', false, 1001);
  now = asked(now, 'a', false, 1002);
  assert.deepEqual(now.waiting, ['a', 'b']);
  assert.deepEqual(answered(now, 'a').waiting, ['b']);
  assert.deepEqual(answered(now, 'c').waiting, ['a', 'b']);
});

test('the one the user picked comes first', () => {
  const now = asked({ waiting: ['a', 'b'], quietUntil: 0 }, 'b', true, 1000);
  assert.deepEqual(now.waiting, ['b', 'a']);
});

test('after closing it, nothing opens by itself for a minute', () => {
  const now = refused(1000);
  assert.deepEqual(now, { waiting: [], quietUntil: 1000 + QUIET_FOR });
  assert.deepEqual(asked(now, 'a', false, 999 + QUIET_FOR).waiting, []);
  assert.deepEqual(asked(now, 'a', false, 1000 + QUIET_FOR).waiting, ['a']);
  assert.deepEqual(asked(now, 'a', true, 1001).waiting, ['a']);
});

test('only whole web links are taken', () => {
  for (const good of ['https://a.example/f.zip?x=1', ' http://10.0.0.2:8080/f ', 'HTTPS://A.example']) assert.equal(linkReady(good), true, good);
  for (const bad of ['', 'a.example/f.zip', 'ftp://a.example/f', 'https://', 'https:///f', 'https://a.example/a b', 'magnet:?xt=1']) assert.equal(linkReady(bad), false, bad);
});

test('the window closes when the download goes on or is gone', () => {
  const then = { url: 'https://a.example/1', status: 'failed' };
  assert.equal(isOver(then, then), false);
  assert.equal(isOver(then, undefined), true);
  assert.equal(isOver(then, { ...then, status: 'queued' }), true);
  assert.equal(isOver(then, { ...then, status: 'active' }), true);
  assert.equal(isOver(then, { ...then, status: 'paused' }), false);
  assert.equal(isOver(then, { ...then, url: 'https://a.example/2' }), true);
  const running = { ...then, status: 'active' };
  assert.equal(isOver(running, running), false);
  assert.equal(isOver(running, { ...running, status: 'completed' }), true);
});
