import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useState } from "react";
import type {
  ActionCenterStatus,
  ActivityStats,
  AppSettings,
  BootstrapPayload,
  DiscoveredPet,
  EquippedItem,
  InventoryItem,
  InventorySnapshot,
  OverlayWidth,
  PetState,
  ReminderInput,
  ReminderRecord,
  RpgProfile,
  RpgSnapshot,
  ScheduleType,
  SettingsPatch,
  TaskbarAnchor,
} from "../types/ipc.generated";
import { ActivityHeatmap } from "./ActivityHeatmap";
import "./styles.css";

type PartialSettingsPatch = {
  [K in keyof SettingsPatch]?: Partial<NonNullable<SettingsPatch[K]>> | null;
};

type SettingsTab = "general" | "pets" | "reminders" | "stats";

function actionCenterBadge(status: ActionCenterStatus): {
  label: string;
  className: string;
} {
  switch (status) {
    case "available":
      return { label: "Action Center: Active", className: "badge badge-ok" };
    case "disabled":
      return { label: "Action Center: Off", className: "badge badge-muted" };
    case "permission_denied":
      return {
        label: "Action Center: Permission Denied",
        className: "badge badge-warn",
      };
    case "no_package_identity":
      return {
        label: "Action Center: Unsigned Build (Unavailable)",
        className: "badge badge-muted",
      };
  }
}

function xpForNextLevel(level: number): number {
  return Math.floor(50 * Math.pow(Math.max(1, level), 1.5));
}

export function App() {
  const [tab, setTab] = useState<SettingsTab>("general");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [pets, setPets] = useState<DiscoveredPet[]>([]);
  const [activePetState, setActivePetState] = useState<PetState | null>(null);
  const [rpgProfile, setRpgProfile] = useState<RpgProfile | null>(null);
  const [inventory, setInventory] = useState<InventoryItem[]>([]);
  const [equipped, setEquipped] = useState<EquippedItem[]>([]);
  const [actionCenterStatus, setActionCenterStatus] =
    useState<ActionCenterStatus>("disabled");
  const [actionCenterAvailable, setActionCenterAvailable] = useState(false);

  const [reminders, setReminders] = useState<ReminderRecord[]>([]);
  const [activityStats, setActivityStats] = useState<ActivityStats | null>(null);

  // Custom Reminder creation form
  const [remTitle, setRemTitle] = useState("");
  const [remBody, setRemBody] = useState("");
  const [remType, setRemType] = useState<ScheduleType>("interval");
  const [remIntervalMins, setRemIntervalMins] = useState(30);
  const [remCronExpr, setRemCronExpr] = useState("09:00");

  // Ignored apps input
  const [ignoredAppsInput, setIgnoredAppsInput] = useState("");

  const refreshBootstrap = useCallback(async () => {
    try {
      const payload = await invoke<BootstrapPayload>("bootstrap_state");
      setSettings(payload.settings);
      setPets(payload.discovered_pets);
      setActivePetState(payload.active_pet_state);
      setRpgProfile(payload.rpg_profile);
      setInventory(payload.inventory);
      setEquipped(payload.equipped_items);
      setActionCenterStatus(payload.action_center_status);
      setActionCenterAvailable(payload.action_center_available);
      setIgnoredAppsInput(payload.settings.notifications.ignored_apps.join(", "));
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
      }),
    ];

    return () => {
      for (const p of unlisteners) {
        void p.then((unlisten) => unlisten());
      }
    };
  }, [refreshBootstrap, refreshReminders, refreshStats]);

  const patchSettings = async (patch: PartialSettingsPatch) => {
    try {
      const updated = await invoke<AppSettings>("update_settings", { patch });
      setSettings(updated);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleToggleMode = async () => {
    if (!settings) return;
    try {
      await invoke("set_mode", { rpgActive: !settings.rpg.rpg_active });
      await refreshBootstrap();
    } catch (err) {
      setError(String(err));
    }
  };

  const handleSelectPet = async (slug: string) => {
    try {
      const nextState = await invoke<PetState>("select_active_pet", { slug });
      setActivePetState(nextState);
      await refreshInventory();
      setError(null);
    } catch (err) {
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
      await refreshInventory();
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleCreateReminder = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!remTitle.trim()) return;
    const input: ReminderInput = {
      id: null,
      title: remTitle.trim(),
      body: remBody.trim() ? remBody.trim() : null,
      schedule_type: remType,
      schedule_expr: remType === "daily_cron" ? remCronExpr.trim() : null,
      timezone: null,
      interval_secs: remType === "interval" ? Math.max(60, remIntervalMins * 60) : null,
      next_fire_at: remType === "once" ? Math.floor(Date.now() / 1000) + Math.max(60, remIntervalMins * 60) : null,
      is_enabled: true,
    };
    try {
      await invoke("upsert_reminder", { reminder: input });
      setRemTitle("");
      setRemBody("");
      await refreshReminders();
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleToggleReminder = async (r: ReminderRecord) => {
    const input: ReminderInput = {
      id: r.id,
      title: r.title,
      body: r.body,
      schedule_type: r.schedule_type,
      schedule_expr: r.schedule_expr,
      timezone: r.timezone,
      interval_secs: r.interval_secs,
      next_fire_at: r.next_fire_at,
      is_enabled: !r.is_enabled,
    };
    try {
      await invoke("upsert_reminder", { reminder: input });
      await refreshReminders();
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDeleteReminder = async (id: number) => {
    try {
      await invoke("delete_reminder", { id });
      await refreshReminders();
    } catch (err) {
      setError(String(err));
    }
  };

  const handleSaveIgnoredApps = async () => {
    const apps = ignoredAppsInput
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    await patchSettings({
      notifications: { ignored_apps: apps },
    });
  };

  const activeEquippedWeapon = useMemo(() => {
    if (!activePetState) return "";
    return (
      equipped.find(
        (e) => e.pet_slug === activePetState.pet_slug && e.slot === "weapon",
      )?.item_id ?? ""
    );
  }, [equipped, activePetState]);

  const activeEquippedCharm = useMemo(() => {
    if (!activePetState) return "";
    return (
      equipped.find(
        (e) => e.pet_slug === activePetState.pet_slug && e.slot === "charm",
      )?.item_id ?? ""
    );
  }, [equipped, activePetState]);

  const activeBonuses = useMemo(() => {
    let atk = 0;
    let def = 0;
    let hp = 0;
    let crit = 0;
    for (const id of [activeEquippedWeapon, activeEquippedCharm]) {
      if (!id) continue;
      const item = inventory.find((i) => i.item_id === id);
      if (item) {
        atk += item.stat_bonus.attack_bonus;
        def += item.stat_bonus.defense_bonus;
        hp += item.stat_bonus.hp_bonus;
        crit += item.stat_bonus.crit_bonus;
      }
    }
    return { atk, def, hp, crit };
  }, [activeEquippedWeapon, activeEquippedCharm, inventory]);

  if (loading || !settings) {
    return (
      <div className="settings-shell">
        <div className="settings-content">
          <div className="card">Loading Tap Pet Settings…</div>
        </div>
      </div>
    );
  }

  const weapons = inventory.filter((i) => i.item_type === "weapon");
  const charms = inventory.filter((i) => i.item_type === "charm");
  const effectiveActionCenterStatus: ActionCenterStatus = actionCenterAvailable
    ? settings.notifications.action_center_mirroring
      ? "available"
      : "disabled"
    : actionCenterStatus;
  const acBadge = actionCenterBadge(effectiveActionCenterStatus);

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
          <>
            <section className="card">
              <h2>Taskbar Overlay Layout</h2>
              <div className="grid-2">
                <div className="field">
                  <label htmlFor="overlay-width">Overlay Width</label>
                  <select
                    id="overlay-width"
                    value={settings.taskbar.width}
                    onChange={(e) =>
                      void patchSettings({
                        taskbar: { width: e.target.value as OverlayWidth },
                      })
                    }
                  >
                    <option value="quarter">Quarter (25%)</option>
                    <option value="half">Half (50%)</option>
                    <option value="full">Full (100%)</option>
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="taskbar-anchor">Taskbar Anchor</label>
                  <select
                    id="taskbar-anchor"
                    value={settings.taskbar.anchor}
                    onChange={(e) =>
                      void patchSettings({
                        taskbar: { anchor: e.target.value as TaskbarAnchor },
                      })
                    }
                  >
                    <option value="system_tray">System Tray (Right)</option>
                    <option value="center">Center</option>
                    <option value="left">Left</option>
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="sprite-scale">
                    Sprite Scale ({Math.round(settings.taskbar.sprite_scale * 100)}%)
                  </label>
                  <input
                    id="sprite-scale"
                    type="range"
                    min={0.15}
                    max={1.0}
                    step={0.05}
                    value={settings.taskbar.sprite_scale}
                    onChange={(e) =>
                      void patchSettings({
                        taskbar: { sprite_scale: parseFloat(e.target.value) },
                      })
                    }
                  />
                </div>

                <div className="field">
                  <label htmlFor="vertical-offset">Vertical Offset (px)</label>
                  <input
                    id="vertical-offset"
                    type="number"
                    value={settings.taskbar.vertical_offset_px}
                    onChange={(e) =>
                      void patchSettings({
                        taskbar: {
                          vertical_offset_px: parseInt(e.target.value, 10) || 0,
                        },
                      })
                    }
                  />
                </div>
              </div>
            </section>

            <section className="card">
              <h2>Behavior &amp; Audio</h2>
              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Launch on Windows Startup</span>
                  <span className="toggle-desc">Start Tap Pet automatically when you sign in.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.general.launch_on_startup}
                  onChange={(e) =>
                    void patchSettings({
                      general: { launch_on_startup: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Hide During Fullscreen</span>
                  <span className="toggle-desc">Automatically hide the Overlay during fullscreen games or videos.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.general.hide_during_fullscreen}
                  onChange={(e) =>
                    void patchSettings({
                      general: { hide_during_fullscreen: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Respect Taskbar Auto-Hide</span>
                  <span className="toggle-desc">Hide the Overlay when the Windows taskbar retracts.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.taskbar.respect_auto_hide}
                  onChange={(e) =>
                    void patchSettings({
                      taskbar: { respect_auto_hide: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Start in Idle RPG Mode</span>
                  <span className="toggle-desc">Automatically launch into Idle RPG Mode instead of Companion Mode.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.rpg.start_in_rpg_mode}
                  onChange={(e) =>
                    void patchSettings({
                      rpg: { start_in_rpg_mode: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Sound Chimes</span>
                  <span className="toggle-desc">Play subtle Web Audio chimes for reminders, loot, and level-ups.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.general.sound_enabled}
                  onChange={(e) =>
                    void patchSettings({
                      general: { sound_enabled: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="field" style={{ marginTop: 10 }}>
                <label htmlFor="sound-volume">
                  Volume ({Math.round(settings.general.volume * 100)}%)
                </label>
                <input
                  id="sound-volume"
                  type="range"
                  min={0}
                  max={1}
                  step={0.05}
                  disabled={!settings.general.sound_enabled}
                  value={settings.general.volume}
                  onChange={(e) =>
                    void patchSettings({
                      general: { volume: parseFloat(e.target.value) },
                    })
                  }
                />
              </div>
            </section>

            <section className="card">
              <h2>Diagnostics</h2>
              <button
                type="button"
                className="btn"
                onClick={() => void invoke("open_logs_folder")}
              >
                Open Logs Folder
              </button>
            </section>
          </>
        )}

        {tab === "pets" && (
          <>
            {rpgProfile && (
              <section className="grid-3">
                <div className="stat-box">
                  <div className="stat-label">Gold</div>
                  <div className="stat-value">{rpgProfile.gold.toLocaleString()}</div>
                </div>
                <div className="stat-box">
                  <div className="stat-label">Highest Wave</div>
                  <div className="stat-value">Wave {rpgProfile.highest_wave}</div>
                </div>
                <div className="stat-box">
                  <div className="stat-label">Total Kills</div>
                  <div className="stat-value">{rpgProfile.total_kills.toLocaleString()}</div>
                </div>
              </section>
            )}

            {activePetState && (
              <section className="card">
                <h2>
                  Active Pet: {activePetState.pet_slug} · Level {activePetState.level} · Wave{" "}
                  {activePetState.current_wave}
                </h2>
                <div style={{ marginBottom: 12 }}>
                  <div className="stat-label" style={{ marginBottom: 4 }}>
                    XP: {activePetState.xp} / {xpForNextLevel(activePetState.level)}
                  </div>
                  <div className="xp-bar-track">
                    <div
                      className="xp-bar-fill"
                      style={{
                        width: `${Math.min(
                          100,
                          Math.round(
                            (activePetState.xp / Math.max(1, xpForNextLevel(activePetState.level))) *
                              100,
                          ),
                        )}%`,
                      }}
                    />
                  </div>
                </div>
                <div className="grid-4">
                  <div className="stat-box">
                    <div className="stat-label">Max HP</div>
                    <div className="stat-value">
                      {activePetState.hp_max + activeBonuses.hp}
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Attack</div>
                    <div className="stat-value">
                      {activePetState.base_attack + activeBonuses.atk}
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Defense</div>
                    <div className="stat-value">
                      {activePetState.base_defense + activeBonuses.def}
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Crit Chance</div>
                    <div className="stat-value">
                      {Math.round(
                        Math.min(0.95, activePetState.crit_chance + activeBonuses.crit) * 100,
                      )}
                      %
                    </div>
                  </div>
                </div>
              </section>
            )}

            <section className="card">
              <h2>Equipment Slots</h2>
              <div className="grid-2">
                <div className="field">
                  <label htmlFor="equip-weapon">Weapon</label>
                  <select
                    id="equip-weapon"
                    value={activeEquippedWeapon}
                    onChange={(e) => void handleEquip("weapon", e.target.value)}
                  >
                    <option value="">— None —</option>
                    {weapons.map((item) => (
                      <option key={item.item_id} value={item.item_id}>
                        {item.name} (+{item.stat_bonus.attack_bonus} ATK) [
                        {item.quantity - item.equipped_count}/{item.quantity} free]
                      </option>
                    ))}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="equip-charm">Charm</label>
                  <select
                    id="equip-charm"
                    value={activeEquippedCharm}
                    onChange={(e) => void handleEquip("charm", e.target.value)}
                  >
                    <option value="">— None —</option>
                    {charms.map((item) => (
                      <option key={item.item_id} value={item.item_id}>
                        {item.name} (+{item.stat_bonus.defense_bonus} DEF, +
                        {item.stat_bonus.hp_bonus} HP) [
                        {item.quantity - item.equipped_count}/{item.quantity} free]
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            </section>

            <section className="card">
              <h2>Discovered Pet Packs</h2>
              <div className="pet-roster">
                {pets.map((pet) => {
                  const isActive = pet.slug === settings.pet.active_pet_slug;
                  return (
                    <div
                      key={pet.slug}
                      className={`pet-card ${isActive ? "active" : ""}`}
                    >
                      <div className="row-inline" style={{ justifyContent: "space-between" }}>
                        <strong>{pet.display_name}</strong>
                        <span
                          className={
                            pet.is_available ? "badge badge-ok" : "badge badge-warn"
                          }
                        >
                          {pet.is_available ? "Available" : "Missing"}
                        </span>
                      </div>
                      <span className="toggle-desc">
                        slug: {pet.slug} · atlas v{pet.atlas_version}
                      </span>
                      <button
                        type="button"
                        className={`btn ${isActive ? "btn-primary" : ""}`}
                        disabled={!pet.is_available || isActive}
                        onClick={() => void handleSelectPet(pet.slug)}
                      >
                        {isActive ? "Active Pet" : "Select Pet"}
                      </button>
                    </div>
                  );
                })}
              </div>
            </section>

            <section className="card">
              <h2>Idle RPG Options</h2>
              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Auto-Advance Waves</span>
                  <span className="toggle-desc">Automatically progress to the next Wave after clearing Enemies.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.rpg.auto_advance_waves}
                  onChange={(e) =>
                    void patchSettings({
                      rpg: { auto_advance_waves: e.target.checked },
                    })
                  }
                />
              </div>
              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Show Health Bars</span>
                  <span className="toggle-desc">Render compact HP bars above the Pet and Enemies.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.rpg.show_health_bars}
                  onChange={(e) =>
                    void patchSettings({
                      rpg: { show_health_bars: e.target.checked },
                    })
                  }
                />
              </div>
              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Show Floating Damage Numbers</span>
                  <span className="toggle-desc">Display animated damage, crit, and level-up numbers on the Overlay.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.rpg.show_damage_numbers}
                  onChange={(e) =>
                    void patchSettings({
                      rpg: { show_damage_numbers: e.target.checked },
                    })
                  }
                />
              </div>
            </section>
          </>
        )}

        {tab === "reminders" && (
          <>
            <section className="card">
              <div className="row-inline" style={{ justifyContent: "space-between", marginBottom: 12 }}>
                <h2 style={{ margin: 0 }}>Windows Action Center Mirroring</h2>
                <span className={acBadge.className}>{acBadge.label}</span>
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Mirror Action Center Toasts</span>
                  <span className="toggle-desc">Relay Windows notifications above the Pet (requires Package Identity &amp; OS permission).</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.notifications.action_center_mirroring}
                  disabled={!actionCenterAvailable && !settings.notifications.action_center_mirroring}
                  onChange={(e) =>
                    void patchSettings({
                      notifications: { action_center_mirroring: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Respect Typing Pause</span>
                  <span className="toggle-desc">Defer notifications until 3s of typing idle (60s max deferral cap).</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.notifications.respect_typing_pause}
                  onChange={(e) =>
                    void patchSettings({
                      notifications: { respect_typing_pause: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Log Mirrored Notifications</span>
                  <span className="toggle-desc">Opt-in rolling history for mirrored Windows toasts (pruned to 7 days / 500 rows).</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.notifications.log_mirrored_notifications}
                  onChange={(e) =>
                    void patchSettings({
                      notifications: { log_mirrored_notifications: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="field" style={{ marginTop: 10 }}>
                <label htmlFor="ignored-apps">Ignored Apps (comma-separated app names or AUMIDs)</label>
                <div className="row-inline">
                  <input
                    id="ignored-apps"
                    type="text"
                    style={{ flex: 1 }}
                    value={ignoredAppsInput}
                    placeholder="e.g. Slack, Discord, Microsoft.Teams"
                    onChange={(e) => setIgnoredAppsInput(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn"
                    onClick={() => void handleSaveIgnoredApps()}
                  >
                    Save
                  </button>
                </div>
              </div>
            </section>

            <section className="card">
              <h2>Built-in Wellness Reminders</h2>
              <div className="grid-2">
                <div className="field">
                  <label className="row-inline">
                    <input
                      type="checkbox"
                      checked={settings.notifications.hydration_enabled}
                      onChange={(e) =>
                        void patchSettings({
                          notifications: { hydration_enabled: e.target.checked },
                        })
                      }
                    />
                    <span>Hydration Reminder (mins)</span>
                  </label>
                  <input
                    type="number"
                    min={1}
                    value={settings.notifications.hydration_interval_mins}
                    onChange={(e) =>
                      void patchSettings({
                        notifications: {
                          hydration_interval_mins: Math.max(1, parseInt(e.target.value, 10) || 45),
                        },
                      })
                    }
                  />
                </div>

                <div className="field">
                  <label className="row-inline">
                    <input
                      type="checkbox"
                      checked={settings.notifications.break_enabled}
                      onChange={(e) =>
                        void patchSettings({
                          notifications: { break_enabled: e.target.checked },
                        })
                      }
                    />
                    <span>Break Reminder (mins)</span>
                  </label>
                  <input
                    type="number"
                    min={1}
                    value={settings.notifications.break_interval_mins}
                    onChange={(e) =>
                      void patchSettings({
                        notifications: {
                          break_interval_mins: Math.max(1, parseInt(e.target.value, 10) || 60),
                        },
                      })
                    }
                  />
                </div>
              </div>
            </section>

            <section className="card">
              <h2>Custom Reminders</h2>
              <form onSubmit={(e) => void handleCreateReminder(e)} style={{ marginBottom: 14 }}>
                <div className="grid-2" style={{ marginBottom: 8 }}>
                  <div className="field">
                    <label htmlFor="rem-title">Title</label>
                    <input
                      id="rem-title"
                      type="text"
                      placeholder="Stand up and stretch"
                      value={remTitle}
                      onChange={(e) => setRemTitle(e.target.value)}
                      required
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="rem-body">Body (optional)</label>
                    <input
                      id="rem-body"
                      type="text"
                      placeholder="Take a 2-minute walk"
                      value={remBody}
                      onChange={(e) => setRemBody(e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="rem-type">Schedule</label>
                    <select
                      id="rem-type"
                      value={remType}
                      onChange={(e) => setRemType(e.target.value as ScheduleType)}
                    >
                      <option value="interval">Repeating Interval</option>
                      <option value="once">One-Time (from now)</option>
                      <option value="daily_cron">Daily Time / Cron</option>
                    </select>
                  </div>
                  {remType === "daily_cron" ? (
                    <div className="field">
                      <label htmlFor="rem-expr">Time (HH:MM or 5-field cron)</label>
                      <input
                        id="rem-expr"
                        type="text"
                        value={remCronExpr}
                        onChange={(e) => setRemCronExpr(e.target.value)}
                      />
                    </div>
                  ) : (
                    <div className="field">
                      <label htmlFor="rem-mins">Minutes</label>
                      <input
                        id="rem-mins"
                        type="number"
                        min={1}
                        value={remIntervalMins}
                        onChange={(e) =>
                          setRemIntervalMins(Math.max(1, parseInt(e.target.value, 10) || 15))
                        }
                      />
                    </div>
                  )}
                </div>
                <button type="submit" className="btn btn-primary">
                  Add Custom Reminder
                </button>
              </form>

              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {reminders.length === 0 ? (
                  <span className="toggle-desc">No Custom Reminders configured yet.</span>
                ) : (
                  reminders.map((r) => (
                    <div key={r.id} className="reminder-item">
                      <div>
                        <strong>{r.title}</strong>
                        {r.body && <div className="toggle-desc">{r.body}</div>}
                        <div className="toggle-desc">
                          {r.schedule_type}
                          {r.interval_secs ? ` · every ${Math.round(r.interval_secs / 60)}m` : ""}
                          {r.schedule_expr ? ` · ${r.schedule_expr}` : ""}
                        </div>
                      </div>
                      <div className="row-inline">
                        <input
                          type="checkbox"
                          checked={r.is_enabled}
                          onChange={() => void handleToggleReminder(r)}
                        />
                        <button
                          type="button"
                          className="btn btn-danger"
                          onClick={() => void handleDeleteReminder(r.id)}
                        >
                          Delete
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </section>
          </>
        )}

        {tab === "stats" && (
          <>
            {activityStats && (
              <>
                <section className="grid-4">
                  <div className="stat-box">
                    <div className="stat-label">Total Keystrokes</div>
                    <div className="stat-value">
                      {activityStats.total_keys.toLocaleString()}
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Total Mouse Clicks</div>
                    <div className="stat-value">
                      {activityStats.total_clicks.toLocaleString()}
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Companion Mode</div>
                    <div className="stat-value" style={{ fontSize: 14 }}>
                      {activityStats.companion_keys.toLocaleString()}k ·{" "}
                      {activityStats.companion_clicks.toLocaleString()}c
                    </div>
                  </div>
                  <div className="stat-box">
                    <div className="stat-label">Idle RPG Mode</div>
                    <div className="stat-value" style={{ fontSize: 14 }}>
                      {activityStats.rpg_keys.toLocaleString()}k ·{" "}
                      {activityStats.rpg_clicks.toLocaleString()}c
                    </div>
                  </div>
                </section>

                <ActivityHeatmap stats={activityStats} />
              </>
            )}

            <section className="card">
              <h2>Privacy-First Input Tracking</h2>
              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Enable Input Tracking</span>
                  <span className="toggle-desc">Counts aggregate keystrokes &amp; clicks only (zero key codes, characters, or coordinates).</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.input_tracking.enabled}
                  onChange={(e) =>
                    void patchSettings({
                      input_tracking: { enabled: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Count Keystrokes</span>
                  <span className="toggle-desc">Include keyboard events in Input Buckets.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.input_tracking.count_keystrokes}
                  onChange={(e) =>
                    void patchSettings({
                      input_tracking: { count_keystrokes: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Count Mouse Clicks</span>
                  <span className="toggle-desc">Include mouse button clicks in Input Buckets.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.input_tracking.count_mouse_clicks}
                  onChange={(e) =>
                    void patchSettings({
                      input_tracking: { count_mouse_clicks: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="toggle-row">
                <div className="toggle-meta">
                  <span className="toggle-title">Ignore Key Auto-Repeat</span>
                  <span className="toggle-desc">Count a held key once instead of repeating while held.</span>
                </div>
                <input
                  type="checkbox"
                  checked={settings.input_tracking.ignore_key_repeat}
                  onChange={(e) =>
                    void patchSettings({
                      input_tracking: { ignore_key_repeat: e.target.checked },
                    })
                  }
                />
              </div>

              <div className="field" style={{ marginTop: 10, maxWidth: 240 }}>
                <label htmlFor="max-inputs">Max Combined Inputs / Second</label>
                <input
                  id="max-inputs"
                  type="number"
                  min={1}
                  max={100}
                  value={settings.input_tracking.max_inputs_per_sec}
                  onChange={(e) =>
                    void patchSettings({
                      input_tracking: {
                        max_inputs_per_sec: Math.max(1, parseInt(e.target.value, 10) || 15),
                      },
                    })
                  }
                />
              </div>
            </section>
          </>
        )}
      </main>
    </div>
  );
}
