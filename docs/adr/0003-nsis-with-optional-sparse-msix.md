# NSIS installer with optional sparse MSIX Package Identity

Tap Pet distributes via Tauri's standard NSIS installer rather than requiring pure MSIX packaging, with an optional sparse package manifest registration script to grant Windows Package Identity for `UserNotificationListener`. This preserves Tauri's built-in auto-updater and allows unsigned local/release builds to run cleanly by degrading gracefully to Built-in and Custom Reminders when Package Identity or user consent is unavailable.
