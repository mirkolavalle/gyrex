//! How large the images can be to reach the screen in time. When they cannot stay on the graphics
//! card that draws, every frame is copied to memory: how long that takes depends on the computer
//! and on the video, so it is measured, once for each kind of images. If it takes too long, the card
//! makes them smaller before the copy, only as much as needed.

use std::sync::{Barrier, Mutex};
use std::time::Instant;

use ffmpeg_next as ffmpeg;

use super::convert::Converter;
use super::source::Source;
use crate::media::hwdecode::{DecodeOn, Images, Lighter};
use crate::media::stuck;
use crate::tr;

/// Part of the time of a frame that its copy may take: meanwhile the card also decodes the next ones.
const BUSY: f64 = 0.7;
/// Never smaller than this part of the height: beyond it some frames are skipped (see `pace`).
const SMALLEST: f64 = 0.5;
/// Copies measured, after a first one that also prepares what the others use.
const COPIES: u32 = 3;

/// Roughly what a lens sees from side to side of its image.
pub const LENS_DEGREES: f32 = 195.0;

/// Height of the images from which thumbnails are drawn, 160 pixels wide at most: the lighter the
/// better, for the card is busy with playback.
const THUMBNAILS: u32 = 512;

/// The heights found, until the app is closed: every jump opens the video again, and the images
/// must not change size each time.
static FOUND: Mutex<Vec<(DecodeOn, Images, Option<u32>)>> = Mutex::new(Vec::new());

/// Sets the height at which the images of all the `sources` of a video are copied in time.
pub(super) fn fit(sources: Vec<Source>) -> Result<Vec<Source>, String> {
    let (mut sources, height) = height(sources)?;
    for s in &mut sources {
        s.height = height;
    }
    Ok(sources)
}

/// The same for the work beside playback, which must not slow it down: very small for a
/// `thumbnail`; else smaller only if it is known already that these images are not copied in time.
pub(super) fn fit_beside_playback(sources: &mut [Source], thumbnail: bool) {
    let height = card_and_images(sources).and_then(|(card, images)| {
        if thumbnail { Some(THUMBNAILS).filter(|h| *h < images.height) } else { known(card, images).flatten() }
    });
    for s in sources {
        s.height = height;
    }
}

/// The same for a work that needs only `detail` pixels per degree.
pub(super) fn fit_for_detail(sources: &mut [Source], detail: f32) {
    let height = card_and_images(sources).and_then(|(_, images)| enough(images.height, detail));
    for s in sources {
        s.height = height;
    }
}

/// The card that decodes all the `sources`, and what.
fn card_and_images(sources: &[Source]) -> Option<(DecodeOn, Images)> {
    let first = sources.first()?;
    let card = first.card.filter(|c| sources.iter().all(|s| s.card == Some(*c)))?;
    Some((card, first.images))
}

/// The height already found, if any.
fn known(card: DecodeOn, images: Images) -> Option<Option<u32>> {
    let found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    found.iter().find(|(c, i, _)| (*c, *i) == (card, images)).map(|(_, _, height)| *height)
}

fn height(sources: Vec<Source>) -> Result<(Vec<Source>, Option<u32>), String> {
    let Some((card, images)) = card_and_images(&sources) else { return Ok((sources, None)) };
    if let Some(height) = known(card, images) {
        return Ok((sources, height));
    }
    let measure = move || {
        let mut sources = sources;
        copy_time(&mut sources).map(|seconds| (sources, seconds))
    };
    let (sources, seconds) = stuck::within_limit(card, measure).ok_or_else(|| tr!("error-no-frame-decoded"))??;
    let height = seconds.and_then(|s| fitting(images.height, s, sources[0].frame_period));
    // another thread may have measured the same meanwhile: one value for all
    if known(card, images).is_none() {
        FOUND.lock().unwrap_or_else(|e| e.into_inner()).push((card, images, height));
    }
    Ok((sources, known(card, images).unwrap_or(height)))
}

/// Seconds to copy one frame, with the lenses at the same time as in playback. `None` if the card
/// could not make the images smaller anyway.
fn copy_time(sources: &mut [Source]) -> Result<Option<f64>, String> {
    let mut images = Vec::new();
    for s in sources.iter_mut() {
        images.push((s.first_image(None)?, s.hint));
        s.back_to_start()?;
    }
    if !images.iter().all(|(image, _)| Lighter::can_resize(image)) {
        return Ok(None);
    }
    let ready = Barrier::new(images.len());
    let copy = |image: &ffmpeg::frame::Video, hint| {
        let mut converter = Converter::new(hint);
        let first = converter.convert(image, 0.0);
        ready.wait();
        let start = Instant::now();
        first?;
        for _ in 0..COPIES {
            converter.convert(image, 0.0)?;
        }
        Ok::<_, String>(start.elapsed().as_secs_f64() / f64::from(COPIES))
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = images.iter().map(|(image, hint)| scope.spawn(|| copy(image, *hint))).collect();
        let times = threads.into_iter().map(|t| t.join().unwrap_or_else(|_| Err("copy thread panicked".into())));
        times.reduce(|a, b| Ok(a?.max(b?))).transpose()
    })
}

/// Height at which an image that takes `seconds` to be copied takes `BUSY` of a frame's `period`;
/// `None` if it is in time already. The time goes with the number of pixels.
fn fitting(height: u32, seconds: f64, period: f64) -> Option<u32> {
    let side = (BUSY * period / seconds).sqrt();
    // a multiple of 64, as the drivers like
    (side < 1.0).then(|| ((f64::from(height) * side.max(SMALLEST)) as u32) & !63)
}

/// Height at which the image of a lens has `detail` pixels per degree; `None` if it is not smaller.
fn enough(height: u32, detail: f32) -> Option<u32> {
    let (height_now, needed) = (height as f32, detail * LENS_DEGREES);
    let needed = needed.clamp(height_now * SMALLEST as f32, height_now) as u32;
    Some(needed.next_multiple_of(64)).filter(|h| *h < height)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn as_much_as_needed() {
        // 3840 pixels have 19.7 per degree
        assert_eq!(enough(3840, 30.0), None);
        assert_eq!(enough(3840, f32::INFINITY), None);
        assert_eq!(enough(3840, 19.6), None);
        assert_eq!(enough(3840, 12.0), Some(2368));
        assert_eq!(enough(3840, 1.0), Some(1920));
    }

    #[test]
    fn smaller_only_if_late() {
        let thirty = 1.0 / 30.0;
        assert_eq!(fitting(4864, 0.020, thirty), None);
        // twice too slow: half the pixels
        let half = fitting(4864, 2.0 * BUSY * thirty, thirty).unwrap();
        assert!((3376..=3440).contains(&half) && half.is_multiple_of(64), "{half}");
        // the same copy is in time at 15 frames a second
        assert_eq!(fitting(4864, 2.0 * BUSY * thirty, 2.0 * thirty), None);
        // never less than half
        assert_eq!(fitting(4864, 1.0, thirty), Some(2432));
    }
}
