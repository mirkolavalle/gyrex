//! The speed changes of a video, and changing them.

use super::Rate;
use crate::marks::{self, Marks, Range};

/// Asked with the keys, the menus or the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Where they are: the same as for the export ranges.
    Place(marks::Change),
    /// How fast the one with this number goes.
    Rate(usize, Rate),
    /// Whether it gets there little by little.
    Gradual(usize, bool),
}

/// How a change goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub rate: Rate,
    /// It gets to its rate little by little, and comes back in the same way.
    pub gradual: bool,
}

/// That of a new change.
impl Default for Speed {
    fn default() -> Self {
        Self { rate: Rate::default(), gradual: true }
    }
}

/// In order of time, none over another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Speeds {
    places: Marks,
    /// As many as the places.
    how: Vec<Speed>,
}

impl Speeds {
    pub fn new(duration: f64) -> Self {
        Self { places: Marks::new(duration), how: Vec::new() }
    }

    /// Whatever they are, within the video and not over one another.
    pub(super) fn from_parts(mut parts: Vec<(Range, Speed)>, duration: f64) -> Self {
        let mut speeds = Self::new(duration);
        parts.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));
        for (range, speed) in parts {
            if speeds.places.push(range) {
                speeds.how.push(speed);
            }
        }
        speeds
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Range, Speed)> + '_ {
        self.places.ranges().iter().copied().zip(self.how.iter().copied())
    }

    pub fn is_empty(&self) -> bool {
        self.how.is_empty()
    }

    /// The one at second `t`, as `Marks::at`.
    pub fn at(&self, t: f64) -> Option<usize> {
        self.places.at(t)
    }

    /// The one a command at second `t` is about, as `Marks::meant_at`.
    pub fn meant_at(&self, t: f64) -> Option<usize> {
        self.places.meant_at(t)
    }

    /// `false` if nothing changed.
    pub fn apply(&mut self, change: Change) -> bool {
        let place = match change {
            Change::Place(place) => place,
            Change::Rate(i, rate) => return self.set(i, |s| Speed { rate, ..s }),
            Change::Gradual(i, gradual) => return self.set(i, |s| Speed { gradual, ..s }),
        };
        let before = self.places.ranges().to_vec();
        if !self.places.apply(place) {
            return false;
        }
        // each keeps its speed
        let after = self.places.ranges();
        match place {
            marks::Change::Remove(i) => {
                self.how.remove(i);
            }
            marks::Change::Clear => self.how.clear(),
            _ if after.len() > before.len() => {
                let new = before.iter().zip(after).position(|(a, b)| a != b).unwrap_or(before.len());
                self.how.insert(new, Speed::default());
            }
            _ => {}
        }
        true
    }

    /// `false` if there is no such change, or it was already so.
    fn set(&mut self, i: usize, new: impl FnOnce(Speed) -> Speed) -> bool {
        let Some(speed) = self.how.get_mut(i) else { return false };
        let before = std::mem::replace(speed, new(*speed));
        *speed != before
    }
}

#[cfg(test)]
mod test {
    use super::Change::{Gradual, Place, Rate as Set};
    use super::*;
    use crate::marks::Change::*;

    fn parts(speeds: &Speeds) -> Vec<(f64, f64, f64)> {
        speeds.iter().map(|(r, speed)| (r.start, r.end, speed.rate.times())).collect()
    }

    fn rate(times: f64) -> Rate {
        Rate::try_from(times).unwrap()
    }

    #[test]
    fn each_keeps_its_rate() {
        let mut speeds = Speeds::new(100.0);
        for c in [Place(MarkStart(20.0)), Place(MarkEnd(30.0)), Set(0, rate(8.0)), Place(MarkStart(60.0)), Place(MarkEnd(70.0)), Set(1, rate(0.5))] {
            assert!(speeds.apply(c));
            assert!(!speeds.apply(c), "the same again changes nothing");
        }
        assert_eq!(parts(&speeds), [(20.0, 30.0, 8.0), (60.0, 70.0, 0.5)]);
        // a new one between the two, touching both, and one before all
        speeds.apply(Place(MarkStart(30.0)));
        speeds.apply(Place(MarkEnd(5.0)));
        assert_eq!(parts(&speeds), [(0.0, 5.0, 2.0), (20.0, 30.0, 8.0), (30.0, 60.0, 2.0), (60.0, 70.0, 0.5)]);
        speeds.apply(Place(DragEnd(1, 25.0)));
        speeds.apply(Place(Remove(2)));
        assert_eq!(parts(&speeds), [(0.0, 5.0, 2.0), (20.0, 25.0, 8.0), (60.0, 70.0, 0.5)]);
        assert!(!speeds.apply(Place(Remove(3))) && !speeds.apply(Set(3, rate(4.0))) && !speeds.apply(Gradual(3, false)));
        // gradual unless asked not to, and that too stays with its change
        assert!(speeds.apply(Gradual(1, false)) && !speeds.apply(Gradual(1, false)));
        speeds.apply(Place(Remove(0)));
        assert_eq!(speeds.iter().map(|(_, s)| s.gradual).collect::<Vec<_>>(), [false, true]);
        speeds.apply(Place(Clear));
        assert!(speeds.is_empty() && speeds.iter().len() == 0);
    }

    /// Whatever is done, nobody takes the rate of another.
    #[test]
    fn rates_stay_with_their_places() {
        let mut seed = 11u64;
        let mut random = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut speeds = Speeds::new(100.0);
        for step in 0..5_000 {
            let (t, i) = (random(1100) as f64 * 0.1 - 5.0, random(6) as usize);
            let change = match random(22) {
                0..=5 => Place(MarkStart(t)),
                6..=11 => Place(MarkEnd(t)),
                12..=13 => Place(DragStart(i, t)),
                14..=15 => Place(DragEnd(i, t)),
                16 => Place(Remove(i)),
                17 => Place(Move(i, t)),
                18..=19 => Gradual(i, random(2) == 0),
                _ => Set(i, Rate::ALL[random(6) as usize]),
            };
            let before: Vec<_> = speeds.iter().collect();
            speeds.apply(change);
            assert_eq!(speeds.places.ranges().len(), speeds.how.len());
            if let Place(_) = change {
                // one that still has its ends where they were still has its speed
                for (r, speed) in &before {
                    let same = speeds.iter().find(|(now, _)| now.start == r.start && now.end == r.end);
                    assert!(same.is_none_or(|(_, now)| now == *speed), "step {step}: {change:?} on {before:?} gives {speeds:?}");
                }
            }
        }
    }
}
