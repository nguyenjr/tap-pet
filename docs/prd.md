# Product Requirements Document: Tap Pet

| Field | Value |
| :--- | :--- |
| **Product Name** | Tap Pet (*Tap Pet: Taskbar Companion & Idle RPG*) |
| **Target Platform** | Windows 10 / 11 (x64) |
| **Document Status** | Locked v1.1 (Domain, Architecture & Test Plan Settled) |
| **Primary Stack** | Tauri v2 (Rust backend, dual-entry Vite TypeScript frontend), SQLite (WAL), JSON |

> Canonical domain vocabulary is defined in [GLOSSARY.md](../GLOSSARY.md). Architectural trade-offs are recorded in [docs/adr/](adr/).

---

## 1. Product Overview

**Tap Pet** is a lightweight Windows desktop application that resides along the top edge of the Windows taskbar and system tray. It combines four distinct capabilities into a single non-intrusive utility:
1. **Taskbar Companion:** An animated **Pet** rendered on a transparent, click-through **Overlay** anchored to the taskbar during normal desktop work.
2. **Notifications & Reminders:** **Built-in Reminders**, **Custom Reminders**, and **Mirrored Notifications** from Windows Action Center rendered as compact cards above the Pet.
3. **Toggleable Idle RPG:** A system-tray toggle that switches between **Companion Mode** and **Idle RPG Mode**, turning the configured Overlay strip into an automated 1D combat lane where the Pet battles **Waves** of **Enemies**, earns XP and gold, and collects **Equipment**.
4. **Privacy-First Activity Tracking:** Count-only, time-bucketed global keyboard and mouse click telemetry (**Input Buckets**) powering historical productivity analytics and future RPG progression mechanics.

---

## 2. Target Audience & Core Use Cases

* **Primary Users:** Developers, knowledge workers, and desktop power users on Windows who spend extended hours at their workstations and want ambient desktop companionship, lightweight wellness reminders, and passive gamification without losing screen real estate.
* **Key User Flows:**
  * **Zero-Setup First Run:** User installs and launches Tap Pet; a bundled `"default"` **Pet Pack** appears immediately above the taskbar with zero external files required. Dropping local Codex/Petdex Pet Packs into watched folders expands the roster automatically.
  * **Unobtrusive Alerts:** User receives hydration/break prompts, Custom Reminders, or Mirrored Notifications one card at a time above the Pet, delayed briefly while typing (capped at 60 seconds).
  * **Passive Progression:** User toggles **Idle RPG Mode** from the system tray; the Pet automatically marches within the configured Overlay width, fights Waves of local Pet Pack Enemies (or a **Shadow Clone** fallback if only 1 Pet Pack exists), levels up, and collects stackable Weapon/Charm Equipment.
  * **Activity Review:** User opens the lazy-loaded Settings & Stats window (via tray left-click or menu) to inspect a 365-day input heatmap, peak focus hours, Pet/Equipment loadouts, and Custom Reminders.

---

## 3. Scope Definition

### In Scope (MVP — v1.0)
* Borderless, transparent, always-on-top, click-through taskbar **Overlay** with configurable width (`Full`, `Half`, `Quarter` of taskbar width), `SystemTray` / `Center` / `Left` anchoring, and dynamic hit-testing with 4 px exit hysteresis.
* Stable multi-monitor anchoring, mixed-DPI support, display/Explorer-restart re-anchoring, and automatic hiding during exclusive fullscreen, borderless fullscreen, and taskbar auto-hide states.
* Bundled `"default"` Pet Pack plus local folder watching for Codex/Petdex Pet Packs (`~/.codex/pets/`, `~/.petdex/pets/`, plus custom user paths) with permissive `pet.json` parsing and soft-delete indexing.
* Built-in hydration/break timers (driven from `settings.json`), SQLite-backed Custom Reminders (`once`, `interval`, `daily_cron`), and feature-gated Windows Action Center mirroring via WinRT `UserNotificationListener` with graceful degradation when unsigned or denied.
* Rust-authoritative 2 Hz Idle RPG simulation (per-Pet `current_wave`, defeat step-back farming, boss every 5th Wave, Shadow Clone fallback, curated wave-tiered Weapon/Charm Equipment catalog, stackable inventory & per-Pet equipment slots) with 60 fps Canvas 2D interpolation.
* Optional synthesized Web Audio API chimes (`sound_enabled` / `volume`).
* Privacy-first Raw Input tracking (`WM_INPUT` / `RIDEV_INPUTSINK`) with SQLite time-bucketed rollups, combined 15/sec anti-spam cap, persistent tray pause toggle, and a 365-day contribution heatmap.
* Single-instance enforcement, autostart support (`tauri-plugin-autostart`), system tray controls, privacy-safe rolling diagnostic logs, and a lazy-created Settings & Stats window.

### Out of Scope (Post-MVP Backlog)
* **Gold Shop, Consumables & Cosmetics:** `gold` accrues in v1.0; `consumable` and `cosmetic` item types remain schema placeholders.
* **Pet Unlock Economy:** All discovered Pet Packs default to `is_unlocked = 1` in v1.0 (`is_unlocked` remains a schema placeholder).
* **Input-to-RPG Reward Formula:** Converting counted keystrokes/clicks into Focus Shards or passive XP (`focus_shards` and `xp_awarded` remain schema placeholders).
* **In-App Petdex Registry Browser:** Fetching, previewing, and downloading remote Pet Packs from `https://petdex.dev/api/manifest`.
* **Local Webhook / CLI Endpoint:** Local HTTP or named pipe interface for external scripts or coding assistants.
* **Vertical (Left/Right) Taskbar Docking & Cross-Platform Support:** v1.0 targets bottom-docked Windows 10/11 taskbars (falling back to the bottom of the monitor work area if docked elsewhere).

---

## 4. Functional Requirements

### 4.1 Taskbar Habitation & Windowing
* **FR-1.1 Overlay Geometry & Anchoring:** The Overlay attaches along the top edge of the bottom-docked Windows taskbar on the selected monitor (identified by stable Win32 device name/EDID ID, falling back to primary if disconnected; falling back to the bottom of the work area if the taskbar is docked elsewhere). Width is user-configurable as `Full`, `Half`, or `Quarter` of taskbar width, aligned horizontally via `TaskbarAnchor` (`SystemTray` = right, `Center` = centered, `Left` = left), with a fixed logical height tall enough for the Pet and notification cards.
* **FR-1.2 Dynamic Click-Through:** The Overlay remains click-through (`WS_EX_TRANSPARENT`) by default. A 20–30 Hz cursor-polling loop in Rust disables click-through only when the cursor enters a registered interactive bounding box (`HitRect`, converted from window-local logical CSS pixels to physical screen pixels) with a 4 logical px exit hysteresis pad.
* **FR-1.3 Fullscreen, Auto-Hide & Display Resilience:** When `hide_during_fullscreen` is enabled, the Overlay hides and pauses frontend rendering whenever the target monitor displays an exclusive fullscreen app (`SHQueryUserNotificationState`) or a borderless fullscreen window. When `respect_auto_hide` is enabled, it hides when the taskbar auto-hides. Monitor plug/unplug, DPI changes, and Explorer restarts (`TaskbarCreated`) trigger automatic re-anchoring.
* **FR-1.4 Startup & Single-Instance Behavior:** The Overlay initializes hidden (`visible: false`), resolves geometry and DPI, applies Win32 extended styles (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), and then becomes visible to prevent launch flicker. Launching a second instance focuses/opens the Settings & Stats window instead of starting a duplicate process.

### 4.2 Local Asset Pipeline
* **FR-2.1 Bundled Starters & Sprite Contract:** Bundle `"default"` (atlas v2 `8 × 11` companion) and `"slime"` (atlas v1 `8 × 9`, `kind: "enemy"`) Pet Packs inside app resources so first-run works immediately with cursor tracking and real Idle RPG Enemies. Support standard Codex/Petdex Pet Packs (`pet.json` + transparent `.webp`/`.png` spritesheet, `192 × 208` px cells in an 8-column grid; v1 `8 × 9` and v2 `8 × 11` with cursor-tracking rows 9–10), idle-frame thumbnails in Settings, and folder-based Pet Pack import with bundled-slug protection and overwrite confirmation. Parse `pet.json` permissively (fallback slug to folder name, infer `atlas_version` from dimensions, ignore unknown fields).
* **FR-2.2 Folder Watching & Fault Isolation:** Monitor default directories (`~/.codex/pets`, `~/.petdex/pets`) and user-configured `watch_directories` via `notify` (~500 ms debounce). Log and skip malformed `pet.json` or missing spritesheets without blocking valid Pet Packs.
* **FR-2.3 Soft-Delete Indexing & Active Fallback:** Mark missing or unmounted Pet Packs as `is_available = 0` in `discovered_pets` rather than deleting rows, preserving `pet_state`. If the active Pet Pack disappears from disk, automatically fall back to rendering `"default"` (with a subtle notification) while preserving the missing Pet's progression.
* **FR-2.4 Secure Asset Serving:** Serve local spritesheets strictly via `pet-asset://localhost/<slug>/<filename>`, validating `<slug>` against available indexed Pet Packs, allowing only `.png`/`.webp`, and rejecting path traversal, absolute/UNC paths, and symlink escapes.

### 4.3 Notifications, Reminders & Audio
* **FR-3.1 Built-In & Custom Reminders:** Drive Built-in Reminders (hydration/break intervals) in memory from `settings.json` (resetting cleanly on restart/edit and clamping wake-up deltas after sleep). Persist Custom Reminders (`once` with future date/time picker, `interval`, `daily_cron` with IANA timezone selector, and inline editing) in SQLite `reminders`. Reminder cards on the Overlay support one-shot in-memory **Snooze (+5m / +15m)** re-entering `NotificationQueue` with normal typing-pause gating.
* **FR-3.2 Action Center Mirroring & Graceful Degradation:** When running with Package Identity and user consent (`UserNotificationListener`), mirror incoming Windows toasts into compact cards above the Pet, filtering out `ignored_apps`. If unsigned, lacking Package Identity, or denied, disable Action Center mirroring cleanly in the UI while keeping Built-in and Custom Reminders fully functional.
* **FR-3.3 Queueing & Typing-Pause Gating:** Display at most 1 notification card at a time via a priority FIFO queue (reminders ahead of Mirrored Notifications). When `respect_typing_pause` is enabled, defer cards until 3 seconds of input idle have elapsed (falling back to Win32 `GetLastInputInfo` when `input_tracking.enabled` is `false`), with a uniform 60-second maximum deferral cap.
* **FR-3.4 Notification History Retention:** Mirrored toast logging is disabled by default (`log_mirrored_notifications: false`). Logged entries are pruned automatically by rolling limits (default: 7 days / 500 rows).
* **FR-3.5 Optional Sound Effects:** When `sound_enabled` is `true`, synthesize subtle Web Audio API chimes scaled by `volume` for reminders, loot drops, and level-ups.

### 4.4 Companion & Idle RPG Modes
* **FR-4.1 Mode Toggle & Pet Click:** Users switch between **Companion Mode** and **Idle RPG Mode** via the system tray or Settings window. Left-clicking the Pet triggers a playful reaction animation (`waving`/`jumping`), petting particles, and a subtle chime in Companion Mode.
* **FR-4.2 Authoritative Simulation & Resync:** Rust runs a 2 Hz combat loop over a normalized `[0.0, 1.0]` lane mapped strictly inside the configured Overlay width (`Full`/`Half`/`Quarter`), computing engagement distance from rendered sprite width relative to Overlay width. Simulation continues while hidden (clamping sleep/wake deltas) and emits a full `rpg:snapshot` with monotonic `seq` on visibility resume, mode switch, or Pet switch.
* **FR-4.3 Codex Animation Mapping:** Map RPG states (`Resting`, `Marching`, `Attacking`, `ChargingSkill`, `BossTelegraph`, `LootWaiting`, `Victory`, `Defeated`) directly to Codex sprite rows 0–8.
* **FR-4.4 Per-Pet Waves, Enemies, Defeat & Economy:**
  * Each Pet tracks its own `current_wave` in `pet_state` (starting at 1), while `highest_wave`, `gold`, and `total_kills` are global in `rpg_profile`. Switching Pets mid-wave saves the outgoing Pet and starts a clean encounter at the incoming Pet's `current_wave`.
  * Enemies are drawn from available Pet Packs (`use_as_enemy = 1`, excluding the active Pet and `excluded_enemy_slugs`). If none are eligible, synthesize a tinted/mirrored **Shadow Clone** of the active Pet.
  * On Player Defeat (after the 6-tick `Defeated` recovery), step back to `max(1, current_wave - 1)` at full HP to farm XP/loot, automatically re-attempting the next Wave upon clear when `auto_advance_waves` is enabled.
  * Standard kills have an 8% loot drop rate; Boss kills (every 5th Wave) have a 100% drop rate. Pending loot can be clicked to claim or auto-claimed after 30 seconds when `auto_advance_waves` is enabled.
* **FR-4.5 Curated Equipment & Stackable Inventory:** v1.0 drops roll from a wave-tiered catalog (~10–15 items) of stat-bearing `weapon` and `charm` Equipment with fixed stats per `item_id`. Duplicates stack in `inventory_items.quantity`; `equipped_items` assigns slots per Pet with Rust enforcing `equipped_count <= quantity`.

### 4.5 Privacy-First Input Tracking
* **FR-5.1 Capture Mechanism:** Capture global keyboard press and mouse click counts exclusively via Windows Raw Input (`WM_INPUT` with `RIDEV_INPUTSINK`) on a dedicated `HWND_MESSAGE` thread.
* **FR-5.2 Strict Data Minimization:** Discard key codes, characters, and cursor coordinates immediately inside the Raw Input callback, incrementing only lock-free atomic counters (`pending_keys`, `pending_clicks`).
* **FR-5.3 Anti-Spam & Persistent Pause:** Filter OS auto-repeat (`ignore_key_repeat`), enforce a combined per-second cap across keys + clicks (`max_inputs_per_sec`, default 15), and provide a **Pause / Resume Input Tracking** tray toggle that persists to `input_tracking.enabled` in `settings.json`.
* **FR-5.4 Time-Bucketed Storage & Analytics:** Flush counts periodically into SQLite `input_buckets` keyed by `(bucket_start, rpg_active)`. Render a 365-day contribution heatmap and peak focus hours in the Settings & Stats window.

### 4.6 System Tray & Diagnostics
* **FR-6.1 System Tray Controls:** Context menu provides: **Toggle Companion / Idle RPG Mode**, **Pause / Resume Input Tracking**, **Hide / Show Overlay**, **Settings & Stats…**, and **Quit**. Left-clicking the tray icon opens/focuses Settings & Stats.
* **FR-6.2 Autostart & Diagnostics:** Wire `launch_on_startup` via `tauri-plugin-autostart`. Write privacy-safe daily-rotated `tracing` logs (5-day cap) to `<app_local_data_dir>/logs/` with an "Open Logs Folder" button in Settings.

---

## 5. Non-Functional Requirements

| Category | Requirement |
| :--- | :--- |
| **Performance & Memory** | Dual-entry Vite frontend: zero-framework TypeScript + Canvas 2D for `overlay.html`, React + TypeScript for lazy-created `settings.html` (destroyed on close). Suspend `requestAnimationFrame` when hidden for near-zero GPU usage. |
| **Input Latency** | Raw Input runs off the OS hook chain (`HWND_MESSAGE`) with zero heap allocations or locks in the message callback. |
| **Data Integrity & Resilience** | Atomic write-then-rename for `settings.json` with corrupt-file backup (`settings.json.bak.<timestamp>`) and default recovery. Single-actor SQLite (WAL) with transactional `PRAGMA user_version` migrations and `PRAGMA wal_checkpoint(TRUNCATE)` on graceful shutdown. |
| **Security & Privacy** | Zero network telemetry in v1.0. Strict path canonicalization and extension allow-listing on `pet-asset://`. Never persist or log raw keystrokes, cursor coordinates, or opt-out mirrored toast text. |
| **Distribution** | Standard Tauri NSIS installer with graceful degradation when unsigned, plus an optional sparse MSIX package registration script to grant Package Identity for `UserNotificationListener` when signed. |
| **Verification** | 4-layer test pyramid (Rust pure unit tests behind OS traits, Rust SQLite/settings integration tests, frontend `vitest` tests, manual per-slice Windows smoke checklist) gated by GitHub Actions CI on `windows-latest`. |

---

## 6. Release Milestones

| Milestone | Deliverable Scope | Exit Criteria |
| :--- | :--- | :--- |
| **Slice 1: Windowing, Assets & CI** | Tauri v2 scaffold, GitHub Actions CI (`windows-latest`), pure geometry/hit-test/protocol engines + Win32 adapters, bundled `"default"` Pet Pack, `pet-asset://` protocol, Canvas 2D Overlay (`Full`/`Half`/`Quarter` width). | Pet renders cleanly above the taskbar on multi-monitor/mixed-DPI setups, stays click-through with 4 px hysteresis, hides during fullscreen/auto-hide, and CI passes. |
| **Slice 2: Persistence, Watcher & Tray** | Atomic `settings.json` (corrupt recovery + `watch::channel`), SQLite actor (`PRAGMA user_version` migrations), `notify` Pet Pack watcher (permissive `pet.json`, soft-delete, `"default"` fallback), single-instance, autostart, system tray, rolling `tracing` logs. | Local Pet Packs hot-reload without data loss; settings and active Pet persist across restarts; tray controls and single-instance work cleanly. |
| **Slice 3: Input Tracking** | `platform/raw_input.rs` (`HWND_MESSAGE` + `RIDEV_INPUTSINK`), lock-free atomics, combined 15/sec anti-spam cap, `input_buckets` flusher with mode split, persistent tray pause toggle. | Global key/click counts record accurately (including over elevated windows) with auto-repeat filtering, zero key-code storage, and mode-split buckets. |
| **Slice 4: Notifications & Reminders** | Built-in in-memory hydration/break timers, SQLite Custom Reminders, 1-card priority FIFO queue, 3s typing-pause gate (60s cap + `GetLastInputInfo` fallback), HTML/CSS cards + `HitRect`s, Web Audio chimes, feature-gated `UserNotificationListener` + sparse-package script. | Reminders and Mirrored Notifications render above the Pet, respect typing pauses and retention caps, and degrade gracefully when unsigned. |
| **Slice 5: Idle RPG & Settings/Stats UI** | Rust 2 Hz RPG engine (per-Pet `current_wave`, defeat step-back, Shadow Clone fallback, curated Weapon/Charm catalog, `seq` snapshot resync), 60 fps Canvas 2D interpolation, lazy React Settings & Stats window (General/Taskbar, Pets & Equipment, Reminders, 365-day heatmap). | Full Idle RPG loop runs unattended and persists milestones; Settings & Stats window renders analytics and frees memory on close. |
