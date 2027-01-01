# Tap Pet — Consolidated Architecture Specification

* **Working Title:** **Tap Pet** (`tap-pet` / `TapPet`)
* **Subtitle:** *Taskbar Companion & Idle RPG*
* **Target Platform:** Windows 10 / 11 (x64)
* **Tech Stack:** **Tauri v2** (Rust backend + dual-entry Vite TypeScript frontend: zero-framework Canvas 2D Overlay, React Settings & Stats window), SQLite (WAL), JSON
* **Domain Glossary:** [GLOSSARY.md](../GLOSSARY.md)
* **ADRs:** [docs/adr/](adr/)

---

## 1. Locked Architectural Decisions

### Windowing, Click-Through, and Display Topology
* **Dynamic Click-Through ([ADR-0002](adr/0002-dynamic-click-through-polling.md)):** Keep the Overlay click-through (`WS_EX_TRANSPARENT`) by default; poll `GetCursorPos` at 20–30 Hz in Rust and toggle `WS_EX_TRANSPARENT` off only when the cursor enters an interactive `HitRect`, applying a **4 logical px exit hysteresis pad** to prevent 1px border flicker.
* **Configurable Overlay Width & Anchoring:** Support `OverlayWidth` (`Full`, `Half`, `Quarter` of target monitor taskbar width) aligned horizontally via `TaskbarAnchor` (`SystemTray` = right, `Center` = centered, `Left` = left), with a fixed logical height on the bottom taskbar edge (falling back to the bottom of the monitor work area if docked elsewhere).
* **Mixed-DPI Coordinate Contract:** The frontend always sends `HitRect`s in **window-local logical CSS pixels**. Rust is the single source of truth for converting them into physical virtual-screen rects using the Overlay's current Win32 origin and per-monitor DPI scale factor (recomputing on move, display change, or `WM_DPICHANGED`).
* **Monitor Identification & Display Lifecycle:** Store a stable Win32 display device name or EDID-derived ID (`monitor_id: Option<String>`), falling back to `MONITOR_DEFAULTTOPRIMARY` if disconnected. Re-resolve geometry on monitor plug/unplug, resolution/DPI changes, and Explorer restart (`TaskbarCreated`).
* **Fullscreen Detection:** Tiered detection combining `SHQueryUserNotificationState` (`QUNS_BUSY` / `QUNS_RUNNING_D3D_FULL_SCREEN`) with a foreground window bounds check against the target monitor's full rect (excluding desktop shell windows).

### Pure Domain Engines & Platform Seams
* **Thin Win32 Trait Adapters ([ADR-0005](adr/0005-pure-engines-behind-platform-traits.md)):** Isolate all Windows APIs, clocks, and randomness behind small Rust traits (`Clock`, `RngSource`, `DisplayProbe`, `FullscreenProbe`, `IdleProbe`, `NotificationBridge`) so geometry, hit-testing, RPG simulation, notification gating, input rate-limiting, and `pet-asset://` security resolution are 100% pure Rust and deterministically unit-testable in `cargo test`.

### Windows Package Identity and Distribution
* **Packaging & Graceful Degradation ([ADR-0003](adr/0003-nsis-with-optional-sparse-msix.md)):** Distribute via Tauri's standard NSIS installer with an optional sparse MSIX package registration script for `UserNotificationListener`. Detect Package Identity and `UserNotificationListenerAccessStatus::Allowed` at startup; degrade gracefully to Built-in and Custom Reminders when unsigned or denied.

### Simulation Architecture, IPC & Lifecycle
* **Rust-Authoritative Simulation ([ADR-0001](adr/0001-rust-authoritative-simulation.md)):** Run the 2 Hz Idle RPG loop, Wave progression, and SQLite writes in Rust; emit compact deltas to the frontend for 60 fps Canvas 2D interpolation.
* **Visibility Resync & Ordering:** Attach a monotonic `seq: u64` to `rpg:snapshot` and `rpg:tick`. Emit a full `rpg:snapshot` on every `overlay:visibility` `false -> true` transition, mode switch, and Pet switch; discard stale ticks (`tick.seq < snapshot.seq`) on the frontend.
* **Typed IPC via `ts-rs`:** Derive `ts_rs::TS` on Rust IPC payload types to generate TypeScript interfaces automatically and verify zero drift in CI.
* **Reactive Settings & Ordered Shutdown:** Broadcast immutable `Arc<AppSettings>` snapshots over `tokio::sync::watch::channel` so subsystems react immediately without polling locks, and coordinate shutdown with a `CancellationToken`. Clamp elapsed deltas on system sleep/wake so resume never bursts missed reminders or simulates hours of offline combat.
* **Single Instance & Runtime Storage:** Enforce single-instance via `tauri-plugin-single-instance` (focusing/opening Settings & Stats on second launch). Store `settings.json`, `tappet.db`, and rolling `tracing` logs (5-day cap, zero PII) in `app_local_data_dir()`.

### Persistence & Input Tracking
* **Single SQLite Actor ([ADR-0006](adr/0006-single-sqlite-actor-for-reads-and-writes.md)):** Route all `tappet.db` reads and writes through one dedicated SQLite actor thread (WAL mode) with embedded, transactional forward-only SQL migrations tracked by `PRAGMA user_version`.
* **Raw Input Only ([ADR-0004](adr/0004-raw-input-dedicated-thread.md)):** Capture global keystroke and click counts strictly via `WM_INPUT` (`RIDEV_INPUTSINK`) on a dedicated `HWND_MESSAGE` thread, discarding key codes, characters, and cursor coordinates immediately in the callback. Fall back to `GetLastInputInfo` for `respect_typing_pause` when `input_tracking.enabled` is `false`.

---

## 2. Hybrid Persistence Architecture

1. **`settings.json`** — Human-readable, versioned preferences updated with atomic write-then-rename saves. On JSON parse corruption, rename to `settings.json.bak.<timestamp>`, load defaults, and surface a warning card.
2. **`tappet.db` (SQLite)** — ACID-safe database (WAL mode) managed by a single actor thread for Pet Packs, Pet progression, global RPG economy, inventory/equipment, Custom Reminders, notification history, and Input Buckets.

### 2.1 `settings.json` — Rust `serde` Structs

All structs derive `#[serde(default)]` and `ts_rs::TS` for backward compatibility and TypeScript generation.

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarAnchor {
    SystemTray,
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum OverlayWidth {
    Full,
    Half,
    Quarter,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct TaskbarSettings {
    /// Stable Win32 display device name or EDID-derived ID (None = primary display)
    pub monitor_id: Option<String>,
    /// Overlay strip width relative to the target monitor's taskbar
    pub width: OverlayWidth,
    /// Horizontal anchor region for Half/Quarter widths and Companion Mode idling
    pub anchor: TaskbarAnchor,
    /// Pixel offset above taskbar top edge
    pub vertical_offset_px: i32,
    /// Scale multiplier for 192x208 Codex/Petdex sprites (e.g., 0.25 = 48x52 px)
    pub sprite_scale: f32,
    /// Stay hidden when taskbar auto-hides
    pub respect_auto_hide: bool,
}
```

Other settings groups match the v1.0 contract (`GeneralSettings`, `PetSettings` with `active_pet_slug: "default"`, `NotificationSettings` with `hydration_interval_mins`/`break_interval_mins` driving in-memory Built-in Reminders, `InputTrackingSettings` with combined `max_inputs_per_sec: 15`, and `RpgSettings`).

### 2.2 `tappet.db` — SQLite Schema (Migration v1)

Tracked via `PRAGMA user_version = 1;` inside an atomic startup transaction.

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;

-- 1. Discovered Pet Packs (bundled "default" + local watch dirs; soft-delete via is_available)
CREATE TABLE IF NOT EXISTS discovered_pets (
    slug          TEXT PRIMARY KEY,
    display_name  TEXT NOT NULL,
    source_path   TEXT NOT NULL, -- "bundled://default" or canonical directory path
    atlas_version INTEGER NOT NULL DEFAULT 1, -- 1 (8x9) or 2 (8x11)
    sprite_file   TEXT NOT NULL,
    kind          TEXT,
    is_available  INTEGER NOT NULL DEFAULT 1, -- 0 = folder missing/unmounted, 1 = available
    is_unlocked   INTEGER NOT NULL DEFAULT 1, -- forward-compatible hook (always 1 in v1.0)
    use_as_enemy  INTEGER NOT NULL DEFAULT 1,
    last_seen_at  INTEGER NOT NULL
);

-- 2. Persistent Pet Progression (per-Pet current_wave; no ON DELETE CASCADE)
CREATE TABLE IF NOT EXISTS pet_state (
    pet_slug      TEXT PRIMARY KEY REFERENCES discovered_pets(slug),
    level         INTEGER NOT NULL DEFAULT 1,
    xp            INTEGER NOT NULL DEFAULT 0,
    current_wave  INTEGER NOT NULL DEFAULT 1,
    hp_current    INTEGER NOT NULL DEFAULT 100,
    hp_max        INTEGER NOT NULL DEFAULT 100,
    base_attack   INTEGER NOT NULL DEFAULT 10,
    base_defense  INTEGER NOT NULL DEFAULT 2,
    crit_chance   REAL    NOT NULL DEFAULT 0.05,
    total_wins    INTEGER NOT NULL DEFAULT 0,
    total_losses  INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
);

-- 3. Global RPG Economy & Records (Singleton row id = 1)
CREATE TABLE IF NOT EXISTS rpg_profile (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    gold           INTEGER NOT NULL DEFAULT 0,
    focus_shards   INTEGER NOT NULL DEFAULT 0, -- post-MVP placeholder
    highest_wave   INTEGER NOT NULL DEFAULT 1,
    total_kills    INTEGER NOT NULL DEFAULT 0,
    updated_at     INTEGER NOT NULL
);

INSERT OR IGNORE INTO rpg_profile (id, gold, focus_shards, highest_wave, total_kills, updated_at)
VALUES (1, 0, 0, 1, 0, strftime('%s', 'now'));

-- 4. Stackable Equipment Inventory
CREATE TABLE IF NOT EXISTS inventory_items (
    item_id         TEXT PRIMARY KEY,
    item_type       TEXT NOT NULL, -- 'weapon', 'charm' in v1.0 ('consumable', 'cosmetic' placeholders)
    name            TEXT NOT NULL,
    quantity        INTEGER NOT NULL DEFAULT 1,
    stat_bonus_json TEXT,
    acquired_at     INTEGER NOT NULL
);

-- 5. Per-Pet Equipped Assignments (Rust enforces total equipped count <= inventory_items.quantity)
CREATE TABLE IF NOT EXISTS equipped_items (
    pet_slug    TEXT NOT NULL REFERENCES discovered_pets(slug),
    slot        TEXT NOT NULL, -- 'weapon', 'charm' in v1.0 ('cosmetic' placeholder)
    item_id     TEXT NOT NULL REFERENCES inventory_items(item_id) ON DELETE CASCADE,
    equipped_at INTEGER NOT NULL,
    PRIMARY KEY (pet_slug, slot)
);

-- 6. Privacy-First Input Buckets (split by mode)
CREATE TABLE IF NOT EXISTS input_buckets (
    bucket_start  INTEGER NOT NULL,
    rpg_active    INTEGER NOT NULL DEFAULT 0, -- 0 = Companion Mode, 1 = Idle RPG Mode
    key_count     INTEGER NOT NULL DEFAULT 0,
    click_count   INTEGER NOT NULL DEFAULT 0,
    xp_awarded    INTEGER NOT NULL DEFAULT 0, -- post-MVP placeholder
    PRIMARY KEY (bucket_start, rpg_active)
);

CREATE INDEX IF NOT EXISTS idx_input_buckets_rpg
    ON input_buckets (rpg_active, bucket_start);

-- 7. User-Created Custom Reminders (Built-in hydration/break timers live in memory from settings.json)
CREATE TABLE IF NOT EXISTS reminders (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    title         TEXT NOT NULL,
    body          TEXT,
    schedule_type TEXT NOT NULL, -- 'once', 'interval', 'daily_cron'
    schedule_expr TEXT,
    timezone      TEXT,
    next_fire_at  INTEGER NOT NULL,
    interval_secs INTEGER,
    is_enabled    INTEGER NOT NULL DEFAULT 1,
    last_fired_at INTEGER,
    created_at    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_reminders_due
    ON reminders (is_enabled, next_fire_at);

-- 8. Rolling Notification History (mirrored toast logging opt-in; pruned to 7 days / 500 rows)
CREATE TABLE IF NOT EXISTS notification_log (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    source        TEXT NOT NULL, -- 'reminder', 'action_center', 'rpg_milestone', 'system'
    app_name      TEXT,
    title         TEXT NOT NULL,
    body          TEXT,
    shown_at      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_notification_log_shown
    ON notification_log (shown_at DESC);
```

---

## 3. Rust-to-Frontend IPC Contract

All payload structs derive `ts_rs::TS` and export to `src/types/ipc.generated.ts`.

### 3.1 Tauri Commands (Frontend → Rust)

| Command | Parameters | Return Type | Purpose |
| :--- | :--- | :--- | :--- |
| `bootstrap_state` | None | `BootstrapPayload` | Returns `AppSettings`, discovered Pet Packs, active `PetState`, `RpgProfile`, `RpgSnapshot` (if RPG active), active notification card, and Action Center capability status. |
| `update_hit_rects` | `rects: Vec<HitRect>` | `()` | Registers window-local logical CSS bounding boxes; Rust converts to physical screen rects using current origin + DPI scale. |
| `update_settings` | `patch: SettingsPatch` | `AppSettings` | Validates, atomically saves `settings.json`, and broadcasts via `watch::Sender<Arc<AppSettings>>`. |
| `set_mode` | `rpg_active: bool` | `()` | Toggles Companion Mode ↔ Idle RPG Mode and emits fresh `rpg:snapshot` when entering RPG Mode. |
| `select_active_pet` | `slug: String` | `PetState` | Switches active Pet if available; if mid-wave, persists outgoing Pet and spawns a fresh Wave at incoming Pet's `current_wave`. |
| `claim_loot` | `drop_id: u64` | `LootClaimResult` | Claims a pending RPG loot drop (`LootWaiting` state). |
| `equip_item` | `pet_slug: String, slot: String, item_id: Option<String>` | `Vec<EquippedItem>` | Equips/unequips Equipment while enforcing `equipped_count <= inventory_items.quantity`, returning the updated equipped assignments. |
| `get_inventory` | None | `InventorySnapshot` | Returns current stackable `inventory_items` and `equipped_items` for the Settings Equipment UI. |
| `dismiss_notification` | `card_id: String` | `()` | Dismisses the currently displayed notification card and advances the priority FIFO queue. |
| `snooze_notification` | `card_id: String, minutes: u32` | `bool` | Dismisses an active reminder card and schedules a one-shot in-memory deferral re-entering `NotificationQueue`. |
| `import_pet_pack` | `source_dir: String, overwrite: bool` | `ImportPetPackResult` | Validates a local Pet Pack folder, rejects bundled slug collisions, copies into the primary watch folder (`app_local_data_dir()/pets` fallback), and syncs the catalog. |
| `upsert_reminder` | `reminder: ReminderInput` | `ReminderRecord` | Creates/updates a Custom Reminder and recalculates `next_fire_at` (rejecting past timestamps for enabled `once` reminders). |
| `delete_reminder` | `id: i64` | `()` | Deletes a Custom Reminder. |
| `list_reminders` | None | `Vec<ReminderRecord>` | Lists all configured Custom Reminders from SQLite. |
| `get_activity_stats` | `range_days: u32` | `ActivityStats` | Executes indexed SQLite rollups over `input_buckets` via the SQLite actor. |
| `list_monitors` | None | `Vec<MonitorOption>` | Enumerates connected display monitors (ID, resolution, DPI scale, primary flag) for the Settings monitor selector. |
| `open_logs_folder` | None | `()` | Opens `<app_local_data_dir>/logs/` in Windows Explorer. |
| `open_sparse_package_scripts_folder` | None | `()` | Opens the bundled Sparse Package scripts directory (`register-sparse-package.ps1`, `AppxManifest.xml`) in Windows Explorer. |

### 3.2 Tauri Events (Rust → Frontend)

| Event Name | Cadence / Trigger | Payload Type | Purpose |
| :--- | :--- | :--- | :--- |
| `rpg:snapshot` | Mode switch, visibility resume, Pet switch, Wave start | `RpgSnapshot` (includes `seq: u64`) | Full authoritative state of active Pet, active Enemies (or Shadow Clone), Wave number, and pending loot. |
| `rpg:tick` | 2 Hz (while RPG active & visible) | `RpgTickDiff` (includes `seq: u64`) | Compact delta of positions, HP changes, animation rows, and combat events; frontend drops ticks with `seq < latest_snapshot.seq`. |
| `companion:action` | Event-driven (Companion Mode) | `CompanionAction` | Directs Pet behavior (`PatrolTo(x)`, `Idle`, `Wave`, `Jump`, `ReactToNotification`). |
| `notification:show` | Priority FIFO dequeue | `NotificationCard` | Displays 1 card above the Pet (gated by 3s typing-pause / 60s max deferral cap in Rust). |
| `notification:expire` | Timer expiry | `{ card_id: String }` | Animates out the active card and allows the next queued card to show. |
| `overlay:visibility` | Fullscreen / auto-hide / tray hide | `{ visible: bool, reason: String }` | Suspends Canvas 2D `requestAnimationFrame` when `false`; triggers `rpg:snapshot` on `true`. |
| `overlay:cursor` | ~10 Hz change-only (v2 Pet, Companion Mode, <=240 px) | `{ x: f64, y: f64 }` | Ephemeral window-local logical cursor coordinates for v2 (`8×11`) cursor-tracking rows (never persisted or logged). |
| `pets:catalog_updated` | `notify` watcher change | `Vec<DiscoveredPet>` | Updates available Pet Packs when folders are added, modified, or soft-deleted. |
| `pet:active_changed` | Pet switch or missing-pack fallback | `PetAssetMeta` | Notifies the Overlay to load and render the newly active Pet Pack spritesheet. |
| `settings:updated` | `update_settings` / mode or tray toggle | `AppSettings` | Broadcasts validated settings updates to open Overlay and Settings windows. |
| `input:pulse` | Batched (250–1000 ms, optional) | `{ keys: u32, clicks: u32 }` | Lightweight activity pulse for subtle Companion reactions. |

### 3.3 Custom URI Scheme (`pet-asset://`)
* **Format:** `pet-asset://localhost/<slug>/<filename>`
* **Security Resolver:** Isolated pure function `resolve_pet_asset(catalog, slug, filename) -> Result<AssetSource, AssetError>` handling bundled `"default"` resources and local Pet Packs. Enforces: `<slug>` exists with `is_available == 1`; filename has no path separators, `..`, drive letters, or UNC prefixes; canonicalized file remains inside canonicalized Pet Pack root (blocking symlink escapes); extension is strictly `.png` or `.webp`.

---

## 4. Rust Module & Threading Architecture

### 4.1 Module Layout (`src-tauri/src/`)

```text
src-tauri/src/
├── main.rs                    # Entry point, panic hook, tracing file-logger init
├── lib.rs                     # Tauri builder, single-instance, autostart, protocol, tray
├── state.rs                   # Shared AppState, watch::Sender<Arc<AppSettings>>, CancellationToken
├── settings.rs                # AppSettings, atomic load/save, corrupt-file backup & recovery
├── traits.rs                  # Clock, RngSource, DisplayProbe, FullscreenProbe, IdleProbe
├── ipc/
│   ├── commands.rs            # #[tauri::command] handlers
│   ├── events.rs              # Typed Rust -> Frontend event emitters
│   └── protocol.rs            # pet-asset:// URI handler + pure resolve_pet_asset()
├── db/
│   ├── mod.rs                 # Connection setup (WAL), PRAGMA user_version migrations
│   ├── actor.rs               # Single SQLite actor (reads & writes over mpsc + oneshot)
│   └── queries.rs             # Parameterized SQL queries & retention pruning
├── sim/
│   ├── mod.rs                 # Mode coordinator, seq generator, sleep/wake delta clamping
│   ├── rpg.rs                 # Pure 2 Hz combat engine, Wave scaling, Shadow Clone, defeat step-back
│   ├── catalog.rs             # Curated wave-tiered v1.0 Weapon & Charm Equipment catalog
│   └── companion.rs           # Pure Companion Mode patrol/idle/click-reaction state machine
├── notifications/
│   ├── mod.rs                 # Pure priority FIFO queue, 3s typing-pause gate, 60s deferral cap
│   ├── reminders.rs           # In-memory Built-in Reminders + SQLite Custom Reminder scheduler
│   └── action_center.rs       # Feature-gated WinRT UserNotificationListener adapter
├── assets/
│   ├── parser.rs              # Pure permissive pet.json parser & dimension-based atlas detector
│   └── watcher.rs             # notify crate watcher, 500 ms debouncer, soft-delete sync
└── platform/
    ├── geometry.rs            # Pure Overlay width/anchor/DPI rect & HitRect hysteresis math
    ├── raw_input.rs           # Dedicated HWND_MESSAGE thread (WM_INPUT) + pure rate-limiter
    ├── taskbar.rs             # Thin Win32 SHAppBarMessage / monitor / TaskbarCreated adapter
    ├── fullscreen.rs          # Thin Win32 SHQueryUserNotificationState + foreground rect adapter
    └── hit_test.rs            # 20–30 Hz GetCursorPos poller & WS_EX_TRANSPARENT toggle
```

### 4.2 Threading & Graceful Shutdown
* **Tauri Main Thread:** WebView2 host, system tray, Win32 window placement/styles (`app_handle.run_on_main_thread`).
* **OS Thread — Raw Input:** Synchronous `GetMessageW` loop for `WM_INPUT`, writing only lock-free `AtomicU32` (`pending_keys`, `pending_clicks`) and `AtomicI64` (`last_input_ms`).
* **OS Thread — SQLite Actor:** Owns the sole `rusqlite::Connection` for all reads and writes.
* **Tokio Async Runtime:** 2 Hz Sim Loop, Input Flusher, Notification/Reminder Manager, Asset Watcher debouncer, 20–30 Hz Hit-Test Poller, subscribing to `watch::Receiver<Arc<AppSettings>>` and `CancellationToken`.
* **Shutdown Sequence:**
  1. Cancel `CancellationToken` and post `WM_QUIT` to the Raw Input thread; join.
  2. Drain remaining `pending_keys` / `pending_clicks` into a final `DbCommand::FlushInputBucket`.
  3. Persist active Pet HP/XP/`current_wave` and global `rpg_profile`.
  4. Send `DbCommand::Shutdown` to drain queued DB commands, execute `PRAGMA wal_checkpoint(TRUNCATE)`, and close cleanly.

---

## 5. Idle RPG Combat & Scaling Rules

* **Lane & Engagement:** Normalized 1D lane $x \in [0.0, 1.0]$ spanning the configured Overlay width (`Full`, `Half`, or `Quarter`). Engagement distance $d_{\text{engage}} = \text{clamp}(0.9 \times W_{\text{sprite}} / W_{\text{overlay}},\ 0.02,\ 0.35)$ so sprites never overlap on `Quarter` width or spread too wide on ultrawides.
* **Codex Row Mapping:** Row 0 `Resting` (`idle`), Rows 1–2 `Marching` (`running-right`/`left`), Row 3 `Victory` (`waving`, 3 ticks), Row 4 `Attacking` (`jumping`, every 2 ticks), Row 5 `Defeated` (`failed`, 6 ticks → step back to `max(1, current_wave - 1)` at full HP), Row 6 `LootWaiting` (`waiting`, 30 s auto-claim), Row 7 `ChargingSkill` (2 ticks → $2.0\times$ dmg), Row 8 `BossTelegraph` (2 ticks → $1.5\times$ dmg).
* **Formulas:**
  * $\text{Mitigation} = 100 / (100 + 5 \times \text{DEF}_{\text{target}})$
  * $\text{Damage} = \max(1,\ \lfloor \text{ATK}_{\text{attacker}} \times \text{Mitigation} \times \text{CritMult} \rfloor)$ ($\text{CritMult} = 1.75$ on crit)
  * $\text{XP}_{\text{next}}(L) = \lfloor 50 \times L^{1.5} \rfloor$ (per level: `hp_max` $+15$ + full heal, `base_attack` $+3$, `base_defense` $+1$, `crit_chance` $+0.005$ capped at $0.50$)
  * Wave $W$: Enemy count $1 + \min(3, \lfloor W/4 \rfloor)$ (1 Boss if $W \bmod 5 = 0$); HP $\lfloor 35 \times 1.18^{W-1} \rfloor$ ($2.5\times$ Boss); ATK $\lfloor 6 \times 1.12^{W-1} \rfloor$ ($1.4\times$ Boss); DEF $\lfloor 1 + 0.5(W-1) \rfloor$ ($1.5\times$ Boss); XP $\lfloor 12 \times 1.15^{W-1} \rfloor$ ($3.0\times$ Boss); Gold $\lfloor 5 \times 1.14^{W-1} \rfloor$ ($4.0\times$ Boss).
* **SQLite Write Cadence:** Persist only on discrete milestones (Enemy KO, level-up, Wave clear/defeat, loot claim, Pet/mode switch, shutdown).

---

## 6. Frontend Architecture & Test Plan

### 6.1 Dual-Entry Vite Setup
* **`overlay.html` (`src/overlay/`):** Zero-framework TypeScript + Canvas 2D + minimal HTML/CSS notification cards + Web Audio API chimes. Pauses `requestAnimationFrame` on `overlay:visibility: false`.
* **`settings.html` (`src/settings/`):** Lazy-created React + TypeScript window (destroyed on close) with tabs for **General & Taskbar**, **Pets & Equipment**, **Reminders & Notifications**, and **Activity Stats** (365-day heatmap & peak focus hours).

### 6.2 4-Layer Test Pyramid & CI Gate
1. **Rust Pure Unit Tests (`cargo test`):** Geometry/DPI/width/anchor math, 4 px hit-test hysteresis, RPG combat/scaling/defeat/Shadow Clone/seeded-RNG loot/equipment stack enforcement, notification priority FIFO & 3s/60s typing-pause gate, combined 15/sec input cap & mode-split bucketing, permissive `pet.json` parser, and `resolve_pet_asset` security suite.
2. **Rust Integration Tests (`cargo test`):** SQLite actor against `:memory:`/tempdir DBs (migrations, soft-delete preservation, 365-day rollups, 7-day/500-row log pruning, shutdown checkpoint), atomic `settings.json` round-trip/corrupt recovery, and `ts-rs` TypeScript drift verification.
3. **Frontend Unit Tests (`vitest`):** 60 fps interpolation & `seq` resync, `8×9` vs `8×11` sprite row/frame mapping, notification queue & `HitRect` calculation.
4. **Manual Windows Smoke Checklist:** [docs/testing/windows-smoke-checklist.md](testing/windows-smoke-checklist.md) executed per slice on live Windows 10/11.
5. **GitHub Actions CI (`windows-latest`):** Runs `cargo test`, `cargo clippy -- -D warnings`, `tsc --noEmit`, and `vitest run` on every push and PR.
