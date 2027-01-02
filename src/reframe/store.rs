//! Keyframes saved on disk, one JSON file per video, in `~/.local/share/gyrex/reframe/`
//! (or `$XDG_DATA_HOME/gyrex/reframe/`). The file name is built from the video file
//! name and size, so the same video copied elsewhere is recognised.
//! Angles are written in degrees. A missing file is an empty set; a broken one too (with a
//! message on stderr). Saving writes a temporary file and renames it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{Curve, Followed, Framing, Keyframe, Keyframes};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct FileData {
    version: u32,
    video: String,
    size: u64,
    keyframes: Vec<KeyframeData>,
    /// What the followed stretches had replaced, by the number of the stretch.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    replaced: BTreeMap<u32, Vec<KeyframeData>>,
}

#[derive(Serialize, Deserialize)]
struct KeyframeData {
    time: f64,
    yaw: f32,
    pitch: f32,
    roll: f32,
    fov: f32,
    #[serde(default)]
    curve: Curve,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    followed: Option<Followed>,
    /// The number of the ready-made move, apart from `followed`: who does not know it reads the
    /// keyframes as set by hand.
    #[serde(default, rename = "move", skip_serializing_if = "Option::is_none")]
    made_by: Option<u32>,
}

impl From<&Keyframe> for KeyframeData {
    fn from(k: &Keyframe) -> Self {
        let Framing { yaw, pitch, roll, fov } = k.framing;
        let (followed, made_by) = match k.followed {
            Some(Followed { stretch, score: None }) => (None, Some(stretch)),
            followed => (followed, None),
        };
        Self { time: k.time, yaw, pitch, roll, fov, curve: k.curve, followed, made_by }
    }
}

impl From<KeyframeData> for Keyframe {
    fn from(k: KeyframeData) -> Self {
        let framing = Framing { yaw: k.yaw, pitch: k.pitch, roll: k.roll, fov: k.fov };
        Self { time: k.time, framing, curve: k.curve, followed: k.followed.or(k.made_by.map(|stretch| Followed { stretch, score: None })) }
    }
}

/// The app's data folder (`$XDG_DATA_HOME/gyrex` if absolute, else `~/.local/share/gyrex`);
/// `None` if neither `XDG_DATA_HOME` nor `HOME` is set.
pub fn data_root() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
    Some(data.join("gyrex"))
}

/// Folder of the reframing files.
pub fn data_dir() -> Option<PathBuf> {
    Some(data_root()?.join("reframe"))
}

/// Name and size of a video, which identify its keyframes file.
fn identity(video: &Path) -> Result<(String, u64), String> {
    let name = video.file_name().ok_or("invalid video name")?.to_string_lossy().into_owned();
    let size = std::fs::metadata(video).map_err(|e| format!("could not read {}: {e}", video.display()))?.len();
    Ok((name, size))
}

/// File of the keyframes of a video inside `folder`: `NAME-SIZE.json`.
pub fn file_in(folder: &Path, video: &Path) -> Result<PathBuf, String> {
    let (name, size) = identity(video)?;
    Ok(folder.join(format!("{name}-{size}.json")))
}

/// The file `old` is now `new`, perhaps with another name: its keyframes, color adjustments,
/// marked ranges and speed changes follow it. What `new` already has is not touched.
pub fn follow_rename(old: &Path, new: &Path) {
    let Some(root) = data_root() else { return };
    for folder in ["reframe", "color", "range", "speed"] {
        if let Err(e) = follow_rename_in(&root.join(folder), old, new) {
            eprintln!("edits of {}: {e}", new.display());
        }
    }
}

fn follow_rename_in(folder: &Path, old: &Path, new: &Path) -> Result<(), String> {
    let old_name = old.file_name().ok_or("invalid video name")?.to_string_lossy();
    // the size does not change with the name: another video finds nothing
    let (_, size) = identity(new)?;
    let (from, to) = (folder.join(format!("{old_name}-{size}.json")), file_in(folder, new)?);
    if from == to || to.exists() || !from.is_file() {
        return Ok(());
    }
    std::fs::copy(&from, &to).map(|_| ()).map_err(|e| format!("could not write {}: {e}", to.display()))
}

/// Something else saved for a video, in a file of `folder` named as that of the keyframes; `None` if there
/// is nothing or it is not valid (with a message on stderr).
pub fn read_edit<T: DeserializeOwned>(folder: &Path, video: &Path) -> Option<T> {
    let path = file_in(folder, video).ok()?;
    let text = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&text).inspect_err(|e| eprintln!("{} not valid ({e}), ignored", path.display())).ok()
}

/// Writes what `read_edit` reads; `None` deletes the file.
pub fn write_edit<T: Serialize>(folder: &Path, video: &Path, edit: Option<&T>) -> Result<(), String> {
    let path = file_in(folder, video)?;
    let Some(edit) = edit else {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not delete {}: {e}", path.display())),
            _ => Ok(()),
        };
    };
    let text = serde_json::to_string_pretty(edit).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&temporary, text + "\n"))
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|e| format!("could not write {}: {e}", path.display()))
}

pub fn load(video: &Path) -> Keyframes {
    match data_dir() {
        Some(folder) => load_in(&folder, video),
        None => Keyframes::new(),
    }
}

pub fn save(video: &Path, keyframes: &Keyframes) -> Result<(), String> {
    let folder = data_dir().ok_or("unknown data folder")?;
    save_in(&folder, video, keyframes)
}

/// Like `load`, with the folder given (for tests).
pub fn load_in(folder: &Path, video: &Path) -> Keyframes {
    let Ok(path) = file_in(folder, video) else { return Keyframes::new() };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Keyframes::new(),
        Err(e) => {
            eprintln!("keyframes: could not read {}: {e}", path.display());
            return Keyframes::new();
        }
    };
    match serde_json::from_str::<FileData>(&text) {
        Ok(data) if data.version <= VERSION => {
            let read = |items: Vec<KeyframeData>| items.into_iter().map(Keyframe::from).collect::<Vec<_>>();
            Keyframes::from_vec(read(data.keyframes)).with_replaced(data.replaced.into_iter().map(|(s, items)| (s, read(items))))
        }
        Ok(data) => {
            eprintln!("keyframes: {} has version {} (not supported), ignored", path.display(), data.version);
            Keyframes::new()
        }
        Err(e) => {
            eprintln!("keyframes: {} not valid ({e}), ignored", path.display());
            Keyframes::new()
        }
    }
}

/// Like `save`, with the folder given. Empty keyframes: the file is deleted instead.
pub fn save_in(folder: &Path, video: &Path, keyframes: &Keyframes) -> Result<(), String> {
    let (name, size) = identity(video)?;
    let path = folder.join(format!("{name}-{size}.json"));
    if keyframes.is_empty() {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("could not delete {}: {e}", path.display())),
        };
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("could not create {}: {e}", folder.display()))?;
    let data = FileData {
        version: VERSION,
        video: name,
        size,
        keyframes: keyframes.iter().map(KeyframeData::from).collect(),
        replaced: keyframes.replaced().iter().map(|(s, items)| (*s, items.iter().map(KeyframeData::from).collect())).collect(),
    };
    let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text + "\n")
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|e| format!("could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn edits_follow_a_renamed_video() {
        let base = std::env::temp_dir().join(format!("gyrex-rename-test-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let (old, new, other) = (base.join("VID_a.insv"), base.join("trip.insv"), base.join("other.insv"));
        std::fs::write(&old, [0u8; 50]).unwrap();
        let folder = base.join("data");
        let mut k = Keyframes::new();
        k.set(1.5, Framing { yaw: 20.0, pitch: 0.0, roll: 0.0, fov: 90.0 });
        save_in(&folder, &old, &k).unwrap();
        std::fs::rename(&old, &new).unwrap();
        // a video of another size is another video
        std::fs::write(&other, [0u8; 60]).unwrap();
        follow_rename_in(&folder, &old, &other).unwrap();
        assert!(load_in(&folder, &other).is_empty());
        assert!(load_in(&folder, &new).is_empty());
        follow_rename_in(&folder, &old, &new).unwrap();
        assert_eq!(load_in(&folder, &new), k);
        // what the video has by now stays
        k.set(3.0, Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 90.0 });
        save_in(&folder, &new, &k).unwrap();
        follow_rename_in(&folder, &old, &new).unwrap();
        assert_eq!(load_in(&folder, &new), k);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn round_trip_in_degrees() {
        let base = std::env::temp_dir().join(format!("gyrex-reframe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let video = base.join("VID_TEST_00_001.insv");
        std::fs::write(&video, vec![0u8; 1234]).unwrap();
        let folder = base.join("data");

        assert!(load_in(&folder, &video).is_empty());

        let mut k = Keyframes::new();
        k.set(1.5, Framing { yaw: -170.0, pitch: 12.5, roll: -3.0, fov: 90.0 });
        k.set(4.0, Framing { yaw: 45.0, pitch: -10.0, roll: 0.0, fov: 60.0 });
        k.set_curve(0, Curve::EaseOut);
        k.set_curve(1, Curve::Continuous);
        save_in(&folder, &video, &k).unwrap();

        let path = file_in(&folder, &video).unwrap();
        assert!(path.ends_with("VID_TEST_00_001.insv-1234.json"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"yaw\": -170.0"), "{text}");
        assert!(text.contains("\"curve\": \"ease_out\""), "{text}");
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(load_in(&folder, &video), k);

        // a followed stretch, and what it had replaced
        let by_hand = k.clone();
        let followed = Some(Followed { stretch: 0, score: Some(0.5) });
        k.write_stretch(0, [3.0, 5.0].map(|time| Keyframe { time, followed, ..by_hand.as_slice()[0] }).to_vec());
        save_in(&folder, &video, &k).unwrap();
        let mut again = load_in(&folder, &video);
        assert_eq!(again, k);
        again.remove_stretch(0);
        assert_eq!(again, by_hand);

        // Same name and size elsewhere: same file. Different size: nothing.
        let other = base.join("copy");
        std::fs::create_dir_all(&other).unwrap();
        let copy = other.join("VID_TEST_00_001.insv");
        std::fs::write(&copy, vec![1u8; 1234]).unwrap();
        assert_eq!(load_in(&folder, &copy), k);
        std::fs::write(&copy, vec![1u8; 10]).unwrap();
        assert!(load_in(&folder, &copy).is_empty());

        // Broken file = empty.
        std::fs::write(&path, "{ not json").unwrap();
        assert!(load_in(&folder, &video).is_empty());

        // Empty keyframes delete the file.
        save_in(&folder, &video, &k).unwrap();
        save_in(&folder, &video, &Keyframes::new()).unwrap();
        assert!(!path.exists());
        save_in(&folder, &video, &Keyframes::new()).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }
}
