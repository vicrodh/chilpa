//! When each picture is shown. Times are in microseconds.

/// Later than this the video was held, or the machine was: it goes on from
/// where it is and does not run after the time that passed.
const HELD: u64 = 250_000;

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Show it after this long.
    Show(u64),
    /// The one after it is already due.
    Skip,
}

/// The moment at which a video would have begun to be where it is.
#[derive(Default)]
pub struct Pace(Option<i128>);

impl Pace {
    /// What to do, at `now`, with a picture due at `due` that stays `lasts`.
    pub fn step(&mut self, now: u64, due: u64, lasts: u64) -> Step {
        let fresh = i128::from(now) - i128::from(due);
        let began = *self.0.get_or_insert(fresh);
        let late = fresh - began;
        if late > HELD.into() {
            self.0 = Some(fresh);
            return Step::Show(0);
        }
        if late > 0 && late >= lasts.into() {
            return Step::Skip;
        }
        Step::Show(u64::try_from(-late).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_picture_waits_for_its_time() {
        let mut pace = Pace::default();
        assert_eq!(pace.step(1_000, 0, 40_000), Step::Show(0));
        assert_eq!(pace.step(3_000, 40_000, 40_000), Step::Show(38_000));
        assert_eq!(pace.step(41_000, 80_000, 40_000), Step::Show(40_000));
    }

    #[test]
    fn a_window_that_is_slower_than_the_video_skips_what_it_cannot_show() {
        let mut pace = Pace::default();
        pace.step(0, 0, 10_000);
        // One that is a little late is still the one to see.
        assert_eq!(pace.step(19_000, 10_000, 10_000), Step::Show(0));
        assert_eq!(pace.step(33_000, 20_000, 10_000), Step::Skip);
        assert_eq!(pace.step(33_000, 30_000, 10_000), Step::Show(0));
        assert_eq!(pace.step(33_000, 40_000, 10_000), Step::Show(7_000));
    }

    #[test]
    fn one_that_was_held_goes_on_from_where_it_is() {
        let mut pace = Pace::default();
        pace.step(0, 0, 40_000);
        assert_eq!(pace.step(9_000_000, 40_000, 40_000), Step::Show(0));
        assert_eq!(pace.step(9_001_000, 80_000, 40_000), Step::Show(39_000));
    }
}
