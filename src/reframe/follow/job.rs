//! Following a subject in the background, while the player shows the result just behind.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};

use super::crop::Scene;
use super::SAME_FRAME;
use super::path::{SMOOTH_REACH, STEP, add, keyframes, smoothed, steady_size};
use super::tracker::{Found, Subject, Tracker};
use crate::insta360::lenses::Lenses;
use crate::insta360::stabilization::{Mode, Stabilizer};
use crate::insta360::trailer::Trailer;
use crate::media::video::SteadyReader;
use crate::reframe::{Followed, Framing, Keyframes};

/// Once the player has caught up, how much more than strictly needed to find before it goes on
/// (seconds): one longer wait instead of many short ones.
const HEAD_START: f64 = 1.5;
/// Two frames searched one after the other are nearer than this, in seconds.
const NEXT_SEARCHED: f64 = 0.06;

/// What to follow, and where.
pub struct Request {
    pub video: PathBuf,
    /// The frame where the subject was chosen: the search goes from there to the end of the video.
    pub start: f64,
    pub subject: Subject,
    /// The view when it was chosen: its zoom and roll are kept.
    pub framing: Framing,
    pub mode: Mode,
    pub rolling_shutter: bool,
}

/// A subject being followed. Dropping it stops the search.
pub struct Following {
    found: Option<Receiver<Result<Found, String>>>,
    thread: Option<JoinHandle<()>>,
    /// Without what covered the subject for a moment.
    seen: Vec<Found>,
    /// Yaw and pitch of the view for the first of them: those that the next ones no longer change.
    path: Vec<(f32, f32)>,
    start: f64,
    /// The view when the subject was chosen; its zoom and roll are those of all the stretch.
    pub framing: Framing,
    /// The number of the stretch, and up to where it was written as keyframes.
    stretch: u32,
    written: Option<f64>,
}

impl Following {
    /// `stretch` is a new number (`Keyframes::new_stretch`); `wake` is called after each frame.
    pub fn start(request: Request, stretch: u32, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (start, framing) = (request.start, request.framing);
        let (send, found) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("follow".into())
            .spawn(move || {
                if let Err(e) = search(&request, &send, &wake) {
                    let _ = send.send(Err(e));
                }
                drop(send);
                wake();
            })
            .map_err(|e| format!("follow: {e}"))?;
        let mut following = Self::new(found, start, framing, stretch);
        following.thread = Some(thread);
        Ok(following)
    }

    fn new(found: Receiver<Result<Found, String>>, start: f64, framing: Framing, stretch: u32) -> Self {
        Self { found: Some(found), thread: None, seen: Vec::new(), path: Vec::new(), start, framing, stretch, written: None }
    }

    /// Takes what was found since the last time. The error, once, if the video cannot be read.
    pub fn update(&mut self) -> Result<(), String> {
        let result = self.receive();
        let settled = if self.found.is_none() { f64::MAX } else { self.reached().unwrap_or(0.0) - SMOOTH_REACH };
        while let Some(f) = self.seen.get(self.path.len()).filter(|f| f.time <= settled) {
            self.path.push(smoothed(&self.seen, f.time).unwrap_or((f.subject.yaw, f.subject.pitch)));
        }
        result
    }

    fn receive(&mut self) -> Result<(), String> {
        while let Some(found) = &self.found {
            match found.try_recv() {
                Ok(Ok(f)) => {
                    add(&mut self.seen, f);
                    if let Some(since) = f.covered_since {
                        // it was on something else: the path changes from there, even if already shown
                        let kept = self.seen.partition_point(|s| s.time < since - SMOOTH_REACH);
                        self.path.truncate(kept);
                    }
                }
                Ok(Err(e)) => {
                    self.found = None;
                    return Err(e);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.found = None,
            }
        }
        Ok(())
    }

    /// Whether the frame at `time` can be shown: what comes after it counts too, because the path
    /// is smoothed. `waiting`: the player is stopped there, and starts again with some margin.
    pub fn is_ready(&self, time: f64, waiting: bool) -> bool {
        let margin = if waiting { HEAD_START } else { 0.0 };
        self.found.is_none() || self.reached().is_some_and(|last| last >= time + SMOOTH_REACH + margin)
    }

    /// Time of the last frame searched.
    pub fn reached(&self) -> Option<f64> {
        self.seen.last().map(|f| f.time)
    }

    /// Whether `time` is at the end of the stretch: there is nothing more to search.
    pub fn is_over(&self, time: f64) -> bool {
        self.found.is_none() && self.reached().is_none_or(|last| time >= last - SAME_FRAME)
    }

    pub fn contains(&self, time: f64) -> bool {
        time >= self.start - SAME_FRAME
    }

    /// The view with the subject in the middle; `None` before the stretch or with nothing found yet.
    pub fn framing_at(&self, time: f64) -> Option<Framing> {
        if !self.contains(time) {
            return None;
        }
        let (yaw, pitch) = smoothed(&self.seen, time.min(self.reached()?))?;
        Some(Framing { yaw, pitch, ..self.framing })
    }

    /// The box to draw on the frame shown at `time`, without its trembling, and the score.
    pub fn box_at(&self, time: f64) -> Option<(Subject, f32)> {
        let (subject, score) = self.found_at(time)?;
        let (width, height) = steady_size(&self.seen, time).unwrap_or((subject.width, subject.height));
        Some((Subject { width, height, ..subject }, score))
    }

    /// Where the subject is in the frame shown at `time`, and the score. Between two frames searched it is
    /// on the way from one to the other: not all the frames of a fast video are searched, and those where
    /// something covered the subject are thrown away once it is found again (their score is 0).
    fn found_at(&self, time: f64) -> Option<(Subject, f32)> {
        let i = self.seen.partition_point(|f| f.time < time - SAME_FRAME);
        let after = self.seen.get(i)?;
        if after.time <= time + SAME_FRAME {
            return Some((after.subject, after.score));
        }
        let before = self.seen.get(i.checked_sub(1)?)?;
        let score = if after.time - before.time < NEXT_SEARCHED {
            after.score.min(before.score)
        } else if after.covered_since.is_some() {
            0.0
        } else {
            return None;
        };
        let part = ((time - before.time) / (after.time - before.time)) as f32;
        let (a, b) = (before.subject, after.subject);
        let turn = (b.yaw - a.yaw + 180.0).rem_euclid(360.0) - 180.0;
        let between = |a: f32, b: f32| a + (b - a) * part;
        let subject = Subject {
            pitch: between(a.pitch, b.pitch),
            width: between(a.width, b.width),
            height: between(a.height, b.height),
            ..a
        };
        Some((subject.turned(turn * part), score))
    }

    /// Writes the stretch as keyframes from its start to `until`, instead of what it had written before.
    pub fn write(&mut self, keyframes_of_video: &mut Keyframes, until: f64) {
        let path: Vec<(f64, Framing)> = self
            .seen
            .iter()
            .zip(&self.path)
            .take_while(|(f, _)| f.time <= until + SAME_FRAME)
            .map(|(f, &(yaw, pitch))| (f.time, Framing { yaw, pitch, ..self.framing }))
            .collect();
        let mut points = keyframes(&path);
        for i in 0..points.len() {
            let next = points.get(i + 1).map_or(points[i].time, |k| k.time);
            points[i].followed = Some(Followed { stretch: self.stretch, score: Some(self.lowest_score(points[i].time, next)) });
        }
        keyframes_of_video.write_stretch(self.stretch, points);
        self.written = Some(until);
    }

    /// Writes the stretch little by little, up to the last whole `STEP` before the frame shown at
    /// `time`. Whether something was added.
    pub fn trace(&mut self, keyframes_of_video: &mut Keyframes, time: f64) -> bool {
        let until = self.start + ((time + SAME_FRAME - self.start) / STEP).floor() * STEP;
        let more = until >= self.start && !self.path.is_empty() && self.written.is_none_or(|w| until > w + SAME_FRAME);
        if more {
            self.write(keyframes_of_video, until);
        }
        more
    }

    /// Up to where it has written.
    pub fn written(&self) -> f64 {
        self.written.unwrap_or(self.start)
    }

    /// The lowest score from a time to another.
    pub fn lowest_score(&self, from: f64, to: f64) -> f32 {
        let first = self.seen.partition_point(|f| f.time < from - SAME_FRAME);
        let between = self.seen[first..].iter().take_while(|f| f.time <= to + SAME_FRAME);
        between.map(|f| f.score).fold(1.0, f32::min)
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        // nobody listens any more: the thread ends at its next frame
        self.found = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Sends where the subject is in every frame, until the end or until nobody listens.
///
/// With the view locked, the search is done in the `Horizon` one all the same: the camera goes along with
/// the subject, and in a bend the place where it was last seen is still near it only in a view that turns
/// with the camera.
fn search(request: &Request, found: &Sender<Result<Found, String>>, wake: &impl Fn()) -> Result<(), String> {
    let trailer = read_trailer(&request.video);
    let mut reader = SteadyReader::open_beside_the_player(&request.video, request.start, request.subject.detail())?;
    let locked = request.mode == Mode::Locked;
    // to the view of the player (1.0) or from it (-1.0); the numbers do not change if it is the same view
    let turned = |scene: &Scene, subject: Subject, time, way: f32| match &scene.stabilizer {
        Some(s) if locked => subject.turned(way * s.horizon_to_locked(time)),
        _ => subject,
    };
    let mut following: Option<(Scene, Tracker)> = None;
    while let Some(frame) = reader.next_blocking()? {
        if frame.time < request.start - SAME_FRAME {
            continue;
        }
        let (scene, tracker) = following.get_or_insert_with(|| {
            let scene = Scene {
                lenses: Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32),
                stabilizer: trailer.as_ref().and_then(Stabilizer::from_trailer),
                mode: if locked { Mode::Horizon } else { request.mode },
                rolling_shutter: request.rolling_shutter,
            };
            let tracker = Tracker::new(&frame, &scene, turned(&scene, request.subject, frame.time, -1.0));
            (scene, tracker)
        });
        let mut place = tracker.step(&frame, scene);
        place.subject = turned(scene, place.subject, frame.time, 1.0);
        if found.send(Ok(place)).is_err() {
            break;
        }
        wake();
    }
    Ok(())
}

fn read_trailer(video: &Path) -> Option<Trailer> {
    Trailer::read(video).unwrap_or_else(|e| {
        eprintln!("trailer: {e}");
        None
    })
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::reframe::Keyframe;

    fn following(times: std::ops::Range<u32>, over: bool) -> (Option<Sender<Result<Found, String>>>, Following) {
        let (send, found) = mpsc::channel();
        for i in times {
            let subject = Subject { yaw: 10.0, pitch: 5.0, width: 4.0, height: 4.0 };
            send.send(Ok(Found { time: f64::from(i) / 30.0, subject, score: 0.5, covered_since: None })).unwrap();
        }
        let framing = Framing { yaw: 0.0, pitch: 0.0, roll: 1.0, fov: 40.0 };
        let mut f = Following::new(found, 1.0, framing, 7);
        let send = (!over).then_some(send);
        f.update().unwrap();
        (send, f)
    }

    #[test]
    fn the_player_stays_behind() {
        // found from 1 to 4 s, still searching
        let (_send, mut f) = following(30..121, false);
        assert!(f.is_ready(2.4, false) && !f.is_ready(2.6, false) && !f.is_ready(2.4, true) && f.is_ready(1.0, true));
        assert!(f.framing_at(0.9).is_none());
        let view = f.framing_at(2.0).unwrap();
        assert!((view.yaw - 10.0).abs() < 0.01 && (view.pitch - 5.0).abs() < 0.01 && (view.roll, view.fov) == (1.0, 40.0));
        assert!(f.found_at(2.0).is_some() && f.found_at(9.0).is_none() && !f.is_over(4.0));
        // written little by little, then ended by hand before: what was there comes back
        let by_hand = |time| Keyframe { time, framing: f.framing, curve: Default::default(), followed: None };
        let before = Keyframes::from_vec(vec![by_hand(0.5), by_hand(1.5), by_hand(2.2), by_hand(8.0)]);
        let mut all = before.clone();
        let times = |k: &Keyframes| k.iter().map(|k| (k.time * 10.0).round() / 10.0).collect::<Vec<_>>();
        assert!(f.trace(&mut all, 1.2) && !f.trace(&mut all, 1.4));
        assert_eq!(times(&all), [0.5, 1.0, 1.5, 2.2, 8.0]);
        f.write(&mut all, 2.4);
        assert_eq!(times(&all), [0.5, 1.0, 2.4, 8.0]);
        f.write(&mut all, 2.0);
        assert_eq!(times(&all), [0.5, 1.0, 2.0, 2.2, 8.0]);
        let made: Vec<Followed> = all.iter().filter_map(|k| k.followed).collect();
        assert_eq!((made, f.written()), (vec![Followed { stretch: 7, score: Some(0.5) }; 2], 2.0));
        all.remove_stretch(7);
        assert_eq!(all, before);
        // it was on something else for 2 s, part of them already in the path: those are taken away
        let (send, mut f) = following(30..151, false);
        let subject = Subject { yaw: 30.0, pitch: 5.0, width: 4.0, height: 4.0 };
        let back = |i: u32, covered_since| Ok(Found { time: f64::from(i) / 30.0, subject, score: 0.5, covered_since });
        let send = send.unwrap();
        send.send(back(151, Some(3.0))).unwrap();
        (152..200).for_each(|i| send.send(back(i, None)).unwrap());
        f.update().unwrap();
        // meanwhile the box goes from where it was to where it is found again
        let (on_the_way, score) = f.found_at(4.0).unwrap();
        assert!((on_the_way.yaw - 20.0).abs() < 0.1 && score == 0.0, "{on_the_way:?} {score}");
        assert!(f.box_at(4.0).is_some());
        assert!(f.path.len() <= f.seen.len() && (f.path.last().unwrap().0 - 30.0).abs() < 1.0);
        // between two frames searched, across the back
        let (send, found) = mpsc::channel();
        for (time, yaw) in [(1.0, 179.0), (1.04, -179.0), (1.2, 0.0)] {
            let subject = Subject { yaw, pitch: yaw / 100.0, width: 4.0, height: 4.0 };
            send.send(Ok(Found { time, subject, score: 0.5, covered_since: None })).unwrap();
        }
        let mut f = Following::new(found, 1.0, Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 40.0 }, 7);
        f.update().unwrap();
        let Subject { yaw, pitch, .. } = f.found_at(1.02).unwrap().0;
        assert!((yaw.abs() - 180.0).abs() < 0.01 && pitch.abs() < 0.01 && f.found_at(1.1).is_none());
        // nothing more to search: up to the last frame
        let (_, f) = following(30..121, true);
        assert!(f.is_ready(3.9, true) && !f.is_over(3.9) && f.is_over(4.0));
    }
}
