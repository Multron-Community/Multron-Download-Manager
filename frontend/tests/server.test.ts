import { test } from 'node:test';
import assert from 'node:assert/strict';
import { countryName, pingTone, serverLine } from '../src/lib/server.ts';

test('country names follow the language', () => {
  assert.equal(countryName('DE', 'en'), 'Germany');
  assert.equal(countryName('DE', 'tr'), 'Almanya');
  assert.equal(countryName('DE', 'pt-br'), 'Alemanha');
  assert.equal(countryName('DE', 'zh-cn'), '德国');
  assert.equal(countryName('', 'en'), '');
  assert.equal(countryName(null, 'en'), '');
  assert.equal(countryName('1', 'en'), '1');
  assert.equal(countryName('DE', 'not a language'), 'DE');
});

test('the server line leaves out what is not known', () => {
  assert.equal(serverLine({ serverIp: '1.1.1.1', serverCountry: 'US', serverMs: 24 }, 'en'), 'United States · 1.1.1.1 · 24 ms');
  assert.equal(serverLine({ serverIp: '1.1.1.1', serverCountry: null, serverMs: null }, 'en'), '1.1.1.1');
  assert.equal(serverLine({}, 'en'), '');
});

test('slow answers are marked', () => {
  assert.deepEqual([1, 99, 100, 299, 300].map(pingTone), ['ok', 'ok', 'warn', 'warn', 'bad']);
});
