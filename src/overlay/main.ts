import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppSettings,
  BootstrapPayload,
  CombatEvent,
  CompanionAction,
  HitRect,
  InputPulseEvent,
  LootClaimResult,
  NotificationCard,
  NotificationExpireEvent,
  OverlayCursorEvent,
  OverlayVisibilityEvent,
  PetAssetMeta,
  RpgSnapshot,
  RpgTickDiff,
} from "../types/ipc.generated";
import { applyTheme } from "../theme/applyTheme";
import { playMenuSfx } from "../theme/menuAudio";
import "../theme/themes/materia.css";
import "./styles.css";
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
  const actionsEl = document.getElementById("notif-actions");
  const snooze5Btn = document.getElementById("notif-snooze-5");
  const snooze15Btn = document.getElementById("notif-snooze-15");
  const progressBarEl = document.getElementById("notif-progress-bar");

  const bootstrap = await invoke<BootstrapPayload>("bootstrap_state");
  let sfxConfig = {
    ui_theme: bootstrap.settings.general.ui_theme,
    sound_enabled: bootstrap.settings.general.sound_enabled,
    volume: bootstrap.settings.general.volume,
  };
  let resolvedTheme = applyTheme(
    bootstrap.settings.general.ui_theme,
    bootstrap.settings.general.ui_theme_variant,
  );
  let soundEnabled = bootstrap.settings.general.sound_enabled;
  let soundVolume = bootstrap.settings.general.volume;
  let cardDurationSecs = Math.max(
    1,
    bootstrap.settings.notifications.card_duration_secs,
  );

  const notificationStore = new NotificationCardStore();
  let renderer: OverlayRenderer | null = null;

  const playCombatChimes = (events: readonly CombatEvent[]): void => {
    for (const ev of events) {
      if (ev.kind === "level_up") {
        playChime("level_up", soundEnabled, soundVolume);
      } else if (ev.kind === "loot_dropped" || ev.kind === "loot_claimed") {
        playChime("loot", soundEnabled, soundVolume);
      }
    }
  };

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
    if (actionsEl) {
      actionsEl.classList.toggle("visible", active.source === "reminder");
    }
    if (progressBarEl) {
      progressBarEl.style.animation = "none";
      void progressBarEl.offsetWidth;
      progressBarEl.style.animation = `notif-countdown ${cardDurationSecs}s linear forwards`;
    }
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

  const syncActiveNotificationPosition = (): void => {
    if (renderer && notificationStore.getActive()) {
      const { petRect, canvasWidth, canvasHeight } = renderer.getPetLayout();
      positionAndSyncCard(petRect, canvasWidth, canvasHeight);
    }
  };

  const dismissActiveNotification = (): void => {
    const active = notificationStore.getActive();
    if (!active) {
      return;
    }
    const cardId = active.card_id;
    playMenuSfx("cancel", sfxConfig);
    notificationStore.dismiss(cardId);
    renderActiveNotification(false);
    void invoke("dismiss_notification", { cardId }).catch((err) => {
      console.error("Failed to dismiss notification:", err);
    });
  };

  const snoozeActiveNotification = (minutes: number): void => {
    const active = notificationStore.getActive();
    if (!active || active.source !== "reminder") {
      return;
    }
    const cardId = active.card_id;
    playMenuSfx("confirm", sfxConfig);
    notificationStore.dismiss(cardId);
    renderActiveNotification(false);
    void invoke("snooze_notification", { cardId, minutes }).catch((err) => {
      console.error("Failed to snooze notification:", err);
    });
  };

  cardEl?.addEventListener("click", dismissActiveNotification);
  closeBtn?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    dismissActiveNotification();
  });
  snooze5Btn?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    snoozeActiveNotification(5);
  });
  snooze15Btn?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    snoozeActiveNotification(15);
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
      onLootChestClicked: (dropId: number) => {
        void invoke<LootClaimResult>("claim_loot", { dropId })
          .then((res) => {
            if (res.claimed) {
              playChime("loot", soundEnabled, soundVolume);
            }
          })
          .catch((err) => {
            console.error("Failed to claim loot:", err);
          });
      },
      onPetClicked: () => {
        playChime("subtle", soundEnabled, soundVolume);
      },
    },
  );

  renderer.updateVisualSettings({
    spriteScale: bootstrap.settings.taskbar.sprite_scale,
    rpgActive: bootstrap.settings.rpg.rpg_active,
    showHealthBars: bootstrap.settings.rpg.show_health_bars,
    showDamageNumbers: bootstrap.settings.rpg.show_damage_numbers,
    canvasPalette: resolvedTheme.canvasPalette,
  });

  if (typeof document !== "undefined" && "fonts" in document) {
    void document.fonts.ready.then(syncActiveNotificationPosition);
  }

  if (bootstrap.rpg_snapshot) {
    renderer.applyRpgSnapshot(bootstrap.rpg_snapshot);
  }

  await listen<OverlayVisibilityEvent>("overlay:visibility", (event) => {
    renderer?.setVisibility(event.payload.visible);
    if (!event.payload.visible && cardEl) {
      cardEl.classList.remove("visible");
    } else if (event.payload.visible && notificationStore.getActive()) {
      renderActiveNotification(false);
    }
  });

  await listen<OverlayCursorEvent>("overlay:cursor", (event) => {
    renderer?.applyCursorPosition(event.payload.x, event.payload.y);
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

  await listen<RpgSnapshot>("rpg:snapshot", (event) => {
    renderer?.applyRpgSnapshot(event.payload);
    playCombatChimes(event.payload.events);
  });

  await listen<RpgTickDiff>("rpg:tick", (event) => {
    if (renderer?.applyRpgTick(event.payload)) {
      playCombatChimes(event.payload.events);
    }
  });

  await listen<CompanionAction>("companion:action", (event) => {
    renderer?.applyCompanionAction(event.payload);
  });

  await listen<InputPulseEvent>("input:pulse", (event) => {
    renderer?.applyInputPulse(event.payload);
  });

  await listen<AppSettings>("settings:updated", (event) => {
    const s = event.payload;
    sfxConfig = {
      ui_theme: s.general.ui_theme,
      sound_enabled: s.general.sound_enabled,
      volume: s.general.volume,
    };
    resolvedTheme = applyTheme(
      s.general.ui_theme,
      s.general.ui_theme_variant,
    );
    soundEnabled = s.general.sound_enabled;
    soundVolume = s.general.volume;
    cardDurationSecs = Math.max(1, s.notifications.card_duration_secs);
    renderer?.updateVisualSettings({
      spriteScale: s.taskbar.sprite_scale,
      rpgActive: s.rpg.rpg_active,
      showHealthBars: s.rpg.show_health_bars,
      showDamageNumbers: s.rpg.show_damage_numbers,
      canvasPalette: resolvedTheme.canvasPalette,
    });
    syncActiveNotificationPosition();
  });

  await listen<PetAssetMeta>("pet:active_changed", (event) => {
    const nextPet = event.payload;
    void loadImage(nextPet.sprite_url)
      .then((img) => {
        renderer?.updatePetMeta(nextPet, img);
      })
      .catch((err) => {
        console.error("Failed to load switched Pet Pack spritesheet:", err);
      });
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
