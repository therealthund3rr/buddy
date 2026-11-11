// Today's water progress against the daily goal, as shown when the mascot is clicked.
// Pure: the numbers come from storage (ml drunk today) and the effective settings.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    /// Millilitres drunk today.
    pub ml: u32,
    pub goal_ml: u32,
    /// What the "Ho bevuto" button adds, for its label.
    pub glass_ml: u32,
    /// The Italian line for the bubble.
    pub text: String,
}

/// Builds the progress for `drunk_ml` (a sum from the database, so a float) against `goal_ml`.
pub fn progress(drunk_ml: f64, goal_ml: u32, glass_ml: u32) -> Progress {
    // `as u32` on a float rounds toward zero and clamps negatives/NaN to 0: fine for a sum of positive glasses.
    let ml = drunk_ml.round() as u32;
    let text = if ml >= goal_ml {
        format!("Obiettivo raggiunto: {ml} ml su {goal_ml}")
    } else {
        // Widened to u64 so a large goal cannot overflow the multiplication.
        let percent = u64::from(ml) * 100 / u64::from(goal_ml.max(1));
        format!("Oggi hai bevuto {ml} ml su {goal_ml} ({percent}%)")
    };
    Progress { ml, goal_ml, glass_ml, text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partway_shows_millilitres_and_a_rounded_down_percentage() {
        let p = progress(750.0, 2000, 250);
        assert_eq!((p.ml, p.goal_ml, p.glass_ml), (750, 2000, 250));
        assert_eq!(p.text, "Oggi hai bevuto 750 ml su 2000 (37%)");
    }

    #[test]
    fn nothing_drunk_yet() {
        assert_eq!(progress(0.0, 2000, 250).text, "Oggi hai bevuto 0 ml su 2000 (0%)");
    }

    #[test]
    fn reaching_or_passing_the_goal_says_so() {
        assert_eq!(progress(2000.0, 2000, 250).text, "Obiettivo raggiunto: 2000 ml su 2000");
        assert_eq!(progress(2250.0, 2000, 250).text, "Obiettivo raggiunto: 2250 ml su 2000");
    }

    #[test]
    fn a_stray_negative_or_nan_sum_reads_as_zero() {
        assert_eq!(progress(-5.0, 2000, 250).ml, 0);
        assert_eq!(progress(f64::NAN, 2000, 250).ml, 0);
    }
}
