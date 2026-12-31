//! Ready-made camera moves: each one writes the keyframes that would take long to set by hand. They start
//! from the framing shown, or land on it.

use super::curve::Curve;
use super::keyframes::{Followed, Framing, Keyframe, Keyframes, wrap180};

/// The framing of the little planet and of the tube: looking down or up, from far away.
const POLE: f32 = 90.0;
const FAR: f32 = 330.0;
/// Up to here a framing looks at the scene; wider, it bends towards the planet or the tube.
const FLAT: f32 = 140.0;
/// The framing before a cut is kept until this long (one frame) before it.
const CUT: f64 = 1.0 / 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Spiral,
    Bounce,
    FromTube,
    TakeOff,
    RollingTakeOff,
    PlanetTurn,
    PlanetToTube,
    Leap,
    FullTurn,
    Roll,
}

/// In the order of the menu: landing on the scene, leaving it, away from it, from the scene to the scene.
pub const MOVES: [&[Move]; 4] = [
    &[Move::Spiral, Move::Bounce, Move::FromTube],
    &[Move::TakeOff, Move::RollingTakeOff],
    &[Move::PlanetTurn, Move::PlanetToTube],
    &[Move::Leap, Move::FullTurn, Move::Roll],
];

impl Move {
    pub fn seconds(self) -> f64 {
        match self {
            Move::Spiral => 5.0,
            Move::Bounce => 2.5,
            Move::FromTube | Move::TakeOff | Move::PlanetToTube => 4.0,
            Move::RollingTakeOff => 3.5,
            Move::PlanetTurn => 8.0,
            Move::Leap => 6.0,
            Move::FullTurn => 7.0,
            Move::Roll => 1.2,
        }
    }

    /// The keyframes of the move from second `start`, where `shown` is seen now. A move that begins with
    /// another framing cuts to it, so what comes before stays as it is. `scene`: where to land, or to
    /// leave from, when `shown` is already a planet or a tube (see `scene`).
    pub fn keyframes(self, start: f64, shown: Framing, scene: Framing, stretch: u32) -> Vec<Keyframe> {
        let smooth = |u: f64| Curve::Smooth.ease(u);
        let planet = Framing { yaw: scene.yaw, pitch: -POLE, roll: 0.0, fov: FAR };
        // as it is now, if it is already there
        let from_pole = |pole: f32, turned: f32| {
            let there = shown.fov > FLAT && (shown.pitch - pole).abs() < POLE / 2.0;
            if there { shown } else { Framing { yaw: scene.yaw + turned, pitch: pole, ..planet } }
        };
        let points: Vec<(f64, Framing, Curve)> = match self {
            Move::Spiral => {
                let from = from_pole(-POLE, 180.0);
                let turn = turn_to(from.yaw, scene.yaw, 540.0);
                path(8, |u| {
                    let down = smooth((u - 0.25) / 0.75);
                    turned(between(from, scene, down), from.yaw, turn * smooth(u))
                })
            }
            Move::Bounce => vec![(0.0, from_pole(-POLE, 0.0), Curve::Back), (1.0, scene, Curve::Smooth)],
            Move::FromTube => {
                let from = from_pole(POLE, 180.0);
                let turn = turn_to(from.yaw, scene.yaw, 180.0);
                path(6, |u| turned(between(from, scene, smooth(u)), from.yaw, turn * smooth(u)))
            }
            Move::TakeOff => path(6, |u| turned(between(scene, planet, smooth(u / 0.8)), scene.yaw, 270.0 * smooth(u))),
            Move::RollingTakeOff => path(8, |u| {
                let up = between(scene, planet, smooth(u));
                Framing { roll: up.roll + (360.0 * smooth(u)) as f32, ..up }
            }),
            Move::PlanetTurn => {
                let from = from_pole(-POLE, 0.0);
                // slower at the ends
                [0.0, 0.375, 0.625, 1.0].iter().zip(0..).map(|(&u, i)| (u, turned(from, from.yaw, 120.0 * f64::from(i)), Curve::Continuous)).collect()
            }
            Move::PlanetToTube => {
                let from = from_pole(-POLE, 0.0);
                vec![(0.0, from, Curve::Smooth), (1.0, Framing { pitch: POLE, ..from }, Curve::Smooth)]
            }
            Move::Leap => path(12, |u| {
                let up = smooth(u.min(1.0 - u) / 0.42);
                turned(between(scene, planet, up), scene.yaw, 360.0 * smooth(u))
            }),
            // fast, then slow and from higher half way, then fast again
            Move::FullTurn => [
                (0.0, 0.0, 0.0, 1.0),
                (1.5, -120.0, -14.0, 1.5),
                (2.6, -165.0, -30.0, 1.95),
                (4.2, -205.0, -30.0, 1.95),
                (5.3, -250.0, -14.0, 1.5),
                (6.8, -360.0, 0.0, 1.0),
            ]
            .iter()
            .map(|&(t, turn, down, wider)| {
                let k = Framing { pitch: (scene.pitch + down).max(-POLE), fov: (scene.fov * wider).min(FAR), ..scene };
                (t / 6.8, turned(k, scene.yaw, turn), Curve::Continuous)
            })
            .collect(),
            Move::Roll => path(8, |u| Framing { roll: scene.roll + (360.0 * Curve::Quick.ease(u)) as f32, ..scene }),
        };
        let followed = Some(Followed { stretch, score: None });
        let mut keyframes: Vec<Keyframe> = Vec::with_capacity(points.len() + 1);
        if !same(points[0].1, shown) && start > 2.0 * CUT {
            keyframes.push(Keyframe { time: start - CUT, framing: shown, curve: Curve::Cut, followed });
        }
        keyframes.extend(points.into_iter().map(|(u, k, curve)| {
            let framing = Framing { yaw: wrap180(k.yaw.into()) as f32, roll: wrap180(k.roll.into()) as f32, ..k };
            Keyframe { time: start + u * self.seconds(), framing, curve, followed }
        }));
        if let Some(last) = keyframes.last_mut() {
            last.curve = Curve::Smooth;
        }
        keyframes
    }
}

/// The scene to land on or to leave from at second `t`: what is shown, or the last framing before it that is
/// not a planet or a tube.
pub fn scene(keyframes: &Keyframes, t: f64, shown: Framing) -> Framing {
    let flat = |k: &Framing| k.fov <= FLAT && k.pitch.abs() < POLE * 0.8;
    if flat(&shown) {
        return shown;
    }
    let all = keyframes.as_slice();
    // half way through a move the view is on its way to somewhere else
    let before = (0..all.len()).rev().filter(|&i| all[i].time <= t && !keyframes.is_inside_move(i)).map(|i| all[i].framing).find(flat);
    before.unwrap_or(Framing { yaw: shown.yaw, pitch: 0.0, roll: 0.0, fov: 100.0 })
}

/// A path along `n` equal steps.
fn path(n: u32, framing: impl Fn(f64) -> Framing) -> Vec<(f64, Framing, Curve)> {
    (0..=n).map(|i| f64::from(i) / f64::from(n)).map(|u| (u, framing(u), Curve::Continuous)).collect()
}

/// Part of the way from a framing to another, without turning.
fn between(a: Framing, b: Framing, s: f64) -> Framing {
    let s = s as f32;
    let mix = |a: f32, b: f32| a + (b - a) * s;
    Framing { yaw: a.yaw, pitch: mix(a.pitch, b.pitch), roll: mix(a.roll, b.roll), fov: a.fov * (b.fov / a.fov).powf(s) }
}

fn turned(k: Framing, yaw: f32, by: f64) -> Framing {
    Framing { yaw: yaw + by as f32, ..k }
}

/// The turn from a yaw to another that is the nearest to `wanted`.
fn turn_to(from: f32, to: f32, wanted: f64) -> f64 {
    let shortest = wrap180(f64::from(to) - f64::from(from));
    shortest + 360.0 * ((wanted - shortest) / 360.0).round()
}

fn same(a: Framing, b: Framing) -> bool {
    let near = |a: f32, b: f32| wrap180(f64::from(a) - f64::from(b)).abs() < 0.01;
    near(a.yaw, b.yaw) && near(a.pitch, b.pitch) && near(a.roll, b.roll) && (a.fov - b.fov).abs() < 0.01
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROAD: Framing = Framing { yaw: -32.0, pitch: -8.0, roll: 3.0, fov: 100.0 };

    fn all() -> impl Iterator<Item = Move> {
        MOVES.into_iter().flatten().copied()
    }

    /// Between a keyframe and the next no angle may turn by half a turn or more: it would go the other way.
    #[test]
    fn steps_are_short() {
        for m in all() {
            let k = m.keyframes(10.0, ROAD, ROAD, 0);
            assert!((k[k.len() - 1].time - 10.0 - m.seconds()).abs() < 1e-9, "{m:?}");
            let path = Keyframes::from_vec(k.clone());
            assert_eq!(path.len(), k.len(), "{m:?}: keyframes too near");
            // no jump from a frame to the next either
            let mut before = path.framing_at(10.0).unwrap();
            for i in 1..=(m.seconds() * 30.0) as u32 {
                let now = path.framing_at(10.0 + f64::from(i) / 30.0).unwrap();
                let step = |a: f32, b: f32| wrap180(f64::from(a - b)).abs();
                assert!(step(now.yaw, before.yaw) < 12.0 && step(now.pitch, before.pitch) < 12.0 && step(now.roll, before.roll) < 21.0, "{m:?} at frame {i}: {before:?} {now:?}");
                before = now;
            }
        }
    }

    /// What was before the move stays as it was, and what lands goes where the view was.
    #[test]
    fn starts_and_lands() {
        for m in all() {
            let path = Keyframes::from_vec(m.keyframes(10.0, ROAD, ROAD, 0));
            assert!(same(path.framing_at(5.0).unwrap(), ROAD) && same(path.framing_at(9.95).unwrap(), ROAD), "{m:?}");
            let end = path.framing_at(60.0).unwrap();
            let away = MOVES[1].contains(&m) || MOVES[2].contains(&m);
            assert_eq!(same(end, ROAD), !away, "{m:?}: {end:?}");
            assert_eq!(end.fov > FLAT, away, "{m:?}");
        }
    }

    /// One after the other: the second goes on from the planet of the first, and lands on the road again.
    #[test]
    fn one_after_the_other() {
        let mut all = Keyframes::from_vec(Vec::new());
        all.write_stretch(0, Move::TakeOff.keyframes(10.0, ROAD, ROAD, 0));
        let planet = all.framing_at(14.0).unwrap();
        let road = scene(&all, 14.0, planet);
        assert!(same(road, ROAD), "{road:?}");
        let second = Move::Spiral.keyframes(14.0, planet, road, 1);
        assert!(same(second[0].framing, planet) && second[0].curve != Curve::Cut);
        all.write_stretch(1, second);
        assert!(same(all.framing_at(30.0).unwrap(), ROAD));
        all.remove_stretch(1);
        assert!(same(all.framing_at(30.0).unwrap(), planet));
        // nothing to land on: straight ahead
        assert_eq!(scene(&Keyframes::new(), 0.0, planet).pitch, 0.0);
    }

    #[test]
    fn slower_and_faster() {
        for m in all() {
            let mut k = Keyframes::from_vec(m.keyframes(10.0, ROAD, ROAD, 0));
            let (last, half) = (k.len() - 1, k.framing_at(10.0 + m.seconds() / 2.0).unwrap());
            let end = 10.0 + 2.0 * m.seconds();
            assert_eq!(k.drag(last, end), Some(end));
            assert!(same(k.framing_at(10.0 + m.seconds()).unwrap(), half), "{m:?}");
            assert!(same(k.framing_at(9.95).unwrap(), ROAD), "{m:?}");
            // never on top of each other
            k.drag(last, 0.0);
            assert_eq!(Keyframes::from_vec(k.iter().copied().collect()).len(), last + 1, "{m:?}");
        }
    }
}
