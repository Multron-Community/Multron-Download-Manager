import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  actionFor,
  assigned,
  between,
  GROUPS,
  layout,
  parts,
  pressed,
  restored,
  SHORTCUTS,
  stepped,
  usable,
  worksOnControls,
  worksWhileTyping,
  type KeyPress
} from '../src/lib/shortcuts.ts';

const press = (key: string, code: string, held = '', extra: Partial<KeyPress> = {}): KeyPress => ({
  key,
  code,
  ctrlKey: held.includes('c'),
  altKey: held.includes('a'),
  shiftKey: held.includes('s'),
  metaKey: held.includes('m'),
  ...extra
});

test('keys get the same name on every keyboard', () => {
  assert.equal(pressed(press('n', 'KeyN', 'c')), 'Ctrl+N');
  assert.equal(pressed(press('т', 'KeyN', 'c')), 'Ctrl+N');
  assert.equal(pressed(press('ν', 'KeyN', 'c')), 'Ctrl+N');
  assert.equal(pressed(press('ı', 'KeyI', 'c')), 'Ctrl+I');
  assert.equal(pressed(press('a', 'KeyQ', 'c')), 'Ctrl+A');
  assert.equal(pressed(press('P', 'KeyP', 'cs')), 'Ctrl+Shift+P');
  assert.equal(pressed(press('&', 'Digit1', 'c')), 'Ctrl+1');
  assert.equal(pressed(press('1', 'Numpad1', 'c')), 'Ctrl+1');
  assert.equal(pressed(press('End', 'Numpad1')), 'End');
  assert.equal(pressed(press(' ', 'Space')), 'Space');
  assert.equal(pressed(press('+', 'NumpadAdd', 'c')), 'Ctrl+Plus');
  assert.equal(pressed(press('ArrowUp', 'ArrowUp', 'cs')), 'Ctrl+Shift+ArrowUp');
  assert.equal(pressed(press('F2', 'F2')), 'F2');
});

test('half presses, special letters and the Windows key are not shortcuts', () => {
  for (const key of ['Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'CapsLock', 'Dead', 'Process', 'Unidentified']) {
    assert.equal(pressed(press(key, key, 'c')), '', key);
  }
  assert.equal(pressed(press('@', 'KeyQ', 'ca', { getModifierState: (k) => k === 'AltGraph' })), '');
  assert.equal(pressed(press('n', 'KeyN', 'c', { isComposing: true })), '');
  assert.equal(pressed(press('n', 'KeyN', 'm')), '');
  assert.equal(pressed(press('n', 'KeyN', 'm'), true), 'Ctrl+N');
});

test('every shortcut is named once and no two share their keys', () => {
  assert.equal(new Set(SHORTCUTS.map((s) => s.id)).size, SHORTCUTS.length);
  const keys = SHORTCUTS.flatMap((s) => [s.keys, s.also ?? '']).filter(Boolean);
  assert.equal(new Set(keys).size, keys.length);
  for (const k of keys) assert.ok(usable(k), k);
  for (const s of SHORTCUTS) {
    assert.ok(GROUPS.includes(s.group), s.id);
    assert.equal(actionFor(s.keys), s.keys ? s.id : null, s.id);
    if (s.also) assert.equal(actionFor(s.also), s.id);
  }
});

test('own keys replace the original ones', () => {
  const own = { new: 'Ctrl+B', palette: 'Ctrl+J' };
  assert.equal(actionFor('Ctrl+B', own), 'new');
  assert.equal(actionFor('Ctrl+N', own), null);
  assert.equal(actionFor('Ctrl+P', own), null);
  assert.equal(actionFor('Ctrl+J', own), 'palette');
  assert.equal(actionFor('Ctrl+N', { new: '' }), null);
  assert.equal(actionFor(''), null);
});

test('keys taken from another action leave it without any until they are free again', () => {
  const first = assigned('new', 'Ctrl+F', {});
  assert.deepEqual(first, { own: { new: 'Ctrl+F' }, lost: 'search' });
  assert.equal(actionFor('Ctrl+F', first.own), 'new');
  assert.equal(layout(first.own).get('search'), '');
  const back = restored('new', first.own);
  assert.deepEqual(back, { own: {}, lost: null });
  assert.equal(actionFor('Ctrl+F', back.own), 'search');
  assert.equal(actionFor('Ctrl+N', back.own), 'new');
  assert.deepEqual(restored('search', first.own), { own: { new: '' }, lost: 'new' });
  assert.deepEqual(restored('theme', { theme: 'F9' }), { own: {}, lost: null });
  const swapped = assigned('search', 'Ctrl+F', first.own);
  assert.deepEqual(swapped, { own: { new: '' }, lost: 'new' });
  assert.equal(actionFor('Ctrl+F', swapped.own), 'search');
  assert.deepEqual(assigned('new', 'Ctrl+N', swapped.own), { own: {}, lost: null });
  assert.deepEqual(assigned('theme', '', {}), { own: {}, lost: null });
});

test('damaged settings do not take a shortcut away', () => {
  const own = { new: 'Ctrl+B', search: 'Ctrl+B', quit: 'Escape', nobody: 'Ctrl+K', palette: 'x'.repeat(200) };
  assert.equal(actionFor('Ctrl+B', own), 'new');
  assert.equal(actionFor('Escape', own), null);
  assert.equal(actionFor('Ctrl+K', own), null);
  assert.equal(layout(own).size, SHORTCUTS.length);
});

test('switched off, only the keys of the lists stay', () => {
  assert.equal(actionFor('Ctrl+N', {}, false), null);
  assert.equal(actionFor('Delete', {}, false), 'remove');
  assert.equal(actionFor('Ctrl+A', {}, false), 'all');
  assert.equal(actionFor('Space', {}, false), 'toggle');
});

test('keys that the window or a text field needs cannot be chosen', () => {
  for (const k of ['', 'Escape', 'Tab', 'Shift+Tab', 'ArrowUp', 'Shift+ArrowDown', 'Home', 'Alt+F4', 'Ctrl+V', 'Ctrl+X', 'Ctrl+Plus', 'Ctrl+-', 'Ctrl+0', 'Shift+F10']) {
    assert.equal(usable(k), false, k);
  }
  for (const k of ['Enter', 'Space', 'Delete', 'F5', 'P', 'Shift+P', 'Alt+ArrowUp', 'Ctrl+Alt+Shift+Z']) assert.ok(usable(k), k);
});

test('typing is never disturbed', () => {
  for (const k of ['Space', 'Delete', 'Enter', 'P', 'Shift+P', 'Ctrl+A', 'Ctrl+C', 'Ctrl+Z', 'Ctrl+Shift+Z', 'Ctrl+ArrowUp', 'Ctrl+Enter', 'Ctrl+Backspace']) {
    assert.equal(worksWhileTyping(k), false, k);
  }
  for (const k of ['Ctrl+N', 'Ctrl+Shift+P', 'F1', 'F12', 'Shift+F3', 'Alt+1', 'Ctrl+,']) assert.ok(worksWhileTyping(k), k);
  for (const k of ['Enter', 'Space', 'ArrowDown', 'P']) assert.equal(worksOnControls(k), false, k);
  for (const k of ['Delete', 'F2', 'Ctrl+A']) assert.ok(worksOnControls(k), k);
});

test('keys are shown the way the keyboard names them', () => {
  assert.deepEqual(parts('Ctrl+Shift+ArrowUp'), ['Ctrl', 'Shift', '↑']);
  assert.deepEqual(parts('Ctrl+Plus'), ['Ctrl', '+']);
  assert.deepEqual(parts('Ctrl+Alt+K', true), ['⌘', '⌥', 'K']);
  assert.deepEqual(parts(''), []);
});

test('the arrow keys walk through the list and stop at its ends', () => {
  const ids = ['a', 'b', 'c'];
  assert.equal(stepped(ids, null, 'ArrowDown'), 'a');
  assert.equal(stepped(ids, 'gone', 'ArrowUp'), 'a');
  assert.equal(stepped(ids, 'a', 'ArrowDown'), 'b');
  assert.equal(stepped(ids, 'c', 'ArrowDown'), 'c');
  assert.equal(stepped(ids, 'a', 'ArrowUp'), 'a');
  assert.equal(stepped(ids, 'a', 'End'), 'c');
  assert.equal(stepped(ids, 'c', 'Home'), 'a');
  assert.equal(stepped([], 'a', 'End'), null);
  assert.deepEqual(between(ids, 'c', 'b'), ['b', 'c']);
  assert.deepEqual(between(ids, 'gone', 'b'), ['b']);
});
