//! Spherical Video V1 metadata: a `uuid` box with the GSpherical XML
//! added inside the video `trak` of an MP4, so that YouTube, VLC and the viewers show the
//! equirectangular video as a navigable 360 video.
//!
//! The `moov` box must be the last one in the file (ffmpeg's default, without faststart):
//! enlarging it then does not move the media data, and the offsets stay valid. Only `moov`
//! is read and rewritten, not the whole file.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::insta360::stabilization::Mode;
use crate::tr;

const SPHERICAL_UUID: [u8; 16] = [
    0xff, 0xcc, 0x82, 0x63, 0xf8, 0x55, 0x4a, 0x93, 0x88, 0x14, 0x58, 0x7a, 0x02, 0x52, 0x1f, 0xdd,
];

const SPHERICAL_XML: &str = concat!(
    r#"<?xml version="1.0"?>"#,
    r#"<rdf:SphericalVideo xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" "#,
    r#"xmlns:GSpherical="http://ns.google.com/videos/1.0/spherical/">"#,
    "<GSpherical:Spherical>true</GSpherical:Spherical>",
    "<GSpherical:Stitched>true</GSpherical:Stitched>",
    "<GSpherical:StitchingSoftware>Gyrex</GSpherical:StitchingSoftware>",
    "<GSpherical:ProjectionType>equirectangular</GSpherical:ProjectionType>",
    "</rdf:SphericalVideo>",
);

/// What tells the exports of Gyrex from the other files.
const MADE_BY_GYREX: &[u8] = b"<GSpherical:StitchingSoftware>Gyrex<";

/// Comment written in the 360 exports: the export of all the videos finds there how a file was made.
pub fn comment(stabilization: Mode) -> &'static str {
    match stabilization {
        Mode::Off => "Gyrex, stabilization: off",
        Mode::Horizon => "Gyrex, stabilization: horizon",
        Mode::Locked => "Gyrex, stabilization: locked",
    }
}

/// A box: type, start and size (header included), header size.
#[derive(Clone, Copy, Debug)]
struct Box4 {
    kind: [u8; 4],
    pos: usize,
    size: usize,
    header: usize,
}

/// The boxes between `start` and `end` of `data`.
fn boxes(data: &[u8], start: usize, end: usize) -> Result<Vec<Box4>, String> {
    let mut out = Vec::new();
    let mut pos = start;
    while pos + 8 <= end {
        let size32 = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
        let (size, header) = match size32 {
            0 => (end - pos, 8),
            1 if pos + 16 <= end => (u64::from_be_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize, 16),
            _ => (size32, 8),
        };
        if size < header || pos + size > end {
            return Err(tr!("error-mp4-structure"));
        }
        out.push(Box4 { kind, pos, size, header });
        pos += size;
    }
    Ok(out)
}

/// Type of track (`vide`, `soun`…) from trak/mdia/hdlr.
fn handler(data: &[u8], trak: Box4) -> Result<Option<[u8; 4]>, String> {
    for mdia in boxes(data, trak.pos + trak.header, trak.pos + trak.size)? {
        if &mdia.kind == b"mdia" {
            for hdlr in boxes(data, mdia.pos + mdia.header, mdia.pos + mdia.size)? {
                // hdlr: header, version/flags (4), pre_defined (4), handler type (4)
                let at = hdlr.pos + hdlr.header + 8;
                if &hdlr.kind == b"hdlr" && at + 4 <= hdlr.pos + hdlr.size {
                    return Ok(Some(data[at..at + 4].try_into().unwrap()));
                }
            }
        }
    }
    Ok(None)
}

/// Adds 360 metadata to `moov` (the box bytes); `false` if already there.
fn add_to_moov(moov: &mut Vec<u8>) -> Result<bool, String> {
    let top = boxes(moov, 0, moov.len())?;
    let m = *top.first().filter(|b| &b.kind == b"moov").ok_or_else(|| tr!("error-mp4-no-moov"))?;
    for trak in boxes(moov, m.header, m.size)? {
        if &trak.kind != b"trak" || handler(moov, trak)? != Some(*b"vide") {
            continue;
        }
        let inside = boxes(moov, trak.pos + trak.header, trak.pos + trak.size)?;
        if inside.iter().any(|b| &b.kind == b"uuid" && moov[b.pos + b.header..].starts_with(&SPHERICAL_UUID)) {
            return Ok(false);
        }
        let mut entry = Vec::new();
        entry.extend_from_slice(&((8 + 16 + SPHERICAL_XML.len()) as u32).to_be_bytes());
        entry.extend_from_slice(b"uuid");
        entry.extend_from_slice(&SPHERICAL_UUID);
        entry.extend_from_slice(SPHERICAL_XML.as_bytes());
        let at = trak.pos + trak.size;
        moov.splice(at..at, entry.iter().copied());
        // the sizes of trak and moov grow by the new box
        for b in [trak, m] {
            if b.header == 16 {
                let old = u64::from_be_bytes(moov[b.pos + 8..b.pos + 16].try_into().unwrap());
                moov[b.pos + 8..b.pos + 16].copy_from_slice(&(old + entry.len() as u64).to_be_bytes());
            } else {
                let old = u32::from_be_bytes(moov[b.pos..b.pos + 4].try_into().unwrap());
                let new = u32::try_from(old as u64 + entry.len() as u64).map_err(|_| tr!("error-mp4-box-too-large"))?;
                moov[b.pos..b.pos + 4].copy_from_slice(&new.to_be_bytes());
            }
        }
        return Ok(true);
    }
    Err(tr!("error-mp4-no-video-track"))
}

/// Reads the `moov` box, which must be the last one, and where it starts. Of the others only the headers
/// are read.
fn read_moov(file: &mut File) -> io::Result<(u64, Vec<u8>)> {
    let broken = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
    let len = file.metadata()?.len();
    let mut pos = 0u64;
    let mut last = None;
    while pos + 8 <= len {
        let mut header = [0u8; 16];
        file.seek(SeekFrom::Start(pos))?;
        let n = (len - pos).min(16) as usize;
        file.read_exact(&mut header[..n])?;
        let size = match u32::from_be_bytes(header[..4].try_into().unwrap()) {
            0 => len - pos,
            1 => u64::from_be_bytes(header[8..16].try_into().unwrap()),
            s => s as u64,
        };
        if size < 8 || size > len - pos {
            return Err(broken(tr!("error-mp4-structure")));
        }
        last = Some((<[u8; 4]>::try_from(&header[4..8]).unwrap(), pos, size));
        pos += size;
    }
    let Some((kind, moov_pos, moov_size)) = last else { return Err(broken(tr!("error-mp4-empty"))) };
    if &kind != b"moov" || moov_pos + moov_size != len {
        return Err(broken(tr!("error-mp4-moov-not-last")));
    }

    let mut moov = vec![0u8; moov_size as usize];
    file.seek(SeekFrom::Start(moov_pos))?;
    file.read_exact(&mut moov)?;
    Ok((moov_pos, moov))
}

/// Whether the file at `path` is a 360 video exported by Gyrex, any version.
pub fn made_by_gyrex(path: &Path) -> io::Result<bool> {
    match read_moov(&mut File::open(path)?) {
        Ok((_, moov)) => Ok(moov.windows(MADE_BY_GYREX.len()).any(|w| w == MADE_BY_GYREX)),
        Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Marks the MP4 at `path` as an equirectangular 360 video.
pub fn inject(path: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| tr!("error-360-metadata", error = e.to_string());
    let mut file = OpenOptions::new().read(true).write(true).open(path).map_err(fail)?;
    let (moov_pos, mut moov) = read_moov(&mut file).map_err(fail)?;
    if add_to_moov(&mut moov).map_err(|e| tr!("error-360-metadata", error = e))? {
        file.seek(SeekFrom::Start(moov_pos)).map_err(fail)?;
        file.write_all(&moov).map_err(fail)?;
        file.sync_all().map_err(fail)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_box(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut b = ((8 + content.len()) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(content);
        b
    }

    fn trak(handler: &[u8; 4]) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(handler);
        hdlr.extend_from_slice(&[0u8; 12]);
        mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"hdlr", &hdlr)))
    }

    /// A minimal MP4: ftyp, mdat, moov with an audio and a video track.
    fn sample() -> Vec<u8> {
        let mut f = mp4_box(b"ftyp", b"isom");
        f.extend(mp4_box(b"mdat", &[7u8; 100]));
        let mut tracks = trak(b"soun");
        tracks.extend(trak(b"vide"));
        f.extend(mp4_box(b"moov", &tracks));
        f
    }

    #[test]
    fn inject_into_video_track() {
        let dir = std::env::temp_dir().join(format!("gyrex-spherical-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mp4");
        let original = sample();
        std::fs::write(&path, &original).unwrap();
        assert!(!made_by_gyrex(&path).unwrap());
        inject(&path).unwrap();
        assert!(made_by_gyrex(&path).unwrap());
        let data = std::fs::read(&path).unwrap();
        // everything before moov untouched
        let moov_at = 12 + 108; // ftyp + mdat
        assert_eq!(&data[..moov_at], &original[..moov_at]);
        // the boxes still cover the file exactly, moov and the video trak got the uuid
        let top = boxes(&data, 0, data.len()).unwrap();
        assert_eq!(top.iter().map(|b| &b.kind).collect::<Vec<_>>(), [b"ftyp", b"mdat", b"moov"]);
        let moov = top[2];
        let traks = boxes(&data, moov.pos + 8, moov.pos + moov.size).unwrap();
        assert_eq!(traks.len(), 2);
        let video = boxes(&data, traks[1].pos + 8, traks[1].pos + traks[1].size).unwrap();
        assert!(video.iter().any(|b| &b.kind == b"uuid"));
        let audio = boxes(&data, traks[0].pos + 8, traks[0].pos + traks[0].size).unwrap();
        assert!(audio.iter().all(|b| &b.kind != b"uuid"));
        // a second time changes nothing
        inject(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn moov_not_last_is_refused() {
        let dir = std::env::temp_dir().join(format!("gyrex-spherical-b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.mp4");
        let mut f = mp4_box(b"ftyp", b"isom");
        f.extend(mp4_box(b"moov", &trak(b"vide")));
        f.extend(mp4_box(b"mdat", &[0u8; 10]));
        std::fs::write(&path, &f).unwrap();
        assert!(inject(&path).is_err());
        assert!(!made_by_gyrex(&path).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
