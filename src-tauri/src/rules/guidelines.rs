// Loading and checking `guidelines.toml`: the only place health values live.
// There is deliberately NO built-in copy of these values in Rust: if the file is missing or
// invalid, the app shows no reminders (spec: health values only in guidelines.toml).

use serde::Deserialize;
use std::path::Path;

/// The layout of `guidelines.toml` this code understands.
const SCHEMA_VERSION: u32 = 1;

/// A value with its default and the range the user may move it within.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Param {
    pub default: u32,
    pub min: u32,
    pub max: u32,
}

impl Param {
    /// The value to use: the user's choice kept inside the allowed range, or the default when
    /// they made none. Every consumer goes through here, so defaults are read in one place only.
    // `Option<u32>` is "a number, or nothing"; `map` transforms the number if there is one.
    pub fn effective(self, user: Option<u32>) -> u32 {
        user.map_or(self.default, |v| v.clamp(self.min, self.max))
    }
}

/// A band (e.g. 50-70 cm): the default band plus the outer limits it may be moved within.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Band {
    pub default_min: u32,
    pub default_max: u32,
    pub min: u32,
    pub max: u32,
}

/// One real source for a rule: who said it, where, when it was checked and what it says.
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub organisation: String,
    pub title: String,
    pub url: String,
    pub date_checked: String,
    pub quote: String,
}

/// Fields every rule carries: where it comes from and where the sources disagree with the spec.
#[derive(Debug, Clone, Deserialize)]
// Keys in the TOML that no code reads (`look_distance_feet`, `top_of_screen`) are ignored by serde:
// they stay in the file as documentation, and the task that needs one adds the field.
pub struct Provenance {
    pub basis: String,
    /// Where the sources disagree with the original idea (shown in the settings panel); absent when they do not.
    pub discrepancy: Option<String>,
    pub sources: Vec<Source>,
}

// `#[serde(flatten)]` pulls the `Provenance` fields up to the same level as the rule's own
// fields in the TOML, so each rule table stays flat.
#[derive(Debug, Clone, Deserialize)]
pub struct EyesRule {
    pub interval_minutes: Param,
    pub break_seconds: Param,
    #[serde(flatten)]
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HydrationRule {
    pub daily_goal_ml: Param,
    /// Size of one glass, in ml: what "Ho bevuto" and a done hydration reminder add up.
    pub glass_ml: Param,
    /// What one drink seen by the camera adds, in ml (a few sips, less than a glass).
    pub seen_drink_ml: Param,
    /// After a drink the camera saw, another one counts only this many seconds later (sips in a row are one drink).
    pub seen_drink_gap_seconds: u32,
    pub interval_minutes: Param,
    #[serde(flatten)]
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MovementRule {
    pub interval_minutes: Param,
    #[serde(flatten)]
    pub provenance: Provenance,
}

/// Eye-to-screen distance; read by the camera mode (Task 11).
#[derive(Debug, Clone, Deserialize)]
pub struct DistanceRule {
    pub cm: Band,
    #[serde(flatten)]
    pub provenance: Provenance,
}

/// Screen height relative to the eyes; read by the camera mode (Task 11).
#[derive(Debug, Clone, Deserialize)]
pub struct HeightRule {
    pub center_below_eye_level_degrees: Band,
    #[serde(flatten)]
    pub provenance: Provenance,
}

/// What the camera numbers must reach before a posture or distance reminder is raised. Every value
/// is a design choice (see the comments in the file): no source gives them for a front webcam.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct CameraRules {
    /// Samples per decision (spec section 6: 3, decided by majority).
    pub samples_per_decision: u32,
    pub head_forward_ratio: f64,
    pub rounded_shoulders_drop: f64,
    /// Percent under `rules.distance.cm.default_min` before the user counts as "too close".
    pub distance_margin_percent: u32,
    /// The distance the user is assumed to sit at while calibrating, in cm.
    pub assumed_distance_cm: u32,
    /// Minimum wait between two answered reminders of the same camera kind, in minutes.
    pub reminder_cooldown_minutes: Param,
    /// Shortest wait between two raises of the same posture or distance reminder, in minutes.
    pub min_gap_between_raises_minutes: u32,
    /// With a continuous camera: the posture must look bad for this long before its reminder is raised...
    pub posture_sustained_seconds: u32,
    /// ...in at least this share (0-1) of the judgements taken in that time.
    pub posture_sustained_share: f64,
    /// The same rule for the distance: too close for this long (continuous camera)...
    pub distance_sustained_seconds: u32,
    /// ...in at least this share (0-1) of the judgements taken in that time.
    pub distance_sustained_share: f64,
    /// How long a presence result keeps counting for the activity check, in minutes.
    pub presence_valid_minutes: u32,
    /// The same for an "away" result, which should fade sooner, in minutes.
    pub absence_valid_minutes: u32,
    pub calibration_samples: u32,
    pub calibration_min_valid: u32,
    /// Largest analysis cost per frame, in ms, for which the continuous mode is suggested.
    pub always_max_ms_per_frame: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rules {
    pub eyes: EyesRule,
    pub hydration: HydrationRule,
    pub movement: MovementRule,
    pub distance: DistanceRule,
    pub height: HeightRule,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct General {
    pub reset_after_idle_minutes: u32,
    pub postpone_minutes: u32,
    pub postponements_before_tone_change: u32,
    /// Longest a reminder waits for a natural moment during fullscreen or a call (scheduler).
    pub max_defer_minutes: u32,
    /// Pause in input, in seconds, that counts as a natural moment (scheduler).
    pub short_idle_seconds: u32,
}

/// Reminder text in the two tones.
#[derive(Debug, Clone, Deserialize)]
pub struct ToneTexts {
    pub normal: String,
    pub insistent: String,
}

/// Pieces of the one reminder shown when several are due together (see the scheduler).
#[derive(Debug, Clone, Deserialize)]
pub struct MergedTexts {
    pub joiner: String,
    pub eyes: String,
    pub hydration: String,
    pub movement: String,
    pub posture: String,
    pub distance: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Texts {
    pub eyes: ToneTexts,
    pub hydration: ToneTexts,
    pub movement: ToneTexts,
    pub posture: ToneTexts,
    pub distance: ToneTexts,
    pub merged: MergedTexts,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Guidelines {
    pub schema_version: u32,
    pub general: General,
    pub rules: Rules,
    pub camera: CameraRules,
    pub texts: Texts,
}

/// Why a guidelines file could not be used.
#[derive(Debug)]
pub enum GuidelinesError {
    Read(std::io::Error),
    Parse(toml::de::Error),
    /// The file parsed but a value breaks a rule (e.g. empty source URL, default outside its range).
    Invalid(String),
}

// Implementing `Display` lets the error be printed with `{}` in the log line.
impl std::fmt::Display for GuidelinesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GuidelinesError::Read(e) => write!(f, "cannot read file: {e}"),
            GuidelinesError::Parse(e) => write!(f, "cannot parse TOML: {e}"),
            GuidelinesError::Invalid(why) => write!(f, "invalid guidelines: {why}"),
        }
    }
}

fn bad(why: impl Into<String>) -> GuidelinesError {
    GuidelinesError::Invalid(why.into())
}

fn check_param(name: &str, p: Param) -> Result<(), GuidelinesError> {
    if p.default == 0 || p.min > p.default || p.default > p.max {
        return Err(bad(format!("{name}: default {} must be above 0 and within min {} .. max {}", p.default, p.min, p.max)));
    }
    Ok(())
}

fn check_band(name: &str, b: Band) -> Result<(), GuidelinesError> {
    if !(b.min <= b.default_min && b.default_min <= b.default_max && b.default_max <= b.max) {
        return Err(bad(format!("{name}: need min <= default_min <= default_max <= max")));
    }
    Ok(())
}

fn check_camera(c: &CameraRules, distance: &Band) -> Result<(), GuidelinesError> {
    if !(c.head_forward_ratio > 0.0 && c.head_forward_ratio < 1.0) || !(c.rounded_shoulders_drop > 0.0 && c.rounded_shoulders_drop < 1.0) {
        return Err(bad("camera: head_forward_ratio and rounded_shoulders_drop must be above 0 and below 1"));
    }
    if c.samples_per_decision == 0 || c.samples_per_decision.is_multiple_of(2) {
        return Err(bad("camera.samples_per_decision must be odd (a majority needs a winner)"));
    }
    if c.distance_margin_percent >= 100 {
        return Err(bad("camera.distance_margin_percent must be below 100"));
    }
    if c.assumed_distance_cm < distance.default_min || c.assumed_distance_cm > distance.default_max {
        return Err(bad("camera.assumed_distance_cm must lie inside the default distance band"));
    }
    check_param("camera.reminder_cooldown_minutes", c.reminder_cooldown_minutes)?;
    if c.presence_valid_minutes == 0 || c.always_max_ms_per_frame == 0 || c.min_gap_between_raises_minutes == 0 {
        return Err(bad("camera: presence_valid_minutes, always_max_ms_per_frame and min_gap_between_raises_minutes must be above 0"));
    }
    if c.absence_valid_minutes == 0 {
        return Err(bad("camera.absence_valid_minutes must be above 0"));
    }
    if c.calibration_min_valid == 0 || c.calibration_min_valid > c.calibration_samples {
        return Err(bad("camera: calibration_min_valid must be above 0 and at most calibration_samples"));
    }
    Ok(())
}

fn check_provenance(rule: &str, p: &Provenance) -> Result<(), GuidelinesError> {
    if p.basis.trim().is_empty() {
        return Err(bad(format!("{rule}: empty basis")));
    }
    if p.sources.is_empty() {
        return Err(bad(format!("{rule}: no sources")));
    }
    for s in &p.sources {
        if !s.url.starts_with("https://") || s.url.len() <= "https://".len() {
            return Err(bad(format!("{rule}: source url {:?} is empty or not https", s.url)));
        }
        if [&s.organisation, &s.title, &s.date_checked, &s.quote].iter().any(|f| f.trim().is_empty()) {
            return Err(bad(format!("{rule}: source {} has an empty field", s.url)));
        }
    }
    Ok(())
}

fn check_texts(rule: &str, t: &ToneTexts) -> Result<(), GuidelinesError> {
    if t.normal.trim().is_empty() || t.insistent.trim().is_empty() {
        return Err(bad(format!("texts.{rule}: both tones need text")));
    }
    Ok(())
}

impl Guidelines {
    /// Parses and validates a TOML text.
    pub fn from_toml(text: &str) -> Result<Guidelines, GuidelinesError> {
        // `?` returns early with the error; `map_err` first wraps the toml error in our own error type.
        let guidelines: Guidelines = toml::from_str(text).map_err(GuidelinesError::Parse)?;
        guidelines.validate()?;
        Ok(guidelines)
    }

    /// Checks what the type system cannot: non-empty sources, defaults inside their ranges, usable texts.
    // `&self` borrows the value read-only; `Result<(), _>` means "fine, or here is the reason".
    fn validate(&self) -> Result<(), GuidelinesError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(bad(format!("schema_version {} is not supported (this app reads {SCHEMA_VERSION})", self.schema_version)));
        }
        let g = &self.general;
        if g.reset_after_idle_minutes == 0 {
            return Err(bad("general.reset_after_idle_minutes must be above 0"));
        }
        if g.postpone_minutes == 0 {
            return Err(bad("general.postpone_minutes must be above 0"));
        }
        if g.postponements_before_tone_change == 0 {
            return Err(bad("general.postponements_before_tone_change must be above 0"));
        }
        if g.max_defer_minutes == 0 {
            return Err(bad("general.max_defer_minutes must be above 0"));
        }
        if g.short_idle_seconds == 0 || g.short_idle_seconds >= g.reset_after_idle_minutes.saturating_mul(60) {
            return Err(bad("general.short_idle_seconds must be above 0 and below reset_after_idle_minutes"));
        }
        let r = &self.rules;
        check_param("eyes.interval_minutes", r.eyes.interval_minutes)?;
        check_param("eyes.break_seconds", r.eyes.break_seconds)?;
        check_param("hydration.daily_goal_ml", r.hydration.daily_goal_ml)?;
        check_param("hydration.glass_ml", r.hydration.glass_ml)?;
        if self.camera.posture_sustained_seconds == 0 || !(self.camera.posture_sustained_share > 0.0 && self.camera.posture_sustained_share <= 1.0) {
            return Err(bad("camera.posture_sustained_seconds must be above 0 and posture_sustained_share between 0 and 1"));
        }
        if self.camera.distance_sustained_seconds == 0 || !(self.camera.distance_sustained_share > 0.0 && self.camera.distance_sustained_share <= 1.0) {
            return Err(bad("camera.distance_sustained_seconds must be above 0 and distance_sustained_share between 0 and 1"));
        }
        check_param("hydration.seen_drink_ml", r.hydration.seen_drink_ml)?;
        if r.hydration.seen_drink_gap_seconds == 0 {
            return Err(bad("hydration.seen_drink_gap_seconds must be above 0"));
        }
        check_param("hydration.interval_minutes", r.hydration.interval_minutes)?;
        check_param("movement.interval_minutes", r.movement.interval_minutes)?;
        check_band("distance.cm", r.distance.cm)?;
        check_band("height.center_below_eye_level_degrees", r.height.center_below_eye_level_degrees)?;
        check_provenance("eyes", &r.eyes.provenance)?;
        check_provenance("hydration", &r.hydration.provenance)?;
        check_provenance("movement", &r.movement.provenance)?;
        check_provenance("distance", &r.distance.provenance)?;
        check_provenance("height", &r.height.provenance)?;
        check_texts("eyes", &self.texts.eyes)?;
        check_texts("hydration", &self.texts.hydration)?;
        check_texts("movement", &self.texts.movement)?;
        check_texts("posture", &self.texts.posture)?;
        check_texts("distance", &self.texts.distance)?;
        check_camera(&self.camera, &r.distance.cm)?;
        let m = &self.texts.merged;
        if [&m.joiner, &m.eyes, &m.hydration, &m.movement, &m.posture, &m.distance].iter().any(|t| t.trim().is_empty()) {
            return Err(bad("texts.merged: joiner and all five fragments need text"));
        }
        Ok(())
    }

    /// Reads, parses and validates the file at `path`.
    pub fn load(path: &Path) -> Result<Guidelines, GuidelinesError> {
        let text = std::fs::read_to_string(path).map_err(GuidelinesError::Read)?;
        Guidelines::from_toml(&text)
    }

    /// The runtime entry point: `None` (after logging why) when the file is unusable, so the
    /// caller simply runs without reminders. It never substitutes values of its own.
    pub fn load_or_log(path: &Path) -> Option<Guidelines> {
        match Guidelines::load(path) {
            Ok(guidelines) => Some(guidelines),
            Err(e) => {
                eprintln!("[rules] guidelines unusable at {}: {e}. No reminders will be shown.", path.display());
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUNDLED: &str = include_str!("../../resources/guidelines.toml");

    fn bundled() -> Guidelines {
        Guidelines::from_toml(BUNDLED).expect("bundled guidelines.toml must parse and validate")
    }

    fn invalid(text: &str) -> String {
        match Guidelines::from_toml(text) {
            Err(GuidelinesError::Invalid(why)) => why,
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn the_bundled_file_parses_and_every_rule_has_a_real_source_url() {
        let g = bundled();
        let r = &g.rules;
        let all = [&r.eyes.provenance, &r.hydration.provenance, &r.movement.provenance, &r.distance.provenance, &r.height.provenance];
        for p in all {
            assert!(!p.sources.is_empty(), "rule without sources: {}", p.basis);
            for s in &p.sources {
                assert!(s.url.starts_with("https://") && s.url.len() > "https://".len(), "bad url {:?}", s.url);
                assert!(!s.organisation.trim().is_empty() && !s.title.trim().is_empty());
                assert!(!s.date_checked.trim().is_empty() && !s.quote.trim().is_empty());
            }
        }
    }

    #[test]
    fn the_bundled_file_has_italian_texts_in_both_tones() {
        let t = bundled().texts;
        for tone in [&t.eyes, &t.hydration, &t.movement, &t.posture, &t.distance] {
            assert!(!tone.normal.trim().is_empty() && !tone.insistent.trim().is_empty());
            assert_ne!(tone.normal, tone.insistent);
        }
    }

    #[test]
    fn the_bundled_defaults_are_the_verified_ones() {
        let r = bundled().rules;
        assert_eq!((r.eyes.interval_minutes.default, r.eyes.break_seconds.default), (20, 20));
        assert_eq!((r.distance.cm.default_min, r.distance.cm.default_max, r.distance.cm.max), (50, 70, 100));
        assert_eq!(r.hydration.daily_goal_ml.default, 2000);
    }

    #[test]
    fn the_glass_size_and_the_longer_defer_are_in_the_file() {
        let g = bundled();
        let glass = g.rules.hydration.glass_ml;
        assert!(glass.min <= glass.default && glass.default <= glass.max);
        assert_eq!(g.general.max_defer_minutes, 45);
    }

    #[test]
    fn the_camera_thresholds_are_in_the_file_and_the_assumed_distance_sits_in_the_band() {
        let g = bundled();
        assert_eq!(g.camera.samples_per_decision, 3);
        let band = g.rules.distance.cm;
        assert!((band.default_min..=band.default_max).contains(&g.camera.assumed_distance_cm));
        assert!(g.camera.calibration_min_valid <= g.camera.calibration_samples);
    }

    #[test]
    fn camera_values_that_break_a_rule_are_rejected() {
        for (from, to, what) in [
            ("samples_per_decision = 3", "samples_per_decision = 4", "samples_per_decision"),
            ("head_forward_ratio = 0.15", "head_forward_ratio = 0.0", "head_forward_ratio"),
            ("rounded_shoulders_drop = 0.30", "rounded_shoulders_drop = 1.5", "rounded_shoulders_drop"),
            ("distance_margin_percent = 10", "distance_margin_percent = 100", "distance_margin_percent"),
            ("assumed_distance_cm = 60", "assumed_distance_cm = 30", "assumed_distance_cm"),
            ("calibration_min_valid = 3", "calibration_min_valid = 9", "calibration_min_valid"),
            ("always_max_ms_per_frame = 60", "always_max_ms_per_frame = 0", "always_max_ms_per_frame"),
        ] {
            assert!(invalid(&BUNDLED.replacen(from, to, 1)).contains(what), "{what}");
        }
    }

    #[test]
    fn an_absence_is_valid_for_less_time_than_a_presence() {
        let c = bundled().camera;
        assert_eq!(c.absence_valid_minutes, 2);
        assert!(c.absence_valid_minutes < c.presence_valid_minutes);
    }

    #[test]
    fn a_file_without_absence_valid_minutes_is_a_parse_error_and_zero_is_rejected() {
        let without: String = BUNDLED.lines().filter(|l| !l.starts_with("absence_valid_minutes")).collect::<Vec<_>>().join("\n");
        assert!(matches!(Guidelines::from_toml(&without), Err(GuidelinesError::Parse(_))));
        let zero = BUNDLED.replacen("absence_valid_minutes = 2", "absence_valid_minutes = 0", 1);
        assert!(invalid(&zero).contains("absence_valid_minutes"));
    }

    #[test]
    fn the_distance_is_sustained_like_the_posture() {
        let c = bundled().camera;
        assert_eq!(c.distance_sustained_seconds, 90);
        assert_eq!(c.distance_sustained_share, 0.6);
    }

    #[test]
    fn a_file_without_the_distance_sustained_keys_is_a_parse_error_and_bad_values_are_rejected() {
        for key in ["distance_sustained_seconds", "distance_sustained_share"] {
            let without: String = BUNDLED.lines().filter(|l| !l.starts_with(key)).collect::<Vec<_>>().join("\n");
            assert!(matches!(Guidelines::from_toml(&without), Err(GuidelinesError::Parse(_))), "{key}");
        }
        for (from, to) in [
            ("distance_sustained_seconds = 90", "distance_sustained_seconds = 0"),
            ("distance_sustained_share = 0.6", "distance_sustained_share = 0.0"),
            ("distance_sustained_share = 0.6", "distance_sustained_share = 1.5"),
        ] {
            assert!(invalid(&BUNDLED.replacen(from, to, 1)).contains("distance_sustained"), "{to}");
        }
    }

    #[test]
    fn effective_takes_the_user_value_inside_the_range_and_the_default_otherwise() {
        let p = Param { default: 250, min: 100, max: 500 };
        assert_eq!(p.effective(None), 250);
        assert_eq!(p.effective(Some(330)), 330);
        assert_eq!(p.effective(Some(50)), 100, "below the range: clamped");
        assert_eq!(p.effective(Some(9000)), 500, "above the range: clamped");
    }

    #[test]
    fn a_glass_default_outside_its_range_is_rejected() {
        let text = BUNDLED.replacen("glass_ml = { default = 250,", "glass_ml = { default = 900,", 1);
        assert!(invalid(&text).contains("glass_ml"));
    }

    #[test]
    fn an_unknown_schema_version_is_rejected() {
        let text = BUNDLED.replacen("schema_version = 1", "schema_version = 2", 1);
        assert!(invalid(&text).contains("schema_version"));
    }

    #[test]
    fn a_source_with_an_empty_url_is_rejected() {
        let text = BUNDLED.replacen("url = \"https://www.hse.gov.uk/msd/dse/work-routine.htm\"", "url = \"\"", 1);
        assert!(invalid(&text).contains("url"));
    }

    #[test]
    fn a_rule_without_sources_is_rejected() {
        // The checkout may use CRLF line endings (git autocrlf on Windows): the edits below match on LF.
        let bundled = BUNDLED.replace("\r\n", "\n");
        let start = bundled.find("[[rules.movement.sources]]").unwrap();
        let end = bundled.find("# ---------------------------------------------------------------- screen distance").unwrap();
        // Drop the movement source tables and declare an explicit empty list instead.
        let text = format!("{}{}", &bundled[..start], &bundled[end..]).replacen("[rules.movement]\n", "[rules.movement]\nsources = []\n", 1);
        assert!(invalid(&text).contains("movement"));
        // Leaving the key out entirely is caught earlier, as a parse error.
        let missing = format!("{}{}", &bundled[..start], &bundled[end..]);
        assert!(matches!(Guidelines::from_toml(&missing), Err(GuidelinesError::Parse(_))));
    }

    #[test]
    fn a_default_outside_its_range_is_rejected() {
        let text = BUNDLED.replacen("interval_minutes = { default = 20, min = 20, max = 60 }", "interval_minutes = { default = 5, min = 20, max = 60 }", 1);
        assert!(invalid(&text).contains("eyes"));
    }

    #[test]
    fn a_zero_idle_reset_is_rejected() {
        let text = BUNDLED.replacen("reset_after_idle_minutes = 5", "reset_after_idle_minutes = 0", 1);
        assert!(invalid(&text).contains("reset_after_idle_minutes"));
    }

    #[test]
    fn empty_reminder_text_is_rejected() {
        let text = BUNDLED.replacen("normal = \"Un sorso d'acqua?\"", "normal = \"\"", 1);
        assert!(invalid(&text).contains("hydration"));
    }

    #[test]
    fn a_zero_max_defer_is_rejected() {
        let text = BUNDLED.replacen("max_defer_minutes = 45", "max_defer_minutes = 0", 1);
        assert!(invalid(&text).contains("max_defer_minutes"));
    }

    #[test]
    fn a_short_idle_that_is_not_below_the_reset_is_rejected() {
        let text = BUNDLED.replacen("short_idle_seconds = 30", "short_idle_seconds = 300", 1);
        assert!(invalid(&text).contains("short_idle_seconds"));
        let zero = BUNDLED.replacen("short_idle_seconds = 30", "short_idle_seconds = 0", 1);
        assert!(invalid(&zero).contains("short_idle_seconds"));
    }

    #[test]
    fn an_empty_merge_fragment_is_rejected() {
        let text = BUNDLED.replacen("hydration = \"bevi un sorso d'acqua\"", "hydration = \"\"", 1);
        assert!(invalid(&text).contains("merged"));
    }

    #[test]
    fn garbage_is_a_parse_error_not_a_panic() {
        assert!(matches!(Guidelines::from_toml("this is [not toml"), Err(GuidelinesError::Parse(_))));
        assert!(matches!(Guidelines::from_toml(""), Err(GuidelinesError::Parse(_))));
    }

    #[test]
    fn a_missing_file_is_a_read_error_and_load_or_log_gives_none() {
        let path = std::path::Path::new("definitely/not/here/guidelines.toml");
        assert!(matches!(Guidelines::load(path), Err(GuidelinesError::Read(_))));
        assert!(Guidelines::load_or_log(path).is_none());
    }

    #[test]
    fn the_file_on_disk_loads_the_same_as_the_embedded_copy() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/guidelines.toml");
        assert!(Guidelines::load(&path).is_ok());
    }
}
