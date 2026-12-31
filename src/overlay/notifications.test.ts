import { describe, expect, it } from "vitest";
import type { HitRect, NotificationCard } from "../types/ipc.generated";
import {
  chimeKindForNotification,
  computeNotificationCardHitRect,
  mergeOverlayHitRects,
  NotificationCardStore,
} from "./notifications";

function makeCard(
  overrides: Partial<NotificationCard> = {},
): NotificationCard {
  return {
    card_id: "rem-1",
    source: "reminder",
    title: "Hydration Reminder",
    body: "Time for a quick sip of water.",
    app_name: null,
    ...overrides,
  };
}

describe("overlay notifications", () => {
  it("tracks active notification card lifecycle and ignores stale expiry events", () => {
    const store = new NotificationCardStore();
    expect(store.getActive()).toBeNull();

    const first = makeCard({ card_id: "card-1" });
    store.show(first);
    expect(store.getActive()).toEqual(first);

    // Expiring an unknown/stale card_id does not clear the active card
    expect(store.expire("card-0")).toBe(false);
    expect(store.getActive()).toEqual(first);

    // Showing a replacement card updates active cleanly
    const second = makeCard({ card_id: "card-2", title: "Break Reminder" });
    store.show(second);
    expect(store.getActive()).toEqual(second);

    // Dismissing the active card clears it
    expect(store.dismiss("card-2")).toBe(true);
    expect(store.getActive()).toBeNull();
  });

  it("positions notification card HitRect centered above the Pet and clamped inside Overlay bounds", () => {
    const petRect: HitRect = {
      id: "pet",
      x: 206,
      y: 88,
      width: 68,
      height: 72,
    };

    const cardRect = computeNotificationCardHitRect("rem-1", {
      petRect,
      canvasWidth: 480,
      canvasHeight: 160,
      cardWidth: 220,
      cardHeight: 56,
    });

    expect(cardRect.id).toBe("notification:rem-1");
    expect(cardRect.width).toBe(220);
    expect(cardRect.height).toBe(56);
    // Centered over petCenterX = 240 -> 240 - 110 = 130
    expect(cardRect.x).toBe(130);
    // Positioned 8px above petRect.y (88 - 56 - 8 = 24)
    expect(cardRect.y).toBe(24);

    // When Pet is near the far-left edge, card clamps to left margin (8px)
    const leftClamped = computeNotificationCardHitRect("rem-2", {
      petRect: { id: "pet", x: 0, y: 88, width: 68, height: 72 },
      canvasWidth: 480,
      canvasHeight: 160,
      cardWidth: 220,
      cardHeight: 56,
    });
    expect(leftClamped.x).toBe(8);

    // When Pet is near the far-right edge, card clamps to right margin (480 - 220 - 8 = 252)
    const rightClamped = computeNotificationCardHitRect("rem-3", {
      petRect: { id: "pet", x: 412, y: 88, width: 68, height: 72 },
      canvasWidth: 480,
      canvasHeight: 160,
      cardWidth: 220,
      cardHeight: 56,
    });
    expect(rightClamped.x).toBe(252);
  });

  it("merges Pet and active notification card HitRects cleanly", () => {
    const petRect: HitRect = { id: "pet", x: 100, y: 88, width: 68, height: 72 };
    const cardRect: HitRect = {
      id: "notification:rem-1",
      x: 24,
      y: 24,
      width: 220,
      height: 56,
    };

    expect(mergeOverlayHitRects(petRect, null)).toEqual([petRect]);
    expect(mergeOverlayHitRects(petRect, cardRect)).toEqual([petRect, cardRect]);
  });

  it("maps notification sources to appropriate Web Audio chime kinds", () => {
    expect(chimeKindForNotification(makeCard({ source: "reminder" }))).toBe(
      "reminder",
    );
    expect(
      chimeKindForNotification(
        makeCard({ source: "rpg_milestone", title: "Level Up!" }),
      ),
    ).toBe("level_up");
    expect(
      chimeKindForNotification(
        makeCard({ source: "rpg_milestone", title: "Rare Weapon Dropped" }),
      ),
    ).toBe("loot");
    expect(
      chimeKindForNotification(makeCard({ source: "action_center" })),
    ).toBe("subtle");
  });
});
