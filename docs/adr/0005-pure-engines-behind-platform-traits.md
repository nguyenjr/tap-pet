# Pure domain engines behind thin Win32 trait adapters

All Windows-specific OS calls (`SHAppBarMessage`, `SHQueryUserNotificationState`, `GetCursorPos`, `WM_INPUT`, `GetLastInputInfo`, WinRT `UserNotificationListener`), system clocks, and randomness are isolated behind small Rust traits in thin `platform/` and `notifications/action_center.rs` adapters. Keeping geometry, hit-testing, RPG simulation, notification gating, and input rate-limiting in pure Rust engines lets the full core test suite run deterministically in `cargo test` without a live Windows desktop session.
