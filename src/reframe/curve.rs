//! Timing curves of a segment between two keyframes.

use serde::{Deserialize, Serialize};

/// Curve of the segment that STARTS at a keyframe (towards the next one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    /// Ease in and out: s = 3u² − 2u³ (smoothstep).
    #[default]
    Smooth,
    /// Constant speed: s = u.
    Linear,
    /// Slow start, fast end: s = u².
    EaseIn,
    /// Fast start, slow end: s = 1 − (1 − u)².
    EaseOut,
    /// Stronger S than `Smooth` (slower at the ends, faster in the middle): smootherstep
    /// s = 6u⁵ − 15u⁴ + 10u³.
    Quick,
    /// Hard cut: stay on this framing until the next keyframe, then jump.
    Cut,
    /// Cubic Hermite through the neighbouring keyframes (Catmull-Rom style, monotone and
    /// non-uniform in time); see `keyframes.rs`. Its `ease` is the identity: the shape comes
    /// from the tangents, not from a timing curve.
    Continuous,
    /// Overshoots the next keyframe a little (about 10%) and settles back on it
    /// ("back out"): s = 1 + c₃(u − 1)³ + c₁(u − 1)², c₁ = 1.70158, c₃ = c₁ + 1.
    Back,
    /// Overshoots and oscillates a couple of times before settling, like a spring
    /// ("elastic out"): s = 2^(−10u)·sin((10u − 0.75)·2π/3) + 1.
    Elastic,
    /// Like `Continuous` but with the classic (non-uniform) Catmull-Rom tangents, without the
    /// monotone limit: it may overshoot a keyframe and come back, where the data makes it.
    ContinuousElastic,
}

impl Curve {
    /// Maps the local time `u` in [0, 1] of a segment to the progress `s` in [0, 1].
    pub fn ease(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Curve::Smooth => u * u * (3.0 - 2.0 * u),
            Curve::Linear | Curve::Continuous | Curve::ContinuousElastic => u,
            Curve::EaseIn => u * u,
            Curve::EaseOut => 1.0 - (1.0 - u) * (1.0 - u),
            Curve::Quick => u * u * u * (u * (u * 6.0 - 15.0) + 10.0),
            Curve::Cut => {
                if u < 1.0 { 0.0 } else { 1.0 }
            }
            Curve::Back => {
                const C1: f64 = 1.70158;
                const C3: f64 = C1 + 1.0;
                let v = u - 1.0;
                1.0 + C3 * v * v * v + C1 * v * v
            }
            Curve::Elastic => {
                if u <= 0.0 || u >= 1.0 {
                    return u;
                }
                let c4 = std::f64::consts::TAU / 3.0;
                2f64.powf(-10.0 * u) * ((u * 10.0 - 0.75) * c4).sin() + 1.0
            }
        }
    }

    /// The segment is shaped by tangents through the neighbouring keyframes (not by `ease`).
    pub fn is_continuous(self) -> bool {
        matches!(self, Curve::Continuous | Curve::ContinuousElastic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bouncy_curves() {
        for c in [Curve::Back, Curve::Elastic] {
            assert!(c.ease(0.0).abs() < 1e-9 && (c.ease(1.0) - 1.0).abs() < 1e-9, "{c:?}");
            // they go past the target somewhere before settling on it
            let peak = (0..=100).map(|i| c.ease(i as f64 / 100.0)).fold(0.0, f64::max);
            assert!(peak > 1.05, "{c:?}: {peak}");
        }
        // Back overshoots by about 10%
        let peak = (0..=1000).map(|i| Curve::Back.ease(i as f64 / 1000.0)).fold(0.0, f64::max);
        assert!((peak - 1.1).abs() < 0.01, "{peak}");
        assert!(Curve::ContinuousElastic.is_continuous() && !Curve::Back.is_continuous());
    }
}
