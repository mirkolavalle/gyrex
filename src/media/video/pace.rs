//! Keeping up with the clock when the frames of the graphics card must be copied to memory: with
//! 8K the card decodes them all in time, but the copy may not. The ones to skip are skipped
//! before it, so that the video loses frames instead of slowing down.
//!
//! And where the video is played faster than it was recorded: only the frames that the screen can show are
//! passed on, and if decoding them all takes too long, only the first ones of each group (a keyframe and
//! those that need it) are decoded.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::reframe::speed::Speeds;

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
/// Frames a second that are enough where the video goes faster, and where they must be copied to memory.
const FAST: f64 = 60.0;
const FAST_COPIED: f64 = 30.0;
/// Like `SETTLE`, where the video goes faster: those parts are soon over.
const SETTLE_FAST: Duration = Duration::from_millis(300);

/// Shared by the player, which knows the time, and by the decoding threads.
pub struct Pace {
    /// Whether frames can be skipped also at the speed of the recording.
    copied: bool,
    state: Mutex<State>,
}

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
    speeds: Speeds,
    /// How many times faster than recorded it can decode all the frames, as far as it is known.
    most: f64,
    /// Seconds from a keyframe to the next one.
    group: f64,
    /// Where decoding must jump to, having been left behind, and the number of this jump.
    jump: (u32, f64),
}

/// The group of frames that a decoding thread is reading.
#[derive(Default)]
pub(super) struct Group {
    /// Second of its keyframe.
    start: Option<f64>,
    length: f64,
    /// The rest of it is not decoded.
    cut: bool,
    /// Number of the last jump made.
    jumps: u32,
}

impl Group {
    /// After a jump: nothing until a keyframe.
    fn jumped(&mut self) {
        self.start = None;
        self.cut = true;
    }
}

impl Default for Pace {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Pace {
    /// `copied`: at the speed of the recording the frames that are late may be skipped.
    pub(super) fn new(copied: bool) -> Self {
        let state = State {
            from: f64::MIN,
            ahead: AHEAD,
            step: 1,
            first: 0,
            since: None,
            calm: CALM,
            trying: false,
            speeds: Speeds::default(),
            most: f64::INFINITY,
            group: 0.0,
            jump: (0, 0.0),
        };
        Self { copied, state: Mutex::new(state) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where the video is played faster or slower.
    pub fn set_speeds(&self, speeds: Speeds) {
        self.lock().speeds = speeds;
    }

    /// How fast this video can be decoded, to pass it on to the next reader.
    pub fn most(&self) -> f64 {
        self.lock().most
    }

    pub fn set_most(&self, most: f64) {
        self.lock().most = most;
    }

    /// Always one frame in so many that about 30 a second are left, for a video with a frame
    /// every `period` seconds. The one at second `from` is always there.
    pub(super) fn thirty_a_second(&self, period: f64, from: f64) {
        let mut s = self.lock();
        s.step = (1.0 / (30.0 * period)).round().max(1.0) as u32;
        s.first = (from / period).round() as i64;
    }

    /// Said by the player at every repaint while it plays: it shows second `shown`, and the
    /// clock is at `clock`.
    pub fn report(&self, shown: f64, clock: f64) {
        self.report_at(shown, clock, Instant::now());
    }

    fn report_at(&self, shown: f64, clock: f64, now: Instant) {
        let mut s = self.lock();
        let quiet = s.since.map(|t| now.duration_since(t));
        let behind = s.speeds.lasting(shown, clock);
        if let Some((range, speed)) = s.speeds.change_at(clock).filter(|(_, speed)| speed.rate.times() > 1.0) {
            let rate = speed.rate.times();
            // where the groups are cut, the last frame of each stays until the next one
            let waiting = if s.most < rate { s.group / s.speeds.times_at(clock).max(s.most) } else { 0.0 };
            if behind > LATE + waiting && quiet.is_none_or(|q| q > SETTLE_FAST) {
                s.most = s.most.min(rate) / 2.0;
                s.since = Some(now);
                let to = s.speeds.after(clock, AHEAD);
                s.from = to;
                // not beyond the end, where all the frames are needed again
                if to + s.group < range.end {
                    s.jump = (s.jump.0 + 1, to);
                }
            }
            return;
        }
        // `shown < from`: it is already catching up
        if behind > LATE && shown >= s.from {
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
        let s = self.lock();
        let number = (time / period).round() as i64;
        let late = self.copied && time < s.from;
        let times = s.speeds.times_at(time);
        if times > 1.0 {
            let enough = if self.copied { FAST_COPIED } else { FAST };
            let step = (times / period / enough).round().max(1.0) as i64;
            // of a cut group all those decoded: they are few
            return late || (s.most >= times && number % step != 0);
        }
        late || (self.copied && (number - s.first) % i64::from(s.step) != 0)
    }

    /// Where a decoding thread, which has arrived at second `at`, must jump to: to a keyframe from there on.
    pub(super) fn jump(&self, at: f64, group: &mut Group) -> Option<f64> {
        let (number, to) = self.lock().jump;
        if std::mem::replace(&mut group.jumps, number) == number || to <= at {
            return None;
        }
        group.jumped();
        Some(to)
    }

    /// Whether the frame at second `time`, the next one of `group` or the keyframe of a new one, is to be
    /// decoded.
    pub(super) fn decodes(&self, time: f64, key: bool, group: &mut Group) -> bool {
        let mut s = self.lock();
        if key {
            if let Some(start) = group.start.filter(|start| time > *start) {
                group.length = time - start;
                s.group = group.length;
            }
            group.start = Some(time);
            group.cut = false;
            return true;
        }
        if group.cut {
            return false;
        }
        let Some(start) = group.start.filter(|_| group.length > 0.0) else { return true };
        let times = s.speeds.times_at(time);
        if let Some((range, _)) = s.speeds.change_at(time)
            && s.most < times
            // the frames after the end need all those of their group
            && start + group.length <= range.end
        {
            group.cut = time - start.max(range.start) >= group.length * s.most / times;
        }
        !group.cut
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::marks::Change::{MarkEnd, MarkStart};
    use crate::reframe::speed::{Change, Rate};

    /// From second 2 to second 8, `rate` times faster.
    fn faster(rate: f64) -> Speeds {
        let mut speeds = Speeds::new(20.0);
        speeds.apply(Change::Place(MarkStart(2.0)));
        speeds.apply(Change::Place(MarkEnd(8.0)));
        speeds.apply(Change::Rate(0, Rate::try_from(rate).unwrap()));
        speeds.apply(Change::Gradual(0, false));
        speeds
    }

    /// Getting to 16× and coming back, the frames become fewer only as the speed grows.
    #[test]
    fn as_many_frames_while_the_speed_changes() {
        let (p, mut speeds) = (Pace::new(false), faster(16.0));
        speeds.apply(Change::Gradual(0, true));
        p.set_speeds(speeds.clone());
        let shown: Vec<f64> = (0..300).map(|i| f64::from(i) / 30.0).filter(|t| !p.skips(*t, 1.0 / 30.0)).collect();
        for pair in shown.windows(2) {
            let apart = speeds.lasting(pair[0], pair[1]);
            assert!(apart < 1.0 / 29.0, "{apart:.3} s between {} and {}", pair[0], pair[1]);
        }
    }

    /// No more frames than the screen can show, and all of them before and after.
    #[test]
    fn only_the_frames_that_can_be_shown() {
        for (copied, rate, fps, a_second) in [(false, 2.0, 30.0, 60.0), (false, 4.0, 30.0, 60.0), (false, 16.0, 30.0, 60.0), (true, 8.0, 30.0, 30.0), (false, 0.25, 100.0, 25.0)] {
            let p = Pace::new(copied);
            p.set_speeds(faster(rate));
            let kept = |from: f64, to: f64| ((from * fps) as i64..(to * fps) as i64).filter(|i| !p.skips(*i as f64 / fps, 1.0 / fps)).count() as f64;
            assert_eq!([kept(0.0, 2.0), kept(8.0, 10.0)], [2.0 * fps; 2]);
            assert!((kept(2.0, 8.0) / (6.0 / rate) - a_second).abs() < 2.0, "{rate}× at {fps}: {}", kept(2.0, 8.0));
        }
    }

    /// Left behind at 8×, it jumps ahead and decodes half of every group, but the last one whole.
    #[test]
    fn part_of_every_group_when_decoding_is_slow() {
        let (p, start) = (Pace::new(false), Instant::now());
        p.set_speeds(faster(8.0));
        let mut group = Group::default();
        // 20 frames a second, a keyframe every ten: the last one before the end is at 7.75
        let mut decoded = |from: i64, to: i64| (from..to).filter(|i| p.decodes(*i as f64 / 20.0, i % 10 == 5, &mut group)).count();
        assert_eq!(decoded(5, 65), 60);
        p.report_at(2.9, 3.0, start);
        assert_eq!(p.jump(3.0, &mut Group::default()), None);
        p.report_at(2.0, 4.0, start);
        assert_eq!(p.most(), 4.0);
        assert_eq!([decoded(65, 155), decoded(155, 165), decoded(165, 205)], [45, 10, 40]);
        let mut other = Group::default();
        assert!(p.jump(3.0, &mut other).is_some_and(|to| (to - 4.8).abs() < 1e-9));
        assert!(p.jump(3.0, &mut other).is_none(), "once");
        assert!(!p.decodes(4.85, false, &mut other) && p.decodes(5.0, true, &mut other) && p.decodes(5.05, false, &mut other));
    }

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
