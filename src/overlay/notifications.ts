import type { HitRect, NotificationCard } from "../types/ipc.generated";
import type { ChimeKind } from "./audio";

export const DEFAULT_CARD_WIDTH = 224;
export const DEFAULT_CARD_HEIGHT = 58;
const CARD_MARGIN_X = 8;
const CARD_MARGIN_TOP = 4;
const CARD_GAP_ABOVE_PET = 8;

export interface NotificationCardLayoutInput {
  petRect: HitRect;
  canvasWidth: number;
  canvasHeight: number;
  cardWidth?: number;
  cardHeight?: number;
  gapPx?: number;
}

/**
 * Pure view-model tracking the currently displayed Overlay notification card.
 * Rust's `NotificationQueue` enforces the single-card priority FIFO; this store
 * keeps the frontend DOM and `HitRect`s synchronized with `notification:show`
 * and `notification:expire` events.
 */
export class NotificationCardStore {
  private active: NotificationCard | null = null;

  public getActive(): NotificationCard | null {
    return this.active;
  }

  public show(card: NotificationCard): NotificationCard {
    this.active = card;
    return card;
  }

  public expire(cardId: string): boolean {
    if (this.active && this.active.card_id === cardId) {
      this.active = null;
      return true;
    }
    return false;
  }

  public dismiss(cardId: string): boolean {
    return this.expire(cardId);
  }

  public clear(): void {
    this.active = null;
  }
}

/**
 * Computes a window-local logical CSS `HitRect` for the active notification card,
 * anchored directly above the Pet and clamped inside the Overlay bounds.
 */
export function computeNotificationCardHitRect(
  cardId: string,
  input: NotificationCardLayoutInput,
): HitRect {
  const maxAllowedWidth = Math.max(80, input.canvasWidth - CARD_MARGIN_X * 2);
  const width = Math.min(input.cardWidth ?? DEFAULT_CARD_WIDTH, maxAllowedWidth);
  const height = Math.max(32, input.cardHeight ?? DEFAULT_CARD_HEIGHT);
  const gap = input.gapPx ?? CARD_GAP_ABOVE_PET;

  const petCenterX = input.petRect.x + input.petRect.width / 2;
  const maxX = Math.max(CARD_MARGIN_X, input.canvasWidth - width - CARD_MARGIN_X);
  const x = Math.min(maxX, Math.max(CARD_MARGIN_X, petCenterX - width / 2));

  const preferredY = input.petRect.y - height - gap;
  const maxY = Math.max(CARD_MARGIN_TOP, input.canvasHeight - height - CARD_MARGIN_TOP);
  const y = Math.min(maxY, Math.max(CARD_MARGIN_TOP, preferredY));

  return {
    id: `notification:${cardId}`,
    x,
    y,
    width,
    height,
  };
}

/**
 * Merges the Pet `HitRect` with an optional active notification card `HitRect`
 * for registration with Rust via `update_hit_rects`.
 */
export function mergeOverlayHitRects(
  petRect: HitRect,
  cardRect: HitRect | null,
): HitRect[] {
  return cardRect ? [petRect, cardRect] : [petRect];
}

/**
 * Maps a `NotificationCard` to the appropriate Web Audio chime cue.
 */
export function chimeKindForNotification(card: NotificationCard): ChimeKind {
  switch (card.source) {
    case "reminder":
      return "reminder";
    case "rpg_milestone":
      return card.title.toLowerCase().includes("level") ? "level_up" : "loot";
    case "action_center":
    case "system":
      return "subtle";
  }
}
