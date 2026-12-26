//! Whether a graphics card decodes a kind of images well: some fill them with stripes without
//! giving any error. The first image of the first video of that kind is decoded by the CPU too,
//! and the two must be the same: both formats, H.264 and HEVC, leave no freedom to the decoder.

use ffmpeg::codec::threading;
use ffmpeg::format::Pixel;
use ffmpeg_next as ffmpeg;

use super::convert::to_8_bits;

/// More different values than this, out of all of them = damaged. A driver may round when it
/// hands over the image; the card this was written for damages 4–5% of the pixels.
const TOLERATED: f64 = 0.001;

/// The first image of a stream as a graphics card decoded it, copied to memory, with what is needed
/// to decode it again.
pub(super) struct FirstImage {
    pub(super) packets: Vec<ffmpeg::Packet>,
    pub(super) parameters: ffmpeg::codec::Parameters,
    pub(super) image: ffmpeg::frame::Video,
}

impl FirstImage {
    /// Whether the CPU gets the same image. If it cannot tell, the card is trusted.
    pub(super) fn is_right(&self) -> bool {
        let share = self.decode().and_then(|cpu| different(&self.image, &cpu));
        share.is_none_or(|share| share <= TOLERATED)
    }

    /// The same image, decoded by the CPU.
    fn decode(&self) -> Option<ffmpeg::frame::Video> {
        let mut context = ffmpeg::codec::context::Context::from_parameters(self.parameters.clone()).ok()?;
        let mut config = threading::Config::kind(threading::Type::Slice);
        config.count = 0;
        context.set_threading(config);
        let mut decoder = context.decoder().video().ok()?;
        let mut image = ffmpeg::frame::Video::empty();
        for packet in &self.packets {
            decoder.send_packet(packet).ok()?;
            if decoder.receive_frame(&mut image).is_ok() {
                return Some(image);
            }
        }
        decoder.send_eof().ok()?;
        decoder.receive_frame(&mut image).ok()?;
        Some(image)
    }
}

/// How many values differ by more than one level out of 256, as a share of all of them. `card`
/// has interleaved chroma (NV12, P010), `cpu` separate; `None` for other formats.
fn different(card: &ffmpeg::frame::Video, cpu: &ffmpeg::frame::Video) -> Option<f64> {
    let bytes = match (card.format(), cpu.format()) {
        (Pixel::NV12, Pixel::YUV420P | Pixel::YUVJ420P) => 1,
        (Pixel::P010LE, Pixel::YUV420P10LE) => 2,
        _ => return None,
    };
    if (card.width(), card.height()) != (cpu.width(), cpu.height()) {
        return None;
    }
    let value = |v: &[u8], high: bool| if bytes == 1 { v[0] } else { to_8_bits(u16::from_le_bytes([v[0], v[1]]), high) };
    let (width, height) = (card.width() as usize, card.height() as usize);
    let (mut wrong, mut all) = (0usize, 0usize);
    // plane of the card, position in its pairs, plane of the CPU
    for (plane, place, other) in [(0, 0, 0), (1, 0, 1), (1, 1, 2)] {
        let (step, w, h) = if plane == 0 { (1, width, height) } else { (2, width / 2, height / 2) };
        for row in 0..h {
            let a = card.data(plane)[row * card.stride(plane)..][..w * step * bytes].chunks_exact(step * bytes);
            let b = cpu.data(other)[row * cpu.stride(other)..][..w * bytes].chunks_exact(bytes);
            wrong += a.zip(b).filter(|(a, b)| value(&a[place * bytes..], true).abs_diff(value(b, false)) > 1).count();
        }
        all += w * h;
    }
    Some(wrong as f64 / all as f64)
}

#[cfg(test)]
mod test {
    use super::*;

    /// A grey image; `value` in the units of the format.
    fn grey(format: Pixel, value: u16) -> ffmpeg::frame::Video {
        let mut f = ffmpeg::frame::Video::new(format, 64, 64);
        for plane in 0..f.planes() {
            for (i, b) in f.data_mut(plane).iter_mut().enumerate() {
                *b = if matches!(format, Pixel::P010LE | Pixel::YUV420P10LE) { value.to_le_bytes()[i % 2] } else { value as u8 };
            }
        }
        f
    }

    #[test]
    fn damaged_images_are_seen() {
        let same = |a: &_, b: &_| different(a, b).map(|share| share <= TOLERATED);
        for (card, cpu, shift) in [(Pixel::NV12, Pixel::YUVJ420P, 0), (Pixel::P010LE, Pixel::YUV420P10LE, 6)] {
            let mut image = grey(card, 100 << shift);
            assert_eq!(same(&image, &grey(cpu, 100)), Some(true));
            // rounding is allowed, a stripe is not, in luma or in chroma
            assert_eq!(same(&image, &grey(cpu, 101)), Some(true));
            for plane in [0, 1] {
                image = grey(card, 100 << shift);
                let stride = image.stride(plane);
                image.data_mut(plane)[4 * stride..5 * stride].fill(0);
                assert_eq!(same(&image, &grey(cpu, 100)), Some(false));
            }
        }
        assert_eq!(same(&grey(Pixel::NV12, 1), &grey(Pixel::YUV420P10LE, 1)), None);
    }
}
