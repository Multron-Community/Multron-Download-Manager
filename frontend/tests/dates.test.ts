import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { count, date, day, shortDate } from '../src/lib/dates.ts';

const at = new Date(2026, 11, 24, 18, 14, 59).getTime();
const languages = fs.readdirSync(new URL('../../lang/', import.meta.url)).filter((f) => f.endsWith('.ini')).map((f) => f.slice(0, -4));

test('dates are written the way the language of the app writes them', () => {
  assert.equal(date(at, 'en').replace(/\s/g, ' '), '12/24/2026, 6:14:59 PM');
  assert.equal(date(at, 'tr').replace(/\s/g, ' '), '24.12.2026 18:14:59');
  assert.equal(date(at, 'de').replace(/\s/g, ' '), '24.12.2026, 18:14:59');
  assert.equal(day(at, 'fr'), '24/12/2026');
  assert.match(day(at, 'zh-cn'), /^2026\/12\/24$/);
});

test('every language has dates and numbers with the digits the rest of the app uses', () => {
  assert.ok(languages.length >= 37);
  for (const lang of languages) {
    for (const text of [date(at, lang), day(at, lang), shortDate(at, lang, at), shortDate(at, lang, 0), count(1284, lang)]) {
      assert.match(text, /[0-9]/, `${lang}: ${text}`);
      assert.doesNotMatch(text, /[٠-٩۰-۹০-৯०-९๐-๙]/, `${lang}: ${text}`);
    }
    assert.match(date(at, lang), /14.59/, lang);
  }
});

test('the short form leaves the year out only for this year', () => {
  assert.equal(shortDate(at, 'en', at).replace(/\s/g, ' '), 'Dec 24, 6:14 PM');
  assert.equal(shortDate(at, 'en', new Date(2027, 0, 2).getTime()), 'Dec 24, 2026');
});

test('missing and impossible values and unknown languages do not break the page', () => {
  assert.equal(date(null), '—');
  assert.equal(date(0, 'de'), '—');
  assert.equal(shortDate(undefined, 'de'), '—');
  assert.equal(date(Number.NaN, 'de'), '—');
  assert.equal(date(9e18, 'de'), '—');
  assert.match(date(at, 'my own language'), /2026/);
  assert.match(count(1284, 'my own language'), /1,?284/);
});
