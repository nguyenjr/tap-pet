export interface ThumbnailSourceRect {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
}

const DEFAULT_COLUMNS = 8;

/**
 * Computes the idle-frame `(row 0, col 0)` source rectangle for a Pet Pack spritesheet
 * from its actual natural image dimensions and atlas version (v1 = 8x9, v2 = 8x11).
 */
export function computeThumbnailSourceRect(
  naturalWidth: number,
  naturalHeight: number,
  atlasVersion: number,
): ThumbnailSourceRect {
  const rows = atlasVersion === 2 ? 11 : 9;
  const sw = Math.max(1, Math.floor(naturalWidth / DEFAULT_COLUMNS));
  const sh = Math.max(1, Math.floor(naturalHeight / rows));
  return { sx: 0, sy: 0, sw, sh };
}
