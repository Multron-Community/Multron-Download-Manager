import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as release from '../src/lib/release.ts';

test('the next versions follow from the installed one', () => {
  assert.deepEqual(release.nextVersions('1.4.0'), { small: '1.4.1', big: '1.5.0' });
  assert.deepEqual(release.nextVersions('2.10.9'), { small: '2.10.10', big: '2.11.0' });
});

test('release notes become plain lines without markup', () => {
  const lines = release.noteLines('## New\r\n\r\n- **Faster** [torrents](https://example.com)\n* `code`\nplain <b>text</b>');
  assert.equal(lines[0].kind, 'title');
  assert.equal(lines[0].text, 'New');
  assert.ok(lines.filter((l) => l.kind === 'item').length === 2);
  assert.ok(!lines.some((l) => /\*\*|\]\(/.test(l.text)));
  assert.deepEqual(release.noteLines(''), []);
});

test('code, tables, rules and empty lines are left out', () => {
  const texts = (notes: string, most?: number) => release.noteLines(notes, most).map((l) => l.text);
  assert.deepEqual(texts('before\n```sh\nsudo rm\n```\nafter'), ['before', 'after']);
  assert.deepEqual(texts('| a | b |\n|---|---|\nafter'), ['after']);
  assert.deepEqual(texts('one\n---\n***\n\n   \ntwo'), ['one', 'two']);
  assert.deepEqual(texts('--'), ['--']);
  assert.deepEqual(texts('<br>\nx'), ['x']);
  assert.deepEqual(texts('a\nb\nc', 2), ['a', 'b']);
  assert.deepEqual(release.noteLines('1. first\n2) second').map((l) => l.kind), ['item', 'item']);
});
