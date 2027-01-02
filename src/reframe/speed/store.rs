//! Saved per video in `~/.local/share/gyrex/speed/`, one JSON file named as the keyframes' one; no
//! changes = no file.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Rate, Speed, Speeds};
use crate::marks::Range;
use crate::reframe::{data_root, read_edit, write_edit};

#[derive(Serialize, Deserialize)]
struct Saved {
    changes: Vec<SavedChange>,
}

#[derive(Serialize, Deserialize)]
struct SavedChange {
    start: f64,
    end: f64,
    speed: Rate,
    /// Not in the files of before: those changes stay sharp.
    #[serde(default)]
    gradual: bool,
}

pub fn load(video: &Path, duration: f64) -> Speeds {
    data_root().map_or_else(|| Speeds::new(duration), |d| load_in(&d.join("speed"), video, duration))
}

pub fn save(video: &Path, speeds: &Speeds) -> Result<(), String> {
    save_in(&data_root().ok_or("unknown data folder")?.join("speed"), video, speeds)
}

fn load_in(folder: &Path, video: &Path, duration: f64) -> Speeds {
    let changes = read_edit::<Saved>(folder, video).map(|s| s.changes).unwrap_or_default();
    Speeds::from_parts(changes.into_iter().map(|c| (Range { start: c.start, end: c.end }, Speed { rate: c.speed, gradual: c.gradual })).collect(), duration)
}

fn save_in(folder: &Path, video: &Path, speeds: &Speeds) -> Result<(), String> {
    let changes = speeds.iter().map(|(r, s)| SavedChange { start: r.start, end: r.end, speed: s.rate, gradual: s.gradual }).collect();
    write_edit(folder, video, (!speeds.is_empty()).then_some(&Saved { changes }))
}

#[cfg(test)]
mod test {
    use super::super::Change;
    use super::*;
    use crate::marks::Change::*;
    use crate::reframe::file_in;

    #[test]
    fn saved_per_video() {
        let base = std::env::temp_dir().join(format!("gyrex-test-speed-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let video = base.join("VID_TEST_00_001.insv");
        std::fs::write(&video, [0u8; 100]).unwrap();
        let folder = base.join("speed");
        let load = || load_in(&folder, &video, 100.0);

        assert!(load().is_empty());
        let mut speeds = Speeds::new(100.0);
        for c in [Change::Place(MarkStart(12.5)), Change::Place(MarkEnd(40.25)), Change::Rate(0, Rate::ALL[0]), Change::Place(MarkStart(60.0)), Change::Gradual(0, false)] {
            speeds.apply(c);
            save_in(&folder, &video, &speeds).unwrap();
            assert_eq!(load(), speeds);
        }
        let path = file_in(&folder, &video).unwrap();
        // out of order, over one another, outside the video, empty: each keeps its own speed
        std::fs::write(&path, r#"{ "changes": [{ "start": 50, "end": 900, "speed": 8 }, { "start": 9, "end": 8, "speed": 16 }, { "start": -3, "end": 60, "speed": 0.5 }] }"#).unwrap();
        let found: Vec<_> = load().iter().map(|(r, s)| (r.start, r.end, s.rate.times(), s.gradual)).collect();
        assert_eq!(found, [(0.0, 60.0, 0.5, false), (60.0, 100.0, 8.0, false)]);
        // a broken file, or a speed that does not exist: ignored; no changes leave no file
        for text in ["{ not json", r#"{ "changes": [{ "start": 1, "end": 2, "speed": 0 }] }"#] {
            std::fs::write(&path, text).unwrap();
            assert!(load().is_empty());
        }
        for _ in 0..2 {
            save_in(&folder, &video, &Speeds::new(100.0)).unwrap();
            assert!(!path.exists());
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
