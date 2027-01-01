pub mod display_events;
pub mod fullscreen;
pub mod geometry;
pub mod hit_test;
pub mod raw_input;
pub mod taskbar;

use std::path::Path;

/// Opens a directory in Windows File Explorer (no-op on non-Windows targets).
pub fn open_folder_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|e| format!("failed to open folder in Explorer: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}
