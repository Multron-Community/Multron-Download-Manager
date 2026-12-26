import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ask, message, open, save } from '../src/lib/dialogs.ts';

type Call = { command: string; args: Record<string, any> };

function answering(answer: unknown): Call[] {
  const calls: Call[] = [];
  (globalThis as any).window = {
    __TAURI_INTERNALS__: {
      invoke: async (command: string, args: Call['args']) => {
        calls.push({ command, args });
        return answer;
      },
    },
  };
  return calls;
}

test('a chosen folder or file comes back as one path or as a list', async () => {
  const calls = answering(['/a', '/b']);
  assert.equal(await open({ directory: true }), '/a');
  assert.deepEqual(await open({ multiple: true }), ['/a', '/b']);
  assert.deepEqual(calls.map((c) => c.command), ['choose_paths', 'choose_paths']);
  answering(null);
  assert.equal(await open({}), null);
  assert.equal(await open({ multiple: true }), null);
  assert.equal(await save({ defaultPath: 'a.json' }), null);
});

test('a question is only confirmed by its own button', async () => {
  const calls = answering('Yes');
  assert.equal(await ask('Sure?'), true);
  assert.equal(calls[0].args.buttons, 'YesNo');
  assert.equal(await ask('Sure?', { okLabel: 'Delete' }), false);
  assert.deepEqual(calls[1].args.buttons, { OkCancelCustom: ['Delete', 'No'] });
  for (const other of ['No', 'Cancel', null]) {
    answering(other);
    assert.equal(await ask('Sure?'), false);
  }
  answering('Delete');
  assert.equal(await ask('Sure?', { okLabel: 'Delete', cancelLabel: 'Keep' }), true);
});

test('every kind of button reaches the app', async () => {
  const calls = answering('Ok');
  await message('a');
  await message('a', { okLabel: 'Fine' });
  await message('a', { buttons: { yes: 'Merge', no: 'Show', cancel: 'Close' } });
  await message('a', { buttons: { ok: 'Again', cancel: 'Close' } });
  await message('a', { buttons: 'OkCancel' });
  assert.deepEqual(calls.map((c) => c.args.buttons), [undefined, { OkCustom: 'Fine' }, { YesNoCancelCustom: ['Merge', 'Show', 'Close'] }, { OkCancelCustom: ['Again', 'Close'] }, 'OkCancel']);
});
