import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';

const source = fs.readFileSync(new URL('../src/lib/pictures.ts', import.meta.url), 'utf8').replace("import { api } from './api';", '').replace('export function', 'function');
const asked: string[] = [];
const dropped: string[] = [];
const api = {
  webPicture: async (url: string) => {
    asked.push(url);
    if (url.includes('bad')) throw new Error('refused');
    return new Uint8Array([1]);
  }
};
const URLs = { createObjectURL: () => `blob:${asked.length}`, revokeObjectURL: (u: string) => dropped.push(u) };
const picture = new Function('api', 'URL', `${stripTypeScriptTypes(source)}; return picture;`)(api, URLs) as (url: string) => Promise<string>;

test('pictures that are already on this computer are not asked for', async () => {
  for (const url of ['data:image/png;base64,AA', 'blob:x', '/logo.png']) assert.equal(await picture(url), url);
  assert.equal(asked.length, 0);
});

test('one picture is asked for once, a failed one can be tried again', async () => {
  const [a, b] = await Promise.all([picture('https://a.example/1.png'), picture('https://a.example/1.png')]);
  assert.equal(a, b);
  assert.equal(asked.length, 1);
  await assert.rejects(picture('https://bad.example/1.png'));
  await assert.rejects(picture('https://bad.example/1.png'));
  assert.equal(asked.length, 3);
});

test('old pictures are let go when there are many', async () => {
  for (let n = 0; n < 200; n++) await picture(`https://many.example/${n}.png`);
  await new Promise((r) => setTimeout(r, 10));
  assert.ok(dropped.length >= 40 && dropped.length <= 42, String(dropped.length));
});
