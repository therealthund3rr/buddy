// The settings panel, backend side and pure: which changes the panel may make, whether they are
// inside the ranges of `guidelines.toml`, and the view of everything the panel shows. The ranges
// are checked HERE, not only in the page: a page that sends a wrong number is refused.

use super::Settings;
use crate::rules::guidelines::{Param, Provenance, Rules};
use crate::storage::DayStats;
use serde::{Deserialize, Serialize};

/// Longest call-app fragment and longest list the panel accepts (a typo guard, not a health value).
const CALL_APP_MAX_LEN: usize = 40;
const CALL_APPS_MAX: usize = 30;

/// The three reminders that run on a timer, whose interval the user may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntervalRule {
    Eyes,
    Hydration,
    Movement,
}

impl IntervalRule {
    /// The name used in the Italian error message.
    fn label(self) -> &'static str {
        match self {
            IntervalRule::Eyes => "Pausa occhi",
            IntervalRule::Hydration => "Promemoria acqua",
            IntervalRule::Movement => "Movimento",
        }
    }

    fn param(self, rules: &Rules) -> Param {
        match self {
            IntervalRule::Eyes => rules.eyes.interval_minutes,
            IntervalRule::Hydration => rules.hydration.interval_minutes,
            IntervalRule::Movement => rules.movement.interval_minutes,
        }
    }
}

/// One change the panel asks for. `None` in a number field means "back to the default".
// `tag = "kind"` makes the JSON carry the variant name in a `kind` field, e.g.
// `{ "kind": "interval", "rule": "eyes", "minutes": 30 }`; serde picks the variant from it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Interval { rule: IntervalRule, minutes: Option<u32> },
    WaterGoal { ml: Option<u32> },
    StrictMode { on: bool },
    CallApps { apps: Vec<String> },
}

fn within(what: &str, unit: &str, value: Option<u32>, range: Param) -> Result<Option<u32>, String> {
    match value {
        None => Ok(None),
        Some(v) if (range.min..=range.max).contains(&v) => Ok(Some(v)),
        Some(_) => Err(format!("{what}: scegli un valore tra {} e {} {unit}.", range.min, range.max)),
    }
}

/// Trims, lowercases and de-duplicates the fragments (matching ignores case anyway). Refuses an
/// entry that is empty after trimming, too long, or holds control characters.
fn clean_call_apps(apps: &[String]) -> Result<Vec<String>, String> {
    if apps.len() > CALL_APPS_MAX {
        return Err(format!("Troppe app: al massimo {CALL_APPS_MAX}."));
    }
    let mut clean: Vec<String> = Vec::new();
    for app in apps {
        let name = app.trim().to_lowercase();
        if name.is_empty() {
            return Err("Una voce dell'elenco è vuota.".to_string());
        }
        if name.chars().count() > CALL_APP_MAX_LEN || name.chars().any(char::is_control) {
            return Err(format!("\"{name}\" non è un nome valido (al massimo {CALL_APP_MAX_LEN} caratteri, senza caratteri speciali)."));
        }
        if !clean.contains(&name) {
            clean.push(name);
        }
    }
    Ok(clean)
}

impl Change {
    /// Checks the change against the allowed ranges and returns it cleaned up, or the Italian reason
    /// it was refused. Nothing is changed here.
    // `&self` borrows the change to read it; the cleaned copy is a new value.
    pub fn check(&self, rules: &Rules) -> Result<Change, String> {
        Ok(match self {
            Change::Interval { rule, minutes } => Change::Interval { rule: *rule, minutes: within(rule.label(), "minuti", *minutes, rule.param(rules))? },
            Change::WaterGoal { ml } => Change::WaterGoal { ml: within("Obiettivo acqua", "ml", *ml, rules.hydration.daily_goal_ml)? },
            Change::StrictMode { on } => Change::StrictMode { on: *on },
            Change::CallApps { apps } => Change::CallApps { apps: clean_call_apps(apps)? },
        })
    }

    /// Writes an already checked change into the settings.
    pub fn apply(&self, settings: &mut Settings) {
        match self {
            Change::Interval { rule: IntervalRule::Eyes, minutes } => settings.eyes_interval_minutes = *minutes,
            Change::Interval { rule: IntervalRule::Hydration, minutes } => settings.hydration_interval_minutes = *minutes,
            Change::Interval { rule: IntervalRule::Movement, minutes } => settings.movement_interval_minutes = *minutes,
            Change::WaterGoal { ml } => settings.daily_water_goal_ml = *ml,
            Change::StrictMode { on } => settings.strict_mode = *on,
            Change::CallApps { apps } => settings.call_apps = apps.clone(),
        }
    }
}

/// A number the panel edits: what is in force, the default, the allowed range, and whether the user changed it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ValueView {
    pub value: u32,
    pub default: u32,
    pub min: u32,
    pub max: u32,
    pub custom: bool,
}

fn value_view(range: Param, chosen: Option<u32>) -> ValueView {
    ValueView { value: range.effective(chosen), default: range.default, min: range.min, max: range.max, custom: chosen.is_some() }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceView {
    pub organisation: String,
    pub title: String,
    pub url: String,
}

/// Where one rule comes from, for the "Fonti" section.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleSourcesView {
    /// Italian name of the rule.
    pub rule: &'static str,
    pub basis: String,
    /// Where the sources disagree with the original idea; the text is in English, like the sources.
    pub discrepancy: Option<String>,
    pub sources: Vec<SourceView>,
}

fn rule_sources(rule: &'static str, p: &Provenance) -> RuleSourcesView {
    RuleSourcesView {
        rule,
        basis: p.basis.clone(),
        discrepancy: p.discrepancy.clone(),
        sources: p.sources.iter().map(|s| SourceView { organisation: s.organisation.clone(), title: s.title.clone(), url: s.url.clone() }).collect(),
    }
}

/// Everything the settings window draws, except the camera (which has its own live status).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PanelView {
    pub eyes_interval: ValueView,
    pub hydration_interval: ValueView,
    pub movement_interval: ValueView,
    /// How long the eye break lasts (seconds), for the first-run guide's text.
    pub eyes_break_seconds: u32,
    pub water_goal: ValueView,
    pub strict_mode: bool,
    pub call_apps: Vec<String>,
    /// A posture baseline is saved (the calibration was done at least once).
    pub calibrated: bool,
    pub onboarding_done: bool,
    pub stats: DayStats,
    pub sources: Vec<RuleSourcesView>,
}

pub fn panel_view(settings: &Settings, rules: &Rules, stats: DayStats) -> PanelView {
    PanelView {
        eyes_interval: value_view(rules.eyes.interval_minutes, settings.eyes_interval_minutes),
        hydration_interval: value_view(rules.hydration.interval_minutes, settings.hydration_interval_minutes),
        movement_interval: value_view(rules.movement.interval_minutes, settings.movement_interval_minutes),
        eyes_break_seconds: rules.eyes.break_seconds.default,
        water_goal: value_view(rules.hydration.daily_goal_ml, settings.daily_water_goal_ml),
        strict_mode: settings.strict_mode,
        call_apps: settings.call_apps.clone(),
        calibrated: settings.posture_baseline.is_some(),
        onboarding_done: settings.onboarding_done,
        stats,
        sources: vec![
            rule_sources("Pausa occhi (20-20-20)", &rules.eyes.provenance),
            rule_sources("Acqua", &rules.hydration.provenance),
            rule_sources("Movimento", &rules.movement.provenance),
            rule_sources("Distanza dallo schermo", &rules.distance.provenance),
            rule_sources("Altezza dello schermo", &rules.height.provenance),
        ],
    }
}

/// True when `url` is one of the source links of the guidelines. The only link the app ever opens
/// is one of these, and only after a click, so the page cannot make Buddy open an arbitrary address.
pub fn is_known_source_url(rules: &Rules, url: &str) -> bool {
    [&rules.eyes.provenance, &rules.hydration.provenance, &rules.movement.provenance, &rules.distance.provenance, &rules.height.provenance]
        .iter()
        .flat_map(|p| p.sources.iter())
        .any(|s| s.url == url)
        // Runtime check on top of the file's own validation: only https links are ever handed to Windows.
        && url.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::guidelines::Guidelines;

    fn rules() -> Rules {
        // The real bundled file: the ranges tested here are the ones the app ships with.
        Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).expect("bundled guidelines must be valid").rules
    }

    fn interval(rule: IntervalRule, minutes: Option<u32>) -> Change {
        Change::Interval { rule, minutes }
    }

    #[test]
    fn a_value_inside_the_range_is_accepted_at_both_edges() {
        let r = rules();
        for (rule, p) in [(IntervalRule::Eyes, r.eyes.interval_minutes), (IntervalRule::Hydration, r.hydration.interval_minutes), (IntervalRule::Movement, r.movement.interval_minutes)] {
            for minutes in [p.min, p.default, p.max] {
                assert_eq!(interval(rule, Some(minutes)).check(&r), Ok(interval(rule, Some(minutes))), "{rule:?} {minutes}");
            }
        }
        let goal = r.hydration.daily_goal_ml;
        assert_eq!(Change::WaterGoal { ml: Some(goal.min) }.check(&r), Ok(Change::WaterGoal { ml: Some(goal.min) }));
        assert_eq!(Change::WaterGoal { ml: Some(goal.max) }.check(&r), Ok(Change::WaterGoal { ml: Some(goal.max) }));
    }

    #[test]
    fn a_value_outside_the_range_is_refused_with_the_range_in_the_message() {
        let r = rules();
        for (rule, p) in [(IntervalRule::Eyes, r.eyes.interval_minutes), (IntervalRule::Hydration, r.hydration.interval_minutes), (IntervalRule::Movement, r.movement.interval_minutes)] {
            for bad in [0, p.min - 1, p.max + 1, 100_000] {
                let err = interval(rule, Some(bad)).check(&r).unwrap_err();
                assert!(err.contains(&format!("tra {} e {}", p.min, p.max)), "{rule:?} {bad}: {err}");
            }
        }
        let goal = r.hydration.daily_goal_ml;
        for bad in [0, goal.min - 1, goal.max + 1, u32::MAX] {
            assert!(Change::WaterGoal { ml: Some(bad) }.check(&r).is_err(), "{bad}");
        }
    }

    #[test]
    fn none_means_back_to_the_default_and_is_always_accepted() {
        let r = rules();
        assert_eq!(interval(IntervalRule::Eyes, None).check(&r), Ok(interval(IntervalRule::Eyes, None)));
        assert_eq!(Change::WaterGoal { ml: None }.check(&r), Ok(Change::WaterGoal { ml: None }));
    }

    #[test]
    fn a_checked_change_lands_in_its_own_field_only() {
        let mut s = Settings::default();
        interval(IntervalRule::Hydration, Some(45)).apply(&mut s);
        Change::WaterGoal { ml: Some(2500) }.apply(&mut s);
        Change::StrictMode { on: true }.apply(&mut s);
        Change::CallApps { apps: vec!["skype".into()] }.apply(&mut s);
        let expected = Settings { hydration_interval_minutes: Some(45), daily_water_goal_ml: Some(2500), strict_mode: true, call_apps: vec!["skype".into()], ..Settings::default() };
        assert_eq!(s, expected);
        interval(IntervalRule::Hydration, None).apply(&mut s);
        assert_eq!(s.hydration_interval_minutes, None);
    }

    #[test]
    fn call_apps_are_trimmed_lowercased_and_deduplicated() {
        let r = rules();
        let change = Change::CallApps { apps: vec!["  Zoom ".into(), "zoom".into(), "Teams".into()] };
        assert_eq!(change.check(&r), Ok(Change::CallApps { apps: vec!["zoom".into(), "teams".into()] }));
        assert_eq!(Change::CallApps { apps: vec![] }.check(&r), Ok(Change::CallApps { apps: vec![] }), "an empty list switches call detection off");
    }

    #[test]
    fn call_apps_that_are_empty_too_long_or_too_many_are_refused() {
        let r = rules();
        assert!(Change::CallApps { apps: vec!["zoom".into(), "   ".into()] }.check(&r).is_err());
        assert!(Change::CallApps { apps: vec!["x".repeat(CALL_APP_MAX_LEN + 1)] }.check(&r).is_err());
        assert!(Change::CallApps { apps: vec!["zo\u{0}om".into()] }.check(&r).is_err());
        let many: Vec<String> = (0..=CALL_APPS_MAX).map(|i| format!("app{i}")).collect();
        assert!(Change::CallApps { apps: many }.check(&r).is_err());
    }

    #[test]
    fn the_page_sends_changes_as_tagged_json() {
        let change: Change = serde_json::from_str(r#"{"kind":"interval","rule":"eyes","minutes":30}"#).unwrap();
        assert_eq!(change, interval(IntervalRule::Eyes, Some(30)));
        let change: Change = serde_json::from_str(r#"{"kind":"water_goal","ml":null}"#).unwrap();
        assert_eq!(change, Change::WaterGoal { ml: None });
        assert!(serde_json::from_str::<Change>(r#"{"kind":"format_disk"}"#).is_err());
        assert!(serde_json::from_str::<Change>(r#"{"kind":"interval","rule":"eyes","minutes":-5}"#).is_err(), "a negative number is not even a number here");
    }

    #[test]
    fn the_view_shows_the_effective_value_the_range_and_whether_it_is_custom() {
        let r = rules();
        let view = panel_view(&Settings::default(), &r, DayStats::default());
        assert_eq!(view.eyes_interval, ValueView { value: r.eyes.interval_minutes.default, default: r.eyes.interval_minutes.default, min: r.eyes.interval_minutes.min, max: r.eyes.interval_minutes.max, custom: false });
        assert!(!view.calibrated && !view.onboarding_done && !view.strict_mode);
        assert_eq!(view.eyes_break_seconds, r.eyes.break_seconds.default);
        let chosen = Settings { daily_water_goal_ml: Some(3000), movement_interval_minutes: Some(40), ..Settings::default() };
        let view = panel_view(&chosen, &r, DayStats::default());
        assert_eq!((view.water_goal.value, view.water_goal.custom), (3000, true));
        assert_eq!((view.movement_interval.value, view.movement_interval.custom), (40, true));
    }

    #[test]
    fn the_view_lists_every_rule_with_its_sources_and_the_discrepancy_notes() {
        let r = rules();
        let view = panel_view(&Settings::default(), &r, DayStats::default());
        assert_eq!(view.sources.len(), 5);
        for rule in &view.sources {
            assert!(!rule.sources.is_empty(), "{}", rule.rule);
            assert!(rule.sources.iter().all(|s| s.url.starts_with("https://") && !s.organisation.is_empty() && !s.title.is_empty()));
        }
        // The bundled file records, e.g., that the AAO pages do not state 20-20-20: that note must reach the panel.
        assert!(view.sources[0].discrepancy.as_deref().is_some_and(|d| d.contains("American Optometric Association")));
    }

    #[test]
    fn a_listed_url_is_still_refused_unless_it_is_https() {
        // An edited guidelines file must not be able to make the app open file:, http: or any other scheme.
        let mut r = rules();
        for bad in ["file:///C:/Windows/System32/calc.exe", "http://example.com/a", "ms-settings:privacy", "HTTPS://example.com"] {
            r.eyes.provenance.sources[0].url = bad.to_string();
            assert!(!is_known_source_url(&r, bad), "{bad}");
        }
        r.eyes.provenance.sources[0].url = "https://example.com/ok".to_string();
        assert!(is_known_source_url(&r, "https://example.com/ok"));
    }

    #[test]
    fn only_a_url_from_the_guidelines_may_be_opened() {
        let r = rules();
        assert!(is_known_source_url(&r, "https://www.hse.gov.uk/msd/dse/work-routine.htm"));
        assert!(!is_known_source_url(&r, "https://www.hse.gov.uk/msd/dse/work-routine.htm?x=1"));
        assert!(!is_known_source_url(&r, "https://example.com"));
        assert!(!is_known_source_url(&r, "file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_known_source_url(&r, ""));
    }
}
