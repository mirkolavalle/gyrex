//! Keeping up with the clock when the frames of the graphics card must be copied to memory: with
//! 8K the card decodes them all in time, but the copy may not. The ones to skip are skipped
//! before it, so that the video loses frames instead of slowing down.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Behind the clock by more than this (seconds) = late.
const LATE: f64 = 0.15;
/// Catching up aims a little after the clock, which goes on meanwhile: more if the frames take
/// longer to arrive, up to `FARTHEST`.
const AHEAD: f64 = 0.1;
const FARTHEST: f64 = 1.0;
/// Late again within this time: not a single hiccup, the copy cannot keep up.
const AGAIN: Duration = Duration::from_secs(3);
/// Just after a change the frames on their way are still the old ones: late again does not count.
const SETTLE: Duration = Duration::from_millis(700);
/// After this time without being late, more frames are tried; twice as long after every failure.
const CALM: Duration = Duration::from_secs(10);
/// At least one frame in this many is always shown.
const FEWEST: u32 = 5;

/// Shared by the player, which knows the time, and by the decoding threads.
pub struct Pace(Mutex<State>);

struct State {
    /// Frames before this second are not needed any more.
    from: f64,
    /// How far after the clock it aimed.
    ahead: f64,
    /// One frame in `step` is copied.
    step: u32,
    /// Number of a frame that is copied, whatever the step.
    first: i64,
    /// When the step or `from` changed.
    since: Option<Instant>,
    /// Wait before trying more frames.
    calm: Duration,
    /// More frames are being tried.
    trying: bool,
}

impl Default for Pace {
    fn default() -> Self {
        Self(Mutex::new(State { from: f64::MIN, ahead: AHEAD, step: 1, first: 0, since: None, calm: CALM, trying: false }))
    }
}

impl Pace {
    /// Always one frame in so many that about 30 a second are left, for a video with a frame
    /// every `period` seconds. The one at second `from` is always there.
    pub(super) fn thirty_a_second(&self, period: f64, from: f64) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.step = (1.0 / (30.0 * period)).round().max(1.0) as u32;
        s.first = (from / period).round() as i64;
    }

    /// Said by the player at every repaint while it plays: it shows second `shown`, and the
    /// clock is at `clock`.
    pub fn report(&self, shown: f64, clock: f64) {
        self.report_at(shown, clock, Instant::now());
    }

    fn report_at(&self, shown: f64, clock: f64, now: Instant) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = s.since.map(|t| now.duration_since(t));
        // `shown < from`: it is already catching up
        if clock - shown > LATE && shown >= s.from {
            let settling = quiet.is_some_and(|q| q < SETTLE);
            // it aimed too near, and when the frame arrived it was late already
            s.ahead = if settling { (s.ahead + clock - shown).min(FARTHEST) } else { AHEAD };
            s.from = clock + s.ahead;
            if settling {
                return;
            }
            if quiet.is_some_and(|q| q < AGAIN) {
                s.step = (s.step + 1).min(FEWEST);
                if std::mem::take(&mut s.trying) {
                    s.calm *= 2;
                }
            }
            s.since = Some(now);
        } else if s.step > 1 && quiet.is_some_and(|q| q > s.calm) {
            s.step -= 1;
            s.trying = true;
            s.since = Some(now);
        }
    }

    /// Whether the frame at second `time` is to be skipped, in a video with a frame every
    /// `period` seconds. The two lenses give the same answer for the same frame.
    pub(super) fn skips(&self, time: f64, period: f64) -> bool {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        time < s.from || ((time / period).round() as i64 - s.first) % i64::from(s.step) != 0
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn thirty_frames_a_second() {
        let kept = |rate: f64, from: f64| {
            let p = Pace::default();
            p.thirty_a_second(1.0 / rate, from);
            assert!(!p.skips(from, 1.0 / rate));
            (0..rate as i64).filter(|i| !p.skips(from + *i as f64 / rate, 1.0 / rate)).count()
        };
        assert_eq!([25.0, 30.0, 50.0, 60.0].map(|rate| kept(rate, 3.0 + 1.0 / rate)), [25, 30, 25, 30]);
    }

    #[test]
    fn a_hiccup_does_not_cost_frames() {
        let (p, start) = (Pace::default(), Instant::now());
        let at = |s: f64| start + Duration::from_secs_f64(s);
        assert!(!p.skips(0.0, 0.02) && !p.skips(0.02, 0.02));
        p.report_at(1.0, 1.1, at(1.1));
        assert!(!p.skips(1.02, 0.02));
        // late once: jumps to the clock, then all the frames
        p.report_at(1.0, 1.3, at(1.3));
        assert!(p.skips(1.38, 0.02) && !p.skips(1.42, 0.02) && !p.skips(1.44, 0.02));
    }

    /// Where every frame takes long to arrive, a jump that aims too near would be followed by
    /// another, and hardly any frame would be seen.
    #[test]
    fn aims_farther_when_frames_take_long() {
        let (p, start) = (Pace::default(), Instant::now());
        let at = |s: f64| start + Duration::from_secs_f64(s);
        p.report_at(1.0, 1.2, at(1.2));
        // the first frame after the jump arrives half a second later
        p.report_at(1.3, 1.7, at(1.7));
        assert!(p.skips(2.18, 0.02) && !p.skips(2.22, 0.02));
        // and this one in time
        p.report_at(2.2, 2.2, at(2.2));
        assert!(!p.skips(2.24, 0.02) && !p.skips(2.26, 0.02));
    }

    #[test]
    fn fewer_frames_while_it_cannot_keep_up() {
        let (p, start) = (Pace::default(), Instant::now());
        let at = |s: f64| start + Duration::from_secs_f64(s);
        p.report_at(1.0, 1.2, at(1.2));
        // still catching up: not a second time
        p.report_at(1.0, 1.25, at(1.25));
        assert!(!p.skips(1.32, 0.02) && !p.skips(1.34, 0.02));
        p.report_at(2.0, 2.2, at(2.2));
        assert!(!p.skips(2.32, 0.02) && p.skips(2.34, 0.02) && !p.skips(2.36, 0.02));
        // on time for a while: all of them again
        p.report_at(12.4, 12.4, at(12.4));
        assert!(!p.skips(12.42, 0.02));
        // it was too much: twice the wait before the next attempt
        p.report_at(13.4, 13.6, at(13.6));
        assert!(p.skips(13.74, 0.02));
        p.report_at(24.0, 24.0, at(24.0));
        assert!(p.skips(24.02, 0.02));
        p.report_at(34.0, 34.0, at(34.0));
        assert!(!p.skips(34.02, 0.02));
        for i in 0..20 {
            let t = 40.0 + f64::from(i);
            p.report_at(t, t + 0.3, at(t));
        }
        assert_eq!((0..100).filter(|i| !p.skips(100.0 + f64::from(*i) * 0.02, 0.02)).count(), 100 / FEWEST as usize);
    }
}
