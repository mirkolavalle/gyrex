//! The ranges marked on a video with the I and O keys. Saved per video in `~/.local/share/gyrex/range/`,
//! one JSON file named as the keyframes' one; no ranges = no file.
//!
//! One rule for I and O: inside a range they move its start or its end, outside they mark a new
//! one, which reaches the range next to it or the end of the video. So ranges never overlap, and
//! marking somewhere never changes a range that is elsewhere.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::reframe::{data_root, read_edit, write_edit};

/// Shortest range (seconds), about a frame: a jump to the end of a range lands on the frame after it.
/// This close to its end, I is already outside a range; this close to its start, O is: marking an end
/// and a start at the same place makes two ranges.
const SHORTEST: f64 = 0.04;

/// Seconds from the start of the video.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}

impl Range {
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
}

/// A change to the ranges, asked with the keys, the menus or the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// I and O at this second.
    MarkStart(f64),
    MarkEnd(f64),
    /// The start or the end of the range with this number is dragged to this second.
    DragStart(usize, f64),
    DragEnd(usize, f64),
    /// The whole of it is dragged, to start at this second: it stays as long as it is.
    Move(usize, f64),
    Remove(usize),
    Clear,
}

/// The ranges of a video that lasts `duration`: in order of time, none over another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    ranges: Vec<Range>,
    duration: f64,
}

/// The file. Until 0.2 a video had one range at most, saved here only by development versions as
/// `start` and `end`: a missing one is the start or the end of the video.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    ranges: Vec<Range>,
    #[serde(skip_serializing)]
    start: Option<f64>,
    #[serde(skip_serializing)]
    end: Option<f64>,
}

impl Marks {
    pub fn new(duration: f64) -> Self {
        Self { ranges: Vec::new(), duration }
    }

    fn from_saved(saved: Saved, duration: f64) -> Self {
        let mut found = saved.ranges;
        if saved.start.is_some() || saved.end.is_some() {
            found.push(Range { start: saved.start.unwrap_or(0.0), end: saved.end.unwrap_or(duration) });
        }
        found.sort_by(|a, b| a.start.total_cmp(&b.start));
        // whatever the file says, within the video and not over one another
        let mut marks = Self::new(duration);
        for r in found {
            marks.push(r);
        }
        marks
    }

    /// Adds a range that does not start before the others, as much of it as is free; `false` if nothing is.
    pub fn push(&mut self, r: Range) -> bool {
        let count = self.ranges.len();
        if r.start.is_finite() && r.end.is_finite() {
            self.insert(count, r.start.max(self.end_before(count)), r.end.min(self.duration));
        }
        self.ranges.len() > count
    }

    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    /// The range at second `t`, or within a frame of it; where two touch, the one that starts there.
    pub fn at(&self, t: f64) -> Option<usize> {
        let within = |margin: f64| self.ranges.iter().rposition(|r| r.start - margin <= t && t <= r.end + margin);
        within(0.0).or_else(|| within(SHORTEST))
    }

    /// The range a command at second `t` is about: the one there, or the only one.
    pub fn meant_at(&self, t: f64) -> Option<usize> {
        self.at(t).or((self.ranges.len() == 1).then_some(0))
    }

    /// `false` if nothing changed.
    pub fn apply(&mut self, change: Change) -> bool {
        let before = self.ranges.clone();
        match change {
            Change::MarkStart(t) => self.mark_start(t.clamp(0.0, self.duration)),
            Change::MarkEnd(t) => self.mark_end(t.clamp(0.0, self.duration)),
            Change::DragStart(i, t) => {
                let limit = self.end_before(i);
                if let Some(r) = self.ranges.get_mut(i) {
                    r.start = t.min(r.end - SHORTEST).max(limit);
                }
            }
            Change::DragEnd(i, t) => {
                let limit = self.start_from(i + 1);
                if let Some(r) = self.ranges.get_mut(i) {
                    r.end = t.max(r.start + SHORTEST).min(limit);
                }
            }
            Change::Move(i, t) => {
                let (from, to) = (self.end_before(i), self.start_from(i + 1));
                if let Some(r) = self.ranges.get_mut(i) {
                    let length = r.length();
                    r.start = t.min(to - length).max(from);
                    r.end = (r.start + length).min(to);
                }
            }
            Change::Remove(i) => {
                if i < self.ranges.len() {
                    self.ranges.remove(i);
                }
            }
            Change::Clear => self.ranges.clear(),
        }
        self.ranges != before
    }

    fn mark_start(&mut self, t: f64) {
        if let Some(r) = self.ranges.iter_mut().find(|r| r.start <= t && t < r.end - SHORTEST) {
            r.start = t;
            return;
        }
        // the ranges before it end within SHORTEST of `t`, at the latest
        let next = self.ranges.partition_point(|r| r.start <= t);
        self.insert(next, t.max(self.end_before(next)), self.start_from(next));
    }

    fn mark_end(&mut self, t: f64) {
        if let Some(r) = self.ranges.iter_mut().find(|r| r.start + SHORTEST < t && t <= r.end) {
            r.end = t;
            return;
        }
        let next = self.ranges.partition_point(|r| r.end < t);
        self.insert(next, self.end_before(next), t.min(self.start_from(next)));
    }

    /// Where range `i` can start: the end of the one before it, or the start of the video.
    fn end_before(&self, i: usize) -> f64 {
        i.checked_sub(1).and_then(|i| self.ranges.get(i)).map_or(0.0, |r| r.end)
    }

    /// Where range `i` starts, or the end of the video if there is none.
    fn start_from(&self, i: usize) -> f64 {
        self.ranges.get(i).map_or(self.duration, |r| r.start)
    }

    /// Unless it would be too short.
    fn insert(&mut self, i: usize, start: f64, end: f64) {
        if end - start >= SHORTEST {
            self.ranges.insert(i, Range { start, end });
        }
    }
}

pub fn load(video: &Path, duration: f64) -> Marks {
    let saved = data_root().and_then(|d| read_edit(&d.join("range"), video)).unwrap_or_default();
    Marks::from_saved(saved, duration)
}

pub fn save(video: &Path, marks: &Marks) -> Result<(), String> {
    write(&data_root().ok_or("unknown data folder")?.join("range"), video, marks)
}

fn write(folder: &Path, video: &Path, marks: &Marks) -> Result<(), String> {
    let saved = Saved { ranges: marks.ranges.clone(), ..Default::default() };
    write_edit(folder, video, (!marks.ranges.is_empty()).then_some(&saved))
}

#[cfg(test)]
mod test {
    use super::Change::*;
    use super::*;
    use crate::reframe::file_in;

    /// Ranges in a video of 100 s, after these changes.
    fn after(changes: &[Change]) -> Vec<(f64, f64)> {
        let mut marks = Marks::new(100.0);
        for c in changes {
            marks.apply(*c);
        }
        pairs(&marks)
    }

    fn pairs(marks: &Marks) -> Vec<(f64, f64)> {
        marks.ranges.iter().map(|r| (r.start, r.end)).collect()
    }

    /// With no ranges and inside the only one, as when there was only one.
    #[test]
    fn one_range() {
        assert_eq!(after(&[MarkStart(20.0)]), [(20.0, 100.0)]);
        assert_eq!(after(&[MarkEnd(20.0)]), [(0.0, 20.0)]);
        assert_eq!(after(&[MarkStart(20.0), MarkEnd(30.0)]), [(20.0, 30.0)]);
        assert_eq!(after(&[MarkEnd(30.0), MarkStart(20.0)]), [(20.0, 30.0)]);
        assert_eq!(after(&[MarkStart(20.0), MarkEnd(30.0), MarkStart(25.0), MarkEnd(28.0)]), [(25.0, 28.0)]);
    }

    /// Outside, a new one: the others stay as they are.
    #[test]
    fn outside_the_others() {
        let two = [MarkStart(20.0), MarkEnd(30.0), MarkStart(60.0), MarkEnd(70.0)];
        assert_eq!(after(&two), [(20.0, 30.0), (60.0, 70.0)]);
        let then = |more: &[Change]| after(&[&two, more].concat());
        // between two
        assert_eq!(then(&[MarkStart(40.0)]), [(20.0, 30.0), (40.0, 60.0), (60.0, 70.0)]);
        assert_eq!(then(&[MarkEnd(50.0)]), [(20.0, 30.0), (30.0, 50.0), (60.0, 70.0)]);
        // in any order, the same range
        for changes in [[MarkStart(40.0), MarkEnd(50.0)], [MarkEnd(50.0), MarkStart(40.0)]] {
            assert_eq!(then(&changes), [(20.0, 30.0), (40.0, 50.0), (60.0, 70.0)]);
        }
        // before and after all of them
        assert_eq!(then(&[MarkStart(5.0)]), [(5.0, 20.0), (20.0, 30.0), (60.0, 70.0)]);
        assert_eq!(then(&[MarkEnd(5.0)]), [(0.0, 5.0), (20.0, 30.0), (60.0, 70.0)]);
        assert_eq!(then(&[MarkStart(80.0)]), [(20.0, 30.0), (60.0, 70.0), (80.0, 100.0)]);
        assert_eq!(then(&[MarkEnd(80.0)]), [(20.0, 30.0), (60.0, 70.0), (70.0, 80.0)]);
    }

    /// An end and a start at the same place make two ranges; none is ever empty.
    #[test]
    fn on_the_edge() {
        let one = [MarkStart(20.0), MarkEnd(30.0)];
        let then = |more: &[Change]| after(&[&one, more].concat());
        assert_eq!(then(&[MarkStart(30.0)]), [(20.0, 30.0), (30.0, 100.0)]);
        assert_eq!(then(&[MarkEnd(20.0)]), [(0.0, 20.0), (20.0, 30.0)]);
        // a hair inside counts as the edge, and they still do not overlap
        assert_eq!(then(&[MarkStart(29.995)]), [(20.0, 30.0), (30.0, 100.0)]);
        assert_eq!(then(&[MarkEnd(20.005)]), [(0.0, 20.0), (20.0, 30.0)]);
        // on the frame after the end: O has nothing to add, I starts there
        assert_eq!(then(&[MarkEnd(30.03)]), [(20.0, 30.0)]);
        assert_eq!(then(&[MarkStart(30.03)]), [(20.0, 30.0), (30.03, 100.0)]);
        // where two touch: already marked, nothing to do
        let touching = then(&[MarkStart(30.0), MarkEnd(40.0)]);
        assert_eq!(then(&[MarkStart(30.0), MarkEnd(40.0), MarkStart(30.0), MarkEnd(30.0)]), touching);
        assert_eq!(after(&[MarkStart(100.0)]), []);
        assert_eq!(after(&[MarkEnd(0.0)]), []);
    }

    /// A dragged end stops at the other end, at the next range and at the ends of the video.
    #[test]
    fn dragged_ends() {
        let two = [MarkStart(20.0), MarkEnd(30.0), MarkStart(60.0), MarkEnd(70.0)];
        let then = |change| after(&[&two[..], &[change]].concat());
        assert_eq!(then(DragEnd(0, 50.0)), [(20.0, 50.0), (60.0, 70.0)]);
        assert_eq!(then(DragEnd(0, 65.0)), [(20.0, 60.0), (60.0, 70.0)]);
        assert_eq!(then(DragStart(1, 10.0)), [(20.0, 30.0), (30.0, 70.0)]);
        assert_eq!(then(DragStart(0, -5.0)), [(0.0, 30.0), (60.0, 70.0)]);
        assert_eq!(then(DragEnd(1, 200.0)), [(20.0, 30.0), (60.0, 100.0)]);
        assert_eq!(then(DragStart(0, 65.0)), [(30.0 - SHORTEST, 30.0), (60.0, 70.0)]);
        assert_eq!(then(DragEnd(1, 0.0)), [(20.0, 30.0), (60.0, 60.0 + SHORTEST)]);
        assert_eq!(then(DragEnd(7, 80.0)), [(20.0, 30.0), (60.0, 70.0)]);
    }

    /// As long as before, it stops at the ranges next to it and at the ends of the video.
    #[test]
    fn moved() {
        let three = [MarkStart(20.0), MarkEnd(30.0), MarkStart(40.0), MarkEnd(45.0), MarkStart(60.0), MarkEnd(70.0)];
        let then = |change| after(&[&three[..], &[change]].concat());
        assert_eq!(then(Move(1, 50.0)), [(20.0, 30.0), (50.0, 55.0), (60.0, 70.0)]);
        assert_eq!(then(Move(1, 58.0)), [(20.0, 30.0), (55.0, 60.0), (60.0, 70.0)]);
        assert_eq!(then(Move(1, 5.0)), [(20.0, 30.0), (30.0, 35.0), (60.0, 70.0)]);
        assert_eq!(then(Move(0, -5.0)), [(0.0, 10.0), (40.0, 45.0), (60.0, 70.0)]);
        assert_eq!(then(Move(2, 99.0)), [(20.0, 30.0), (40.0, 45.0), (90.0, 100.0)]);
        assert_eq!(then(Move(7, 50.0)), [(20.0, 30.0), (40.0, 45.0), (60.0, 70.0)]);
    }

    #[test]
    fn removed() {
        let two = [MarkStart(20.0), MarkEnd(30.0), MarkStart(60.0), MarkEnd(70.0)];
        let then = |change| after(&[&two[..], &[change]].concat());
        assert_eq!(then(Remove(0)), [(60.0, 70.0)]);
        assert_eq!(then(Remove(2)), [(20.0, 30.0), (60.0, 70.0)]);
        assert_eq!(then(Clear), []);
    }

    #[test]
    fn which_one() {
        let mut marks = Marks::new(100.0);
        assert_eq!(marks.meant_at(25.0), None);
        for c in [MarkStart(20.0), MarkEnd(30.0)] {
            assert!(marks.apply(c));
            assert!(!marks.apply(c), "the same again changes nothing");
        }
        assert_eq!((marks.at(25.0), marks.at(50.0), marks.meant_at(50.0)), (Some(0), None, Some(0)));
        assert_eq!((marks.at(30.03), marks.at(19.97), marks.at(30.05)), (Some(0), Some(0), None));
        marks.apply(MarkStart(30.0));
        marks.apply(MarkEnd(40.0));
        assert_eq!((marks.at(30.0), marks.at(40.0), marks.meant_at(50.0)), (Some(1), Some(1), None));
    }

    /// Any sequence of marks and drags leaves the ranges in order, apart and within the video.
    #[test]
    fn always_apart() {
        let mut seed = 7u64;
        let mut random = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut marks = Marks::new(100.0);
        for step in 0..200_000 {
            // few different places, so that edges meet often
            let t = random(1100) as f64 * 0.1 - 5.0 + [0.0, 0.004, -0.004][random(3) as usize];
            let i = random(6) as usize;
            let (before, inside) = (marks.clone(), marks.ranges.iter().any(|r| r.start <= t && t <= r.end));
            let change = match random(22) {
                20.. => Move(i, t),
                0..=6 => MarkStart(t),
                7..=13 => MarkEnd(t),
                14..=15 => DragStart(i, t),
                16..=17 => DragEnd(i, t),
                18 => Remove(i),
                _ if random(20) == 0 => Clear,
                _ => continue,
            };
            marks.apply(change);
            let mut last = 0.0;
            for r in &marks.ranges {
                assert!(r.start >= last && r.length() > SHORTEST * 0.99 && r.end <= 100.0, "step {step}: {change:?} on {before:?} gives {marks:?}");
                last = r.end;
            }
            if matches!(change, MarkStart(_) | MarkEnd(_)) && !inside {
                assert!(before.ranges.iter().all(|r| marks.ranges.contains(r)), "step {step}: {change:?} on {before:?} gives {marks:?}");
            }
        }
    }

    #[test]
    fn saved_per_video() {
        let base = std::env::temp_dir().join(format!("gyrex-test-range-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let video = base.join("VID_TEST_00_001.insv");
        std::fs::write(&video, [0u8; 100]).unwrap();
        let folder = base.join("range");
        let load = || read_edit::<Saved>(&folder, &video).map(|s| Marks::from_saved(s, 100.0));

        assert_eq!(load(), None);
        let mut marks = Marks::new(100.0);
        for c in [MarkStart(12.5), MarkEnd(40.25), MarkStart(60.0)] {
            marks.apply(c);
            write(&folder, &video, &marks).unwrap();
            assert_eq!(load(), Some(marks.clone()));
        }
        let path = file_in(&folder, &video).unwrap();
        // the single range of before
        for (text, range) in [
            (r#"{ "start": 12.5, "end": 40.25 }"#, (12.5, 40.25)),
            (r#"{ "start": 12.5, "end": null }"#, (12.5, 100.0)),
            (r#"{ "start": null, "end": 40.25 }"#, (0.0, 40.25)),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(pairs(&load().unwrap()), [range]);
        }
        // out of order, over one another, outside the video
        std::fs::write(&path, r#"{ "ranges": [{ "start": 50, "end": 900 }, { "start": -3, "end": 60 }, { "start": 9, "end": 8 }] }"#).unwrap();
        assert_eq!(pairs(&load().unwrap()), [(0.0, 60.0), (60.0, 100.0)]);
        // a broken file is ignored, and no ranges leave no file
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(), None);
        for _ in 0..2 {
            write(&folder, &video, &Marks::new(100.0)).unwrap();
            assert!(!path.exists());
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
