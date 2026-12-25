//! From where the subject was in every frame to keyframes that keep it in the middle of the view:
//! as few as possible, because they are then corrected by hand.

use glam::Vec3;

use super::crop::{angles, turn};
use super::tracker::Found;
use super::SAME_FRAME;
use crate::reframe::{Curve, Framing, Keyframe, Keyframes};

/// The box trembles a little: each direction is the mean of those around it (seconds, standard
/// deviation of the weights).
const SMOOTH: f64 = 0.5;
/// How far from that path the view may be, as a share of its width.
const TOLERANCE: f32 = 0.02;
/// There is always a keyframe every so many seconds from the start: one is always near to correct,
/// and those already there stay where they are while the stretch gets longer.
pub(super) const STEP: f64 = 3.0;

/// Farther than this from a frame, the others do not count for its direction (seconds).
pub(super) const SMOOTH_REACH: f64 = 3.0 * SMOOTH;

/// The view centred on the subject in every frame, without the trembling.
#[cfg(test)]
pub fn smooth_path(found: &[Found], framing: Framing) -> Vec<(f64, Framing)> {
    let mut seen = Vec::with_capacity(found.len());
    for f in found {
        add(&mut seen, *f);
    }
    seen.iter()
        .filter_map(|f| smoothed(&seen, f.time).map(|(yaw, pitch)| (f.time, Framing { yaw, pitch, ..framing })))
        .collect()
}

/// Adds the next frame, dropping those where the box was on what covered the subject.
pub(super) fn add(seen: &mut Vec<Found>, next: Found) {
    if let Some(since) = next.covered_since {
        seen.truncate(seen.partition_point(|f| f.time < since));
    }
    seen.push(next);
}

/// Yaw and pitch towards the subject at `time`: the mean of the directions around it.
pub(super) fn smoothed(seen: &[Found], time: f64) -> Option<(f32, f32)> {
    let sum: Vec3 = around(seen, time).map(|(f, weight)| turn(f.subject.yaw, f.subject.pitch) * Vec3::Z * weight).sum();
    sum.try_normalize().map(angles)
}

/// Width and height of the box to draw at `time`. The search changes them in small steps, back and
/// forth many times a second: this is the (geometric) mean of those around.
pub(super) fn steady_size(seen: &[Found], time: f64) -> Option<(f32, f32)> {
    let (width, height, weights) = around(seen, time).fold((0.0, 0.0, 0.0), |sum, (f, weight)| {
        (sum.0 + f.subject.width.ln() * weight, sum.1 + f.subject.height.ln() * weight, sum.2 + weight)
    });
    (weights > 0.0).then(|| ((width / weights).exp(), (height / weights).exp()))
}

/// The frames near `time`, with how much each one counts.
fn around(seen: &[Found], time: f64) -> impl Iterator<Item = (&Found, f32)> {
    let first = seen.partition_point(|f| time - f.time > SMOOTH_REACH);
    seen[first..]
        .iter()
        .take_while(move |f| f.time - time <= SMOOTH_REACH)
        .map(move |f| (f, (-((f.time - time) / SMOOTH).powi(2) / 2.0).exp() as f32))
}

/// The keyframes that follow a path: one every `STEP`, and in between more where the view is
/// farthest from the path, until it is never too far away. The last one goes smoothly towards
/// whatever comes after.
pub fn keyframes(path: &[(f64, Framing)]) -> Vec<Keyframe> {
    let (Some(first), Some(last)) = (path.first(), path.len().checked_sub(1)) else { return Vec::new() };
    let tolerance = first.1.fov * TOLERANCE;
    let mut chosen: Vec<usize> = (0..)
        .map(|step| path.partition_point(|(time, _)| *time < first.0 + f64::from(step) * STEP - SAME_FRAME))
        .take_while(|i| *i < last)
        .chain([last])
        .collect();
    loop {
        let mut items: Vec<Keyframe> = chosen
            .iter()
            .map(|&i| Keyframe { time: path[i].0, framing: path[i].1, curve: Curve::Continuous, followed: None })
            .collect();
        let keyframes = Keyframes::from_vec(items.clone());
        let mut added = Vec::new();
        for ends in chosen.windows(2) {
            let farthest = (ends[0] + 1..ends[1])
                .map(|i| (i, keyframes.framing_at(path[i].0).map_or(0.0, |f| apart(f, path[i].1))))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            added.extend(farthest.filter(|(_, away)| *away > tolerance).map(|(i, _)| i));
        }
        if added.is_empty() {
            if let Some(last) = items.last_mut() {
                last.curve = Curve::Smooth;
            }
            return items;
        }
        chosen.extend(added);
        chosen.sort_unstable();
    }
}

/// Degrees between the directions of two framings.
fn apart(a: Framing, b: Framing) -> f32 {
    (turn(a.yaw, a.pitch) * Vec3::Z).angle_between(turn(b.yaw, b.pitch) * Vec3::Z).to_degrees()
}

#[cfg(test)]
mod test {
    use super::super::tracker::Subject;
    use super::*;

    const FRAMING: Framing = Framing { yaw: 0.0, pitch: 0.0, roll: 3.0, fov: 50.0 };

    fn found(time: f64, yaw: f32, pitch: f32) -> Found {
        Found { time, subject: Subject { yaw, pitch, width: 5.0, height: 5.0 }, score: 0.6, covered_since: None }
    }

    #[test]
    fn few_keyframes_near_the_path() {
        // winding, across ±180°, with a little trembling
        let seen: Vec<Found> = (0..900)
            .map(|i| {
                let t = f64::from(i) / 30.0;
                let shake = if i % 2 == 0 { 0.1 } else { -0.1 };
                let yaw = 175.0 + 20.0 * (t * 0.7).sin() as f32 + shake;
                found(t, if yaw > 180.0 { yaw - 360.0 } else { yaw }, 4.0 * (t * 0.4).cos() as f32)
            })
            .collect();
        let path = smooth_path(&seen, FRAMING);
        let keyframes = keyframes(&smooth_path(&seen, FRAMING));
        assert!((5..40).contains(&keyframes.len()), "{} keyframes", keyframes.len());
        let all = Keyframes::from_vec(keyframes);
        for (t, f) in &path {
            let view = all.framing_at(*t).unwrap();
            assert!(apart(view, *f) <= 1.001, "{:.2}° away at {t:.2} s", apart(view, *f));
            assert_eq!((view.roll, view.fov.round()), (3.0, 50.0));
        }
    }

    #[test]
    fn the_box_does_not_tremble() {
        // it grows by half in 4 s, trembling by 3% at every frame
        let true_width = |t: f64| 5.0 * 1.5f64.powf(t / 4.0) as f32;
        let seen: Vec<Found> = (0..121)
            .map(|i| {
                let mut f = found(f64::from(i) / 30.0, 0.0, 0.0);
                f.subject.width = true_width(f.time) * if i % 2 == 0 { 1.03 } else { 1.0 };
                f.subject.height = 2.0 * f.subject.width;
                f
            })
            .collect();
        let sizes: Vec<(f32, f32)> = seen.iter().map(|f| steady_size(&seen, f.time).unwrap()).collect();
        assert!(sizes.windows(2).all(|s| s[1].0 > s[0].0), "smaller at times");
        assert!(sizes.iter().all(|(w, h)| (h / w - 2.0).abs() < 1e-3));
        let (width, _) = sizes[60];
        assert!((width / true_width(2.0) - 1.015).abs() < 0.01, "{width}");
        assert_eq!(steady_size(&[], 1.0), None);
    }

    #[test]
    fn ignores_what_covered_the_subject() {
        let mut seen: Vec<Found> = (0..60).map(|i| found(f64::from(i) / 30.0, if (30..36).contains(&i) { 25.0 } else { 0.0 }, 0.0)).collect();
        seen[36].covered_since = Some(1.0);
        assert!(smooth_path(&seen, FRAMING).iter().all(|(_, f)| f.yaw.abs() < 1e-3));
        // standing still takes only the two ends, and one now and then in a long stretch
        assert_eq!(keyframes(&smooth_path(&seen, FRAMING)).len(), 2);
        let still: Vec<Found> = (0..300).map(|i| found(f64::from(i) / 30.0, 0.0, 0.0)).collect();
        let few = keyframes(&smooth_path(&still, FRAMING));
        assert!(few.len() <= 5 && few.windows(2).all(|k| k[1].time - k[0].time <= STEP + 0.01), "{few:?}");
        assert_eq!(few.last().map(|k| k.curve), Some(Curve::Smooth));
        assert!(keyframes(&[]).is_empty());
    }
}
