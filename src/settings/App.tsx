import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  ActionCenterStatus,
  ActivityStats,
  AppSettings,
  BootstrapPayload,
  DiscoveredPet,
  EquippedItem,
  InventoryItem,
  InventorySnapshot,
  MonitorOption,
  PetState,
  ReminderRecord,
  RpgProfile,
  RpgSnapshot,
} from "../types/ipc.generated";
import { applyTheme } from "../theme/applyTheme";
import { type MenuSfxKind, playMenuSfx } from "../theme/menuAudio";
import "../theme/themes/materia.css";
import { GeneralTab } from "./GeneralTab";
import { PetsTab } from "./PetsTab";
import { RemindersTab } from "./RemindersTab";
import { StatsTab } from "./StatsTab";
import type { PartialSettingsPatch } from "./types";
import "./styles.css";

type SettingsTab = "general" | "pets" | "reminders" | "stats";

export function App() {
  const [tab, setTab] = useState<SettingsTab>("general");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [monitors, setMonitors] = useState<MonitorOption[]>([]);
  const [pets, setPets] = useState<DiscoveredPet[]>([]);
  const [activePetState, setActivePetState] = useState<PetState | null>(null);
  const activePetRef = useRef<PetState | null>(null);
  activePetRef.current = activePetState;
  const [rpgProfile, setRpgProfile] = useState<RpgProfile | null>(null);
  const [inventory, setInventory] = useState<InventoryItem[]>([]);
  const [equipped, setEquipped] = useState<EquippedItem[]>([]);
  const [actionCenterStatus, setActionCenterStatus] =
    useState<ActionCenterStatus>("disabled");
  const [actionCenterAvailable, setActionCenterAvailable] = useState(false);

  const [reminders, setReminders] = useState<ReminderRecord[]>([]);
  const [activityStats, setActivityStats] = useState<ActivityStats | null>(
    null,
  );

  const refreshBootstrap = useCallback(async () => {
    try {
      const [payload, monitorList] = await Promise.all([
        invoke<BootstrapPayload>("bootstrap_state"),
        invoke<MonitorOption[]>("list_monitors").catch(() => []),
      ]);
      setSettings(payload.settings);
      setMonitors(monitorList);
      setPets(payload.discovered_pets);
      setActivePetState(payload.active_pet_state);
      setRpgProfile(payload.rpg_profile);
      setInventory(payload.inventory);
      setEquipped(payload.equipped_items);
      setActionCenterStatus(payload.action_center_status);
      setActionCenterAvailable(payload.action_center_available);
      setError(null);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  const refreshReminders = useCallback(async () => {
    try {
      const list = await invoke<ReminderRecord[]>("list_reminders");
      setReminders(list);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  const refreshStats = useCallback(async () => {
    try {
      const stats = await invoke<ActivityStats>("get_activity_stats", {
        rangeDays: 365,
      });
      setActivityStats(stats);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  const refreshInventory = useCallback(async () => {
    try {
      const snap = await invoke<InventorySnapshot>("get_inventory");
      setInventory(snap.inventory);
      setEquipped(snap.equipped);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    void refreshBootstrap();
    void refreshReminders();
    void refreshStats();

    const unlisteners: Promise<() => void>[] = [
      listen<AppSettings>("settings:updated", (ev) => {
        setSettings(ev.payload);
      }),
      listen<DiscoveredPet[]>("pets:catalog_updated", (ev) => {
        setPets(ev.payload);
      }),
      listen("pet:active_changed", () => {
        void refreshBootstrap();
      }),
      listen<RpgSnapshot>("rpg:snapshot", (ev) => {
        const snap = ev.payload;
        setRpgProfile((prev) =>
          prev
            ? {
                ...prev,
                gold: snap.gold,
                highest_wave: snap.highest_wave,
                total_kills: snap.total_kills,
              }
            : prev,
        );
        const current = activePetRef.current;
        const needsRefresh =
          !current ||
          current.pet_slug !== snap.pet_slug ||
          current.level !== snap.pet_level ||
          snap.events.some(
            (e) => e.kind === "level_up" || e.kind === "loot_claimed",
          );
        setActivePetState((prev) =>
          prev && prev.pet_slug === snap.pet_slug
            ? {
                ...prev,
                level: snap.pet_level,
                xp: snap.pet_xp,
                current_wave: snap.wave,
                hp_current: snap.pet_hp_current,
              }
            : prev,
        );
        if (needsRefresh) {
          void refreshBootstrap();
        }
      }),
    ];

    return () => {
      for (const p of unlisteners) {
        void p.then((unlisten) => unlisten());
      }
    };
  }, [refreshBootstrap, refreshReminders, refreshStats]);

  useEffect(() => {
    if (!settings) return;
    applyTheme(settings.general.ui_theme, settings.general.ui_theme_variant, {
      syncNativeWindow: true,
    });
  }, [settings?.general.ui_theme, settings?.general.ui_theme_variant]);

  const sfx = useCallback(
    (kind: MenuSfxKind) => {
      if (!settings) return;
      playMenuSfx(kind, settings.general);
    },
    [settings],
  );

  const patchSettings = async (patch: PartialSettingsPatch) => {
    try {
      const updated = await invoke<AppSettings>("update_settings", { patch });
      setSettings(updated);
      setError(null);
    } catch (err) {
      sfx("error");
      setError(String(err));
    }
  };

  const handleToggleMode = async () => {
    if (!settings) return;
    try {
      await invoke("set_mode", { rpgActive: !settings.rpg.rpg_active });
      sfx("confirm");
      await refreshBootstrap();
    } catch (err) {
      sfx("error");
      setError(String(err));
    }
  };

  const handleSelectPet = async (slug: string) => {
    try {
      const nextState = await invoke<PetState>("select_active_pet", { slug });
      setActivePetState(nextState);
      sfx("confirm");
      await refreshInventory();
      setError(null);
    } catch (err) {
      sfx("error");
      setError(String(err));
    }
  };

  const handleEquip = async (slot: "weapon" | "charm", itemId: string) => {
    if (!activePetState) return;
    try {
      await invoke<EquippedItem[]>("equip_item", {
        petSlug: activePetState.pet_slug,
        slot,
        itemId: itemId === "" ? null : itemId,
      });
      sfx("confirm");
      await refreshInventory();
      setError(null);
    } catch (err) {
      sfx("error");
      setError(String(err));
    }
  };

  if (loading || !settings) {
    return (
      <div className="settings-shell">
        <div className="settings-content">
          <div className="card">Loading Tap Pet Settings…</div>
        </div>
      </div>
    );
  }

  return (
    <div className="settings-shell">
      <header className="settings-header">
        <div className="settings-brand">
          <h1>Tap Pet — Settings &amp; Stats</h1>
        </div>
        <button
          type="button"
          className={`mode-pill ${settings.rpg.rpg_active ? "rpg" : ""}`}
          onClick={() => void handleToggleMode()}
        >
          {settings.rpg.rpg_active ? "⚔️ Idle RPG Mode" : "🐾 Companion Mode"}
        </button>
      </header>

      <nav className="tabs-bar" role="tablist">
        {(
          [
            ["general", "General & Taskbar"],
            ["pets", "Pets & Equipment"],
            ["reminders", "Reminders & Notifications"],
            ["stats", "Activity Stats"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            className={`tab-btn ${tab === id ? "active" : ""}`}
            onClick={() => {
              if (tab !== id) sfx("cursor");
              setTab(id);
              if (id === "stats") void refreshStats();
              if (id === "pets") void refreshInventory();
              if (id === "reminders") void refreshReminders();
            }}
          >
            {label}
          </button>
        ))}
      </nav>

      <main className="settings-content">
        {error && <div className="error-banner">{error}</div>}

        {tab === "general" && (
          <GeneralTab
            settings={settings}
            monitors={monitors}
            patchSettings={patchSettings}
          />
        )}

        {tab === "pets" && (
          <PetsTab
            settings={settings}
            pets={pets}
            activePetState={activePetState}
            rpgProfile={rpgProfile}
            inventory={inventory}
            equipped={equipped}
            patchSettings={patchSettings}
            onSelectPet={handleSelectPet}
            onEquip={handleEquip}
          />
        )}

        {tab === "reminders" && (
          <RemindersTab
            settings={settings}
            reminders={reminders}
            actionCenterStatus={actionCenterStatus}
            actionCenterAvailable={actionCenterAvailable}
            patchSettings={patchSettings}
            refreshReminders={refreshReminders}
            onError={setError}
            onSfx={sfx}
          />
        )}

        {tab === "stats" && (
          <StatsTab
            settings={settings}
            activityStats={activityStats}
            patchSettings={patchSettings}
          />
        )}
      </main>
    </div>
  );
}
