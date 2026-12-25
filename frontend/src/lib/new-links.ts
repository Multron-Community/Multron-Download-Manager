export const QUIET_FOR = 60_000;

export interface NewLinkAnswer {
  taken: boolean;
  size: number | null;
  was: number | null;
}

export interface Asked {
  waiting: string[];
  quietUntil: number;
}

export function asked(now: Asked, id: string, wanted: boolean, time: number): Asked {
  if (wanted) return { waiting: [id, ...now.waiting.filter((x) => x !== id)], quietUntil: 0 };
  if (time < now.quietUntil || now.waiting.includes(id)) return now;
  return { ...now, waiting: [...now.waiting, id] };
}

export function answered(now: Asked, id: string): Asked {
  return { ...now, waiting: now.waiting.filter((x) => x !== id) };
}

export function refused(time: number): Asked {
  return { waiting: [], quietUntil: time + QUIET_FOR };
}

export function linkReady(text: string): boolean {
  return /^https?:\/\/[^\s/]+\S*$/i.test(text.trim());
}

export function isOver(then: { url: string; status: string }, now: { url: string; status: string } | undefined): boolean {
  if (!now || now.status === 'completed' || now.url !== then.url) return true;
  return then.status === 'failed' && (now.status === 'active' || now.status === 'queued');
}
