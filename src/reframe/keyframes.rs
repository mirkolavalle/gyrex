//! Keyframes of a video and interpolation of the framing between them.
//!
//! The path is made of ANGLES (yaw, pitch, roll, fov interpolated separately), not of
//! rotations: the horizon stays level, there is no slerp. Units are those of `View`
//! (degrees; fov = horizontal field of view in degrees). Times are seconds from the start.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::curve::Curve;
use crate::gpu::view360::View;

/// Two keyframes closer than this (half a frame at 30 fps, rounded to 1/60 s) are the same one.
pub const MIN_GAP: f64 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov: f32,
}

impl Framing {
    pub fn from_view(view: &View) -> Self {
        Self { yaw: view.yaw, pitch: view.pitch, roll: view.roll, fov: view.fov }
    }

    /// Copies the framing into the view (the other fields of the view are left alone).
    pub fn apply_to(&self, view: &mut View) {
        view.yaw = self.yaw;
        view.pitch = self.pitch;
        view.roll = self.roll;
        view.fov = self.fov;
    }
}

impl From<&View> for Framing {
    fn from(view: &View) -> Self {
        Self::from_view(view)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    /// Seconds from the start of the video.
    pub time: f64,
    pub framing: Framing,
    /// Curve of the segment that starts here, towards the next keyframe.
    pub curve: Curve,
    /// Made by following a subject or by a ready-made move; `None` = set by hand.
    pub followed: Option<Followed>,
}

impl Keyframe {
    /// The number of the followed stretch it belongs to.
    pub fn stretch(&self) -> Option<u32> {
        self.followed.map(|f| f.stretch)
    }
}

/// Where a keyframe not set by hand comes from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Followed {
    /// The number of the stretch of video in which the subject was followed, or of the move.
    pub stretch: u32,
    /// The lowest score from here to the next keyframe (see `follow::Trust`); `None` = a ready-made move.
    pub score: Option<f32>,
}

/// Keyframes of one video, sorted by time, at least `MIN_GAP` apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyframes {
    items: Vec<Keyframe>,
    /// For each followed stretch, the keyframes that it replaced: they come back if it is removed.
    replaced: BTreeMap<u32, Vec<Keyframe>>,
}

/// Wraps an angle to (−180, 180].
pub(super) fn wrap180(a: f64) -> f64 {
    let w = (a + 180.0).rem_euclid(360.0) - 180.0;
    if w <= -180.0 { 180.0 } else { w }
}

/// Fritsch–Butland tangent (weighted harmonic mean) at a point between two segments with
/// slopes `d0` (left, length `h0`) and `d1` (right, length `h1`); zero at a local extremum or
/// plateau. Non-uniform in time, and it never overshoots: the Hermite cubic stays monotone.
/// Classic non-uniform Catmull-Rom tangent: the slope from the previous to the next keyframe.
fn catmull_rom_tangent(d0: f64, d1: f64, h0: f64, h1: f64) -> f64 {
    (d0 * h0 + d1 * h1) / (h0 + h1)
}

fn monotone_tangent(d0: f64, d1: f64, h0: f64, h1: f64) -> f64 {
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let w0 = 2.0 * h1 + h0;
    let w1 = h1 + 2.0 * h0;
    (w0 + w1) / (w0 / d0 + w1 / d1)
}

/// Whether `k` is between the first and the last of `points`, or as good as on one of the two.
fn is_under(k: &Keyframe, points: &[Keyframe]) -> bool {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return false };
    k.time > first.time - MIN_GAP && k.time < last.time + MIN_GAP
}

impl Keyframes {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds from any list: sorted, non-finite entries dropped, keyframes closer than
    /// `MIN_GAP` to the previous one dropped.
    pub fn from_vec(mut items: Vec<Keyframe>) -> Self {
        items.retain(|k| {
            k.time.is_finite()
                && k.time >= 0.0
                && [k.framing.yaw, k.framing.pitch, k.framing.roll, k.framing.fov].iter().all(|v| v.is_finite())
                && k.framing.fov > 0.0
        });
        items.sort_by(|a, b| a.time.total_cmp(&b.time));
        let mut out: Vec<Keyframe> = Vec::with_capacity(items.len());
        for k in items {
            if out.last().is_none_or(|p| k.time - p.time >= MIN_GAP) {
                out.push(k);
            }
        }
        Self { items: out, replaced: BTreeMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Keyframe> {
        self.items.iter()
    }

    pub fn get(&self, index: usize) -> Option<&Keyframe> {
        self.items.get(index)
    }

    pub fn as_slice(&self) -> &[Keyframe] {
        &self.items
    }

    /// Sets the framing at `time`: updates the keyframe within `MIN_GAP` of it (keeping its
    /// time and curve), otherwise inserts a new one. A new keyframe always goes towards the
    /// next one with `Smooth`; the curve of the keyframe before it does not change. Returns
    /// the index of the keyframe.
    pub fn set(&mut self, time: f64, framing: Framing) -> usize {
        let time = time.max(0.0);
        let i = self.items.partition_point(|k| k.time < time);
        // Nearest candidates: i - 1 (before) and i (at or after).
        let near = [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|&j| j < self.items.len() && (self.items[j].time - time).abs() < MIN_GAP)
            .min_by(|&a, &b| (self.items[a].time - time).abs().total_cmp(&(self.items[b].time - time).abs()));
        if let Some(j) = near {
            self.items[j].framing = framing;
            return j;
        }
        self.items.insert(i, Keyframe { time, framing, curve: Curve::Smooth, followed: None });
        i
    }

    /// Copied keyframes at the times they have when the first is pasted at `time`, without those after
    /// `end`. They are as set by hand, also where a subject was followed.
    pub fn placed(copied: &[Keyframe], time: f64, end: f64) -> Vec<Keyframe> {
        let shift = copied.first().map_or(0.0, |first| time.max(0.0) - first.time);
        copied.iter().map(|k| Keyframe { time: k.time + shift, followed: None, ..*k }).filter(|k| k.time <= end).collect()
    }

    /// How many keyframes there are where `points` (in order of time) would be pasted.
    pub fn count_under(&self, points: &[Keyframe]) -> usize {
        self.items.iter().filter(|k| is_under(k, points)).count()
    }

    /// Writes `points` (in order of time) in place of the keyframes between the first and the last. One
    /// alone updates the keyframe that is there, like `set`, and gives it its curve.
    pub fn paste(&mut self, points: &[Keyframe]) {
        if let [k] = points {
            let i = self.set(k.time, k.framing);
            self.set_curve(i, k.curve);
            return;
        }
        // also those that would come back in the middle of them, with the followed path removed
        for items in std::iter::once(&mut self.items).chain(self.replaced.values_mut()) {
            items.retain(|k| !is_under(k, points));
        }
        self.items.extend(points);
        self.items.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    /// Index of the keyframe nearest to `t`, if it is within `tolerance` seconds.
    pub fn nearest_within(&self, t: f64, tolerance: f64) -> Option<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, k)| (k.time - t).abs() <= tolerance)
            .min_by(|a, b| (a.1.time - t).abs().total_cmp(&(b.1.time - t).abs()))
            .map(|(i, _)| i)
    }

    /// Time of the last keyframe more than `margin` seconds before `t`.
    pub fn previous_time(&self, t: f64, margin: f64) -> Option<f64> {
        self.items.iter().rev().map(|k| k.time).find(|&kt| kt < t - margin)
    }

    /// Whether going from `from` to `to` reaches or passes a keyframe (one exactly at `from` does
    /// not count: it was already reached).
    pub fn reached_between(&self, from: f64, to: f64) -> bool {
        self.items.iter().any(|k| k.time > from && k.time <= to)
    }

    /// Writes a stretch made by following a subject (`points` in order of time), in place of what it
    /// had before, of the keyframes between its ends and, if it starts inside another stretch, of the
    /// rest of that one.
    pub fn write_stretch(&mut self, stretch: u32, points: Vec<Keyframe>) {
        self.remove_stretch(stretch);
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
        let (from, to) = (first.time - MIN_GAP, last.time + MIN_GAP);
        let begun = self.stretch_at(first.time);
        let (out, kept) = self
            .items
            .drain(..)
            .partition(|k| k.time > from && (k.time < to || (begun.is_some() && k.stretch() == begun)));
        self.items = kept;
        self.items.extend(points);
        self.items.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.replaced.insert(stretch, out);
    }

    /// How many keyframes `write_stretch` would replace, without those at the start of `points`: there the
    /// view does not change.
    pub fn count_replaced(&self, stretch: u32, points: &[Keyframe]) -> usize {
        let Some(start) = points.iter().find(|k| k.curve != Curve::Cut).map(|k| k.time) else { return 0 };
        let mut after = self.clone();
        after.write_stretch(stretch, points.to_vec());
        after.replaced.get(&stretch).map_or(0, |out| out.iter().filter(|k| (k.time - start).abs() >= MIN_GAP).count())
    }

    /// Takes a stretch away and puts back what it had replaced.
    pub fn remove_stretch(&mut self, stretch: u32) {
        let back = self.replaced.remove(&stretch).unwrap_or_default();
        self.items.retain(|k| k.stretch() != Some(stretch));
        for others in self.replaced.values_mut() {
            others.retain(|k| k.stretch() != Some(stretch));
        }
        let spans: Vec<(u32, f64, f64)> =
            self.replaced.keys().filter_map(|&s| self.span_of(s).map(|(a, b)| (s, a, b))).collect();
        for k in back {
            // where another stretch is now, it will come back with that one
            match spans.iter().find(|(s, a, b)| k.stretch() != Some(*s) && (*a..=*b).contains(&k.time)) {
                Some((s, ..)) => self.replaced.entry(*s).or_default().push(k),
                None => self.items.push(k),
            }
        }
        self.items = Self::from_vec(std::mem::take(&mut self.items)).items;
    }

    /// The followed stretch in which second `t` is.
    pub fn stretch_at(&self, t: f64) -> Option<u32> {
        let near = |k: &&Keyframe| k.time <= t + MIN_GAP;
        let stretch = self.items.iter().take_while(near).last()?.stretch()?;
        self.span_of(stretch).filter(|(_, end)| t <= end + MIN_GAP).map(|_| stretch)
    }

    fn span_of(&self, stretch: u32) -> Option<(f64, f64)> {
        let mut times = self.items.iter().filter(|k| k.stretch() == Some(stretch)).map(|k| k.time);
        let first = times.next()?;
        Some((first, times.next_back().unwrap_or(first)))
    }

    /// A number for a new stretch.
    pub fn new_stretch(&self) -> u32 {
        let used = self.items.iter().chain(self.replaced.values().flatten()).filter_map(Keyframe::stretch);
        used.max().map_or(0, |last| last + 1)
    }

    /// What each stretch has replaced (to save it).
    pub fn replaced(&self) -> &BTreeMap<u32, Vec<Keyframe>> {
        &self.replaced
    }

    /// The same keyframes, with what their stretches had replaced (read from a file).
    pub fn with_replaced(mut self, replaced: impl IntoIterator<Item = (u32, Vec<Keyframe>)>) -> Self {
        self.replaced = replaced.into_iter().map(|(s, items)| (s, Self::from_vec(items).items)).collect();
        self
    }

    /// Time of the first keyframe more than `margin` seconds after `t`.
    pub fn next_time(&self, t: f64, margin: f64) -> Option<f64> {
        self.items.iter().map(|k| k.time).find(|&kt| kt > t + margin)
    }

    /// Removes all the keyframes.
    pub fn clear(&mut self) {
        self.items.clear();
        self.replaced.clear();
    }

    /// Removes a keyframe; out of range is ignored.
    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
        }
    }

    /// Moves a keyframe in time, keeping the order: the time is clamped to stay `MIN_GAP`
    /// away from its neighbours (and not before 0). Returns the time actually set.
    pub fn move_to(&mut self, index: usize, new_time: f64) -> Option<f64> {
        let current = self.items.get(index)?.time;
        let low = if index > 0 { self.items[index - 1].time + MIN_GAP } else { 0.0 };
        let high = if index + 1 < self.items.len() { self.items[index + 1].time - MIN_GAP } else { f64::INFINITY };
        if low > high || !new_time.is_finite() {
            return Some(current);
        }
        let t = new_time.clamp(low, high);
        self.items[index].time = t;
        Some(t)
    }

    /// Whether the stretch at second `t` is a ready-made move.
    pub fn is_move_at(&self, t: f64) -> bool {
        self.stretch_at(t).is_some_and(|s| self.items.iter().any(|k| k.followed == Some(Followed { stretch: s, score: None })))
    }

    /// Whether a keyframe is neither the first nor the last of a ready-made move.
    pub fn is_inside_move(&self, index: usize) -> bool {
        let made = |i: usize| self.items.get(i).and_then(|k| k.followed).filter(|f| f.score.is_none());
        made(index).is_some() && index > 0 && made(index - 1) == made(index) && made(index + 1) == made(index)
    }

    /// `move_to`, but the last keyframe of a ready-made move takes the others along: the whole move gets
    /// slower or faster.
    pub fn drag(&mut self, index: usize, new_time: f64) -> Option<f64> {
        let made = self.items.get(index)?.followed;
        let next = self.items.get(index + 1);
        if made.is_none_or(|f| f.score.is_some()) || next.is_some_and(|k| k.followed == made) {
            return self.move_to(index, new_time);
        }
        // the framing before the cut stays where it is
        let Some(first) = self.items[..index].iter().position(|k| k.followed == made && k.curve != Curve::Cut) else {
            return self.move_to(index, new_time);
        };
        let (start, end) = (self.items[first].time, self.items[index].time);
        let shortest = self.items[first..=index].windows(2).map(|k| k[1].time - k[0].time).fold(f64::INFINITY, f64::min);
        let low = start + (end - start) * MIN_GAP * 1.01 / shortest;
        let high = next.map_or(f64::INFINITY, |k| k.time - MIN_GAP);
        if low > high || !new_time.is_finite() {
            return Some(end);
        }
        let new_end = new_time.clamp(low, high);
        for k in &mut self.items[first..=index] {
            k.time = start + (k.time - start) * (new_end - start) / (end - start);
        }
        self.items[index].time = new_end;
        Some(new_end)
    }

    pub fn set_curve(&mut self, index: usize, curve: Curve) {
        if let Some(k) = self.items.get_mut(index) {
            k.curve = curve;
        }
    }

    /// Framing at `t`. `None` without keyframes; before the first and after the last
    /// keyframe, the framing of that keyframe.
    pub fn framing_at(&self, t: f64) -> Option<Framing> {
        let n = self.items.len();
        let first = self.items.first()?;
        let last = self.items.last()?;
        if t <= first.time || n == 1 {
            return Some(first.framing);
        }
        if t >= last.time {
            return Some(last.framing);
        }
        let k = self.items.partition_point(|x| x.time <= t) - 1; // segment k -> k + 1
        let (a, b) = (&self.items[k], &self.items[k + 1]);
        let u = (t - a.time) / (b.time - a.time);

        // Channels per keyframe: yaw and roll unwrapped along the whole sequence (each step takes the
        // shortest way, so Hermite neighbours are consistent), pitch, ln(fov).
        let mut ch: Vec<[f64; 4]> = Vec::with_capacity(n);
        let (mut prev_yaw, mut prev_roll) = (0.0, 0.0);
        for (i, x) in self.items.iter().enumerate() {
            let raw = x.framing.yaw as f64;
            let yaw = if i == 0 { raw } else { prev_yaw + wrap180(raw - prev_yaw) };
            prev_yaw = yaw;
            // set by hand it is never more than 45°: only a ready-made move goes all the way round
            let raw = x.framing.roll as f64;
            let roll = if i == 0 || (raw - prev_roll).abs() <= 180.0 { raw } else { prev_roll + wrap180(raw - prev_roll) };
            prev_roll = roll;
            ch.push([yaw, x.framing.pitch as f64, roll, (x.framing.fov as f64).ln()]);
        }

        let mut v = [0.0; 4];
        if a.curve.is_continuous() {
            let h = b.time - a.time;
            let before = (k > 0 && self.items[k - 1].curve.is_continuous()).then(|| self.items[k - 1].time);
            let after = (k + 2 < n && self.items[k + 1].curve.is_continuous()).then(|| self.items[k + 2].time);
            // The tangent at a keyframe is the same seen from both segments (velocity continuous):
            // classic Catmull-Rom if either segment touching it is ContinuousElastic, else monotone.
            let elastic_at = |i: usize| {
                self.items[i].curve == Curve::ContinuousElastic || (i > 0 && self.items[i - 1].curve == Curve::ContinuousElastic)
            };
            let tangent = |i: usize, d0: f64, d1: f64, h0: f64, h1: f64| {
                if elastic_at(i) { catmull_rom_tangent(d0, d1, h0, h1) } else { monotone_tangent(d0, d1, h0, h1) }
            };
            let (u2, u3) = (u * u, u * u * u);
            let (h00, h10, h01, h11) = (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2);
            for j in 0..4 {
                let d = (ch[k + 1][j] - ch[k][j]) / h;
                // Tangent at the start / end of this segment; zero (ease-like) where the
                // neighbouring segment is not Continuous or there is no neighbour: positions
                // never jump, and the velocity is continuous wherever both sides are Continuous.
                let m0 = match before {
                    Some(tp) => {
                        let hp = a.time - tp;
                        tangent(k, (ch[k][j] - ch[k - 1][j]) / hp, d, hp, h)
                    }
                    None => 0.0,
                };
                let m1 = match after {
                    Some(tn) => {
                        let hn = tn - b.time;
                        tangent(k + 1, d, (ch[k + 2][j] - ch[k + 1][j]) / hn, h, hn)
                    }
                    None => 0.0,
                };
                v[j] = h00 * ch[k][j] + h10 * h * m0 + h01 * ch[k + 1][j] + h11 * h * m1;
            }
        } else {
            let s = a.curve.ease(u);
            for j in 0..4 {
                v[j] = ch[k][j] + (ch[k + 1][j] - ch[k][j]) * s;
            }
        }
        let roll = if v[2].abs() <= 180.0 { v[2] } else { wrap180(v[2]) };
        Some(Framing { yaw: wrap180(v[0]) as f32, pitch: v[1] as f32, roll: roll as f32, fov: v[3].exp() as f32 })
    }
}

impl<'a> IntoIterator for &'a Keyframes {
    type Item = &'a Keyframe;
    type IntoIter = std::slice::Iter<'a, Keyframe>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn f(yaw: f32, pitch: f32, roll: f32, fov: f32) -> Framing {
        Framing { yaw, pitch, roll, fov }
    }

    fn two(curve: Curve) -> Keyframes {
        let mut k = Keyframes::new();
        k.set(0.0, f(0.0, 0.0, 0.0, 100.0));
        k.set(2.0, f(40.0, 20.0, 10.0, 100.0));
        k.set_curve(0, curve);
        k
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    #[test]
    fn reached_while_playing() {
        let mut k = Keyframes::new();
        assert!(!k.reached_between(0.0, 10.0));
        k.set(5.0, Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 90.0 });
        assert!(k.reached_between(4.98, 5.01));
        assert!(k.reached_between(4.98, 5.0));
        assert!(!k.reached_between(5.0, 5.03));
        assert!(!k.reached_between(4.9, 4.98));
    }

    #[test]
    fn paste_one() {
        let mut k = two(Curve::Smooth);
        let copied = [Keyframe { time: 9.0, framing: f(90.0, 5.0, 0.0, 60.0), curve: Curve::Cut, followed: Some(Followed { stretch: 0, score: Some(0.5) }) }];
        // where there is none: a new one, as set by hand
        k.paste(&Keyframes::placed(&copied, 1.0, 10.0));
        assert_eq!(k.as_slice()[1], Keyframe { time: 1.0, followed: None, ..copied[0] });
        // on one: framing and curve change, its time does not
        k.paste(&Keyframes::placed(&copied, 0.01, 10.0));
        assert_eq!((k.len(), k.as_slice()[0].time), (3, 0.0));
        assert_eq!((k.as_slice()[0].framing, k.as_slice()[0].curve), (copied[0].framing, Curve::Cut));
    }

    #[test]
    fn paste_many() {
        let mut from = Keyframes::new();
        for (t, yaw) in [(3.0, 10.0), (4.0, 20.0), (6.0, 30.0)] {
            let i = from.set(t, f(yaw, 0.0, 0.0, 100.0));
            from.set_curve(i, Curve::Linear);
        }
        let mut k = Keyframes::new();
        for t in [9.0, 10.0, 11.5, 13.0, 14.0] {
            k.set(t, f(0.0, 0.0, 0.0, 100.0));
        }
        let points = Keyframes::placed(from.as_slice(), 10.0, 60.0);
        assert_eq!(k.count_under(&points), 3);
        k.paste(&points);
        let times: Vec<f64> = k.iter().map(|k| k.time).collect();
        assert_eq!(times, [9.0, 10.0, 11.0, 13.0, 14.0]);
        assert_eq!(k.as_slice()[1..4], points);
        assert_eq!((k.as_slice()[0].curve, k.as_slice()[3].curve), (Curve::Smooth, Curve::Linear));
        // what would be after the end is left out
        assert_eq!(Keyframes::placed(from.as_slice(), 10.0, 12.0).len(), 2);
        assert!(Keyframes::placed(&[], 10.0, 12.0).is_empty());
    }

    #[test]
    fn paste_over_a_followed_path() {
        let mut k = Keyframes::new();
        for t in [2.0, 4.0, 6.0] {
            k.set(t, f(0.0, 0.0, 0.0, 100.0));
        }
        let followed = |time| Keyframe { time, framing: f(50.0, 0.0, 0.0, 100.0), curve: Curve::Linear, followed: Some(Followed { stretch: 0, score: Some(0.5) }) };
        k.write_stretch(0, [1.0, 3.0, 5.0, 7.0].map(followed).to_vec());
        let copied = [2.5, 5.5].map(|t| Keyframe { followed: None, ..followed(t) });
        k.paste(&copied);
        k.remove_stretch(0);
        // the old one at 4 s does not come back among the pasted ones
        assert_eq!(k.iter().map(|k| k.time).collect::<Vec<_>>(), [2.0, 2.5, 5.5, 6.0]);
    }

    #[test]
    fn lookup_near_previous_next() {
        let mut k = Keyframes::new();
        for t in [1.0, 3.0, 7.0] {
            k.set(t, f(0.0, 0.0, 0.0, 100.0));
        }
        assert_eq!(k.nearest_within(3.03, 0.04), Some(1));
        assert_eq!(k.nearest_within(3.05, 0.04), None);
        assert_eq!(k.previous_time(3.0, 0.04), Some(1.0));
        assert_eq!(k.previous_time(3.5, 0.04), Some(3.0));
        assert_eq!(k.previous_time(1.0, 0.04), None);
        assert_eq!(k.next_time(3.0, 0.04), Some(7.0));
        assert_eq!(k.next_time(0.0, 0.04), Some(1.0));
        assert_eq!(k.next_time(7.0, 0.04), None);
        // a position a frame after a keyframe (where a jump lands) still counts as "on it"
        assert_eq!(k.previous_time(3.033, 0.04), Some(1.0));
        assert_eq!(k.next_time(2.97, 0.04), Some(7.0)); // 3.0 is within the margin
        k.clear();
        assert!(k.is_empty());
    }

    #[test]
    fn empty_and_outside() {
        assert!(Keyframes::new().framing_at(1.0).is_none());
        let k = two(Curve::Linear);
        assert_eq!(k.framing_at(-5.0).unwrap(), f(0.0, 0.0, 0.0, 100.0));
        assert_eq!(k.framing_at(9.0).unwrap(), f(40.0, 20.0, 10.0, 100.0));
    }

    #[test]
    fn yaw_takes_the_shortest_way() {
        let mut k = Keyframes::new();
        k.set(0.0, f(170.0, 0.0, 0.0, 100.0));
        k.set(2.0, f(-170.0, 0.0, 0.0, 100.0));
        k.set_curve(0, Curve::Linear);
        near(k.framing_at(1.0).unwrap().yaw, 180.0);
        near(k.framing_at(0.5).unwrap().yaw, 175.0);
        near(k.framing_at(1.5).unwrap().yaw, -175.0);
        // The other direction.
        let mut k = Keyframes::new();
        k.set(0.0, f(-170.0, 0.0, 0.0, 100.0));
        k.set(2.0, f(170.0, 0.0, 0.0, 100.0));
        k.set_curve(0, Curve::Linear);
        near(k.framing_at(0.5).unwrap().yaw, -175.0);
    }

    #[test]
    fn fov_is_geometric() {
        let mut k = Keyframes::new();
        k.set(0.0, f(0.0, 0.0, 0.0, 50.0));
        k.set(2.0, f(0.0, 0.0, 0.0, 200.0));
        k.set_curve(0, Curve::Linear);
        near(k.framing_at(1.0).unwrap().fov, 100.0);
    }

    #[test]
    fn curve_endpoints_and_midpoint() {
        // (curve, expected progress at the middle)
        for (c, mid) in [
            (Curve::Linear, 0.5),
            (Curve::Smooth, 0.5),
            (Curve::Quick, 0.5),
            (Curve::EaseIn, 0.25),
            (Curve::EaseOut, 0.75),
        ] {
            assert_eq!(c.ease(0.0), 0.0);
            assert_eq!(c.ease(1.0), 1.0);
            assert!((c.ease(0.5) - mid).abs() < 1e-12, "{c:?}");
            let k = two(c);
            near(k.framing_at(1.0).unwrap().yaw, 40.0 * mid as f32);
        }
        // Quick is a stronger S: flatter than Smooth near the ends, steeper in the middle.
        assert!(Curve::Quick.ease(0.1) < Curve::Smooth.ease(0.1));
        assert!(Curve::Quick.ease(0.4) < Curve::Smooth.ease(0.4));
        let mid = |c: Curve| c.ease(0.55) - c.ease(0.45);
        assert!(mid(Curve::Quick) > mid(Curve::Smooth));
    }

    #[test]
    fn cut_holds_then_jumps() {
        let mut k = two(Curve::Cut);
        k.set(4.0, f(-90.0, 0.0, 0.0, 100.0));
        assert_eq!(k.framing_at(0.0).unwrap().yaw, 0.0);
        assert_eq!(k.framing_at(1.999).unwrap().yaw, 0.0);
        assert_eq!(k.framing_at(2.0).unwrap().yaw, 40.0);
        // The keyframe at 2 s was the last one, so its segment is Smooth: it moves towards -90.
        assert!(k.framing_at(3.0).unwrap().yaw < 40.0);
    }

    #[test]
    fn continuous_passes_through_keyframes_without_overshoot() {
        let mut k = Keyframes::new();
        for (t, y) in [(0.0, 0.0), (1.0, 10.0), (1.5, 11.0), (4.0, 40.0), (5.0, 41.0)] {
            k.set(t, f(y, 0.0, 0.0, 100.0));
        }
        for i in 0..k.len() {
            k.set_curve(i, Curve::Continuous);
        }
        for x in k.iter() {
            near(k.framing_at(x.time).unwrap().yaw, x.framing.yaw);
        }
        let mut last = f32::MIN;
        for i in 0..=5000 {
            let y = k.framing_at(i as f64 * 0.001).unwrap().yaw;
            assert!(y >= last - 1e-4, "not monotone at {i}: {y} < {last}");
            last = y;
        }
        // Between two keyframes the value stays inside their range.
        for i in 1000..=1500 {
            let y = k.framing_at(i as f64 * 0.001).unwrap().yaw;
            assert!((10.0 - 1e-4..=11.0 + 1e-4).contains(&y), "{y}");
        }
    }

    #[test]
    fn continuous_is_c1_at_interior_keyframes() {
        let mut k = Keyframes::new();
        // Not monotone, uneven spacing.
        for (t, y, p) in [(0.0, 0.0, 5.0), (1.0, 10.0, -5.0), (3.0, 30.0, 8.0), (4.0, 35.0, 8.5)] {
            k.set(t, f(y, p, 0.0, 100.0));
        }
        for i in 0..k.len() {
            k.set_curve(i, Curve::Continuous);
        }
        let e = 1e-4;
        for t in [1.0, 3.0] {
            let at = |x: f64| k.framing_at(x).unwrap();
            let left = (at(t).yaw - at(t - e).yaw) as f64 / e;
            let right = (at(t + e).yaw - at(t).yaw) as f64 / e;
            assert!((left - right).abs() < 0.05, "yaw t={t}: {left} vs {right}");
            let left = (at(t).pitch - at(t - e).pitch) as f64 / e;
            let right = (at(t + e).pitch - at(t).pitch) as f64 / e;
            assert!((left - right).abs() < 0.05, "pitch t={t}: {left} vs {right}");
        }
    }

    #[test]
    fn continuous_elastic_overshoots_and_stays_c1() {
        let mut k = Keyframes::new();
        // the view turns right, holds, turns back: classic Catmull-Rom goes past 10 in the middle
        // (the monotone one would stay flat at 10 between 1 and 2 s)
        for (t, y) in [(0.0, 0.0), (1.0, 10.0), (2.0, 10.0), (3.5, 0.0), (5.0, 5.0)] {
            k.set(t, f(y, 0.0, 0.0, 100.0));
        }
        for i in 0..k.len() {
            k.set_curve(i, Curve::ContinuousElastic);
        }
        for x in k.iter() {
            near(k.framing_at(x.time).unwrap().yaw, x.framing.yaw);
        }
        let peak = (1000..=2000).map(|i| k.framing_at(i as f64 * 0.001).unwrap().yaw).fold(f32::MIN, f32::max);
        assert!(peak > 10.5, "classic Catmull-Rom should go past 10 here: {peak}");
        let e = 1e-4;
        for t in [1.0, 2.0, 3.5] {
            let at = |x: f64| k.framing_at(x).unwrap().yaw as f64;
            let (left, right) = ((at(t) - at(t - e)) / e, (at(t + e) - at(t)) / e);
            assert!((left - right).abs() < 0.1, "t={t}: {left} vs {right}");
        }
    }

    #[test]
    fn continuous_next_to_other_curves_does_not_jump() {
        let mut k = Keyframes::new();
        for (t, y) in [(0.0, 0.0), (1.0, 10.0), (2.0, 30.0)] {
            k.set(t, f(y, 0.0, 0.0, 100.0));
        }
        k.set_curve(0, Curve::Continuous);
        k.set_curve(1, Curve::Linear);
        near(k.framing_at(1.0).unwrap().yaw, 10.0);
        near(k.framing_at(0.999999).unwrap().yaw, 10.0);
    }

    #[test]
    fn set_updates_or_inserts_with_smooth_curve() {
        let mut k = Keyframes::new();
        assert_eq!(k.set(1.0, f(1.0, 0.0, 0.0, 90.0)), 0);
        assert_eq!(k.set(5.0, f(2.0, 0.0, 0.0, 90.0)), 1);
        assert_eq!(k.iter().map(|x| x.curve).collect::<Vec<_>>(), [Curve::Smooth, Curve::Smooth]);
        k.set_curve(0, Curve::Linear);
        // Within half a frame: update, same count, time and curve kept.
        assert_eq!(k.set(1.01, f(9.0, 0.0, 0.0, 90.0)), 0);
        assert_eq!(k.len(), 2);
        assert_eq!(k.get(0).unwrap().time, 1.0);
        assert_eq!(k.get(0).unwrap().framing.yaw, 9.0);
        assert_eq!(k.get(0).unwrap().curve, Curve::Linear);
        // Between: Smooth towards the next one, the keyframe before keeps its curve.
        assert_eq!(k.set(3.0, f(5.0, 0.0, 0.0, 90.0)), 1);
        assert_eq!(k.get(1).unwrap().curve, Curve::Smooth);
        assert_eq!(k.get(0).unwrap().curve, Curve::Linear);
        // At the end: Smooth. Before the first: Smooth.
        assert_eq!(k.set(8.0, f(0.0, 0.0, 0.0, 90.0)), 3);
        assert_eq!(k.get(3).unwrap().curve, Curve::Smooth);
        assert_eq!(k.set(0.0, f(0.0, 0.0, 0.0, 90.0)), 0);
        assert_eq!(k.get(0).unwrap().curve, Curve::Smooth);
        assert_eq!(k.len(), 5);
        k.remove(0);
        assert_eq!(k.len(), 4);
    }

    #[test]
    fn move_to_clamps_between_neighbours() {
        let mut k = Keyframes::new();
        for t in [1.0, 2.0, 3.0] {
            k.set(t, f(t as f32, 0.0, 0.0, 90.0));
        }
        let t = k.move_to(1, 9.0).unwrap();
        assert!(t < 3.0 && t > 2.9);
        let t = k.move_to(1, -9.0).unwrap();
        assert!(t > 1.0 && t < 1.1);
        assert_eq!(k.move_to(0, -3.0), Some(0.0));
        assert!((k.move_to(2, 50.0).unwrap() - 50.0).abs() < 1e-12);
        assert!(k.move_to(7, 1.0).is_none());
        let times: Vec<f64> = k.iter().map(|x| x.time).collect();
        assert!(times.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn stretches_come_and_go() {
        let kf = |t: f64| Keyframe { time: t, framing: f(0.0, 0.0, 0.0, 90.0), curve: Curve::Smooth, followed: None };
        let made = |stretch, times: &[f64]| -> Vec<Keyframe> {
            times.iter().map(|&t| Keyframe { followed: Some(Followed { stretch, score: Some(0.5) }), ..kf(t) }).collect()
        };
        let times = |k: &Keyframes| k.iter().map(|x| x.time).collect::<Vec<_>>();
        let by_hand = Keyframes::from_vec(vec![kf(1.0), kf(3.0), kf(6.0), kf(9.0)]);
        let mut k = by_hand.clone();
        k.write_stretch(0, made(0, &[2.0, 4.0, 7.0, 8.0]));
        assert_eq!(times(&k), [1.0, 2.0, 4.0, 7.0, 8.0, 9.0]);
        assert_eq!([1.5, 2.0, 5.0, 8.0, 8.5].map(|t| k.stretch_at(t)), [None, Some(0), Some(0), Some(0), None]);
        assert_eq!(k.new_stretch(), 1);
        let first_alone = k.clone();
        // followed again from the middle: the rest of the first one goes, also after the new end
        k.write_stretch(1, made(1, &[5.0, 6.5]));
        assert_eq!(times(&k), [1.0, 2.0, 4.0, 5.0, 6.5, 9.0]);
        let both = k.clone();
        k.remove_stretch(1);
        assert_eq!(k, first_alone);
        k.remove_stretch(0);
        assert_eq!(k, by_hand);
        // in the other order: what is under the second one comes back only with it
        let mut k = both;
        k.remove_stretch(0);
        assert_eq!(times(&k), [1.0, 3.0, 5.0, 6.5, 9.0]);
        k.remove_stretch(1);
        assert_eq!(k, by_hand);
    }

    #[test]
    fn from_vec_sorts_and_filters() {
        let kf = |t: f64| Keyframe { time: t, framing: f(0.0, 0.0, 0.0, 90.0), curve: Curve::Smooth, followed: None };
        let k = Keyframes::from_vec(vec![kf(3.0), kf(1.0), kf(1.001), kf(f64::NAN), kf(-1.0)]);
        assert_eq!(k.iter().map(|x| x.time).collect::<Vec<_>>(), [1.0, 3.0]);
    }
}
