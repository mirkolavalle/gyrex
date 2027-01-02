//! From the time of the recording to that of who watches, and back.

use super::ramp::Course;
use super::{Speed, Speeds};
use crate::marks::Range;

impl Speeds {
    /// The one that second `t` goes at; its end is already outside.
    pub fn change_at(&self, t: f64) -> Option<(Range, Speed)> {
        self.iter().find(|(r, _)| r.start <= t && t < r.end)
    }

    /// Where the first one after second `t` starts.
    pub fn next_start(&self, t: f64) -> Option<f64> {
        self.iter().map(|(r, _)| r.start).find(|start| *start > t)
    }

    /// Whether one is, at least in part, between second `from` and second `to`.
    pub fn any_between(&self, from: f64, to: f64) -> bool {
        self.iter().any(|(r, _)| r.start < to && r.end > from)
    }

    /// How many times faster than recorded second `t` goes.
    pub fn times_at(&self, t: f64) -> f64 {
        self.change_at(t).map_or(1.0, |(r, speed)| Course::new(r.length(), speed).speed(t - r.start))
    }

    /// How long it takes to play from second `from` to second `to` of the recording.
    pub fn lasting(&self, from: f64, to: f64) -> f64 {
        let changed = self.iter().filter(|(r, _)| r.start < to && r.end > from).map(|(r, speed)| {
            let (first, last) = (r.start.max(from) - r.start, r.end.min(to) - r.start);
            let course = Course::new(r.length(), speed);
            course.seen_at(last) - course.seen_at(first) - (last - first)
        });
        (to - from).max(0.0) + changed.sum::<f64>()
    }

    /// The second of the recording reached after playing for `seconds` from second `from`.
    pub fn after(&self, from: f64, seconds: f64) -> f64 {
        let (mut t, mut left) = (from, seconds.max(0.0));
        for (r, speed) in self.iter().filter(|(r, _)| r.end > from) {
            let before = (r.start - t).max(0.0);
            if left <= before {
                break;
            }
            t += before;
            left -= before;
            let course = Course::new(r.length(), speed);
            let seen = course.seen_at(t - r.start);
            let inside = course.lasting() - seen;
            if left < inside {
                return r.start + course.reached_at(seen + left);
            }
            t = r.end;
            left -= inside;
        }
        t + left
    }

    /// Fades the sound out just before each change and in again just after it: cut at once, it clicks.
    /// `samples`, interleaved, start at second `time` and are `rate` a second.
    pub fn soften(&self, time: f64, rate: f64, channels: usize, samples: &mut [f32]) {
        let n = samples.len() / channels;
        let index = |t: f64| ((t - time) * rate).ceil().clamp(0.0, n as f64) as usize;
        for (r, _) in self.iter() {
            for (from, to, silent) in [(r.start - FADE, r.start, r.start), (r.end, r.end + FADE, r.end)] {
                for i in index(from)..index(to) {
                    let loudness = ((time + i as f64 / rate - silent).abs() / FADE).min(1.0) as f32;
                    samples[i * channels..(i + 1) * channels].iter_mut().for_each(|s| *s *= loudness);
                }
            }
        }
    }
}

/// How long the sound takes to fade at the sides of a change (s).
pub const FADE: f64 = 0.01;

/// Rounding errors of the sums in `Turns`.
const TINY: f64 = 1e-6;

/// Turns the frames of a recording, one after the other, into those of a video with as many a second: where
/// it goes faster some are left out, where it goes slower they are repeated.
pub struct Turns {
    speeds: Speeds,
    /// Seconds from a frame to the next one.
    period: f64,
    /// How long the video is until now, in frames.
    reached: f64,
}

impl Turns {
    pub fn new(speeds: Speeds, period: f64) -> Self {
        Self { speeds, period, reached: 0.0 }
    }

    /// How many times the next frame, the one at second `t`, is in the video.
    pub fn next(&mut self, t: f64) -> u64 {
        let before = self.reached;
        self.reached += self.speeds.lasting(t, t + self.period) / self.period;
        // one for each moment of the video that falls while it is shown
        let moments = |reached: f64| (reached - TINY).ceil().max(0.0) as u64;
        moments(self.reached) - moments(before)
    }
}

#[cfg(test)]
mod test {
    use super::super::Rate;
    use super::*;

    fn either(parts: &[(f64, f64, f64)], gradual: bool) -> Speeds {
        let parts = parts.iter().map(|&(start, end, times)| (Range { start, end }, Speed { rate: Rate::try_from(times).unwrap(), gradual }));
        Speeds::from_parts(parts.collect(), 100.0)
    }

    fn speeds(parts: &[(f64, f64, f64)]) -> Speeds {
        either(parts, false)
    }

    /// Little by little: longer than sharp when faster, and every moment there and back.
    #[test]
    fn gradual() {
        let parts = [(10.0, 30.0, 8.0), (30.0, 31.0, 0.25), (40.0, 41.0, 16.0)];
        let (s, sharp) = (either(&parts, true), speeds(&parts));
        // half a second on each side takes 3.37 s of the recording
        assert!((s.lasting(10.0, 30.0) - (1.0 + (20.0 - 7.0 / 8f64.ln()) / 8.0)).abs() < 1e-9);
        assert!(s.lasting(10.0, 30.0) > sharp.lasting(10.0, 30.0) && s.lasting(30.0, 31.0) < sharp.lasting(30.0, 31.0));
        assert_eq!([9.9, 10.0, 20.0, 30.0, 30.5, 31.0].map(|t| s.times_at(t)), [1.0, 1.0, 8.0, 1.0, 0.25, 1.0]);
        for from in [0.0, 10.3, 20.0, 29.5, 30.2, 40.5, 50.0] {
            for i in 0..600 {
                let seconds = f64::from(i) * 0.05;
                let to = s.after(from, seconds);
                assert!((s.lasting(from, to) - seconds).abs() < 1e-9, "{seconds} s from {from}: {to}");
            }
        }
    }

    /// Silent exactly where the change is, and as it was a little farther.
    #[test]
    fn sound_fades_at_the_sides() {
        let s = speeds(&[(1.0, 2.0, 4.0), (2.0, 3.0, 0.5)]);
        let mut all = vec![1.0f32; 2 * 4000];
        // in two blocks: the same as in one
        let (first, second) = all.split_at_mut(2 * 995);
        s.soften(0.0, 1000.0, 2, first);
        s.soften(0.995, 1000.0, 2, second);
        let at = |i: usize| [all[2 * i], all[2 * i + 1]];
        for (i, loudness) in [(0, 1.0), (989, 1.0), (995, 0.5), (999, 0.1), (3000, 0.0), (3005, 0.5), (3010, 1.0), (3999, 1.0)] {
            assert!(at(i).iter().all(|s| (s - loudness).abs() < 1e-4), "{i}: {:?}", at(i));
        }
    }

    #[test]
    fn from_one_time_to_the_other() {
        let s = speeds(&[(10.0, 18.0, 8.0), (18.0, 20.0, 0.25), (40.0, 44.0, 2.0)]);
        for (from, seconds, to) in [
            (0.0, 4.0, 4.0),
            (0.0, 10.0, 10.0),
            (0.0, 10.5, 14.0),
            (0.0, 11.0, 18.0),
            (0.0, 15.0, 19.0),
            (0.0, 19.0, 20.0),
            (0.0, 41.0, 44.0),
            (0.0, 50.0, 53.0),
            (14.0, 0.5, 18.0),
            (14.0, 0.25, 16.0),
            (44.0, 3.0, 47.0),
            (43.0, 1.5, 45.0),
        ] {
            assert!((s.after(from, seconds) - to).abs() < 1e-9, "{seconds} s from {from}: {}", s.after(from, seconds));
            assert!((s.lasting(from, to) - seconds).abs() < 1e-9, "from {from} to {to}: {}", s.lasting(from, to));
        }
        assert_eq!(Speeds::new(100.0).after(3.0, 4.0), 7.0);
        assert_eq!(s.lasting(30.0, 20.0), 0.0);
    }

    /// Out of the changes every frame once; in them, as many as their length asks.
    #[test]
    fn frames_left_out_and_repeated() {
        let all = [(30000.0 / 1001.0, 2.0), (30.0, 16.0), (25.0, 8.0), (50.0, 0.5), (100.0, 0.25), (100.0, 4.0)];
        for ((fps, rate), gradual) in all.into_iter().flat_map(|one| [(one, false), (one, true)]) {
            let s = either(&[(2.013, 7.4, rate)], gradual);
            let mut turns = Turns::new(s.clone(), 1.0 / fps);
            let frames: Vec<_> = (0..(10.0 * fps) as u64).map(|i| i as f64 / fps).map(|t| (t, turns.next(t))).collect();
            let all: u64 = frames.iter().map(|f| f.1).sum();
            assert!((all as f64 / fps - s.lasting(0.0, 10.0)).abs() < 1.5 / fps, "{rate}x at {fps}: {all}");
            assert_eq!(frames[0].1, 1);
            for (t, times) in &frames {
                let (from, to) = (*t, t + 1.0 / fps);
                if to < 2.013 || from > 7.4 {
                    assert_eq!(*times, 1, "{rate}x at {fps}: {t}");
                } else if from > 2.013 && to < 7.4 {
                    assert!(if rate > 1.0 { *times <= 1 } else { (1.0..=1.0 / rate).contains(&(*times as f64)) && (gradual || *times as f64 == 1.0 / rate) }, "{rate}x at {fps}: {times} at {t}");
                }
            }
            // every moment of the video shows what the player shows then
            let shown = frames.iter().flat_map(|(t, times)| std::iter::repeat_n(*t, *times as usize));
            for (i, t) in shown.enumerate() {
                let due = s.after(0.0, i as f64 / fps);
                assert!(t <= due + 1e-4 && due < t + 1.0 / fps + 1e-4, "{rate}x at {fps}: {t} instead of {due}");
            }
        }
        let mut turns = Turns::new(Speeds::new(100.0), 0.04);
        assert!((0..1000).all(|i| turns.next(f64::from(i) * 0.04) == 1));
    }

    #[test]
    fn where_it_changes() {
        let s = speeds(&[(10.0, 18.0, 8.0), (18.0, 20.0, 0.5)]);
        let at = |t| s.change_at(t).map(|(_, speed)| speed.rate.times());
        assert_eq!([9.9, 10.0, 17.9, 18.0, 20.0].map(at), [None, Some(8.0), Some(8.0), Some(0.5), None]);
        assert_eq!([0.0, 10.0, 18.0].map(|t| s.next_start(t)), [Some(10.0), Some(18.0), None]);
        assert_eq!([(0.0, 10.0), (0.0, 10.1), (12.0, 13.0), (19.9, 30.0), (20.0, 30.0)].map(|(a, b)| s.any_between(a, b)), [false, true, true, true, false]);
    }
}
