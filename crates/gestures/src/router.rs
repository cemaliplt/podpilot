// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// Derived from MousePods (https://github.com/starman-tech/mousepods)
// Copyright 2026 Matteo Gaudioso (starman-tech)
// Changes to the original Python implementation: Rust port for PodPilot.

//! Activation window routing: one mapped action per teeth double click window.

use crate::detector::{GestureConfig, GestureEvent};

#[derive(Debug, Clone, Copy)]
pub struct GestureRouter {
    armed_until_s: f64,
    freeze_until_s: f64,
}

impl Default for GestureRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl GestureRouter {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            armed_until_s: f64::NEG_INFINITY,
            freeze_until_s: f64::NEG_INFINITY,
        }
    }

    #[must_use]
    pub fn armed(&self, t_s: f64) -> bool {
        t_s < self.armed_until_s
    }

    #[must_use]
    pub fn freeze_until_s(&self) -> f64 {
        self.freeze_until_s
    }

    #[must_use]
    pub fn frozen(&self, t_s: f64) -> bool {
        t_s < self.freeze_until_s
    }

    /// Routes one event, returning the action to execute when one applies.
    pub fn route(&mut self, event: &mut GestureEvent, config: &GestureConfig) -> Option<String> {
        let action = config
            .mapping
            .get(&event.kind)
            .filter(|mapped| !mapped.is_empty())
            .cloned()
            .unwrap_or_else(|| "none".to_string());
        if config.require_activation {
            if event.kind == config.activation {
                self.armed_until_s = event.t_s + config.window_s;
                event.action = Some("activation".to_string());
                return None;
            }
            if !self.armed(event.t_s) {
                event.action = None;
                event.blocked = true;
                return None;
            }
            if action == "none" {
                event.action = None;
                return None;
            }
            self.armed_until_s = f64::NEG_INFINITY;
        } else if action == "none" {
            event.action = None;
            return None;
        }
        event.action = Some(action.clone());
        self.freeze_until_s = event.t_s + config.freeze_after_s;
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::GestureRouter;
    use crate::detector::{GestureConfig, GestureEvent, GestureKind};
    use pods_motion::Vec3;

    fn event(t_s: f64, kind: GestureKind) -> GestureEvent {
        GestureEvent {
            t_s,
            kind,
            confidence: 1.0,
            peak: 1.0,
            axis: "+x".to_string(),
            side: None,
            vec: Vec3::new(1.0, 0.0, 0.0),
            dur_ms: 10.0,
            gyro_mean_dps: 0.0,
            gyro_max_dps: 0.0,
            thr: 0.45,
            interval_s: None,
            start: None,
            lobes: None,
            action: None,
            blocked: false,
        }
    }

    #[test]
    fn double_click_opens_window_and_one_action_per_window() {
        let config = GestureConfig::default();
        let mut router = GestureRouter::new();
        let mut activation = event(0.0, GestureKind::TeethDouble);
        assert_eq!(router.route(&mut activation, &config), None);
        assert_eq!(activation.action.as_deref(), Some("activation"));
        assert!(router.armed(0.5));
        let mut click = event(0.5, GestureKind::TeethClick);
        assert_eq!(
            router.route(&mut click, &config).as_deref(),
            Some("left_click")
        );
        assert!(!router.armed(0.9));
        let mut second = event(0.9, GestureKind::TeethClick);
        assert_eq!(router.route(&mut second, &config), None);
        assert!(second.blocked);
    }

    #[test]
    fn window_expires() {
        let config = GestureConfig::default();
        let mut router = GestureRouter::new();
        let mut activation = event(0.0, GestureKind::TeethDouble);
        drop(router.route(&mut activation, &config));
        let mut click = event(2.5, GestureKind::TeethClick);
        assert_eq!(router.route(&mut click, &config), None);
        assert!(click.blocked);
    }

    #[test]
    fn no_activation_routes_by_mapping() {
        let config = GestureConfig {
            require_activation: false,
            ..GestureConfig::default()
        };
        let mut router = GestureRouter::new();
        let mut click = event(1.0, GestureKind::TeethClick);
        assert_eq!(
            router.route(&mut click, &config).as_deref(),
            Some("left_click")
        );
        assert!(!click.blocked);
        assert!(router.frozen(1.5));
        assert!(!router.frozen(1.7));
    }

    #[test]
    fn unmapped_gesture_is_none() {
        let mut config = GestureConfig {
            require_activation: false,
            ..GestureConfig::default()
        };
        config.mapping.clear();
        let mut router = GestureRouter::new();
        let mut click = event(1.0, GestureKind::TeethClick);
        assert_eq!(router.route(&mut click, &config), None);
        assert_eq!(click.action, None);
    }
}
