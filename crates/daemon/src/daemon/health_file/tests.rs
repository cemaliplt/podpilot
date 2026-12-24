//! The health file read at start and written on each new log, inside a temporary directory.

use std::fs;

use pods_core::health::{self, BatteryLog};
use tokio::sync::watch;

use super::{FILE_NAME, follow, load};
use crate::daemon::paused::on_paused_clock;

fn log(level: u8) -> BatteryLog {
    let text = format!(
        r#"{{"version":1,"samples":[{{"at":10,"part":"left","model":11,"level":{level},"listening":true}}]}}"#
    );
    health::parse(&text).unwrap_or_default()
}

#[test]
fn an_absent_or_damaged_file_reads_as_an_empty_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    assert_eq!(load(&path), BatteryLog::default(), "absent");
    fs::write(&path, "{\"version\":1}\n").unwrap();
    assert_eq!(load(&path), BatteryLog::default(), "damaged");
}

#[test]
fn each_new_log_is_written_and_read_back_at_the_next_start() {
    on_paused_clock(async {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let loaded = log(83);
        let (kept, changes) = watch::channel(loaded.clone());
        let follower = tokio::spawn(follow(changes, path.clone(), loaded));
        kept.send_replace(log(84));
        drop(kept);
        follower.await.unwrap();
        assert_eq!(load(&path), log(84));
    });
}

#[test]
fn the_log_already_written_is_not_written_again() {
    on_paused_clock(async {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let loaded = log(83);
        let (kept, changes) = watch::channel(loaded.clone());
        let follower = tokio::spawn(follow(changes, path.clone(), loaded));
        kept.send_replace(log(83));
        drop(kept);
        follower.await.unwrap();
        assert!(!path.exists(), "the loaded log was written again");
    });
}
