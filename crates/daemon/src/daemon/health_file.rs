//! The battery log in `health.json` beside the state file, read once at start and saved when a sample lands.

use std::path::{Path, PathBuf};

use pods_core::health::{self, BatteryLog};
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::log;
use super::owner_file::{self, Failures};
use super::prefs::RETRY_PAUSE;

pub(super) const FILE_NAME: &str = "health.json";

/// The log kept at the last stop, or an empty one when the file is absent or unreadable.
pub(super) fn load(path: &Path) -> BatteryLog {
    let text = match owner_file::read_private(path) {
        Ok(Some(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        Ok(None) => return BatteryLog::default(),
        Err(error) => {
            log(&format!("health: cannot read {}: {error}", path.display()));
            return BatteryLog::default();
        }
    };
    health::parse(&text)
        .inspect_err(|error| log(&format!("health: {} unreadable: {error}", path.display())))
        .unwrap_or_default()
}

/// Saves each log that differs from `written`, the one loaded at start, a failed one again every `RETRY_PAUSE`; once the driver drops the sender it makes one last try and returns.
pub(super) async fn follow(
    mut changes: watch::Receiver<BatteryLog>,
    path: PathBuf,
    mut written: BatteryLog,
) {
    let mut failures = Failures::new(format!("health: {} is saved again", path.display()));
    loop {
        let open = if failures.failing() {
            // The owed log waits out the pause, unless a newer one or the stop comes first.
            timeout(RETRY_PAUSE, changes.changed())
                .await
                .unwrap_or(Ok(()))
                .is_ok()
        } else {
            changes.changed().await.is_ok()
        };
        let latest = changes.borrow_and_update().clone();
        if latest != written || failures.failing() {
            let target = path.clone();
            let text = health::render(&latest);
            match spawn_blocking(move || save(&target, &text)).await {
                // After a failure the file may hold either log, so the next attempt saves the latest.
                Ok(result) => {
                    written = if result.is_ok() {
                        latest
                    } else {
                        BatteryLog::default()
                    };
                    failures.note(result);
                }
                Err(error) => {
                    written = BatteryLog::default();
                    log(&format!("health: the write did not finish: {error}"));
                }
            }
        }
        if !open {
            return;
        }
    }
}

/// Writes `text` to `path`; the log is not worth a directory sync, and a failed write is retried.
fn save(path: &Path, text: &str) -> Result<(), String> {
    owner_file::write(path, text.as_bytes())
        .map_err(|step| format!("health: cannot write {}: {step}", path.display()))
}

#[cfg(test)]
mod tests;
