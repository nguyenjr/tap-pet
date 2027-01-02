import type { UiTheme } from "../types/ipc.generated";
import { type MenuSfxKind, resolveThemeSelection } from "./registry";
import { playToneSequence } from "./webAudio";

export type { MenuSfxKind };

export interface MenuSfxConfig {
  ui_theme: UiTheme | string | null | undefined;
  sound_enabled: boolean;
  volume: number;
}

/**
 * Plays a short retro Web Audio UI menu tone defined by the active Theme,
 * respecting the user's `sound_enabled` and `volume` settings.
 */
export function playMenuSfx(kind: MenuSfxKind, config: MenuSfxConfig): boolean {
  const { theme } = resolveThemeSelection(config.ui_theme, null);
  const notes = theme.menuSfx?.[kind];
  if (!notes) {
    return false;
  }
  return playToneSequence(notes, config.sound_enabled, config.volume, {
    maxGain: 0.14,
    attackSec: 0.008,
    leadInSec: 0.005,
  });
}
