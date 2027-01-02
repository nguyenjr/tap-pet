import type { UiTheme } from "../types/ipc.generated";
import type { ToneNote } from "./webAudio";

export type MenuSfxKind = "cursor" | "confirm" | "cancel" | "error";

export interface OverlayCanvasPalette {
  beveled: boolean;
  waveBg: string;
  bossWaveBg: string;
  waveBorder: string;
  waveText: string;
  bossWaveText: string;
  waveFont: string;
  hpTrackBg: string;
  hpBorder: string | null;
  petHpFill: string;
  enemyHpFill: string;
  damageFont: string;
  critFont: string;
  skillColor: string;
}

export interface ThemeVariantDefinition {
  id: string;
  label: string;
  previewGradient: string;
  accent: string;
  canvasPalette: OverlayCanvasPalette;
}

export interface ThemeDefinition {
  id: UiTheme;
  name: string;
  description: string;
  colorScheme: "dark" | "light";
  menuSfx?: Record<MenuSfxKind, readonly ToneNote[]>;
  preview: {
    background: string;
    border: string;
    accent: string;
    bar: string;
  };
  defaultVariant?: string;
  variants?: readonly ThemeVariantDefinition[];
  canvasPalette: OverlayCanvasPalette;
}

const DEFAULT_CANVAS_PALETTE: OverlayCanvasPalette = {
  beveled: false,
  waveBg: "rgba(15, 23, 42, 0.78)",
  bossWaveBg: "rgba(185, 28, 28, 0.85)",
  waveBorder: "transparent",
  waveText: "#f8fafc",
  bossWaveText: "#f8fafc",
  waveFont: "700 10px 'Segoe UI', sans-serif",
  hpTrackBg: "rgba(15, 23, 42, 0.82)",
  hpBorder: null,
  petHpFill: "#22c55e",
  enemyHpFill: "#ef4444",
  damageFont: "700 11px 'Segoe UI', sans-serif",
  critFont: "800 13px 'Segoe UI', sans-serif",
  skillColor: "#38bdf8",
};

const MATERIA_MENU_SFX: Record<MenuSfxKind, readonly ToneNote[]> = {
  cursor: [
    { freqHz: 1180, startOffsetSec: 0, durationSec: 0.045, type: "square" },
  ],
  confirm: [
    { freqHz: 987.77, startOffsetSec: 0, durationSec: 0.055, type: "square" },
    { freqHz: 1318.5, startOffsetSec: 0.055, durationSec: 0.09, type: "square" },
  ],
  cancel: [
    { freqHz: 520, startOffsetSec: 0, durationSec: 0.06, type: "triangle" },
    { freqHz: 340, startOffsetSec: 0.05, durationSec: 0.09, type: "triangle" },
  ],
  error: [
    { freqHz: 185, startOffsetSec: 0, durationSec: 0.09, type: "sawtooth" },
    { freqHz: 155, startOffsetSec: 0.09, durationSec: 0.11, type: "sawtooth" },
  ],
};

function makeMateriaCanvasPalette(
  waveBg: string,
  accent: string,
  petHpFill: string,
): OverlayCanvasPalette {
  return {
    beveled: true,
    waveBg,
    bossWaveBg: "#6e1020",
    waveBorder: "#eceef2",
    waveText: "#f0f0f4",
    bossWaveText: "#f0e442",
    waveFont: "700 10px 'Materia Silkscreen', Consolas, monospace",
    hpTrackBg: "#1c1e38",
    hpBorder: "#eceef2",
    petHpFill,
    enemyHpFill: "#e83838",
    damageFont: "700 11px 'Materia Silkscreen', Consolas, monospace",
    critFont: "700 13px 'Materia Silkscreen', Consolas, monospace",
    skillColor: accent,
  };
}

export const MATERIA_VARIANTS: readonly ThemeVariantDefinition[] = [
  {
    id: "classic",
    label: "Classic Blue",
    previewGradient: "linear-gradient(135deg, #0000b0, #000020)",
    accent: "#38c8e8",
    canvasPalette: makeMateriaCanvasPalette("#000080", "#7cf4ff", "#6088f4"),
  },
  {
    id: "mako",
    label: "Mako Green",
    previewGradient: "linear-gradient(135deg, #007458, #001812)",
    accent: "#5cecb0",
    canvasPalette: makeMateriaCanvasPalette("#005442", "#b8fcf4", "#5cecb0"),
  },
  {
    id: "crimson",
    label: "Shinra Crimson",
    previewGradient: "linear-gradient(135deg, #941628, #20040a)",
    accent: "#fda4af",
    canvasPalette: makeMateriaCanvasPalette("#6e1020", "#fda4af", "#fb7185"),
  },
  {
    id: "amethyst",
    label: "Midgar Purple",
    previewGradient: "linear-gradient(135deg, #5c1c94, #120424)",
    accent: "#d8b4fe",
    canvasPalette: makeMateriaCanvasPalette("#421270", "#d8b4fe", "#c084fc"),
  },
  {
    id: "midnight",
    label: "Midnight Dark",
    previewGradient: "linear-gradient(135deg, #242636, #06070c)",
    accent: "#93c5fd",
    canvasPalette: makeMateriaCanvasPalette("#181a26", "#93c5fd", "#60a5fa"),
  },
  {
    id: "gold",
    label: "Gold Saucer",
    previewGradient: "linear-gradient(135deg, #8a6410, #1e1402)",
    accent: "#f0e442",
    canvasPalette: makeMateriaCanvasPalette("#684a0c", "#f0e442", "#facc15"),
  },
];

export const THEME_REGISTRY: readonly ThemeDefinition[] = [
  {
    id: "default",
    name: "Default",
    description: "Clean dark slate interface for Settings and Overlay.",
    colorScheme: "dark",
    preview: {
      background: "#0f172a",
      border: "#334155",
      accent: "#38bdf8",
      bar: "#94a3b8",
    },
    canvasPalette: DEFAULT_CANVAS_PALETTE,
  },
  {
    id: "materia",
    name: "Materia",
    description: "Retro 1997 beveled windows, 6 color palettes, and menu SFX.",
    colorScheme: "dark",
    menuSfx: MATERIA_MENU_SFX,
    preview: {
      background: "linear-gradient(135deg, #0000b0, #000020)",
      border: "#eceef2",
      accent: "#38c8e8",
      bar: "#f0f0f4",
    },
    defaultVariant: "classic",
    variants: MATERIA_VARIANTS,
    canvasPalette: MATERIA_VARIANTS[0].canvasPalette,
  },
];

export interface ResolvedTheme {
  theme: ThemeDefinition;
  variant: ThemeVariantDefinition | null;
  canvasPalette: OverlayCanvasPalette;
}

export function resolveThemeSelection(
  themeId: string | null | undefined,
  variantId: string | null | undefined,
): ResolvedTheme {
  const theme =
    THEME_REGISTRY.find((t) => t.id === themeId) ?? THEME_REGISTRY[0];
  if (!theme.variants || theme.variants.length === 0) {
    return { theme, variant: null, canvasPalette: theme.canvasPalette };
  }
  const variant =
    theme.variants.find((v) => v.id === variantId) ??
    theme.variants.find((v) => v.id === theme.defaultVariant) ??
    theme.variants[0];
  return { theme, variant, canvasPalette: variant.canvasPalette };
}
