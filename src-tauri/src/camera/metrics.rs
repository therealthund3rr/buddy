// What the camera sends to the backend: numbers only (this module has no image type at all), the
// personal baseline stored from the calibration, the thresholds the page needs (read from
// guidelines.toml, never copied into the page), and how a presence result feeds the activity check.
// Everything here is pure: time and activity come in as parameters.

use crate::activity::ActivitySnapshot;
use crate::rules::guidelines::{Band, CameraRules};
use serde::{Deserialize, Serialize};

/// The user's own reference numbers from the calibration ("siediti bene e premi OK"). Four
/// numbers, nothing else: no image or landmark list is ever stored.
// `rename_all = "camelCase"`: the page's JSON uses `eyeDistance`, Rust fields use `eye_distance`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostureBaseline {
    /// Distance between the pupils; `None` when the face model did not find them (headphones on).
    #[serde(default)]
    pub eye_distance: Option<f64>,
    pub shoulder_width: f64,
    pub neck_ratio: f64,
    /// Distance between the ears. `Option` + `serde(default)`: a calibration saved before this number
    /// existed still loads (as `None`), and the page then falls back to the pupils.
    #[serde(default)]
    pub head_width: Option<f64>,
}

impl PostureBaseline {
    /// A real calibration gives positive, finite numbers; anything else is refused before it is saved.
    pub fn is_usable(&self) -> bool {
        // The head must have been measured one way or the other: by the pupils or by the ears.
        // `chain` joins the numbers that exist: a missing one is fine, a nonsense one is not.
        (self.eye_distance.is_some() || self.head_width.is_some())
            && [self.shoulder_width, self.neck_ratio].iter().chain(self.eye_distance.iter()).chain(self.head_width.iter()).all(|v| v.is_finite() && *v > 0.0)
    }
}

/// One decision of the page, taken by majority over a group of samples. `None` means "could not
/// tell" and never raises a reminder.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraReport {
    /// Someone is in front of the camera.
    pub present: bool,
    pub posture_bad: Option<bool>,
    pub too_close: Option<bool>,
    /// Estimated distance in cm: approximate, only meaningful next to `too_close`.
    pub distance_cm: Option<f64>,
}

/// What the page needs to turn camera numbers into decisions. Sent as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionConfig {
    pub samples_per_decision: u32,
    pub head_forward_ratio: f64,
    pub rounded_shoulders_drop: f64,
    /// Closer than this counts as "too close": the lower end of the distance band minus its margin.
    pub too_close_cm: f64,
    pub assumed_distance_cm: f64,
    pub calibration_samples: u32,
    pub calibration_min_valid: u32,
    pub always_max_ms_per_frame: u32,
    /// `None` until the user has calibrated: then the page reports presence only.
    pub baseline: Option<PostureBaseline>,
}

impl VisionConfig {
    // `&CameraRules` and `&Band` borrow the loaded guidelines: only read, nothing kept.
    pub fn new(camera: &CameraRules, distance: &Band, baseline: Option<PostureBaseline>) -> VisionConfig {
        let keep = 1.0 - f64::from(camera.distance_margin_percent) / 100.0;
        VisionConfig {
            samples_per_decision: camera.samples_per_decision,
            head_forward_ratio: camera.head_forward_ratio,
            rounded_shoulders_drop: camera.rounded_shoulders_drop,
            too_close_cm: f64::from(distance.default_min) * keep,
            assumed_distance_cm: f64::from(camera.assumed_distance_cm),
            calibration_samples: camera.calibration_samples,
            calibration_min_valid: camera.calibration_min_valid,
            always_max_ms_per_frame: camera.always_max_ms_per_frame,
            baseline,
        }
    }
}

/// The latest presence result and when it arrived.
#[derive(Debug, Default)]
pub struct Presence {
    latest: Option<(u64, bool)>,
}

impl Presence {
    pub fn record(&mut self, now: u64, present: bool) {
        self.latest = Some((now, present));
    }

    /// The activity snapshot with the camera's word added, for as long as the result is fresh
    /// (`present_valid_secs` for "someone is there", the shorter `absent_valid_secs` for "nobody").
    /// Someone at the desk who has not touched the keyboard (reading) is not away,
    /// so the idle time is held just under the reset threshold; nobody at the desk while the input
    /// has paused for a natural moment (`short_idle_secs`) counts as away, so the counters restart.
    /// Input alone decides when the result is stale or missing. (Design choice, see guidelines.toml.)
    pub fn fuse(&self, snapshot: &ActivitySnapshot, now: u64, present_valid_secs: u64, absent_valid_secs: u64, reset_secs: u64, short_idle_secs: u64) -> ActivitySnapshot {
        let mut fused = snapshot.clone();
        let Some((at, present)) = self.latest else { return fused };
        let valid_secs = if present { present_valid_secs } else { absent_valid_secs };
        if now.saturating_sub(at) > valid_secs {
            return fused;
        }
        if present {
            fused.idle_seconds = fused.idle_seconds.min(reset_secs.saturating_sub(1));
        } else if fused.idle_seconds >= short_idle_secs {
            fused.idle_seconds = fused.idle_seconds.max(reset_secs);
        }
        fused
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::guidelines::Guidelines;

    const RESET: u64 = 300;
    const SHORT: u64 = 30;
    const VALID: u64 = 600;
    const ABSENT_VALID: u64 = 120;

    fn guidelines() -> Guidelines {
        Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).expect("bundled guidelines must be valid")
    }
    fn idle(seconds: u64) -> ActivitySnapshot {
        ActivitySnapshot { idle_seconds: seconds, ..ActivitySnapshot::neutral() }
    }
    fn fuse(p: &Presence, snapshot: &ActivitySnapshot, now: u64) -> u64 {
        p.fuse(snapshot, now, VALID, VALID, RESET, SHORT).idle_seconds
    }

    #[test]
    fn the_page_gets_its_thresholds_from_the_file_with_the_margin_applied() {
        let g = guidelines();
        let c = VisionConfig::new(&g.camera, &g.rules.distance.cm, None);
        assert_eq!(c.samples_per_decision, 3);
        // 50 cm lower end of the band, minus the 10 % margin.
        assert!((c.too_close_cm - 45.0).abs() < 1e-9);
        assert_eq!(c.assumed_distance_cm, 60.0);
        assert!(c.baseline.is_none());
    }

    #[test]
    fn the_config_json_uses_the_names_the_page_reads_and_carries_the_baseline() {
        let g = guidelines();
        let baseline = PostureBaseline { eye_distance: Some(0.1), shoulder_width: 0.4, neck_ratio: 0.5, head_width: Some(0.2) };
        let json = serde_json::to_value(VisionConfig::new(&g.camera, &g.rules.distance.cm, Some(baseline))).unwrap();
        assert_eq!(json["tooCloseCm"], 45.0);
        assert_eq!(json["baseline"]["eyeDistance"], 0.1);
        assert_eq!(json["samplesPerDecision"], 3);
    }

    #[test]
    fn a_report_is_read_from_the_pages_json_and_unknowns_stay_unknown() {
        let r: CameraReport = serde_json::from_str(r#"{"present":true,"postureBad":null,"tooClose":true,"distanceCm":41.5}"#).unwrap();
        assert_eq!(r, CameraReport { present: true, posture_bad: None, too_close: Some(true), distance_cm: Some(41.5) });
    }

    #[test]
    fn only_positive_finite_baselines_are_usable() {
        let ok = PostureBaseline { eye_distance: Some(0.1), shoulder_width: 0.4, neck_ratio: 0.5, head_width: Some(0.2) };
        assert!(ok.is_usable());
        assert!(!PostureBaseline { eye_distance: Some(0.0), ..ok }.is_usable());
        assert!(!PostureBaseline { neck_ratio: -1.0, ..ok }.is_usable());
        assert!(!PostureBaseline { shoulder_width: f64::NAN, ..ok }.is_usable());
        assert!(!PostureBaseline { eye_distance: Some(f64::INFINITY), ..ok }.is_usable());
        // Headphones on: no pupils, the ears are enough. Neither of the two: refused.
        assert!(PostureBaseline { eye_distance: None, ..ok }.is_usable());
        assert!(!PostureBaseline { eye_distance: None, head_width: None, ..ok }.is_usable());
        // An old calibration has no ear distance and is still usable; a nonsense one is refused.
        assert!(PostureBaseline { head_width: None, ..ok }.is_usable());
        assert!(!PostureBaseline { head_width: Some(0.0), ..ok }.is_usable());
    }

    #[test]
    fn without_a_presence_result_input_alone_decides() {
        let p = Presence::default();
        assert_eq!(fuse(&p, &idle(0), 100), 0);
        assert_eq!(fuse(&p, &idle(400), 100), 400);
    }

    #[test]
    fn someone_at_the_desk_is_not_away_even_after_a_long_pause_in_input() {
        let mut p = Presence::default();
        p.record(100, true);
        assert_eq!(fuse(&p, &idle(400), 110), RESET - 1, "reading: held under the reset threshold");
        assert_eq!(fuse(&p, &idle(10), 110), 10, "active input is left alone");
    }

    #[test]
    fn nobody_at_the_desk_and_input_paused_counts_as_away() {
        let mut p = Presence::default();
        p.record(100, false);
        assert_eq!(fuse(&p, &idle(SHORT), 110), RESET);
        assert_eq!(fuse(&p, &idle(1000), 110), 1000, "longer idle is kept");
    }

    #[test]
    fn nobody_seen_but_the_mouse_is_moving_is_not_away() {
        let mut p = Presence::default();
        p.record(100, false);
        assert_eq!(fuse(&p, &idle(SHORT - 1), 110), SHORT - 1, "the camera may simply not see the user");
    }

    #[test]
    fn a_stale_result_is_ignored() {
        let mut p = Presence::default();
        p.record(0, true);
        assert_eq!(fuse(&p, &idle(400), VALID), RESET - 1, "still valid at the limit");
        assert_eq!(fuse(&p, &idle(400), VALID + 1), 400, "one second later it no longer counts");
    }

    #[test]
    fn a_newer_result_replaces_the_older_one() {
        let mut p = Presence::default();
        p.record(100, false);
        p.record(200, true);
        assert_eq!(fuse(&p, &idle(400), 210), RESET - 1);
    }

    #[test]
    fn the_other_activity_fields_pass_through() {
        let mut p = Presence::default();
        p.record(0, true);
        let busy = ActivitySnapshot { is_fullscreen: true, in_call: true, foreground_app: Some("zoom.exe".into()), idle_seconds: 500 };
        let fused = p.fuse(&busy, 1, VALID, VALID, RESET, SHORT);
        assert!(fused.is_fullscreen && fused.in_call);
        assert_eq!(fused.foreground_app.as_deref(), Some("zoom.exe"));
    }

    #[test]
    fn an_absence_counts_for_a_shorter_time_than_a_presence() {
        let fuse_at = |p: &Presence, snapshot: &ActivitySnapshot, now: u64| p.fuse(snapshot, now, VALID, ABSENT_VALID, RESET, SHORT).idle_seconds;
        let mut absent = Presence::default();
        absent.record(100, false);
        assert_eq!(fuse_at(&absent, &idle(SHORT), 100 + ABSENT_VALID), RESET, "an empty chair still counts at the limit");
        assert_eq!(fuse_at(&absent, &idle(SHORT), 100 + ABSENT_VALID + 1), SHORT, "later, the input alone decides");
        let mut present = Presence::default();
        present.record(100, true);
        assert_eq!(fuse_at(&present, &idle(400), 100 + ABSENT_VALID + 1), RESET - 1, "a presence of the same age still counts");
    }
}
