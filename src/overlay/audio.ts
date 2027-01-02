import { playToneSequence, type ToneNote } from "../theme/webAudio";

export type ChimeKind = "reminder" | "loot" | "level_up" | "subtle";

const CHIME_PATTERNS: Record<ChimeKind, readonly ToneNote[]> = {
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

/**
 * Synthesizes a subtle Web Audio API chime scaled by `volume` (0.0..=1.0).
 * No-ops cleanly when `enabled` is `false`, `volume <= 0`, or Web Audio is unavailable.
 */
export function playChime(
  kind: ChimeKind,
  enabled: boolean,
  volume: number,
): boolean {
  return playToneSequence(CHIME_PATTERNS[kind], enabled, volume, {
    maxGain: 0.22,
    attackSec: 0.015,
    leadInSec: 0.01,
  });
}
