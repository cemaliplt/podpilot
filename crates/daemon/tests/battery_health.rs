//! The battery health estimate through the built daemon: a kept log, a worn pair's next reading, and the estimate in the status document.

// Inside cfg(test) so the lint table lets helpers unwrap, as it lets the tests themselves.
#[cfg(test)]
#[expect(
    dead_code,
    reason = "each suite uses part of the shared support, so the rest goes unused here"
)]
mod support;

#[cfg(test)]
mod tests {
    use std::fs::{self, DirBuilder};
    use std::os::unix::fs::DirBuilderExt;

    use pods_fake::Profile;
    use pods_samples::Placed::{InEar, OutOfEar};
    use pods_samples::{CASE, Cell, LEFT};
    use serde_json::{Value, json};

    use super::support::rig::{Device, Rig};
    use super::support::wait_for;

    /// `Model::AirPodsPro3`, the model the fake pods name.
    const PRO3: i64 = 11;

    fn draining(level: u8) -> Cell {
        Cell {
            level,
            charging: false,
        }
    }

    #[expect(
        clippy::disallowed_types,
        reason = "health.json is dated by the daemon's wall clock"
    )]
    fn unix_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    /// A linked rig whose log holds the right bud falling from 100 to 72 over 80 minutes, with the bud now at 60.
    fn with_a_kept_run() -> (Rig, Device) {
        let mut rig = Rig::new();
        let device = rig.add_pods(Profile::default());
        device.pods.set_battery(LEFT, draining(60), CASE);
        let file = rig.session().health_file();
        DirBuilder::new()
            .mode(0o700)
            .create(file.parent().unwrap())
            .unwrap();
        let now = unix_now();
        let right = |ago: u64, level: u8| json!({"at": now.saturating_sub(ago), "part": "right", "model": PRO3, "level": level, "listening": true});
        let log = json!({
            "version": 1,
            "samples": [right(7_200, 100), right(4_800, 86), right(2_400, 72)],
        });
        fs::write(&file, format!("{log}\n")).unwrap();
        rig.start();
        rig.link_up(&device);
        rig.wait_filled();
        (rig, device)
    }

    fn kept(rig: &Rig) -> Vec<Value> {
        let text = fs::read_to_string(rig.session().health_file()).unwrap();
        let log: Value = serde_json::from_str(&text).unwrap();
        log["samples"].as_array().unwrap().clone()
    }

    #[test]
    fn a_kept_run_sets_the_estimate_and_wearing_starts_and_ends_another() {
        let (rig, device) = with_a_kept_run();
        // 28 points in 80 minutes is 21% an hour against Apple's 12.5%.
        let status = rig.wait_status("the estimate", |status| status["health_right"] == 60);
        assert_eq!(status["health_left"], 0);
        assert_eq!(status["health_headset"], 0);

        for (listening, placed) in [(true, InEar), (false, OutOfEar)] {
            device.pods.set_ear(placed, placed);
            wait_for(&format!("a sample with listening {listening}"), || {
                let samples = kept(&rig);
                let last = samples.last()?;
                (last["level"] == 60 && last["listening"] == listening).then_some(())
            });
        }
        assert!(
            kept(&rig).iter().all(|sample| sample["part"] == "right"),
            "the left bud is charging"
        );
        rig.finish();
    }

    #[test]
    fn a_pair_out_of_the_ear_adds_nothing() {
        let (rig, device) = with_a_kept_run();
        device.pods.set_ear(OutOfEar, OutOfEar);
        rig.wait_status("both buds out", |status| {
            status["left"]["in_ear"] == false && status["right"]["in_ear"] == false
        });
        let before = kept(&rig).len();
        device.pods.set_battery(LEFT, draining(40), CASE);
        rig.wait_status("the lower reading", |status| status["right"]["level"] == 40);
        assert_eq!(kept(&rig).len(), before);
        rig.finish();
    }
}
