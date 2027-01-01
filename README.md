<p align="center">
  <img src="docs/assets/hero-banner.png" alt="Tap Pet — Taskbar Companion & Idle RPG for Windows" width="100%" />
</p>

# Tap Pet

**Taskbar Companion & Idle RPG for Windows 10 / 11**

Tap Pet is a lightweight Windows desktop app built with Tauri v2, Rust, and TypeScript that anchors an animated **Pet** along your taskbar—combining an ambient **Companion Mode**, a toggleable **Idle RPG Mode**, non-intrusive reminders and **Mirrored Notifications**, and privacy-first input activity tracking.

<p align="center">
  <img src="docs/assets/demo-overlay.gif" alt="Tap Pet Overlay running in Companion Mode with Hydration Reminder and Idle RPG Boss Wave combat" width="100%" />
</p>

---

## Features

- **Click-Through Taskbar Overlay**
  - Transparent, always-on-top **Overlay** anchored to the Windows taskbar (`Full`, `Half`, or `Quarter` width × `SystemTray`, `Center`, or `Left` alignment).
  - Click-through by default (`WS_EX_TRANSPARENT`); Rust toggles interactivity only when the cursor enters an interactive hit region, with hysteresis to avoid edge flicker.
  - Multi-monitor and mixed-DPI aware; automatically hides for fullscreen apps and respects taskbar auto-hide across all edges.
- **Companion Mode & Idle RPG Mode**
  - **Companion Mode**: Your active **Pet** idles, patrols along the taskbar, and reacts to notifications without combat.
  - **Idle RPG Mode**: Rust-authoritative 2 Hz simulation interpolated at 60 fps on a zero-framework Canvas 2D **Overlay**. Battle **Waves** of **Enemies** (with a Boss every 5th Wave), earn XP and gold, collect **Equipment** (Weapons and Charms), and level up each **Pet** independently. Falls back to a **Shadow Clone** when no other eligible **Pet Packs** are available.
- **Pet Packs**
  - Ships with two bundled starter **Pet Packs**: `default` (v2 `8×11` companion spritesheet) and `slime` (v1 `8×9` enemy spritesheet).
  - Hot-reloads local Codex/Petdex-compatible **Pet Packs** (`pet.json` + `.png`/`.webp`) from watched directories or imports directly from Settings, served over a path-validated `pet-asset://` protocol.
- **Notifications & Reminders**
  - **Built-in Reminders** for hydration and breaks, plus persisted **Custom Reminders** (one-time, interval, or IANA-timezone cron schedules) with snooze and typing-pause deferral.
  - Optional **Mirrored Notifications** from Windows Action Center rendered as compact Overlay cards (degrades gracefully to reminders when Package Identity is not registered).
- **Privacy-First Activity Tracking**
  - Global keystroke and click totals are captured via Win32 Raw Input (`WM_INPUT`) on a dedicated message-only thread and stored in SQLite as minute-level **Input Buckets** split by mode.
  - Key codes, characters, window titles, and cursor coordinates are discarded immediately—nothing sensitive is logged or persisted.
  - View a 365-day activity heatmap, peak hours, and RPG stats in the Settings & Stats window.

---

## Screenshots

| Pets, Equipment & Idle RPG | 365-Day Activity Heatmap & Focus Hours |
| :---: | :---: |
| ![Pets & Equipment Settings](docs/assets/settings-pets-rpg.png) | ![Activity Stats & 365-Day Heatmap](docs/assets/settings-stats-heatmap.png) |

<details>
<summary>More screenshots &amp; marketing assets</summary>

#### Reminders & Windows Action Center Mirroring
![Reminders & Notifications Settings](docs/assets/settings-reminders.png)

#### Shareable Social / Launch Card (16:9)
![Tap Pet Social Card](docs/assets/social-card.png)

Ready-to-use visuals live in [`docs/assets/`](docs/assets/):

| Asset | Dimensions | Intended Use |
| --- | --- | --- |
| [`hero-banner.png`](docs/assets/hero-banner.png) | 1280×640 (2:1) | README hero header & GitHub Open Graph social preview |
| [`social-card.png`](docs/assets/social-card.png) | 1200×675 (16:9) | X / Reddit / Product Hunt / launch posts |
| [`demo-overlay.gif`](docs/assets/demo-overlay.gif) | 960×224 (14 fps) | Animated Companion Mode & Idle RPG Boss Wave demo |
| [`settings-pets-rpg.png`](docs/assets/settings-pets-rpg.png) | 1680×1238 | Pets, Equipment & Pet Pack roster showcase |
| [`settings-stats-heatmap.png`](docs/assets/settings-stats-heatmap.png) | 1680×990 | Privacy-first Activity Heatmap & Peak Focus Hours |
| [`settings-reminders.png`](docs/assets/settings-reminders.png) | 1680×1002 | Action Center mirroring & Built-in Reminders |

</details>

---

## Requirements

- **OS**: Windows 10 or Windows 11 (x64)
- **WebView2 Runtime** (preinstalled on Windows 11 and modern Windows 10)
- **Node.js**: 22+
- **Rust**: 1.89+ (`rustup` stable) with Visual Studio C++ Build Tools (MSVC `x86_64-pc-windows-msvc`)

---

## Getting Started

```powershell
# Install frontend dependencies without running lifecycle scripts
npm ci --ignore-scripts

# Run Tap Pet in development mode (Vite + Tauri)
npm run tauri dev
```

To build a release NSIS installer locally:

```powershell
# Standard build
npx tauri build --bundles nsis

# Release build with WinRT Action Center notification mirroring enabled
npx tauri build --bundles nsis -- --features winrt-action-center
```

### Optional: Windows Action Center Mirroring (Sparse MSIX)

Windows requires a Package Identity to call `UserNotificationListener` for **Mirrored Notifications**. Without it, Tap Pet degrades gracefully and continues running **Built-in Reminders** and **Custom Reminders**.

To enable Action Center mirroring on a local or NSIS-installed build:

```powershell
# Register sparse Package Identity (defaults to src-tauri\target\debug or install dir)
.\scripts\register-sparse-package.ps1

# Or specify an explicit directory containing tap-pet.exe
.\scripts\register-sparse-package.ps1 -ExternalLocation "C:\Program Files\Tap Pet"

# Remove registration
.\scripts\register-sparse-package.ps1 -Unregister
```

Then build/launch with `--features winrt-action-center` and grant notification access in **Windows Settings → Privacy & security → Notifications**.

---

## Pet Packs

A **Pet Pack** is a directory containing a `pet.json` manifest and a `.png` or `.webp` spritesheet:

```json
{
  "slug": "default",
  "display_name": "Tap Pet",
  "atlas_version": 2,
  "sprite_file": "spritesheet.png",
  "kind": "companion",
  "cell_width": 192,
  "cell_height": 208,
  "columns": 8,
  "rows": 11
}
```

- Supports atlas v1 (`8×9`) and v2 (`8×11`) grid layouts (auto-inferred from PNG/WebP image dimensions when omitted).
- Drop custom packs into `~/.codex/pets` or `~/.petdex/pets`, or import a folder from **Settings → Pets**.
- To regenerate the bundled starter spritesheets (`default` and `slime`), run:

```powershell
node scripts/generate-starter-pets.mjs
```

---

## Development & Verification

### Frontend

```powershell
npm run typecheck    # TypeScript check (tsc --noEmit)
npm test             # Vitest unit tests
npm run build        # Typecheck + Vite production bundle
```

### Backend (Rust)

```powershell
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
cargo clippy --features winrt-action-center --all-targets -- -D warnings
```

### Regenerating Typed IPC Bindings

Rust IPC payloads derive `ts_rs::TS`. Whenever Rust IPC types change, regenerate `src/types/ipc.generated.ts`:

```powershell
$env:UPDATE_TS_BINDINGS = "1"
cargo test --manifest-path src-tauri/Cargo.toml export_typescript_bindings
```

### CI & Supply-Chain Checks

Pull requests and `main` pushes run:

- **Frontend**: `npm ci --ignore-scripts`, `npm audit --audit-level=high`, `tsc --noEmit`, `vitest`, `vite build`
- **Backend**: `cargo test`, `cargo clippy` (default and `winrt-action-center` features), `cargo-deny` (advisories, licenses, bans, sources)
- **Scripts & Workflows**: `PSScriptAnalyzer` on PowerShell scripts and `zizmor` on GitHub Actions workflows
- **Releases (`v*.*.*`)**: NSIS installer build with SHA-256 checksums, CycloneDX SBOM, and GitHub build provenance attestation

---

## Project Structure

```text
.
├── src/                        # Dual-entry Vite TypeScript frontend
│   ├── overlay/                # Zero-framework Canvas 2D Overlay, interpolator, audio
│   ├── settings/               # React Settings & Stats window (General, Pets, Reminders, Stats)
│   └── types/                  # Generated ts-rs IPC TypeScript definitions
├── src-tauri/                  # Rust Tauri v2 backend
│   ├── resources/              # Bundled starter Pet Packs (default-pet, slime-enemy)
│   ├── src/
│   │   ├── assets/             # Pet Pack parser, importer, and directory watcher
│   │   ├── db/                 # Single SQLite actor (WAL), migrations, queries
│   │   ├── ipc/                # Tauri commands, typed payloads, pet-asset:// protocol
│   │   ├── notifications/      # Built-in/Custom Reminders, queue, WinRT Action Center bridge
│   │   ├── platform/           # Win32 taskbar, hit-testing, Raw Input, display events
│   │   └── sim/                # Pure Rust Companion & Idle RPG engines + Equipment catalog
│   └── deny.toml               # cargo-deny supply-chain policy
├── scripts/                    # Sparse MSIX registration script & starter spritesheet generator
└── docs/                       # Architecture spec, PRD, ADRs, and manual smoke checklist
```

---

## Documentation

- [Domain Glossary](GLOSSARY.md)
- [Product Requirements (PRD)](docs/prd.md)
- [Architecture Specification](docs/architecture.md)
- [Architecture Decision Records (ADRs)](docs/adr/)
- [Windows Manual Smoke Test Checklist](docs/testing/windows-smoke-checklist.md)

---

## License

[MIT](LICENSE)
