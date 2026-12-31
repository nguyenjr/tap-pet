import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  HitRect,
  OverlayBootstrapPayload,
  OverlayVisibilityEvent,
} from "../types/ipc.generated";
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

  const bootstrap = await invoke<OverlayBootstrapPayload>("get_overlay_bootstrap");

  const renderer = new OverlayRenderer(
    canvas,
    bootstrap.active_pet,
    bootstrap.settings.taskbar.sprite_scale,
    {
      onHitRectsChanged: (rects: HitRect[]) => {
        void invoke("update_hit_rects", { rects }).catch((err) => {
          console.error("Failed to update hit rects:", err);
        });
      },
    },
  );

  await listen<OverlayVisibilityEvent>("overlay:visibility", (event) => {
    renderer.setVisibility(event.payload.visible);
  });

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
