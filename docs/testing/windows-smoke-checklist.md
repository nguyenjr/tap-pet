# Windows Manual Smoke Test Checklist

Run the applicable slice checklist on a live Windows 10/11 desktop before closing a slice milestone. Automated unit/integration tests cover pure logic and SQLite; this checklist verifies live Win32/WinRT shell interactions that cannot run headless.

---

## Slice 1 — Windowing, Assets & CI

- [ ] **No Launch Flicker:** Start Tap Pet; confirm the Overlay appears already positioned above the taskbar with no white flash or taskbar button (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`).
- [ ] **Bundled Default Pet:** With empty/nonexistent `~/.codex/pets` and `~/.petdex/pets`, confirm the `"default"` Pet Pack renders and animates cleanly.
- [ ] **Click-Through Default:** Click and drag across transparent areas of the Overlay over Notepad/browser; confirm all mouse events pass through to the underlying window.
- [ ] **Interactive Hit-Testing & Hysteresis:** Hover onto the Pet (and slowly move along its edge); confirm the Pet responds to left-click without `WS_EX_TRANSPARENT` flicker, and clicking outside returns to click-through.
- [ ] **Width & Anchor Modes:** Switch between `Full`, `Half`, and `Quarter` widths × `SystemTray`, `Center`, and `Left` anchors; confirm alignment along the taskbar top edge.
- [ ] **Fullscreen & Taskbar Auto-Hide:**
  - [ ] Launch a borderless fullscreen video/game on the target monitor; confirm the Overlay hides and GPU usage drops to ~0%. Exit fullscreen and confirm the Overlay reappears.
  - [ ] Enable Windows taskbar auto-hide; confirm the Overlay hides when the taskbar retracts and reappears when the taskbar slides up.
- [ ] **Multi-Monitor & Mixed DPI:** Move Overlay to a secondary monitor with a different DPI scale (e.g., 100% vs 150%); verify crisp positioning and accurate click hit-testing. Unplug/disable that monitor and confirm automatic fallback to the primary monitor.

---

## Slice 2 — Persistence, Watcher & Tray

- [ ] **Single Instance:** Launch a second Tap Pet executable while already running; confirm no second Overlay spawns and Settings & Stats opens/focuses instead.
- [ ] **Hot-Reload & Soft-Delete:**
  - [ ] Drop a valid Codex/Petdex Pet Pack into `~/.codex/pets/`; confirm it appears in the roster within ~1 s without restarting.
  - [ ] Drop a malformed `pet.json` folder alongside it; confirm valid packs continue working and a warning is logged.
  - [ ] Move/delete the active Pet Pack folder; confirm Tap Pet falls back to `"default"` with a notification and preserves `pet_state` when the folder is restored.
- [ ] **Corrupt Settings Recovery:** Intentionally break JSON syntax in `settings.json` and relaunch; confirm `settings.json.bak.<timestamp>` is created and the app boots with defaults.
- [ ] **System Tray & Autostart:** Verify all 5 tray menu items (`Toggle Mode`, `Pause/Resume Input Tracking`, `Hide/Show Overlay`, `Settings & Stats…`, `Quit`) and tray left-click. Toggle `launch_on_startup` and verify the `HKCU\...\Run` entry.
- [ ] **Diagnostic Logs:** Click **Open Logs Folder** in Settings; confirm daily-rotated log files exist and contain zero keystrokes or notification bodies.

---

## Slice 3 — Privacy-First Input Tracking

- [ ] **Standard & Elevated Windows:** Type and click in both a normal app (Notepad) and an elevated Administrator window (Admin PowerShell); confirm counts increment in `input_buckets` with zero perceptible typing lag.
- [ ] **Auto-Repeat & Rate Cap:** Hold down a key for 3 seconds; confirm auto-repeat is ignored. Spam keys + clicks rapidly; confirm counts are capped at `max_inputs_per_sec` (default 15/sec combined).
- [ ] **Persistent Tray Pause:** Click **Pause Input Tracking** in the tray, type/click, and restart Tap Pet; confirm counting stays paused across restart until explicitly resumed.
- [ ] **Graceful Shutdown Flush:** Type a few keys and immediately click **Quit** from the tray; confirm the final counts flush to `tappet.db` and no `-wal` journal remains uncheckpointed.

---

## Slice 4 — Notifications, Reminders & Audio

- [ ] **Built-in & Custom Reminders:** Set a 1-minute hydration reminder and a Custom Reminder; confirm compact cards appear above the Pet one at a time, can be clicked to dismiss, and play a Web Audio chime when `sound_enabled` is on.
- [ ] **Typing-Pause & 60s Cap:** Trigger a reminder while typing continuously; confirm it defers until 3 seconds after you stop typing (or force-shows at 60 seconds if you keep typing).
- [ ] **Action Center Graceful Degradation (Unsigned Build):** Launch an unsigned build; confirm Settings clearly indicates Action Center mirroring is unavailable while Built-in and Custom Reminders work normally.
- [ ] **Action Center Mirroring (Signed Dev Sparse Package):** Register the dev sparse package, grant notification permission in Windows Settings, trigger a Windows toast, and confirm it mirrors above the Pet (and respects `ignored_apps`).
- [ ] **Sleep/Wake Clamp:** Put Windows to sleep for several minutes and wake; confirm no burst of queued hydration/break reminders fires at once.

---

## Slice 5 — Idle RPG & Settings/Stats UI

- [ ] **Shadow Clone & Local Enemies:** Toggle Idle RPG Mode with only `"default"` installed; confirm a tinted/mirrored **Shadow Clone** spawns and fights. Add a second Pet Pack and confirm it spawns as an Enemy.
- [ ] **Quarter-Width Combat:** Switch Overlay width to `Quarter` in Idle RPG Mode; confirm the Pet and Enemies engage cleanly without overlapping sprites.
- [ ] **Hide/Resume Resync:** Hide the Overlay (fullscreen or tray) for 30+ seconds while Idle RPG Mode runs, then unhide; confirm the frontend immediately snaps to the authoritative Wave/HP state.
- [ ] **Loot & Equipment:** Claim a dropped Weapon/Charm by clicking the chest (and verify 30s auto-claim when unattended). Equip it in Settings & Stats and confirm effective ATK/DEF increases.
- [ ] **Lazy Settings Window Memory:** Open Settings & Stats (check Task Manager memory), inspect the 365-day heatmap and peak focus hours, then close the window; confirm the Settings WebView process is destroyed and RAM drops back to baseline.

---

## Phases A–C — Post-MVP Polish & Packaging

- [ ] **Win32 Display/DPI Event Re-Anchoring:** Change display scaling or restart Windows Explorer (`explorer.exe`); confirm the Overlay re-anchors immediately via `TaskbarCreated`/`WM_DISPLAYCHANGE`/`WM_DPICHANGED`.
- [ ] **v2 Cursor Tracking:** With the bundled v2 `"default"` Pet Pack in Companion Mode, move the cursor above/beside the Pet (within ~240 px); confirm the Pet looks toward the cursor without breaking click-through.
- [ ] **Bundled Starter Packs & Import:** Verify `"default"` (Shiba companion) and `"slime"` (Emerald Slime enemy) both appear with idle-frame thumbnails in **Pets**. Use **Import Pet Pack…** via native folder picker and confirm validation, overwrite confirmation, and hot-reload.
- [ ] **Petting Particles & Reminder Snooze:** Click the Pet in Companion Mode and confirm heart/sparkle particles + subtle chime. Trigger a reminder and click **Snooze +5m**; confirm the card dismisses and re-fires once after 5 minutes (obeying the 3s typing-pause gate).
- [ ] **Custom Reminder Edit & `"once"` Date/Time:** Create and inline-edit a `"once"` Custom Reminder with the date/time picker; verify past timestamps are rejected.
- [ ] **Guided Action Center Setup:** On an unsigned build, expand **How to enable Action Center Mirroring** in Reminders and click **Open Setup Script Folder**; confirm Explorer opens the folder containing `register-sparse-package.ps1` and `AppxManifest.xml`.
