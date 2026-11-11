// The guided-stretching exercises, loaded from `resources/exercises.toml` so that editing them
// needs no code change. Pure parsing and validation; the file is read by the caller.

use serde::{Deserialize, Serialize};

/// Which mascot animation goes with an exercise. Lives in the data file (`animation = "neck"`),
/// the page maps it to a clip. A missing or unknown value means `Back`, the original stretch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExerciseAnimation {
    Shoulders,
    Neck,
    Wrists,
    #[default]
    Back,
}

impl ExerciseAnimation {
    /// Lenient on purpose: a typo in the data file must not make the whole file unusable.
    fn from_name(name: &str) -> Self {
        match name.trim().to_lowercase().as_str() {
            "shoulders" => Self::Shoulders,
            "neck" => Self::Neck,
            "wrists" => Self::Wrists,
            _ => Self::Back,
        }
    }
}

// A hand-written `Deserialize` (instead of the derive) so that unknown strings fall back to the
// default rather than failing the whole parse.
impl<'de> Deserialize<'de> for ExerciseAnimation {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::from_name(&String::deserialize(d)?))
    }
}

/// One stretch: shown beside the mascot with a countdown.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Exercise {
    pub name: String,
    pub instructions: String,
    pub seconds: u32,
    /// Optional in the file; see `ExerciseAnimation`.
    #[serde(default)]
    pub animation: ExerciseAnimation,
}

/// The longest one exercise may last: a typo like `seconds = 2000` should not trap the user.
const MAX_EXERCISE_SECONDS: u32 = 300;

/// Parses and validates the file's text. Errors say what is wrong, for the log.
pub fn parse(text: &str) -> Result<Vec<Exercise>, String> {
    // The file is a list of `[[exercise]]` tables; this wrapper names that list for serde.
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        exercise: Vec<Exercise>,
    }
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    if file.exercise.is_empty() {
        return Err("no [[exercise]] entries".to_string());
    }
    for e in &file.exercise {
        if e.name.trim().is_empty() {
            return Err("an exercise has no name".to_string());
        }
        if !(1..=MAX_EXERCISE_SECONDS).contains(&e.seconds) {
            return Err(format!("exercise {:?}: seconds must be 1 to {MAX_EXERCISE_SECONDS}, got {}", e.name, e.seconds));
        }
    }
    Ok(file.exercise)
}

/// Reads and parses the file. A problem is logged and gives no exercises, so guided stretching is
/// simply not offered (the rest of Buddy keeps working).
pub fn load_or_log(path: &std::path::Path) -> Vec<Exercise> {
    match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| parse(&text)) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("exercises: {} could not be used: {e}", path.display());
            Vec::new()
        }
    }
}

/// How long the whole sequence lasts.
pub fn total_seconds(exercises: &[Exercise]) -> u64 {
    exercises.iter().map(|e| u64::from(e.seconds)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_file_is_valid_and_short() {
        let list = parse(include_str!("../../resources/exercises.toml")).expect("bundled exercises must be valid");
        assert!((3..=5).contains(&list.len()), "spec: 3-5 short exercises, got {}", list.len());
        assert!(list.iter().all(|e| e.seconds <= 60), "exercises must be short");
    }

    #[test]
    fn exercises_keep_the_file_order() {
        let list = parse("[[exercise]]\nname=\"A\"\ninstructions=\"a\"\nseconds=5\n[[exercise]]\nname=\"B\"\ninstructions=\"b\"\nseconds=7\n").unwrap();
        assert_eq!(list[0].name, "A");
        assert_eq!(list[1].seconds, 7);
        assert_eq!(total_seconds(&list), 12);
    }

    fn with_animation(line: &str) -> Vec<Exercise> {
        parse(&format!("[[exercise]]\nname=\"A\"\ninstructions=\"a\"\nseconds=5\n{line}\n")).unwrap()
    }

    #[test]
    fn a_known_animation_is_read() {
        assert_eq!(with_animation("animation=\"neck\"")[0].animation, ExerciseAnimation::Neck);
        assert_eq!(with_animation("animation=\"shoulders\"")[0].animation, ExerciseAnimation::Shoulders);
        assert_eq!(with_animation("animation=\"wrists\"")[0].animation, ExerciseAnimation::Wrists);
    }

    #[test]
    fn a_missing_or_unknown_animation_falls_back_to_back() {
        assert_eq!(with_animation("")[0].animation, ExerciseAnimation::Back);
        assert_eq!(with_animation("animation=\"cartwheel\"")[0].animation, ExerciseAnimation::Back);
    }

    #[test]
    fn the_animation_is_sent_to_the_page_as_a_lowercase_word() {
        let json = serde_json::to_string(&with_animation("animation=\"wrists\"")[0]).unwrap();
        assert!(json.contains("\"animation\":\"wrists\""), "{json}");
    }

    #[test]
    fn the_bundled_exercises_have_their_own_animations() {
        let list = parse(include_str!("../../resources/exercises.toml")).unwrap();
        let anims: Vec<_> = list.iter().map(|e| e.animation).collect();
        assert_eq!(anims, [ExerciseAnimation::Shoulders, ExerciseAnimation::Neck, ExerciseAnimation::Wrists, ExerciseAnimation::Back]);
    }

    #[test]
    fn an_empty_list_is_rejected() {
        assert!(parse("").is_err());
    }

    #[test]
    fn a_blank_name_or_zero_or_huge_duration_is_rejected() {
        let bad = |name: &str, secs: u32| format!("[[exercise]]\nname=\"{name}\"\ninstructions=\"x\"\nseconds={secs}\n");
        assert!(parse(&bad(" ", 10)).is_err());
        assert!(parse(&bad("A", 0)).is_err());
        assert!(parse(&bad("A", 301)).is_err());
        assert!(parse(&bad("A", 300)).is_ok());
    }

    #[test]
    fn broken_toml_is_an_error_not_a_panic() {
        assert!(parse("[[exercise]\nname=").is_err());
    }
}
