export type ShortcutGroup = 'General' | 'Go to' | 'Selected downloads';

export interface Shortcut {
  id: string;
  label: string;
  icon: string;
  group: ShortcutGroup;
  keys: string;
  also?: string;
}

export interface KeyPress {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  isComposing?: boolean;
  getModifierState?: (key: string) => boolean;
}

export type OwnKeys = Record<string, string>;

export const GROUPS: ShortcutGroup[] = ['General', 'Go to', 'Selected downloads'];

export const SHORTCUTS: Shortcut[] = [
  { id: 'new', label: 'New download', icon: 'plus', group: 'General', keys: 'Ctrl+N' },
  { id: 'torrentFile', label: 'Open .torrent file', icon: 'magnet', group: 'General', keys: 'Ctrl+O' },
  { id: 'pauseAll', label: 'Pause all', icon: 'pause', group: 'General', keys: 'Ctrl+Shift+P' },
  { id: 'resumeAll', label: 'Resume all', icon: 'play', group: 'General', keys: 'Ctrl+Shift+R' },
  { id: 'search', label: 'Search', icon: 'search', group: 'General', keys: 'Ctrl+F' },
  { id: 'palette', label: 'Command palette', icon: 'list', group: 'General', keys: 'Ctrl+K', also: 'Ctrl+P' },
  { id: 'keys', label: 'Keyboard shortcuts', icon: 'keyboard', group: 'General', keys: 'F1' },
  { id: 'turtle', label: 'Turn alternative speed limits on or off', icon: 'turtle', group: 'General', keys: 'Ctrl+Shift+L' },
  { id: 'theme', label: 'Switch between light and dark theme', icon: 'moon', group: 'General', keys: '' },
  { id: 'quit', label: 'Quit', icon: 'power', group: 'General', keys: '' },
  { id: 'downloads', label: 'Downloads', icon: 'down', group: 'Go to', keys: 'Ctrl+1' },
  { id: 'torrents', label: 'Torrents', icon: 'magnet', group: 'Go to', keys: 'Ctrl+2' },
  { id: 'torrentSearch', label: 'Torrent search', icon: 'search', group: 'Go to', keys: 'Ctrl+3' },
  { id: 'rss', label: 'RSS Feeds', icon: 'rss', group: 'Go to', keys: 'Ctrl+4' },
  { id: 'stats', label: 'Statistics', icon: 'gauge', group: 'Go to', keys: 'Ctrl+5' },
  { id: 'grabber', label: 'LinkGrabber', icon: 'link', group: 'Go to', keys: 'Ctrl+L' },
  { id: 'history', label: 'Download history', icon: 'timeMachine', group: 'Go to', keys: 'Ctrl+H' },
  { id: 'settings', label: 'Settings', icon: 'settings', group: 'Go to', keys: 'Ctrl+,' },
  { id: 'toggle', label: 'Pause or resume', icon: 'play', group: 'Selected downloads', keys: 'Space' },
  { id: 'open', label: 'Open', icon: 'file', group: 'Selected downloads', keys: 'Enter' },
  { id: 'folder', label: 'Show in folder', icon: 'folderOpen', group: 'Selected downloads', keys: 'Ctrl+Enter' },
  { id: 'rename', label: 'Rename…', icon: 'edit', group: 'Selected downloads', keys: 'F2' },
  { id: 'move', label: 'Move to…', icon: 'folder', group: 'Selected downloads', keys: 'Ctrl+M' },
  { id: 'copyLink', label: 'Copy link', icon: 'copy', group: 'Selected downloads', keys: 'Ctrl+C' },
  { id: 'remove', label: 'Remove', icon: 'trash', group: 'Selected downloads', keys: 'Delete' },
  { id: 'all', label: 'Select all', icon: 'check', group: 'Selected downloads', keys: 'Ctrl+A' },
  { id: 'up', label: 'Move up in the queue', icon: 'chevronUp', group: 'Selected downloads', keys: 'Ctrl+ArrowUp' },
  { id: 'down', label: 'Move down in the queue', icon: 'chevronDown', group: 'Selected downloads', keys: 'Ctrl+ArrowDown' },
  { id: 'top', label: 'Move to top', icon: 'chevronUp', group: 'Selected downloads', keys: 'Ctrl+Shift+ArrowUp' },
  { id: 'bottom', label: 'Move to bottom', icon: 'chevronDown', group: 'Selected downloads', keys: 'Ctrl+Shift+ArrowDown' }
];

const ALWAYS = ['toggle', 'remove', 'all'];
const RENAMED: Record<string, string> = { ' ': 'Space', Spacebar: 'Space', '+': 'Plus', Del: 'Delete', Up: 'ArrowUp', Down: 'ArrowDown' };
const NOT_A_KEY = /^(Control|Shift|Alt|Meta|OS|Fn|FnLock|AltGraph|CapsLock|NumLock|ScrollLock|Dead|Process|Unidentified|Compose|Hyper|Super)$/;

function nameOf(e: KeyPress): string {
  const digit = /^(?:Digit|Numpad)(\d)$/.exec(e.code);
  if (digit && (e.code[0] === 'D' || /^\d$/.test(e.key))) return digit[1];
  if (RENAMED[e.key]) return RENAMED[e.key];
  if (e.key.length !== 1) return NOT_A_KEY.test(e.key) ? '' : e.key;
  const letter = /^Key([A-Z])$/.exec(e.code);
  return letter && e.key.charCodeAt(0) > 126 ? letter[1] : e.key.toUpperCase();
}

export function pressed(e: KeyPress, mac = false): string {
  if (e.isComposing || (e.metaKey && !mac) || e.getModifierState?.('AltGraph')) return '';
  const key = nameOf(e);
  if (!key) return '';
  return [(e.ctrlKey || e.metaKey) && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', key].filter(Boolean).join('+');
}

export function layout(own: OwnKeys = {}): Map<string, string> {
  const taken = new Set<string>();
  const result = new Map<string, string>();
  const claim = (id: string, keys: string) => {
    const free = keys && !taken.has(keys) ? keys : '';
    if (free) taken.add(free);
    result.set(id, free);
  };
  for (const s of SHORTCUTS) if (own[s.id] !== undefined) claim(s.id, usable(own[s.id]) ? own[s.id] : '');
  for (const s of SHORTCUTS) if (own[s.id] === undefined) claim(s.id, s.keys);
  return result;
}

export function actionFor(keys: string, own: OwnKeys = {}, enabled = true): string | null {
  if (!keys) return null;
  const now = layout(own);
  const id =
    SHORTCUTS.find((s) => now.get(s.id) === keys)?.id ?? SHORTCUTS.find((s) => s.also === keys && own[s.id] === undefined)?.id ?? null;
  return id && (enabled || ALWAYS.includes(id)) ? id : null;
}

export function usable(keys: string): boolean {
  if (!keys || keys.length > 40) return false;
  if (/(^|\+)(Escape|Tab|ContextMenu|PrintScreen|Pause)$/.test(keys)) return false;
  if (/^(Shift\+)?(Arrow\w+|Home|End|PageUp|PageDown)$/.test(keys)) return false;
  return !/^(Shift\+Enter|Shift\+F10|Alt\+F4|Alt\+Space|Ctrl\+(Shift\+)?V|Ctrl\+X|Ctrl\+(Shift\+)?(Plus|=|-|_|0))$/.test(keys);
}

export function worksWhileTyping(keys: string): boolean {
  if (!/^(Ctrl\+|Alt\+|(Shift\+)?F\d)/.test(keys)) return false;
  return !/^Ctrl\+(Shift\+)?([ACXZY]|Backspace|Delete|Insert|Arrow\w+|Home|End|Enter)$/.test(keys);
}

export function worksOnControls(keys: string): boolean {
  return !/^(Shift\+)?(Enter|Space|Arrow\w+|Home|End|PageUp|PageDown|.)$/.test(keys);
}

export function assigned(id: string, keys: string, own: OwnKeys = {}): { own: OwnKeys; lost: string | null } {
  const before = layout(own);
  const lost = keys ? (SHORTCUTS.find((s) => s.id !== id && before.get(s.id) === keys)?.id ?? null) : null;
  const next = { ...own };
  if (lost && next[lost] !== undefined) next[lost] = '';
  next[id] = keys;
  if (SHORTCUTS.find((s) => s.id === id)?.keys === keys) delete next[id];
  return { own: next, lost };
}

export function restored(id: string, own: OwnKeys = {}): { own: OwnKeys; lost: string | null } {
  return assigned(id, SHORTCUTS.find((s) => s.id === id)?.keys ?? '', own);
}

const SIGNS: Record<string, string> = { ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Plus: '+' };

export function parts(keys: string, mac = false): string[] {
  if (!keys) return [];
  return keys.split('+').map((k) => (mac && k === 'Ctrl' ? '⌘' : mac && k === 'Alt' ? '⌥' : (SIGNS[k] ?? k)));
}

export function stepped(ids: string[], current: string | null, key: string): string | null {
  if (!ids.length) return null;
  const at = current === null ? -1 : ids.indexOf(current);
  if (key === 'Home') return ids[0];
  if (key === 'End') return ids[ids.length - 1];
  if (at < 0) return ids[0];
  return ids[Math.max(0, Math.min(ids.length - 1, at + (key === 'ArrowDown' ? 1 : -1)))];
}

export function between(ids: string[], a: string, b: string): string[] {
  const i = ids.indexOf(a);
  const j = ids.indexOf(b);
  return i < 0 || j < 0 ? [b] : ids.slice(Math.min(i, j), Math.max(i, j) + 1);
}
