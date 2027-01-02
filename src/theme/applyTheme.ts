import type { UiTheme } from "../types/ipc.generated";
import { type ResolvedTheme, resolveThemeSelection } from "./registry";

export const THEME_CACHE_KEY = "tap-pet:ui-theme";

export interface ApplyThemeOptions {
  /** Sync Tauri's native window titlebar theme (Settings window only). */
  syncNativeWindow?: boolean;
}

export function applyTheme(
  themeId: UiTheme | string | null | undefined,
  variantId: string | null | undefined,
  options: ApplyThemeOptions = {},
): ResolvedTheme {
  const resolved = resolveThemeSelection(themeId, variantId);

  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.dataset.theme = resolved.theme.id;
    if (resolved.variant) {
      root.dataset.themeVariant = resolved.variant.id;
    } else {
      delete root.dataset.themeVariant;
    }
    root.style.colorScheme = resolved.theme.colorScheme;
  }

  if (typeof localStorage !== "undefined" && typeof localStorage.setItem === "function") {
    try {
      localStorage.setItem(
        THEME_CACHE_KEY,
        JSON.stringify({
          theme: resolved.theme.id,
          variant: resolved.variant?.id ?? null,
        }),
      );
    } catch {
      // Ignore storage failures in restricted WebViews
    }
  }

  if (options.syncNativeWindow && typeof window !== "undefined") {
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) =>
        getCurrentWindow().setTheme(resolved.theme.colorScheme),
      )
      .catch(() => {
        // Not running inside a Tauri WebView (e.g., browser dev / tests)
      });
  }

  return resolved;
}
