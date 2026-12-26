import { invoke } from '@tauri-apps/api/core';
import type {
  ConfirmDialogOptions,
  MessageDialogOptions,
  MessageDialogResult,
  OpenDialogOptions,
  OpenDialogReturn,
  SaveDialogOptions,
} from '@tauri-apps/plugin-dialog';

type Buttons = string | { OkCustom: string } | { OkCancelCustom: [string, string] } | { YesNoCancelCustom: [string, string, string] };

function named(buttons: MessageDialogOptions['buttons']): Buttons | undefined {
  if (!buttons || typeof buttons === 'string') return buttons;
  const { ok = '', yes, no = '', cancel }: Partial<Record<'ok' | 'yes' | 'no' | 'cancel', string>> = buttons;
  if (yes !== undefined) return { YesNoCancelCustom: [yes, no, cancel ?? ''] };
  return cancel !== undefined ? { OkCancelCustom: [ok, cancel] } : { OkCustom: ok };
}

export async function open<T extends OpenDialogOptions>(options: T): Promise<OpenDialogReturn<T>> {
  const chosen = await invoke<string[] | null>('choose_paths', { options });
  return ((options.multiple ? chosen : chosen?.[0]) ?? null) as OpenDialogReturn<T>;
}

export function save(options: SaveDialogOptions): Promise<string | null> {
  return invoke<string | null>('choose_save_path', { options });
}

export function message(text: string, options: MessageDialogOptions = {}): Promise<MessageDialogResult> {
  return invoke<MessageDialogResult>('show_message', {
    message: text,
    title: options.title,
    kind: options.kind,
    buttons: named(options.buttons ?? (options.okLabel ? { ok: options.okLabel } : undefined)),
  });
}

export async function ask(text: string, options: ConfirmDialogOptions = {}): Promise<boolean> {
  const { okLabel, cancelLabel, title, kind } = options;
  const own = okLabel || cancelLabel;
  const yes = okLabel ?? 'Yes';
  return (await message(text, { title, kind, buttons: own ? { ok: yes, cancel: cancelLabel ?? 'No' } : 'YesNo' })) === yes;
}
