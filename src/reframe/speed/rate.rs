//! How fast, and what the frames of a video allow.

use serde::{Deserialize, Serialize};

use crate::i18n::decimal;

/// How many times faster than recorded: one of `Rate::ALL`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f64")]
pub struct Rate(f64);

/// Frames per second that a slowed part must still have, all of them real: none are made up. A little
/// less than 25, for the videos that say 49.98 instead of 50.
const SMOOTH: f64 = 24.9;

impl Rate {
    pub const ALL: [Self; 6] = [Self(0.25), Self(0.5), Self(2.0), Self(4.0), Self(8.0), Self(16.0)];

    pub fn times(self) -> f64 {
        self.0
    }

    /// Whether a video with these frames per second has enough of them; if unknown, it is not slowed down.
    pub fn fits(self, fps: Option<f64>) -> bool {
        self.0 > 1.0 || fps.is_some_and(|fps| fps * self.0 >= SMOOTH)
    }

    /// "4×", "0.25×".
    pub fn label(self) -> String {
        let digits = match self.0 {
            x if x >= 1.0 => 0,
            x if x * 10.0 % 1.0 == 0.0 => 1,
            _ => 2,
        };
        format!("{}×", decimal(self.0, digits))
    }
}

/// That of a new change.
impl Default for Rate {
    fn default() -> Self {
        Self(2.0)
    }
}

impl TryFrom<f64> for Rate {
    type Error = String;

    fn try_from(times: f64) -> Result<Self, String> {
        Self::ALL.into_iter().find(|r| r.0 == times).ok_or_else(|| format!("unknown speed {times}"))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn slower_only_with_enough_frames() {
        let slower = |fps| Rate::ALL.into_iter().filter(|r| r.times() < 1.0 && r.fits(fps)).map(Rate::times).collect::<Vec<_>>();
        for (fps, rates) in [
            (Some(24.0), &[][..]),
            (Some(30000.0 / 1001.0), &[]),
            (Some(49.98), &[0.5]),
            (Some(50.0), &[0.5]),
            (Some(60000.0 / 1001.0), &[0.5]),
            (Some(99.98), &[0.25, 0.5]),
            (Some(120.0), &[0.25, 0.5]),
            (None, &[]),
        ] {
            assert_eq!(slower(fps), rates, "{fps:?}");
            assert!(Rate::ALL.into_iter().filter(|r| r.times() > 1.0).all(|r| r.fits(fps)));
        }
    }

    #[test]
    fn labels() {
        crate::i18n::select_italian_for_tests();
        assert_eq!(Rate::ALL.map(Rate::label), ["0,25×", "0,5×", "2×", "4×", "8×", "16×"]);
    }
}
