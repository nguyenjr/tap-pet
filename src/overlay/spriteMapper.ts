export type SpriteAnimationState =
  | "idle"
  | "running-right"
  | "running-left"
  | "waving"
  | "jumping"
  | "failed"
  | "waiting"
  | "charging"
  | "boss-telegraph"
  | "cursor-look-up"
  | "cursor-look-side";

export type AtlasVersion = 1 | 2;

export const ATLAS_VERSION_V1: AtlasVersion = 1;
export const ATLAS_VERSION_V2: AtlasVersion = 2;

export function normalizeAtlasVersion(version: number): AtlasVersion {
  return version === ATLAS_VERSION_V2 ? ATLAS_VERSION_V2 : ATLAS_VERSION_V1;
}

export interface SpriteAtlasConfig {
  atlasVersion: AtlasVersion;
  cellWidth: number;
  cellHeight: number;
  columns: number;
  rows: number;
}

export interface SpriteSourceRect {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
  row: number;
  col: number;
}

export const CODEX_DEFAULT_CELL_WIDTH = 192;
export const CODEX_DEFAULT_CELL_HEIGHT = 208;
export const CODEX_DEFAULT_COLUMNS = 8;

const BASE_STATE_ROWS: Record<SpriteAnimationState, number> = {
  idle: 0,
  "running-right": 1,
  "running-left": 2,
  waving: 3,
  jumping: 4,
  failed: 5,
  waiting: 6,
  charging: 7,
  "boss-telegraph": 8,
  "cursor-look-up": 9,
  "cursor-look-side": 10,
};

export function rowForAnimationState(
  atlasVersion: AtlasVersion,
  state: SpriteAnimationState,
): number {
  const row = BASE_STATE_ROWS[state];
  if (atlasVersion === ATLAS_VERSION_V1 && row >= 9) {
    return BASE_STATE_ROWS.idle;
  }
  return row;
}

/**
 * Resolves v2 cursor-tracking animation state (`cursor-look-up` / `cursor-look-side`)
 * for an idle Companion Pet based on cursor position relative to the Pet's center.
 * Always returns `"idle"` for v1 atlases or when cursor is inactive.
 */
export function resolveCompanionCursorState(
  atlasVersion: AtlasVersion,
  cursorX: number | null,
  cursorY: number | null,
  petCenterX: number,
  petCenterY: number,
  petWidth: number,
  petHeight: number,
): SpriteAnimationState {
  if (atlasVersion !== ATLAS_VERSION_V2 || cursorX === null || cursorY === null) {
    return "idle";
  }
  const dx = cursorX - petCenterX;
  const dy = cursorY - petCenterY;
  if (dy < -petHeight * 0.25 && Math.abs(dx) < petWidth * 0.9) {
    return "cursor-look-up";
  }
  if (Math.abs(dx) >= petWidth * 0.25) {
    return "cursor-look-side";
  }
  return "idle";
}

export function getSpriteSourceRect(
  atlas: SpriteAtlasConfig,
  state: SpriteAnimationState,
  frameIndex: number,
): SpriteSourceRect {
  const rawRow = rowForAnimationState(atlas.atlasVersion, state);
  const row = atlas.rows > 0 ? Math.min(rawRow, atlas.rows - 1) : 0;
  const cols = Math.max(1, atlas.columns);
  const col = ((Math.trunc(frameIndex) % cols) + cols) % cols;

  return {
    sx: col * atlas.cellWidth,
    sy: row * atlas.cellHeight,
    sw: atlas.cellWidth,
    sh: atlas.cellHeight,
    row,
    col,
  };
}

export function advanceAnimationFrame(
  elapsedMs: number,
  fps: number,
  frameCount: number,
): number {
  if (frameCount <= 1 || fps <= 0 || elapsedMs <= 0) {
    return 0;
  }
  const frameDurationMs = 1000 / fps;
  const step = Math.floor(elapsedMs / frameDurationMs);
  return ((step % frameCount) + frameCount) % frameCount;
}
