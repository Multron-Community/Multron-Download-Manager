import { listen } from '@tauri-apps/api/event';
import { api } from './api';
import { t } from './i18n.svelte';
import { resolveTheme, type ThemePref } from './theme';
import type { Settings } from '../types';

declare global {
  interface Window {
    multronScene?: (host: HTMLElement, light: boolean) => void;
  }
}

const KEY = 'mdm-splash';
const PROGRESS = { interface: 0.3, list: 0.6, window: 0.85 };
type Main = keyof typeof PROGRESS;

const screen = () => document.getElementById('splash');
const line = (name: string) => screen()?.querySelector<HTMLElement>(`[data-step="${name}"]`) ?? null;

function progress(part: number) {
  const bar = screen()?.querySelector<HTMLElement>('.bar i');
  if (bar) bar.style.transform = `scaleX(${part})`;
}

export function splashDone(name: Main, detail = '') {
  const row = line(name);
  if (row) {
    row.className = 'done';
    if (detail) row.append(` ${detail}`);
    const next = row.nextElementSibling;
    if (next && !next.className && !(next as HTMLElement).hidden) next.className = 'now';
  }
  progress(PROGRESS[name]);
}

function background(running: string[]) {
  for (const name of ['updates', 'torrents']) {
    const row = line(name);
    if (!row) continue;
    if (running.includes(name)) {
      row.hidden = false;
      row.className = 'now';
    } else if (!row.hidden) row.className = 'done';
  }
}

export function watchStart() {
  if (!screen()) return;
  listen<string[]>('app://starting', (e) => background(e.payload)).catch(() => {});
  api.startingSteps().then(background).catch(() => {});
}

export function rememberSplash(s: Settings) {
  const texts = {
    interface: t('Loading the interface…'),
    list: t('Loading your downloads…'),
    window: t('Preparing the window…'),
    updates: t('Checking for updates…'),
    torrents: t('Starting the torrent engine…')
  };
  try {
    localStorage.setItem(KEY, JSON.stringify({ theme: resolveTheme(s.theme as ThemePref), motion: s.motion === 'system' ? '' : s.motion, texts }));
  } catch {
    return;
  }
}

const styles = () => document.querySelector<HTMLLinkElement>('link[href$="splash.css"]');

const moved = (motion: Animation) => (motion.effect as KeyframeEffect).target;

function dropStyles() {
  if (!document.querySelector('.splash')) styles()?.remove();
}

export function scenery(host: HTMLElement, light: boolean) {
  const start = screen();
  const stage = start?.classList.contains('gone') ? null : start?.querySelector('.stage');
  const draw = () => {
    if (!start || !stage) {
      window.multronScene?.(host, light);
      return;
    }
    const played = new Map<Element | null, number>();
    for (const motion of stage.getAnimations({ subtree: true })) played.set(moved(motion), Math.max(Number(motion.currentTime), played.get(moved(motion)) ?? 0));
    host.append(stage);
    for (const motion of stage.getAnimations({ subtree: true })) motion.currentTime = played.get(moved(motion)) ?? 0;
  };
  let retry = 0;
  const load = () => {
    const link = document.createElement('link');
    link.rel = 'stylesheet';
    link.href = '/splash.css';
    link.onload = draw;
    link.onerror = () => {
      link.remove();
      retry = window.setTimeout(load, 1000);
    };
    document.head.append(link);
  };
  if (styles()) draw();
  else load();
  return {
    destroy() {
      clearTimeout(retry);
      setTimeout(dropStyles);
    }
  };
}

function leave() {
  const el = screen();
  if (!el || el.classList.contains('gone')) return;
  el.classList.add('gone');
  setTimeout(() => {
    el.remove();
    dropStyles();
  }, 260);
}

export function endSplash() {
  if (!screen()) return;
  splashDone('window');
  progress(1);
  leave();
}
