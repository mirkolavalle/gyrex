//! Thumbnails of the timeline, computed in the background.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::insta360::lenses::Lenses;
use crate::media::background::{FrameServer, Priority};
use crate::media::thumbnail;

/// Thumbnails are computed on a grid of this step (seconds), about one per X2 keyframe.
const GRID: f64 = 0.5;
/// Thumbnails computed at the start, evenly spread, so the whole video is covered at once.
const INITIAL: usize = 64;
/// How many of those come before the thumbnails of the library.
const FIRST: usize = 16;
/// Size of a thumbnail (16:9).
pub(super) const THUMB: [usize; 2] = [96, 54];

/// Grid key of second `t`.
pub(super) fn key(t: f64) -> i64 {
    (t / GRID).round() as i64
}

/// Thumbnails of one video, computed in the background on demand.
pub struct Filmstrip {
    images: BTreeMap<i64, egui::TextureHandle>,
    found: Receiver<(i64, egui::ColorImage)>,
    /// Keys the strip needs now (visible and missing), most urgent first.
    wanted: Arc<Mutex<Vec<i64>>>,
    stop: Arc<AtomicBool>,
    /// Thumbnail of the video for the library, from its first frame.
    cover: Receiver<egui::ColorImage>,
    /// The first thumbnails, those spread over the whole strip, are done.
    covered: Arc<AtomicBool>,
}

impl Filmstrip {
    /// Starts computing the thumbnails of the video of `frames` (`wake` is called for each one).
    pub fn start(frames: FrameServer, duration: f64, lenses: Lenses, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (sender, found) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let wanted: Arc<Mutex<Vec<i64>>> = Arc::default();
        let (stopped, asked) = (Arc::clone(&stop), Arc::clone(&wanted));
        let (cover_sender, cover) = mpsc::channel();
        let covered = Arc::new(AtomicBool::new(false));
        let first_done = Arc::clone(&covered);
        let last = key(duration).max(0);
        let initial: Vec<i64> = coarse_to_fine(INITIAL)
            .into_iter()
            .map(|i| key((i as f64 + 0.5) / INITIAL as f64 * duration))
            .collect();
        thread::Builder::new()
            .name("filmstrip".into())
            .spawn(move || {
                match frames.keyframe(Priority::Timeline, 0.0) {
                    Ok(Some(frame)) => {
                        let _ = cover_sender.send(thumbnail::from_frame(&frame, &lenses, [thumbnail::WIDTH, thumbnail::HEIGHT]));
                        wake();
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("thumbnail: {e}"),
                }
                let mut done = HashSet::new();
                while !stopped.load(Ordering::Relaxed) {
                    // first what the strip shows now, then the spread ones
                    let next = asked.lock().unwrap().iter().copied().find(|k| !done.contains(k));
                    let next = next.or_else(|| initial.iter().copied().find(|k| !done.contains(k)));
                    if (done.len() >= FIRST || next.is_none()) && !first_done.swap(true, Ordering::Relaxed) {
                        wake();
                    }
                    let Some(k) = next else {
                        thread::sleep(Duration::from_millis(40));
                        continue;
                    };
                    let t = (k.clamp(0, last) as f64 * GRID).min((duration - 0.05).max(0.0));
                    // what is on screen is covered first, coarsely: then others can go ahead
                    let priority = if done.len() < FIRST { Priority::Timeline } else { Priority::TimelineRest };
                    done.insert(k);
                    match frames.keyframe(priority, t) {
                        Ok(Some(frame)) => {
                            let image = thumbnail::from_frame(&frame, &lenses, THUMB);
                            if sender.send((k, image)).is_err() {
                                return;
                            }
                            wake();
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("filmstrip: {e}"),
                    }
                }
            })
            .map_err(|e| format!("could not start the filmstrip thread: {e}"))?;
        Ok(Self { images: BTreeMap::new(), found, wanted, stop, cover, covered })
    }

    /// Turns the thumbnails that arrived into textures.
    pub fn update(&mut self, ctx: &egui::Context) {
        while let Ok((k, image)) = self.found.try_recv() {
            let texture = ctx.load_texture(format!("frame {k}"), image, egui::TextureOptions::LINEAR);
            self.images.insert(k, texture);
        }
    }

    /// The thumbnail of the video for the library, once, when it is ready.
    pub fn take_cover(&self) -> Option<egui::ColorImage> {
        self.cover.try_recv().ok()
    }

    /// Whether the thumbnail of the video and the first ones of the strip are done.
    pub fn covered(&self) -> bool {
        self.covered.load(Ordering::Relaxed)
    }

    /// Tells the thread which thumbnails are needed now (replaces the previous request).
    pub(super) fn request(&self, keys: Vec<i64>) {
        *self.wanted.lock().unwrap() = keys;
    }

    pub(super) fn has(&self, k: i64) -> bool {
        self.images.contains_key(&k)
    }

    /// The thumbnail closest to second `t` among those ready.
    pub(super) fn nearest(&self, t: f64) -> Option<&egui::TextureHandle> {
        let k = key(t);
        let before = self.images.range(..=k).next_back();
        let after = self.images.range(k..).next();
        match (before, after) {
            (Some(b), Some(a)) => Some(if k - b.0 <= a.0 - k { b.1 } else { a.1 }),
            (b, a) => b.or(a).map(|(_, texture)| texture),
        }
    }
}

impl Drop for Filmstrip {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Indices from coarse to fine (0, 32, 16, 48, 8, …): the strip fills evenly from the start.
fn coarse_to_fine(n: usize) -> Vec<usize> {
    let mut order = Vec::with_capacity(n);
    let mut done = vec![false; n];
    let mut step = n.next_power_of_two();
    while step > 0 {
        for i in (0..n).step_by(step) {
            if !done[i] {
                done[i] = true;
                order.push(i);
            }
        }
        step /= 2;
    }
    order
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn coarse_to_fine_covers_all_once() {
        let order = coarse_to_fine(INITIAL);
        assert_eq!(order.len(), INITIAL);
        assert_eq!(&order[..4], &[0, 32, 16, 48]);
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, (0..INITIAL).collect::<Vec<_>>());
    }
}
