use std::fs;
use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter};

pub const MAX_LOG_FILES: usize = 5;

/// Prunes old `tap-pet.log*` files in `logs_dir`, keeping at most `max_files` most-recent files.
pub fn prune_old_logs(logs_dir: &Path, max_files: usize) -> usize {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return 0;
    };

    let mut log_files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|name| name.starts_with("tap-pet.log"))
                    .unwrap_or(false)
        })
        .collect();

    if log_files.len() <= max_files {
        return 0;
    }

    // Daily appender filenames sort chronologically by YYYY-MM-DD suffix.
    log_files.sort();
    let to_remove = log_files.len() - max_files;
    let mut removed = 0;
    for path in log_files.into_iter().take(to_remove) {
        if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Initializes daily-rotated, non-blocking file logging in `<app_local_data_dir>/logs/`
/// with a 5-day rolling cap.
pub fn init_logging(logs_dir: &Path) -> Result<WorkerGuard, String> {
    fs::create_dir_all(logs_dir)
        .map_err(|e| format!("failed to create logs directory {}: {e}", logs_dir.display()))?;

    let _ = prune_old_logs(logs_dir, MAX_LOG_FILES);

    let file_appender = tracing_appender::rolling::daily(logs_dir, "tap-pet.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,tao=warn"));

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt::layer().with_ansi(false).with_writer(non_blocking))
        .try_init();

    Ok(guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn prune_old_logs_enforces_five_day_rolling_cap() {
        let tmp = tempdir().unwrap();
        for day in 1..=8 {
            let name = format!("tap-pet.log.2026-01-0{day}");
            fs::write(tmp.path().join(name), "log line").unwrap();
        }
        // Unrelated file must not be touched
        fs::write(tmp.path().join("README.txt"), "keep").unwrap();

        let removed = prune_old_logs(tmp.path(), MAX_LOG_FILES);
        assert_eq!(removed, 3);

        assert!(!tmp.path().join("tap-pet.log.2026-01-01").exists());
        assert!(!tmp.path().join("tap-pet.log.2026-01-02").exists());
        assert!(!tmp.path().join("tap-pet.log.2026-01-03").exists());
        assert!(tmp.path().join("tap-pet.log.2026-01-04").exists());
        assert!(tmp.path().join("tap-pet.log.2026-01-08").exists());
        assert!(tmp.path().join("README.txt").exists());
    }
}
