//! Finds a subject from one frame to the next with a correlation filter (Bolme 2010, Danelljan
//! 2014) on edges and colours, learned from the subject itself and updated at every frame. No
//! neural network and no trained data.

use std::f32::consts::{PI, TAU};
use std::thread;

use glam::Vec3;

use super::crop::{Rgb, Scene, angles, detail, offset, turn};
use crate::media::video::Frame;

/// The picture around the subject is N × N cells of CELL × CELL pixels.
const N: usize = 32;
const CELL: usize = 4;
/// Values per cell: how strong the edges are in each direction, brightness, 2 of colour.
const EDGES: usize = 9;
const CHANNELS: usize = EDGES + 3;
/// Side of the picture, in sizes of the subject.
const AROUND: f32 = 2.5;
/// The picture of a frame is made by this many threads: the search has to keep ahead of the player.
const THREADS: usize = 4;
/// How much of each new frame goes into what was learned.
const LEARNING: f32 = 0.02;
/// Sizes tried at every frame. Changing costs a little, so the box does not flicker.
const SCALES: [f32; 3] = [1.0, 1.0 / 1.03, 1.03];
const SCALE_COST: f32 = 0.985;
/// How many times the box may grow within so many seconds. Who comes closer grows less; more than
/// this it is no longer the subject, but something that passes by.
const GROWTH: (f64, f32) = (5.0, 3.0);
/// Smallest and largest side of the box, in degrees.
const SIDES: (f32, f32) = (1.0, 45.0);
/// When the score falls under LOW the subject either changed or was covered. For WAIT seconds what
/// was learned until then also waits where the subject was: with at least AGAIN there, it was covered.
const LOW: f32 = 0.25;
/// Under this it is most often lost.
const POOR: f32 = 0.1;
const AGAIN: f32 = 0.4;
const WAIT: f64 = 1.0;

/// From this score the subject is surely there, and how it looks is worth remembering.
const SURE: f32 = 0.3;
/// Below this one the box may be on something else: the subject is also looked for around the last
/// place where it was, with what was remembered.
const DOUBTFUL: f32 = 0.2;
/// The other place wins when, for this long (seconds), it looks like the subject at least this much
/// and this many times more than what the box is on.
const PROOF: f64 = 0.46;
const LIKE: f32 = 0.13;
const LIKELIER: f32 = 1.7;
/// How often it looks all around (seconds), how far (degrees), and for how long after the last sure place.
const LOOK_EVERY: f64 = 0.2;
const LOOK_FAR: f32 = 9.0;
const LOOK_FOR: f64 = 5.0;
/// Around a small subject, no farther than this many times its size.
const MOST: i32 = 4;

/// Where the subject is and the box around it, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Subject {
    pub yaw: f32,
    pub pitch: f32,
    pub width: f32,
    pub height: f32,
}

impl Subject {
    /// The box `width` × `height` degrees around a direction.
    pub fn new(direction: Vec3, width: f32, height: f32) -> Self {
        let (yaw, pitch) = angles(direction);
        Self { yaw, pitch, width: Self::side(width), height: Self::side(height) }
    }

    /// The nearest side that a box can have, degrees.
    pub fn side(degrees: f32) -> f32 {
        degrees.clamp(SIDES.0, SIDES.1)
    }

    /// The directions of the corners, in order around the box.
    pub fn corners(&self) -> [Vec3; 4] {
        let (right, up) = (self.width / 2.0, self.height / 2.0);
        [(-right, up), (right, up), (right, -up), (-right, -up)].map(|(x, y)| turn(self.yaw, self.pitch) * offset(x, y))
    }

    /// The same box, this many degrees to the right.
    pub(super) fn turned(self, degrees: f32) -> Self {
        Self { yaw: (self.yaw + degrees + 180.0).rem_euclid(360.0) - 180.0, ..self }
    }

    /// Degrees between the middles.
    fn away_from(&self, other: &Self) -> f32 {
        (turn(self.yaw, self.pitch) * Vec3::Z).angle_between(turn(other.yaw, other.pitch) * Vec3::Z).to_degrees()
    }

    fn size(&self) -> f32 {
        (self.width * self.height).sqrt()
    }

    /// Pixels per degree that a frame needs to follow it from here.
    pub fn detail(&self) -> f32 {
        detail(self.size() * AROUND, N * CELL)
    }
}

/// The subject in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub time: f64,
    pub subject: Subject,
    /// How much it looks like what was learned: mostly 0.3–0.7. A low score means that it changed,
    /// not that it is lost: it also falls while the box is still in the right place.
    pub score: f32,
    /// The subject was covered and is found again: from this time to the frame before this one the
    /// box was on what covered it, and those frames are to be ignored.
    pub covered_since: Option<f64>,
}

/// How much a score deserves to be trusted, to tell the user where to look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Sure,
    /// The subject changed or is partly covered: the box is often still right.
    Unsure,
    /// Almost nothing of what was learned is there: probably lost.
    Poor,
}

impl Trust {
    pub fn of(score: f32) -> Self {
        match score {
            s if s >= LOW => Self::Sure,
            s if s >= POOR => Self::Unsure,
            _ => Self::Poor,
        }
    }
}

type Complex = (f32, f32);
/// N × N values, row by row.
type Map = Vec<Complex>;

fn mul(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

pub struct Tracker {
    now: Memory,
    /// Time and size of the last boxes, for as long as `GROWTH` says.
    sizes: Vec<(f64, f32)>,
    /// Set for a while after the score fell.
    waiting: Option<Waiting>,
    remembered: Option<Remembered>,
    /// Score of the last frame.
    score: f32,
    /// The answer wanted when the subject is in the middle (transformed).
    wanted: Map,
}

/// The subject as it was before the score fell, waiting in the same place.
struct Waiting {
    memory: Memory,
    since: f64,
}

/// The subject as it was when it was last surely there, to find it again if the box ends on
/// something else.
struct Remembered {
    memory: Memory,
    /// When it was remembered.
    learned: f64,
    /// The last trusted place, and when it was there.
    place: Subject,
    time: f64,
    /// Whether the box is no longer trusted.
    doubt: bool,
    looked: f64,
    other: Option<Other>,
}

/// Another place that looks like the subject.
struct Other {
    subject: Subject,
    since: f64,
    /// How much it looks like the subject and how much what the box is on does, added up.
    there: f32,
    here: f32,
    frames: f32,
}

/// Where the subject is and what was learned about it.
#[derive(Clone)]
struct Memory {
    subject: Subject,
    /// The filter, one map per channel, and what they are all divided by.
    filter: Vec<Map>,
    energy: Vec<f32>,
}

impl Tracker {
    /// Learns the subject from the frame where it was chosen.
    pub fn new(frame: &Frame, scene: &Scene, subject: Subject) -> Self {
        // a small bump in the middle
        let sigma = N as f32 / AROUND * 0.1;
        let bump = (0..N * N)
            .map(|c| {
                let (x, y) = ((c % N) as f32 - N as f32 / 2.0, (c / N) as f32 - N as f32 / 2.0);
                ((-(x * x + y * y) / (2.0 * sigma * sigma)).exp(), 0.0)
            })
            .collect();
        let wanted = fourier(&bump, -1.0);
        let mut now = Memory { subject, filter: Vec::new(), energy: Vec::new() };
        (now.filter, now.energy) = now.lesson(frame, scene, &wanted);
        Self { now, sizes: Vec::new(), waiting: None, remembered: None, score: 1.0, wanted }
    }

    /// Finds the subject in the next frame and learns how it looks there.
    pub fn step(&mut self, frame: &Frame, scene: &Scene) -> Found {
        let largest = self.sizes.iter().fold(f32::INFINITY, |most, (_, size)| most.min(size * GROWTH.1));
        let may_grow = self.now.subject.size() * SCALES[2] <= largest;
        let (mut subject, mut score) = self.now.find_among(frame, scene, if may_grow { &SCALES } else { &SCALES[..2] });
        if score < LOW && self.score >= LOW && self.waiting.is_none() {
            self.waiting = Some(Waiting { memory: self.now.clone(), since: frame.time });
        }
        let mut covered_since = None;
        if let Some(w) = self.waiting.take() {
            let (there, likeness) = w.memory.find(frame, scene);
            if likeness >= AGAIN && likeness > score {
                (subject, score, covered_since) = (there, likeness, Some(w.since));
                self.now = w.memory;
            } else if frame.time - w.since < WAIT {
                self.waiting = Some(w);
            }
        }
        if covered_since.is_some() {
            self.remembered = None;
        }
        if score >= SURE && self.remembered.as_ref().is_none_or(|r| !r.doubt && frame.time - r.learned > 0.5) {
            self.remembered = Some(Remembered::new(self.now.clone(), subject, frame.time));
        }
        if let Some(mut r) = self.remembered.take() {
            if let Some((there, likeness)) = r.elsewhere(frame, scene, subject, score) {
                (subject, score, covered_since) = (there, likeness, Some(r.time));
                self.now = r.memory;
            } else if frame.time - r.time <= LOOK_FOR {
                self.remembered = Some(r);
            }
        }
        if covered_since.is_some() {
            // those were the sizes of something else
            self.sizes.clear();
        }
        self.sizes.retain(|(time, _)| frame.time - time <= GROWTH.0);
        self.sizes.push((frame.time, subject.size()));
        self.now.subject = subject;
        self.now.learn(frame, scene, &self.wanted);
        self.score = score;
        Found { time: frame.time, subject, score, covered_since }
    }
}

impl Remembered {
    fn new(memory: Memory, place: Subject, time: f64) -> Self {
        Self { memory, learned: time, place, time, doubt: false, looked: 0.0, other: None }
    }

    /// Where the subject is, with its likeness, if it is surely not in the box.
    fn elsewhere(&mut self, frame: &Frame, scene: &Scene, boxed: Subject, score: f32) -> Option<(Subject, f32)> {
        if !self.doubt && score >= DOUBTFUL {
            (self.place, self.time) = (boxed, frame.time);
            return None;
        }
        self.doubt = true;
        let mut other = self.other.take();
        let (there, likeness) = match &other {
            Some(o) => self.memory.moved(o.subject).find(frame, scene),
            None if frame.time - self.looked > LOOK_EVERY - 0.005 => {
                self.looked = frame.time;
                self.look_around(frame, scene)
            }
            None => return None,
        };
        let here = self.memory.moved(boxed).find(frame, scene).1;
        let mut o = other.take().unwrap_or(Other { subject: there, since: frame.time, there: 0.0, here: 0.0, frames: 0.0 });
        (o.subject, o.there, o.here, o.frames) = (there, o.there + likeness, o.here + here, o.frames + 1.0);
        if there.away_from(&boxed) < there.size().max(boxed.size()) / 2.0 {
            // the box is on it
            if likeness >= LIKE {
                (self.place, self.time, self.doubt) = (boxed, frame.time, false);
            }
        } else if o.there >= LIKE * o.frames && o.there >= LIKELIER * o.here {
            if frame.time - o.since > PROOF {
                return Some((there, likeness));
            }
            self.other = Some(o);
        }
        None
    }

    /// The place most like the subject around the last trusted one. Whatever hides something is
    /// nearer, and who goes away gets smaller: smaller sizes are tried too.
    fn look_around(&self, frame: &Frame, scene: &Scene) -> (Subject, f32) {
        let step = self.place.size();
        let (across, up) = (((LOOK_FAR / step) as i32).min(MOST), ((LOOK_FAR * 0.4 / step).round() as i32).min(MOST / 2));
        let places: Vec<Subject> = [0.65, 0.9]
            .into_iter()
            .flat_map(|scale| (-up..=up).flat_map(move |y| (-across..=across).map(move |x| (scale, x as f32 * step, y as f32 * step))))
            .map(|(scale, x, y)| {
                let (yaw, pitch) = angles(turn(self.place.yaw, self.place.pitch) * offset(x, y));
                let (width, height) = (Subject::side(self.place.width * scale), Subject::side(self.place.height * scale));
                Subject { yaw, pitch, width, height }
            })
            .collect();
        let each = places.len().div_ceil(thread::available_parallelism().map_or(1, usize::from));
        let found: Vec<(Subject, f32)> = thread::scope(|threads| {
            let parts: Vec<_> = places
                .chunks(each)
                .map(|part| threads.spawn(|| part.iter().map(|&s| self.memory.moved(s).find_among(frame, scene, &[1.0])).collect::<Vec<_>>()))
                .collect();
            parts.into_iter().flat_map(|t| t.join().expect("follow")).collect()
        });
        let mut best = (self.place, 0.0);
        for f in found {
            if f.1 > best.1 {
                best = f;
            }
        }
        best
    }
}

impl Memory {
    /// The same memory in another place.
    fn moved(&self, subject: Subject) -> Self {
        Self { subject, ..self.clone() }
    }

    /// Looks for the subject around the last place: where it is now, and the score.
    fn find(&self, frame: &Frame, scene: &Scene) -> (Subject, f32) {
        self.find_among(frame, scene, &SCALES)
    }

    /// The same, trying only these sizes.
    fn find_among(&self, frame: &Frame, scene: &Scene, scales: &[f32]) -> (Subject, f32) {
        let mut best = Answer { score: f32::NEG_INFINITY, right: 0.0, down: 0.0 };
        let mut scale = 1.0;
        // a single size is one of many places, already shared out among the threads
        let split = if scales.len() == 1 { 1 } else { THREADS };
        let answers: Vec<Answer> = thread::scope(|threads| {
            let others: Vec<_> = scales[1..].iter().map(|&s| threads.spawn(move || self.answer(&self.look(frame, scene, s, split)))).collect();
            let first = self.answer(&self.look(frame, scene, scales[0], split));
            std::iter::once(first).chain(others.into_iter().map(|t| t.join().expect("follow"))).collect()
        });
        for (&s, mut answer) in scales.iter().zip(answers) {
            if s != 1.0 {
                answer.score *= SCALE_COST;
            }
            if answer.score > best.score {
                (best, scale) = (answer, s);
            }
        }
        let old = self.subject;
        let cell = old.size() * AROUND * scale / N as f32;
        let (yaw, pitch) = angles(turn(old.yaw, old.pitch) * offset(best.right * cell, -best.down * cell));
        let side = |v: f32| Subject::side(v * scale);
        (Subject { yaw, pitch, width: side(old.width), height: side(old.height) }, best.score)
    }

    /// What there is around the subject, at `scale` times its size.
    fn look(&self, frame: &Frame, scene: &Scene, scale: f32, threads: usize) -> Vec<Map> {
        let s = self.subject;
        features(&scene.crop(frame, (s.yaw, s.pitch), s.size() * AROUND * scale, N * CELL, threads))
    }

    /// The filter that gives the wanted answer on this frame alone.
    fn lesson(&self, frame: &Frame, scene: &Scene, wanted: &Map) -> (Vec<Map>, Vec<f32>) {
        let seen = self.look(frame, scene, 1.0, THREADS);
        let filter = seen.iter().map(|m| m.iter().zip(wanted).map(|(z, g)| mul(*g, (z.0, -z.1))).collect()).collect();
        let energy = (0..N * N).map(|i| seen.iter().map(|m| m[i].0.powi(2) + m[i].1.powi(2)).sum()).collect();
        (filter, energy)
    }

    fn learn(&mut self, frame: &Frame, scene: &Scene, wanted: &Map) {
        let (filter, energy) = self.lesson(frame, scene, wanted);
        for (old, new) in self.filter.iter_mut().flatten().zip(filter.into_iter().flatten()) {
            old.0 += LEARNING * (new.0 - old.0);
            old.1 += LEARNING * (new.1 - old.1);
        }
        for (old, new) in self.energy.iter_mut().zip(energy) {
            *old += LEARNING * (new - *old);
        }
    }

    /// Compares what is seen with what was learned, in all positions at once.
    fn answer(&self, seen: &[Map]) -> Answer {
        let sum: Map = (0..N * N)
            .map(|i| {
                let total = seen.iter().zip(&self.filter).fold((0.0, 0.0), |t: Complex, (z, f)| {
                    let p = mul(z[i], f[i]);
                    (t.0 + p.0, t.1 + p.1)
                });
                let energy = self.energy[i] + 1.0;
                (total.0 / energy, total.1 / energy)
            })
            .collect();
        let answer: Vec<f32> = fourier(&sum, 1.0).iter().map(|c| c.0 / (N * N) as f32).collect();
        let mut top = 0;
        for (i, v) in answer.iter().enumerate() {
            if *v >= answer[top] {
                top = i;
            }
        }
        let (x, y) = (top % N, top / N);
        let at = |x: usize, y: usize| answer[y % N * N + x % N];
        let peak = answer[top];
        Answer {
            score: peak,
            right: x as f32 + between(at(x + N - 1, y), peak, at(x + 1, y)) - N as f32 / 2.0,
            down: y as f32 + between(at(x, y + N - 1), peak, at(x, y + 1)) - N as f32 / 2.0,
        }
    }
}

/// The best position, in cells from the middle.
struct Answer {
    score: f32,
    right: f32,
    down: f32,
}

/// Where the top of the parabola through a peak and its neighbours is, in cells from the peak.
fn between(before: f32, peak: f32, after: f32) -> f32 {
    let bend = before - 2.0 * peak + after;
    if bend.abs() < 1e-6 { 0.0 } else { (0.5 * (before - after) / bend).clamp(-0.5, 0.5) }
}

/// Fourier transform (`sign` −1), or its inverse (+1, not divided by N²).
fn fourier(map: &Map, sign: f32) -> Map {
    let turns: Vec<Complex> = (0..N)
        .map(|k| {
            let (s, c) = (sign * TAU * k as f32 / N as f32).sin_cos();
            (c, s)
        })
        .collect();
    // along the rows, exchanging rows and columns: done twice it covers both directions
    let pass = |map: &Map| -> Map {
        let mut out = vec![(0.0, 0.0); N * N];
        for y in 0..N {
            for k in 0..N {
                let mut total = (0.0, 0.0);
                for x in 0..N {
                    let p = mul(map[y * N + x], turns[k * x % N]);
                    total.0 += p.0;
                    total.1 += p.1;
                }
                out[k * N + y] = total;
            }
        }
        out
    };
    pass(&pass(map))
}

/// The channels of a picture (N · CELL pixels per side), transformed.
fn features(picture: &[Rgb]) -> Vec<Map> {
    let side = N * CELL;
    let grey: Vec<f32> = picture.iter().map(|p| (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]) / 255.0).collect();
    let at = |x: usize, y: usize| grey[y.min(side - 1) * side + x.min(side - 1)];
    let mut cells = vec![vec![0.0f32; N * N]; CHANNELS];
    for y in 0..side {
        for x in 0..side {
            let cell = y / CELL * N + x / CELL;
            let dx = at(x + 1, y) - at(x.saturating_sub(1), y);
            let dy = at(x, y + 1) - at(x, y.saturating_sub(1));
            // direction without sign, split between the two nearest ones
            let direction = (dy.atan2(dx) / PI).rem_euclid(1.0) * EDGES as f32;
            let (i, part) = (direction as usize % EDGES, direction.fract());
            let strength = dx.hypot(dy);
            cells[i][cell] += strength * (1.0 - part);
            cells[(i + 1) % EDGES][cell] += strength * part;
            let [r, g, b] = picture[y * side + x];
            cells[EDGES][cell] += grey[y * side + x] / 16.0;
            cells[EDGES + 1][cell] += (r - g) / 255.0 / 16.0;
            cells[EDGES + 2][cell] += (0.5 * (r + g) - b) / 255.0 / 16.0;
        }
    }
    let around = edges_around(&cells);
    // fading to zero at the borders: the transform joins each one to the opposite one
    let fade = |i: usize| 0.5 * (1.0 - (TAU * (i as f32 + 0.5) / N as f32).cos());
    cells
        .iter()
        .enumerate()
        .map(|(k, m)| {
            let values: Vec<f32> = (0..N * N).map(|c| if k < EDGES { (m[c] / around[c]).min(0.8) } else { m[c] * 2.0 }).collect();
            let mean = values.iter().sum::<f32>() / values.len() as f32;
            fourier(&(0..N * N).map(|c| ((values[c] - mean) * fade(c % N) * fade(c / N), 0.0)).collect(), -1.0)
        })
        .collect()
}

/// How strong the edges are around each cell. Measured against it, light and shade matter less.
fn edges_around(cells: &[Vec<f32>]) -> Vec<f32> {
    let energy: Vec<f32> = (0..N * N).map(|c| cells[..EDGES].iter().map(|m| m[c].powi(2)).sum()).collect();
    let near = |v: usize| [v.saturating_sub(1), v, (v + 1).min(N - 1)];
    (0..N * N)
        .map(|c| {
            let mut total = 0.0;
            for y in near(c / N) {
                for x in near(c % N) {
                    total += energy[y * N + x];
                }
            }
            (total / 9.0 + 1e-3).sqrt()
        })
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::insta360::lenses::Lenses;
    use crate::insta360::stabilization::{Mode, Stabilizer};
    use crate::insta360::trailer::Trailer;
    use crate::media::video::{SteadyReader, init};
    use glam::Vec3;

    /// A frame of the two lenses (ideal geometry) where `paint` gives the brightness of each direction.
    fn frame(time: f64, paint: impl Fn(Vec3) -> f32 + Sync) -> (Frame, Scene) {
        let (width, height) = (640, 320);
        let lenses = Lenses::nominal(width as f32, height as f32);
        let brightness = |x: usize, y: usize| {
            let (px, py) = ((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
            // the lens on the right half is the front one; inverse of `Lenses::uv`
            let front = px >= 0.5;
            let lens = if front { &lenses.front } else { &lenses.back };
            let (right, up) = ((px - lens.center[0]) / lens.focal[0], -(py - lens.center[1]) / lens.focal[1]);
            let d = offset(right.to_degrees(), up.to_degrees());
            if front {
                return paint(d);
            }
            let d = lenses.back_rotation.transpose() * d;
            paint(Vec3::new(-d.x, d.y, -d.z))
        };
        let mut y = vec![0u8; width * height];
        std::thread::scope(|scope| {
            for (n, rows) in y.chunks_mut(40 * width).enumerate() {
                let brightness = &brightness;
                scope.spawn(move || {
                    for (i, p) in rows.iter_mut().enumerate() {
                        *p = brightness(i % width, n * 40 + i / width).clamp(0.0, 255.0) as u8;
                    }
                });
            }
        });
        let chroma = vec![128; width / 2 * height / 2];
        let frame = Frame { width, height, y, u: chroma.clone(), v: chroma, time, full_range: true, bt709: false };
        (frame, Scene { lenses, stabilizer: None, mode: Mode::Off, rolling_shutter: false })
    }

    /// A chequered patch goes round from the front lens to the back one, across ±90° and ±180°.
    #[test]
    fn follows_a_patch_all_around() {
        let paint = |yaw: f32| {
            let to_patch = turn(yaw, 5.0).transpose();
            move |d: Vec3| {
                let (x, y) = angles(to_patch * d);
                let background = 90.0 + 25.0 * (d.x * 9.0).sin() * (d.y * 7.0).cos() + 20.0 * (d.z * 8.0).sin();
                let square = ((x / 4.0).floor() + (y / 4.0).floor()).rem_euclid(2.0);
                if x.abs() < 8.0 && y.abs() < 8.0 { 30.0 + 200.0 * square } else { background }
            }
        };
        let (first, scene) = frame(0.0, paint(60.0));
        let mut tracker = Tracker::new(&first, &scene, Subject { yaw: 60.0, pitch: 5.0, width: 16.0, height: 16.0 });
        for i in 1..=70 {
            let yaw = 60.0 + 2.0 * i as f32;
            let (f, scene) = frame(f64::from(i) / 30.0, paint(yaw));
            let found = tracker.step(&f, &scene);
            let away = (turn(found.subject.yaw, found.subject.pitch) * Vec3::Z).angle_between(turn(yaw, 5.0) * Vec3::Z).to_degrees();
            assert!(away < 1.5, "{away:.2}° away at {yaw}°, score {:.2}", found.score);
        }
    }

    /// Something else passes in front of the subject: the box must not go away with it.
    #[test]
    fn waits_behind_what_passes() {
        let chequers = |x: f32, y: f32, side: f32| 30.0 + 200.0 * ((x / side).floor() + (y / side).floor()).rem_euclid(2.0);
        let paint = |passing: f32| {
            move |d: Vec3| {
                let (x, y) = angles(d);
                if (x - passing).abs() < 12.0 && y.abs() < 20.0 {
                    40.0 + 120.0 * ((x - passing + y) / 3.0).floor().rem_euclid(2.0)
                } else if x.abs() < 8.0 && y.abs() < 8.0 {
                    chequers(x, y, 4.0)
                } else {
                    90.0 + 25.0 * (d.x * 9.0).sin() * (d.y * 7.0).cos()
                }
            }
        };
        let (first, scene) = frame(0.0, paint(-60.0));
        let mut tracker = Tracker::new(&first, &scene, Subject { yaw: 0.0, pitch: 0.0, width: 16.0, height: 16.0 });
        let mut covered = None;
        let mut last = tracker.now.subject;
        for i in 1..=30 {
            let (f, scene) = frame(f64::from(i) / 30.0, paint(-60.0 + 4.0 * i as f32));
            let found = tracker.step(&f, &scene);
            covered = covered.or(found.covered_since);
            last = found.subject;
        }
        assert!(covered.is_some(), "never found again");
        assert!(last.yaw.abs() < 1.5 && last.pitch.abs() < 1.5, "ended at {last:?}");
    }

    /// Hidden for longer than the short wait, by something that takes the box away, the subject comes
    /// out a little farther: the box must go back to it.
    #[test]
    fn goes_back_after_a_long_time() {
        let chequers = |x: f32, y: f32, side: f32| 30.0 + 200.0 * ((x / side).floor() + (y / side).floor()).rem_euclid(2.0);
        // it hides the subject from 0.5 s, stays there until 2 s and then goes away
        let passing = |time: f32| if time < 0.5 { -60.0 } else { 25.0 * (time - 2.0).max(0.0) };
        let subject = |time: f32| -5.0 * (time - 0.5).clamp(0.0, 1.5);
        let paint = |time: f32| {
            move |d: Vec3| {
                let (x, y) = angles(d);
                let (from_passing, from_subject) = (x - passing(time), x - subject(time));
                if from_passing.abs() < 17.0 && y.abs() < 17.0 {
                    40.0 + 120.0 * ((from_passing + y) / 3.0).floor().rem_euclid(2.0)
                } else if from_subject.abs() < 8.0 && y.abs() < 8.0 {
                    chequers(from_subject, y, 4.0)
                } else {
                    90.0 + 25.0 * (d.x * 9.0).sin() * (d.y * 7.0).cos()
                }
            }
        };
        let (first, scene) = frame(0.0, paint(0.0));
        let mut tracker = Tracker::new(&first, &scene, Subject { yaw: 0.0, pitch: 0.0, width: 16.0, height: 16.0 });
        let mut back = None;
        for i in 1..=135 {
            let time = i as f32 / 30.0;
            let (f, scene) = frame(f64::from(i) / 30.0, paint(time));
            let found = tracker.step(&f, &scene);
            if found.covered_since.is_some() {
                back = Some((time, found.covered_since));
            }
        }
        let last = tracker.now.subject;
        println!("back {back:?}, ended at {last:?}");
        assert!((last.yaw - subject(9.0)).abs() < 2.0 && last.pitch.abs() < 2.0, "ended at {last:?}, back {back:?}");
    }

    /// The box grows with who comes closer, but not as much as something that passes by.
    #[test]
    fn grows_only_so_much() {
        // a chequered patch that gets `times` larger in 5 seconds: the size of the box, from 1
        let grown = |times: f32| {
            let paint = |scale: f32| {
                move |d: Vec3| {
                    let (x, y) = angles(d);
                    let (u, v) = (x / scale, y / scale);
                    if u.abs() < 4.0 && v.abs() < 4.0 {
                        30.0 + 200.0 * ((u / 2.0).floor() + (v / 2.0).floor()).rem_euclid(2.0)
                    } else {
                        90.0 + 25.0 * (d.x * 9.0).sin() * (d.y * 7.0).cos()
                    }
                }
            };
            let (first, scene) = frame(0.0, paint(1.0));
            let mut tracker = Tracker::new(&first, &scene, Subject { yaw: 0.0, pitch: 0.0, width: 8.0, height: 8.0 });
            let mut last = 0.0;
            for i in 1..=60 {
                let time = f64::from(i) / 12.0;
                let (f, scene) = frame(time, paint(times.powf(time as f32 / 5.0)));
                last = tracker.step(&f, &scene).subject.size() / 8.0;
            }
            last
        };
        let (closer, passing) = (grown(2.2), grown(4.5));
        println!("{closer:.2} and {passing:.2} times");
        assert!((1.7..2.6).contains(&closer), "{closer:.2} times instead of 2.2");
        assert!((2.5..3.2).contains(&passing), "{passing:.2} times");
    }

    /// The path on a real video must be the one of a reference file (time,yaw,pitch,w,h,score,…).
    /// With GYREX_OUT it is also written there, in the same form.
    /// `GYREX_VIDEO=… GYREX_PATH=….csv GYREX_SUBJECT="from yaw pitch w h" cargo test --release same_path -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn same_path() {
        init().unwrap();
        crate::media::hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
        let video = std::path::PathBuf::from(variable("GYREX_VIDEO"));
        let numbers = |line: &str, by: char| -> Vec<f64> { line.split(by).map(|v| v.parse().unwrap()).collect() };
        let start = numbers(&variable("GYREX_SUBJECT"), ' ');
        let subject = Subject { yaw: start[1] as f32, pitch: start[2] as f32, width: start[3] as f32, height: start[4] as f32 };
        let expected: Vec<Vec<f64>> = std::fs::read_to_string(variable("GYREX_PATH")).unwrap().lines().skip(1).map(|l| numbers(l, ',')).collect();

        let trailer = Trailer::read(&video).unwrap();
        // GYREX_FULL: frames as large as those of the reference
        let detail = if std::env::var("GYREX_FULL").is_ok() { f32::INFINITY } else { subject.detail() };
        let mut reader = SteadyReader::open_beside_the_player(&video, start[0], detail).unwrap();
        let mut following: Option<(Scene, Tracker)> = None;
        let mut path = String::from("time,yaw,pitch,w,h,score,alike\n");
        let (mut worst_angle, mut worst_size, mut worst_score, mut count) = (0.0f64, 0.0f64, 0.0f64, 0);
        let mut skipped = 0;
        let (mut searching, mut searched, began) = (std::time::Duration::ZERO, 0, std::time::Instant::now());
        while count < expected.len()
            && let Some(f) = reader.next_blocking().unwrap()
        {
            if f.time < start[0] - 0.005 {
                continue;
            }
            let (scene, tracker) = following.get_or_insert_with(|| {
                let scene = Scene {
                    lenses: Lenses::from_trailer(trailer.as_ref(), f.width as f32, f.height as f32),
                    stabilizer: trailer.as_ref().and_then(Stabilizer::from_trailer),
                    mode: Mode::Horizon,
                    rolling_shutter: true,
                };
                let tracker = Tracker::new(&f, &scene, subject);
                (scene, tracker)
            });
            let from = std::time::Instant::now();
            let found = tracker.step(&f, scene);
            (searching, searched) = (searching + from.elapsed(), searched + 1);
            // of a fast video only some frames are searched
            while expected.get(count).is_some_and(|e| e[0] < f.time - 0.001) {
                (count, skipped) = (count + 1, skipped + 1);
            }
            let Some(e) = expected.get(count) else { break };
            assert!((e[0] - f.time).abs() < 0.001, "frame {count}: {} instead of {}", f.time, e[0]);
            let s = found.subject;
            if let Some(since) = found.covered_since {
                println!("covered from {since:.2}, found again at {:.2}", f.time);
            }
            path += &format!("{:.3},{:.2},{:.2},{:.2},{:.2},{:.3},{:.2}\n", f.time, s.yaw, s.pitch, s.width, s.height, found.score.max(0.2), found.score);
            worst_angle = worst_angle.max((f64::from(s.yaw) - e[1]).abs()).max((f64::from(s.pitch) - e[2]).abs());
            worst_size = worst_size.max((f64::from(s.width) - e[3]).abs()).max((f64::from(s.height) - e[4]).abs());
            // the reference does not write scores under 0.2 in that column, but in the last one
            worst_score = worst_score.max((f64::from(found.score) - e[5]).abs().min((f64::from(found.score) - e[6]).abs()));
            count += 1;
        }
        if let Ok(out) = std::env::var("GYREX_OUT") {
            std::fs::write(out, path).unwrap();
        }
        println!("{searched} frames searched: {:.0} ms each, {:.0} ms with decoding", searching.as_secs_f64() * 1e3 / f64::from(searched), began.elapsed().as_secs_f64() * 1e3 / f64::from(searched));
        println!("{count} frames of {} ({skipped} not searched); largest differences: angle {worst_angle:.4}, size {worst_size:.4}, score {worst_score:.4}", expected.len());
        assert_eq!(count, expected.len());
        // the reference is rounded to 2 decimals (3 for the score)
        assert!(skipped > 0 || worst_angle <= 0.0051 && worst_size <= 0.0051 && worst_score <= 0.0051);
    }
}
