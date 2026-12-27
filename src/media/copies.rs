//! Copies of the same video in different folders. The name and the size say which files may be
//! one the copy of the other; pieces of their content say if they are.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

/// Pieces of a file that are compared, from its beginning to its end, and their size. The whole
/// file would take minutes on a camera; the data of the gyroscope, near the end, are never the
/// same in two recordings.
const PIECES: u64 = 16;
const PIECE: u64 = 256 * 1024;

/// What a video is to another with the same name and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Copy,
    Different,
    /// The other is no longer there: it cannot be compared.
    OtherGone,
}

/// Compares a video with another, both as their files with the sizes, in the same order.
pub fn compare(files: &[(PathBuf, u64)], other: &[(PathBuf, u64)]) -> Outcome {
    if other.iter().any(|(p, _)| !p.is_file()) {
        return Outcome::OtherGone;
    }
    let same = files.len() == other.len()
        && files.iter().zip(other).all(|((a, _), (b, _))| {
            same_content(a, b).unwrap_or_else(|e| {
                eprintln!("{} not compared with {}: {e}", a.display(), b.display());
                false
            })
        });
    if same { Outcome::Copy } else { Outcome::Different }
}

fn same_content(a: &PathBuf, b: &PathBuf) -> io::Result<bool> {
    let (a, b) = (File::open(a)?, File::open(b)?);
    let size = a.metadata()?.len();
    if b.metadata()?.len() != size {
        return Ok(false);
    }
    let (mut in_a, mut in_b) = (vec![0; PIECE as usize], vec![0; PIECE as usize]);
    for from in pieces(size) {
        let n = PIECE.min(size - from) as usize;
        a.read_exact_at(&mut in_a[..n], from)?;
        b.read_exact_at(&mut in_b[..n], from)?;
        if in_a[..n] != in_b[..n] {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Where the pieces start: a small file is read whole.
fn pieces(size: u64) -> impl Iterator<Item = u64> {
    let step = if size > PIECES * PIECE { (size - PIECE) / (PIECES - 1) } else { PIECE };
    // the last one ends with the file
    let last = size.saturating_sub(PIECE);
    (0..PIECES).map(move |i| if i == PIECES - 1 && size > PIECES * PIECE { last } else { i * step }).filter(move |from| *from < size)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn pieces_from_the_beginning_to_the_end() {
        assert_eq!(pieces(0).count(), 0);
        assert_eq!(pieces(5).collect::<Vec<_>>(), [0]);
        assert_eq!(pieces(PIECE + 1).collect::<Vec<_>>(), [0, PIECE]);
        assert_eq!(pieces(PIECES * PIECE).map(|p| p + PIECE).last(), Some(PIECES * PIECE));
        let size = 3_700_000_001;
        let all: Vec<u64> = pieces(size).collect();
        assert_eq!((all.len() as u64, all[0], all[15] + PIECE), (PIECES, 0, size));
        assert!(all.windows(2).all(|w| w[1] > w[0] + PIECE));
    }

    #[test]
    fn copies_and_others() {
        let folder = std::env::temp_dir().join(format!("gyrex-copies-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let size = (PIECES * PIECE) as usize * 2;
        let content: Vec<u8> = (0..size).map(|i| (i / 7) as u8).collect();
        let file = |name: &str, content: &[u8]| {
            let path = folder.join(name);
            std::fs::write(&path, content).unwrap();
            vec![(path, content.len() as u64)]
        };
        let a = file("a", &content);
        assert_eq!(compare(&file("b", &content), &a), Outcome::Copy);
        for changed in [0, size / 15 * 7, size - 1] {
            let mut other = content.clone();
            other[changed] ^= 1;
            assert_eq!(compare(&file("c", &other), &a), Outcome::Different, "{changed}");
        }
        assert_eq!(compare(&file("d", &content[1..]), &a), Outcome::Different);
        assert_eq!(compare(&a, &[(folder.join("gone"), size as u64)]), Outcome::OtherGone);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
