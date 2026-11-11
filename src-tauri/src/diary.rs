// A small plain-text diary in Buddy's data folder (`camera.log`): one dated line per note. It exists
// so that "the camera stayed off for hours" can be explained afterwards. It takes text only, and the
// camera module (which may not touch files, see scripts/check-camera-privacy.mjs) writes through it:
// when a window opened, closed or failed, and why the camera is not allowed. Never anything it saw.

use std::io::Write;
use std::path::PathBuf;

/// The diary is cut when it passes this size (the previous part is kept once, as `<name>.old`).
const MAX_BYTES: u64 = 300_000;
/// Longest line kept from one note.
const MAX_CHARS: usize = 300;

pub struct Diary {
    path: PathBuf,
}

impl Diary {
    pub fn new(path: PathBuf) -> Diary {
        Diary { path }
    }

    /// Adds one line. A diary that cannot be written is not worth an error: `let _` drops it.
    pub fn note(&self, text: &str) {
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = std::fs::rename(&self.path, self.path.with_extension("log.old"));
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(file, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), one_line(text));
        }
    }
}

/// One line per note, whatever the text holds: control characters (newlines too) are dropped.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_short_line() {
        assert_eq!(one_line("a\nb\r\tc"), "abc");
        assert_eq!(one_line(&"x".repeat(1000)).len(), MAX_CHARS);
    }
}
