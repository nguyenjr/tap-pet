import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  AppSettings,
  DiscoveredPet,
  EquippedItem,
  ImportPetPackResult,
  InventoryItem,
  PetState,
  RpgProfile,
} from "../types/ipc.generated";
import { computeThumbnailSourceRect } from "./thumbnail";
import { type PatchSettingsFn, xpForNextLevel } from "./types";

function PetThumbnail({ pet }: { pet: DiscoveredPet }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !pet.is_available) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      const { sx, sy, sw, sh } = computeThumbnailSourceRect(
        img.naturalWidth,
        img.naturalHeight,
        pet.atlas_version,
      );
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(img, sx, sy, sw, sh, 0, 0, canvas.width, canvas.height);
    };
    img.src = `pet-asset://localhost/${pet.slug}/${pet.sprite_file}`;
    return () => {
      cancelled = true;
    };
  }, [pet.slug, pet.sprite_file, pet.is_available, pet.atlas_version]);

  return (
    <canvas
      ref={canvasRef}
      width={48}
      height={52}
      style={{
        width: 48,
        height: 52,
        borderRadius: 6,
        background: "rgba(255, 255, 255, 0.04)",
        flexShrink: 0,
      }}
    />
  );
}

interface PetsTabProps {
  settings: AppSettings;
  pets: DiscoveredPet[];
  activePetState: PetState | null;
  rpgProfile: RpgProfile | null;
  inventory: InventoryItem[];
  equipped: EquippedItem[];
  patchSettings: PatchSettingsFn;
  onSelectPet: (slug: string) => Promise<void>;
  onEquip: (slot: "weapon" | "charm", itemId: string) => Promise<void>;
}

export function PetsTab({
  settings,
  pets,
  activePetState,
  rpgProfile,
  inventory,
  equipped,
  patchSettings,
  onSelectPet,
  onEquip,
}: PetsTabProps) {
  const [newWatchDir, setNewWatchDir] = useState("");
  const [importMessage, setImportMessage] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [pendingOverwrite, setPendingOverwrite] = useState<{
    sourceDir: string;
    slug: string;
    displayName: string;
  } | null>(null);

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

  const weapons = inventory.filter((i) => i.item_type === "weapon");
  const charms = inventory.filter((i) => i.item_type === "charm");

  const handleAddWatchDir = async (overridePath?: string) => {
    const trimmed = (overridePath ?? newWatchDir).trim();
    if (!trimmed) return;
    const existing = settings.pet.watch_directories;
    if (!existing.includes(trimmed)) {
      await patchSettings({
        pet: { watch_directories: [...existing, trimmed] },
      });
    }
    if (!overridePath) {
      setNewWatchDir("");
    }
  };

  const handleBrowseWatchDir = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Pet Pack Watch Directory",
    });
    if (typeof selected === "string" && selected.trim()) {
      await handleAddWatchDir(selected);
    }
  };

  const runPetPackImport = async (sourceDir: string, overwrite: boolean) => {
    setImportError(null);
    setImportMessage(null);
    try {
      const res = await invoke<ImportPetPackResult>("import_pet_pack", {
        sourceDir,
        overwrite,
      });
      if (res.status === "needs_overwrite") {
        setPendingOverwrite({
          sourceDir,
          slug: res.slug,
          displayName: res.display_name,
        });
      } else {
        setPendingOverwrite(null);
        setImportMessage(
          `Imported "${res.display_name}" (${res.slug}) into ${res.target_dir ?? "watch folder"}.`,
        );
      }
    } catch (err) {
      setPendingOverwrite(null);
      setImportError(String(err));
    }
  };

  const handleImportPetPack = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Pet Pack Folder (containing pet.json)",
    });
    if (typeof selected === "string" && selected.trim()) {
      await runPetPackImport(selected, false);
    }
  };

  const handleRemoveWatchDir = async (dir: string) => {
    const next = settings.pet.watch_directories.filter((d) => d !== dir);
    await patchSettings({ pet: { watch_directories: next } });
  };

  const handleToggleExcludedEnemy = async (slug: string, excluded: boolean) => {
    const current = settings.rpg.excluded_enemy_slugs;
    const next = excluded
      ? Array.from(new Set([...current, slug]))
      : current.filter((s) => s !== slug);
    await patchSettings({ rpg: { excluded_enemy_slugs: next } });
  };

  return (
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
            <div className="stat-value">
              {rpgProfile.total_kills.toLocaleString()}
            </div>
          </div>
        </section>
      )}

      {activePetState && (
        <section className="card">
          <h2>
            Active Pet: {activePetState.pet_slug} · Level {activePetState.level}{" "}
            · Wave {activePetState.current_wave}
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
                      (activePetState.xp /
                        Math.max(1, xpForNextLevel(activePetState.level))) *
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
                  Math.min(
                    0.95,
                    activePetState.crit_chance + activeBonuses.crit,
                  ) * 100,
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
              onChange={(e) => void onEquip("weapon", e.target.value)}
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
              onChange={(e) => void onEquip("charm", e.target.value)}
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
        <div
          className="row-inline"
          style={{ justifyContent: "space-between", marginBottom: 12 }}
        >
          <h2 style={{ margin: 0 }}>Discovered Pet Packs</h2>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleImportPetPack()}
          >
            Import Pet Pack…
          </button>
        </div>

        {pendingOverwrite && (
          <div className="banner banner-error" style={{ marginBottom: 12 }}>
            <div>
              A Pet Pack with slug <code>{pendingOverwrite.slug}</code> (
              {pendingOverwrite.displayName}) already exists. Overwrite it?
            </div>
            <div className="row-inline" style={{ marginTop: 8 }}>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() =>
                  void runPetPackImport(pendingOverwrite.sourceDir, true)
                }
              >
                Overwrite
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => setPendingOverwrite(null)}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {importError && (
          <div className="banner banner-error" style={{ marginBottom: 12 }}>
            {importError}
          </div>
        )}
        {importMessage && (
          <div
            className="banner"
            style={{
              marginBottom: 12,
              background: "rgba(46, 204, 113, 0.14)",
              borderColor: "rgba(46, 204, 113, 0.35)",
            }}
          >
            {importMessage}
          </div>
        )}

        <div className="pet-roster">
          {pets.map((pet) => {
            const isActive = pet.slug === settings.pet.active_pet_slug;
            return (
              <div
                key={pet.slug}
                className={`pet-card ${isActive ? "active" : ""}`}
              >
                <div className="row-inline" style={{ gap: 10 }}>
                  <PetThumbnail pet={pet} />
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div
                      className="row-inline"
                      style={{ justifyContent: "space-between" }}
                    >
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
                      {pet.slug} · v{pet.atlas_version}
                      {pet.kind ? ` · ${pet.kind}` : ""}
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  className={`btn ${isActive ? "btn-primary" : ""}`}
                  disabled={!pet.is_available || isActive}
                  onClick={() => void onSelectPet(pet.slug)}
                >
                  {isActive ? "Active Pet" : "Select Pet"}
                </button>
              </div>
            );
          })}
        </div>
      </section>

      <section className="card">
        <h2>Custom Pet Pack Watch Directories</h2>
        <p className="toggle-desc" style={{ marginBottom: 10 }}>
          In addition to <code>~/.codex/pets</code> and{" "}
          <code>~/.petdex/pets</code>, add local folders containing Pet Packs.
        </p>
        <div className="row-inline" style={{ marginBottom: 10 }}>
          <input
            type="text"
            style={{ flex: 1 }}
            placeholder="e.g. C:\Users\You\MyPets"
            value={newWatchDir}
            onChange={(e) => setNewWatchDir(e.target.value)}
          />
          <button
            type="button"
            className="btn"
            onClick={() => void handleBrowseWatchDir()}
          >
            Browse…
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => void handleAddWatchDir()}
          >
            Add Folder
          </button>
        </div>
        {settings.pet.watch_directories.length === 0 ? (
          <span className="toggle-desc">No custom watch directories added.</span>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {settings.pet.watch_directories.map((dir) => (
              <div key={dir} className="reminder-item">
                <span>{dir}</span>
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => void handleRemoveWatchDir(dir)}
                >
                  Remove
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="card">
        <h2>Idle RPG Options</h2>
        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Auto-Advance Waves</span>
            <span className="toggle-desc">
              Automatically progress to the next Wave after clearing Enemies.
            </span>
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
            <span className="toggle-desc">
              Render compact HP bars above the Pet and Enemies.
            </span>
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
            <span className="toggle-desc">
              Display animated damage, crit, and level-up numbers on the
              Overlay.
            </span>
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

        {pets.length > 0 && (
          <div className="field" style={{ marginTop: 12 }}>
            <label>Excluded Enemy Pet Packs</label>
            <span className="toggle-desc" style={{ marginBottom: 6 }}>
              Checked Pet Packs will not spawn as Enemies in Idle RPG Waves.
            </span>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 10 }}>
              {pets.map((pet) => {
                const isExcluded = settings.rpg.excluded_enemy_slugs.includes(
                  pet.slug,
                );
                return (
                  <label key={pet.slug} className="row-inline">
                    <input
                      type="checkbox"
                      checked={isExcluded}
                      onChange={(e) =>
                        void handleToggleExcludedEnemy(
                          pet.slug,
                          e.target.checked,
                        )
                      }
                    />
                    <span>{pet.display_name}</span>
                  </label>
                );
              })}
            </div>
          </div>
        )}
      </section>
    </>
  );
}
