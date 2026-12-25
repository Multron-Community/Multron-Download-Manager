type Kind = 'done' | 'failed' | 'captcha' | 'alarm';

interface Sound {
  wave: OscillatorType;
  notes: number[];
  step: number;
  short: number;
  last: number;
  loud: number;
}

const SOUNDS: Record<Kind, Sound> = {
  done: { wave: 'sine', notes: [659.25, 783.99, 1046.5], step: 0.13, short: 0.25, last: 0.6, loud: 0.16 },
  failed: { wave: 'triangle', notes: [523.25, 392], step: 0.13, short: 0.25, last: 0.6, loud: 0.16 },
  captcha: { wave: 'sine', notes: [880, 1320], step: 0.16, short: 0.28, last: 0.28, loud: 0.18 },
  alarm: { wave: 'square', notes: [880, 660, 880], step: 0.32, short: 0.26, last: 0.26, loud: 0.09 },
};
export const PAUSE_MS = 1500;
const KEEP_OPEN_MS = 4000;

let speaker: AudioContext | null = null;
let closing: ReturnType<typeof setTimeout> | undefined;
const quietUntil: Partial<Record<Kind, number>> = {};

function closeLater() {
  clearTimeout(closing);
  closing = setTimeout(() => {
    speaker?.close().catch(() => {});
    speaker = null;
  }, KEEP_OPEN_MS);
}

export function play(kind: Kind, now = Date.now()): boolean {
  if (now < (quietUntil[kind] ?? 0)) return false;
  quietUntil[kind] = now + PAUSE_MS;
  try {
    speaker ??= new AudioContext();
    const out = speaker;
    if (out.state === 'suspended') void out.resume().catch(() => {});
    const { wave, notes, step, short, last, loud } = SOUNDS[kind];
    notes.forEach((pitch, i) => {
      const tone = out.createOscillator();
      const volume = out.createGain();
      const at = out.currentTime + i * step;
      const end = at + (i === notes.length - 1 ? last : short);
      tone.type = wave;
      tone.frequency.value = pitch;
      volume.gain.setValueAtTime(0.0001, at);
      volume.gain.exponentialRampToValueAtTime(loud, at + 0.02);
      volume.gain.exponentialRampToValueAtTime(0.0001, end);
      tone.connect(volume).connect(out.destination);
      tone.start(at);
      tone.stop(end + 0.03);
    });
    closeLater();
    return true;
  } catch {
    return false;
  }
}
