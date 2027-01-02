export interface ToneNote {
  freqHz: number;
  startOffsetSec: number;
  durationSec: number;
  type: OscillatorType;
}

let sharedAudioCtx: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
  if (typeof window === "undefined") {
    return null;
  }
  const Ctor =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext })
      .webkitAudioContext;
  if (!Ctor) {
    return null;
  }
  if (!sharedAudioCtx || sharedAudioCtx.state === "closed") {
    sharedAudioCtx = new Ctor();
  }
  if (sharedAudioCtx.state === "suspended") {
    void sharedAudioCtx.resume().catch(() => {});
  }
  return sharedAudioCtx;
}

/**
 * Synthesizes a sequence of Web Audio oscillator notes scaled by `volume` (0.0..=1.0).
 * No-ops cleanly when `enabled` is `false`, `volume <= 0`, or Web Audio is unavailable.
 */
export function playToneSequence(
  notes: readonly ToneNote[],
  enabled: boolean,
  volume: number,
  options: { maxGain: number; attackSec: number; leadInSec?: number },
): boolean {
  if (!enabled || !Number.isFinite(volume) || volume <= 0 || notes.length === 0) {
    return false;
  }

  const ctx = getAudioContext();
  if (!ctx) {
    return false;
  }

  const clampedVolume = Math.min(1, Math.max(0, volume));
  const peakGain = clampedVolume * options.maxGain;
  const baseTime = ctx.currentTime + (options.leadInSec ?? 0.01);

  for (const note of notes) {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    const start = baseTime + note.startOffsetSec;
    const end = start + note.durationSec;

    osc.type = note.type;
    osc.frequency.setValueAtTime(note.freqHz, start);

    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.linearRampToValueAtTime(peakGain, start + options.attackSec);
    gain.gain.exponentialRampToValueAtTime(0.0001, end);

    osc.connect(gain);
    gain.connect(ctx.destination);

    osc.start(start);
    osc.stop(end + 0.02);
  }

  return true;
}
