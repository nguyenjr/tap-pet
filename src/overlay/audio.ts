export type ChimeKind = "reminder" | "loot" | "level_up" | "subtle";

interface ChimeNote {
  freqHz: number;
  startOffsetSec: number;
  durationSec: number;
  type: OscillatorType;
}

const CHIME_PATTERNS: Record<ChimeKind, readonly ChimeNote[]> = {
  // Warm two-note ascending fifth
  reminder: [
    { freqHz: 523.25, startOffsetSec: 0, durationSec: 0.16, type: "sine" },
    { freqHz: 783.99, startOffsetSec: 0.11, durationSec: 0.22, type: "sine" },
  ],
  // Crisp bright sparkle triad
  loot: [
    { freqHz: 659.25, startOffsetSec: 0, durationSec: 0.1, type: "triangle" },
    { freqHz: 880.0, startOffsetSec: 0.08, durationSec: 0.12, type: "triangle" },
    { freqHz: 1046.5, startOffsetSec: 0.16, durationSec: 0.2, type: "sine" },
  ],
  // Celebratory 4-note arpeggio
  level_up: [
    { freqHz: 523.25, startOffsetSec: 0, durationSec: 0.1, type: "triangle" },
    { freqHz: 659.25, startOffsetSec: 0.08, durationSec: 0.1, type: "triangle" },
    { freqHz: 783.99, startOffsetSec: 0.16, durationSec: 0.12, type: "triangle" },
    { freqHz: 1046.5, startOffsetSec: 0.24, durationSec: 0.28, type: "sine" },
  ],
  // Soft single pop for Mirrored Notifications / system notices
  subtle: [
    { freqHz: 587.33, startOffsetSec: 0, durationSec: 0.14, type: "sine" },
  ],
};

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
 * Synthesizes a subtle Web Audio API chime scaled by `volume` (0.0..=1.0).
 * No-ops cleanly when `enabled` is `false`, `volume <= 0`, or Web Audio is unavailable.
 */
export function playChime(
  kind: ChimeKind,
  enabled: boolean,
  volume: number,
): boolean {
  if (!enabled || !Number.isFinite(volume) || volume <= 0) {
    return false;
  }

  const ctx = getAudioContext();
  if (!ctx) {
    return false;
  }

  const clampedVolume = Math.min(1, Math.max(0, volume));
  const peakGain = clampedVolume * 0.22;
  const baseTime = ctx.currentTime + 0.01;
  const notes = CHIME_PATTERNS[kind];

  for (const note of notes) {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();

    osc.type = note.type;
    osc.frequency.setValueAtTime(note.freqHz, baseTime + note.startOffsetSec);

    const start = baseTime + note.startOffsetSec;
    const end = start + note.durationSec;

    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.linearRampToValueAtTime(peakGain, start + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, end);

    osc.connect(gain);
    gain.connect(ctx.destination);

    osc.start(start);
    osc.stop(end + 0.02);
  }

  return true;
}
