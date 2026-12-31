import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  BootstrapPayload,
  HitRect,
  NotificationCard,
  NotificationExpireEvent,
  OverlayVisibilityEvent,
} from "../types/ipc.generated";
import { playChime } from "./audio";
import {
  chimeKindForNotification,
  computeNotificationCardHitRect,
  DEFAULT_CARD_HEIGHT,
  DEFAULT_CARD_WIDTH,
  NotificationCardStore,
} from "./notifications";
import { OverlayRenderer } from "./renderer";

function loadImage(url: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = (err) => reject(err);
    img.src = url;
  });
}

async function initOverlay(): Promise<void> {
  const canvas = document.getElementById("overlay-canvas");
  if (!(canvas instanceof HTMLCanvasElement)) {
    throw new Error("Missing #overlay-canvas element");
  }

  const cardEl = document.getElementById("notification-card");
  const titleEl = document.getElementById("notif-title");
  const bodyEl = document.getElementById("notif-body");
  const closeBtn = document.getElementById("notif-close");

  const bootstrap = await invoke<BootstrapPayload>("bootstrap_state");
  const soundEnabled = bootstrap.settings.general.sound_enabled;
  const soundVolume = bootstrap.settings.general.volume;

  const notificationStore = new NotificationCardStore();
  let renderer: OverlayRenderer | null = null;

  const positionAndSyncCard = (
    petRect: HitRect,
    canvasWidth: number,
    canvasHeight: number,
  ): void => {
    const active = notificationStore.getActive();
    if (!active || !cardEl) {
      if (cardEl) {
        cardEl.classList.remove("visible");
      }
      renderer?.setNotificationHitRect(null);
      return;
    }

    const measuredHeight =
      cardEl.offsetHeight > 0 ? cardEl.offsetHeight : DEFAULT_CARD_HEIGHT;
    const rect = computeNotificationCardHitRect(active.card_id, {
      petRect,
      canvasWidth,
      canvasHeight,
      cardWidth: DEFAULT_CARD_WIDTH,
      cardHeight: measuredHeight,
    });

    cardEl.style.left = `${rect.x}px`;
    cardEl.style.top = `${rect.y}px`;
    cardEl.style.width = `${rect.width}px`;
    renderer?.setNotificationHitRect(rect);
  };

  const renderActiveNotification = (shouldChime: boolean): void => {
    const active = notificationStore.getActive();
    if (!cardEl || !titleEl || !bodyEl) {
      return;
    }

    if (!active) {
      cardEl.classList.remove("visible");
      renderer?.setNotificationHitRect(null);
      return;
    }

    const headerPrefix = active.app_name ? `${active.app_name} · ` : "";
    titleEl.textContent = `${headerPrefix}${active.title}`;
    bodyEl.textContent = active.body ?? "";
    bodyEl.style.display = active.body ? "block" : "none";
    cardEl.classList.add("visible");

    if (renderer) {
      const { petRect, canvasWidth, canvasHeight } = renderer.getPetLayout();
      positionAndSyncCard(petRect, canvasWidth, canvasHeight);
      if (shouldChime) {
        renderer.triggerNotificationReaction();
      }
    }

    if (shouldChime) {
      playChime(chimeKindForNotification(active), soundEnabled, soundVolume);
    }
  };

  const dismissActiveNotification = (): void => {
    const active = notificationStore.getActive();
    if (!active) {
      return;
    }
    const cardId = active.card_id;
    notificationStore.dismiss(cardId);
    renderActiveNotification(false);
    void invoke("dismiss_notification", { cardId }).catch((err) => {
      console.error("Failed to dismiss notification:", err);
    });
  };

  cardEl?.addEventListener("click", dismissActiveNotification);
  closeBtn?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    dismissActiveNotification();
  });

  renderer = new OverlayRenderer(
    canvas,
    bootstrap.active_pet,
    bootstrap.settings.taskbar.sprite_scale,
    {
      onHitRectsChanged: (rects: HitRect[]) => {
        void invoke("update_hit_rects", { rects }).catch((err) => {
          console.error("Failed to update hit rects:", err);
        });
      },
      onPetLayoutChanged: (petRect, canvasWidth, canvasHeight) => {
        if (notificationStore.getActive()) {
          positionAndSyncCard(petRect, canvasWidth, canvasHeight);
        }
      },
    },
  );

  await listen<OverlayVisibilityEvent>("overlay:visibility", (event) => {
    renderer?.setVisibility(event.payload.visible);
    if (!event.payload.visible && cardEl) {
      cardEl.classList.remove("visible");
    } else if (event.payload.visible && notificationStore.getActive()) {
      renderActiveNotification(false);
    }
  });

  await listen<NotificationCard>("notification:show", (event) => {
    notificationStore.show(event.payload);
    renderActiveNotification(true);
  });

  await listen<NotificationExpireEvent>("notification:expire", (event) => {
    if (notificationStore.expire(event.payload.card_id)) {
      renderActiveNotification(false);
    }
  });

  if (bootstrap.active_notification) {
    notificationStore.show(bootstrap.active_notification);
    renderActiveNotification(false);
  }

  try {
    const spriteImage = await loadImage(bootstrap.active_pet.sprite_url);
    renderer.setSpriteImage(spriteImage);
  } catch (err) {
    console.error("Failed to load Pet Pack spritesheet:", err);
  }

  renderer.start();
}

void initOverlay().catch((err) => {
  console.error("Failed to initialize Tap Pet Overlay:", err);
});
