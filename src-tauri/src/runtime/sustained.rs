// The "sustained" rule shared by the posture and the distance: with a continuous camera one
// judgement is noise, so a reminder needs the problem to last. Pure logic, no clock and no I/O.

use std::collections::VecDeque;

/// Keeps the recent judgements of one measure and turns them into a lasting verdict.
pub struct Sustained {
    /// The judgements of the last `secs` seconds (time, bad), oldest first.
    // `VecDeque`: a list that is cheap to push at the back and pop at the front.
    seen: VecDeque<(u64, bool)>,
    secs: u64,
    share: f64,
}

impl Sustained {
    /// `secs`: how long the problem must last; `share` (0-1): how many of the judgements in that time must say "bad".
    pub fn new(secs: u64, share: f64) -> Sustained {
        Sustained { seen: VecDeque::new(), secs, share }
    }

    /// Forgets everything seen so far (empty chair, pause): the count starts again.
    // `&mut self` borrows the value mutably: the method may change it (here, empty the list) and the caller keeps it.
    pub fn clear(&mut self) {
        self.seen.clear();
    }

    /// Whether the measure counts as bad (`Some(true)`), as fine (`Some(false)`), or cannot be
    /// said yet (`None`). With a continuous camera one judgement is noise: it is bad only when most
    /// of the last `secs` were, and fine again only when clearly few of them are
    /// (half the share), so a reminder does not flicker on and off around the limit.
    pub fn verdict(&mut self, bad: bool, continuous: bool, now: u64) -> Option<bool> {
        if !continuous {
            self.seen.clear();
            return Some(bad);
        }
        self.seen.push_back((now, bad));
        // `while let`: keep dropping the oldest judgement for as long as it is older than the window.
        while let Some(&(at, _)) = self.seen.front() {
            if now.saturating_sub(at) <= self.secs {
                break;
            }
            self.seen.pop_front();
        }
        let share = self.seen.iter().filter(|(_, bad)| *bad).count() as f64 / self.seen.len() as f64;
        // The judgements must cover (nearly) the whole time: right after sitting down nothing has lasted yet.
        let covered = self.seen.front().is_some_and(|(first, _)| now.saturating_sub(*first) * 10 >= self.secs * 9);
        if covered && share >= self.share {
            Some(true)
        } else if share <= self.share / 2.0 {
            Some(false)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECS: u64 = 90;
    const SHARE: f64 = 0.6;

    fn sustained() -> Sustained {
        Sustained::new(SECS, SHARE)
    }

    #[test]
    fn one_moment_is_not_enough() {
        let mut s = sustained();
        assert_eq!(s.verdict(true, true, 100), None);
        assert_eq!(s.verdict(true, true, 102), None);
    }

    #[test]
    fn bad_for_the_whole_time_counts() {
        let mut s = sustained();
        let mut now = 100;
        // "The whole time" allows for the gap between two judgements: nine tenths of it is enough.
        while now < 100 + SECS * 9 / 10 {
            assert_ne!(s.verdict(true, true, now), Some(true), "too early at {now}");
            now += 2;
        }
        assert_eq!(s.verdict(true, true, now), Some(true));
    }

    #[test]
    fn a_few_good_judgements_do_not_hide_it_but_mostly_good_never_counts() {
        let mut slouching = sustained();
        let mut mostly_good = sustained();
        let mut last = (None, None);
        for i in 0..=SECS / 2 + 1 {
            let now = 100 + i * 2;
            last = (slouching.verdict(i % 5 != 0, true, now), mostly_good.verdict(i % 5 == 0, true, now));
        }
        assert_eq!(last.0, Some(true));
        assert_ne!(last.1, Some(true));
    }

    #[test]
    fn it_is_withdrawn_only_when_clearly_fine() {
        let mut s = sustained();
        let mut now = 100;
        while now <= 100 + SECS {
            s.verdict(true, true, now);
            now += 2;
        }
        assert_ne!(s.verdict(false, true, now), Some(false), "one good judgement changes nothing");
        let mut later = now + 2;
        let mut last = None;
        while later <= now + 2 + SECS + 10 {
            last = s.verdict(false, true, later);
            later += 2;
        }
        assert_eq!(last, Some(false));
    }

    #[test]
    fn without_a_continuous_camera_each_decision_counts_by_itself() {
        let mut s = sustained();
        assert_eq!(s.verdict(true, false, 100), Some(true));
        assert_eq!(s.verdict(false, false, 101), Some(false));
    }

    #[test]
    fn clearing_starts_the_count_again() {
        let mut s = sustained();
        let mut now = 100;
        while now < 100 + SECS - 10 {
            s.verdict(true, true, now);
            now += 2;
        }
        s.clear();
        for step in 1..=10 {
            assert_ne!(s.verdict(true, true, now + step * 2), Some(true));
        }
    }
}
