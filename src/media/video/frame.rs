//! A decoded frame, in memory or on the graphics card.

use std::borrow::Cow;
use std::sync::Arc;

use ffmpeg_next::format::Pixel;

use super::convert::to_8_bits;
use crate::media::hwdecode::CardImage;

/// An 8-bit YUV 4:2:0 frame: three planes with contiguous rows (no padding).
/// The conversion to RGB is done by the shader.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    /// Chroma planes, half as wide and high (rounded up).
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    /// Presentation time in seconds from the start of the video.
    pub time: f64,
    /// `true` if values go from 0 to 255 ("full" range, e.g. the X2's yuvj420p),
    /// `false` if from 16 to 235 ("TV" range).
    pub full_range: bool,
    /// `true` for the BT.709 colour matrix, `false` for BT.601 (the X2's one).
    pub bt709: bool,
}

impl Frame {
    pub fn chroma_width(&self) -> usize {
        self.width.div_ceil(2)
    }
    pub fn chroma_height(&self) -> usize {
        self.height.div_ceil(2)
    }
}

/// A frame that stays in the GPU's memory, where it was decoded.
pub struct CardPicture {
    /// One image with the two lenses side by side, or `[left, right]`.
    pub images: Vec<CardImage>,
    pub time: f64,
    pub full_range: bool,
    pub bt709: bool,
}

/// A frame for the screen.
#[derive(Clone)]
pub enum Picture {
    /// On the GPU: the usual way, for every camera.
    Card(Arc<CardPicture>),
    /// In memory: where the GPU cannot decode the video or share its images.
    Memory(Arc<Frame>),
}

impl Picture {
    pub fn size(&self) -> [usize; 2] {
        match self {
            Self::Card(p) => [p.images.iter().map(CardImage::width).sum(), p.images[0].height()],
            Self::Memory(f) => [f.width, f.height],
        }
    }

    pub fn time(&self) -> f64 {
        match self {
            Self::Card(p) => p.time,
            Self::Memory(f) => f.time,
        }
    }

    /// The luma plane, to measure on the CPU (from the GPU it is a slow copy).
    pub fn luma(&self) -> Result<Cow<'_, [u8]>, String> {
        let p = match self {
            Self::Memory(f) => return Ok(Cow::Borrowed(&f.y)),
            Self::Card(p) => p,
        };
        let copies = p.images.iter().map(CardImage::download).collect::<Result<Vec<_>, _>>()?;
        let [width, height] = self.size();
        let mut y = Vec::with_capacity(width * height);
        for row in 0..height {
            for c in &copies {
                let (start, width) = (row * c.stride(0), c.width() as usize);
                if c.format() == Pixel::P010LE {
                    let values = c.data(0)[start..start + 2 * width].chunks_exact(2);
                    y.extend(values.map(|v| to_8_bits(u16::from_le_bytes([v[0], v[1]]), true)));
                } else {
                    y.extend_from_slice(&c.data(0)[start..start + width]);
                }
            }
        }
        Ok(Cow::Owned(y))
    }
}

/// Puts two frames side by side (`left` then `right`); the time and colour flags are the right one's.
/// `None` if the heights differ.
pub(super) fn compose(left: Frame, right: Frame) -> Option<Frame> {
    if left.height != right.height || !left.width.is_multiple_of(2) {
        return None;
    }
    let join = |l: &[u8], lw: usize, r: &[u8], rw: usize, rows: usize| {
        let mut out = Vec::with_capacity((lw + rw) * rows);
        for y in 0..rows {
            out.extend_from_slice(&l[y * lw..(y + 1) * lw]);
            out.extend_from_slice(&r[y * rw..(y + 1) * rw]);
        }
        out
    };
    let (lw, rw, h) = (left.width, right.width, left.height);
    let (lcw, rcw, ch) = (left.chroma_width(), right.chroma_width(), left.chroma_height());
    Some(Frame {
        width: lw + rw,
        height: h,
        y: join(&left.y, lw, &right.y, rw, h),
        u: join(&left.u, lcw, &right.u, rcw, ch),
        v: join(&left.v, lcw, &right.v, rcw, ch),
        time: right.time,
        full_range: right.full_range,
        bt709: right.bt709,
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn compose_side_by_side() {
        let mk = |w: usize, val: u8| Frame {
            width: w,
            height: 2,
            y: vec![val; w * 2],
            u: vec![val; w.div_ceil(2)],
            v: vec![val; w.div_ceil(2)],
            time: 1.0,
            full_range: true,
            bt709: false,
        };
        let f = compose(mk(4, 1), mk(4, 2)).unwrap();
        assert_eq!((f.width, f.height), (8, 2));
        assert_eq!(&f.y[..8], &[1, 1, 1, 1, 2, 2, 2, 2]);
        assert_eq!(&f.u[..4], &[1, 1, 2, 2]);
    }
}
