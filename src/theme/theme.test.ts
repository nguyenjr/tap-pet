import { afterEach, describe, expect, it } from "vitest";
import { applyTheme, THEME_CACHE_KEY } from "./applyTheme";
import { playMenuSfx } from "./menuAudio";
import { resolveThemeSelection, THEME_REGISTRY } from "./registry";

describe("theme registry & applier", () => {
  afterEach(() => {
    if (typeof document !== "undefined") {
      delete document.documentElement.dataset.theme;
      delete document.documentElement.dataset.themeVariant;
    }
    if (typeof localStorage !== "undefined" && typeof localStorage.removeItem === "function") {
      localStorage.removeItem(THEME_CACHE_KEY);
    }
  });

  it("exposes default and materia themes with unique variant ids", () => {
    const ids = THEME_REGISTRY.map((t) => t.id);
    expect(ids).toContain("default");
    expect(ids).toContain("materia");

    const materia = THEME_REGISTRY.find((t) => t.id === "materia");
    expect(materia?.variants?.length).toBe(6);
    const variantIds = materia?.variants?.map((v) => v.id) ?? [];
    expect(new Set(variantIds).size).toBe(variantIds.length);
  });

  it("falls back safely for unknown theme or variant ids", () => {
    const fallbackTheme = resolveThemeSelection("nonexistent", "mako");
    expect(fallbackTheme.theme.id).toBe("default");
    expect(fallbackTheme.variant).toBeNull();

    const fallbackVariant = resolveThemeSelection("materia", "invalid-variant");
    expect(fallbackVariant.theme.id).toBe("materia");
    expect(fallbackVariant.variant?.id).toBe("classic");

    const validVariant = resolveThemeSelection("materia", "mako");
    expect(validVariant.variant?.id).toBe("mako");
  });

  it("sets data-theme attributes and caches to localStorage when DOM exists", () => {
    const resolved = applyTheme("materia", "gold");
    expect(resolved.theme.id).toBe("materia");
    expect(resolved.variant?.id).toBe("gold");

    if (typeof document !== "undefined") {
      expect(document.documentElement.dataset.theme).toBe("materia");
      expect(document.documentElement.dataset.themeVariant).toBe("gold");
    }
    if (typeof localStorage !== "undefined" && typeof localStorage.getItem === "function") {
      expect(JSON.parse(localStorage.getItem(THEME_CACHE_KEY) || "{}")).toEqual({
        theme: "materia",
        variant: "gold",
      });
    }
  });

  it("no-ops menu SFX when disabled, muted, or on default theme", () => {
    expect(
      playMenuSfx("cursor", { ui_theme: "materia", sound_enabled: false, volume: 0.8 }),
    ).toBe(false);
    expect(
      playMenuSfx("cursor", { ui_theme: "materia", sound_enabled: true, volume: 0 }),
    ).toBe(false);
    expect(
      playMenuSfx("cursor", { ui_theme: "default", sound_enabled: true, volume: 0.8 }),
    ).toBe(false);
  });
});
