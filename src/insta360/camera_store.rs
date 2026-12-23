//! Measurements made once per camera (on its first `VIDEOS` videos), saved in `~/.local/share/gyrex/cameras/` (or
//! `$XDG_DATA_HOME/gyrex/cameras/`), one JSON file per camera named after its serial
//! number. Today: the rotation between the two lenses (`lens_rotation`).
//! A missing or broken file means "not measured". Saving writes a temporary file and renames it.
//! The date is kept as Unix seconds (no date crate in the project) and formatted for display
//! by `format_date`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use crate::tr;

const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub version: u32,
    pub serial: String,
    pub model: String,
    /// Rotation of the back lens relative to the front one, degrees (see `lenses::rotation_xyz`).
    pub back_rotation_deg: [f32; 3],
    /// Frames used by the measurement.
    pub frames: usize,
    /// Cost (mean robust difference in the overlap) with the default rotation and with the found one.
    pub cost_before: f32,
    pub cost_after: f32,
    /// Unix seconds.
    pub measured_at: u64,
    /// File name of the video used (of the last one, when several are combined).
    pub video: String,
    /// The measurement of each video, when several are combined (the fields above are then their
    /// combination: angles averaged with the frames as weights, frames summed). Empty in a
    /// measurement of a single video.
    #[serde(default)]
    pub parts: Vec<Part>,
}

/// The measurement of one video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub video: String,
    pub back_rotation_deg: [f32; 3],
    pub frames: usize,
    pub cost_before: f32,
    pub cost_after: f32,
    pub measured_at: u64,
}

/// On how many videos of a camera the rotation is measured: on a single one the result depends a
/// little on the scene (on a ONE X2 the y angle moved by up to 0.3° between videos), the
/// average of a few is steadier. After that it is not measured again.
pub const VIDEOS: usize = 3;

impl Measurement {
    /// The single measurements in it (itself, if it was never combined).
    pub fn parts(&self) -> Vec<Part> {
        if !self.parts.is_empty() {
            return self.parts.clone();
        }
        vec![Part {
            video: self.video.clone(),
            back_rotation_deg: self.back_rotation_deg,
            frames: self.frames,
            cost_before: self.cost_before,
            cost_after: self.cost_after,
            measured_at: self.measured_at,
        }]
    }

    /// Number of videos measured.
    pub fn videos(&self) -> usize {
        self.parts.len().max(1)
    }

    /// The video has already been measured.
    pub fn has_video(&self, video: &str) -> bool {
        self.parts().iter().any(|p| p.video == video)
    }

    /// More videos of this camera are still to be measured.
    pub fn wants_more(&self) -> bool {
        self.videos() < VIDEOS
    }

    /// Adds the measurement of another video: angles averaged with the frames as weights
    /// (the angles are small, a few degrees, so averaging them is sound).
    pub fn combined_with(&self, new: &Measurement) -> Measurement {
        let mut parts: Vec<Part> = self.parts().into_iter().filter(|p| !new.has_video(&p.video)).collect();
        parts.extend(new.parts());
        let frames: usize = parts.iter().map(|p| p.frames).sum();
        let weight = |p: &Part| p.frames as f32 / frames.max(1) as f32;
        let mut angles = [0.0f32; 3];
        for p in &parts {
            for k in 0..3 {
                angles[k] += p.back_rotation_deg[k] * weight(p);
            }
        }
        let cost = |f: fn(&Part) -> f32| parts.iter().map(|p| f(p) * weight(p)).sum::<f32>();
        Measurement {
            version: VERSION,
            serial: new.serial.clone(),
            model: new.model.clone(),
            back_rotation_deg: angles,
            frames,
            cost_before: cost(|p| p.cost_before),
            cost_after: cost(|p| p.cost_after),
            measured_at: new.measured_at,
            video: new.video.clone(),
            parts,
        }
    }
}

impl Measurement {
    pub fn new(
        serial: &str,
        model: &str,
        back_rotation_deg: [f32; 3],
        frames: usize,
        cost_before: f32,
        cost_after: f32,
        video: &str,
    ) -> Self {
        let measured_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            version: VERSION,
            serial: serial.into(),
            model: model.into(),
            back_rotation_deg,
            frames,
            cost_before,
            cost_after,
            measured_at,
            video: video.into(),
            parts: Vec::new(),
        }
    }
}

/// Folder of the camera files; `None` if the data folder is unknown.
pub fn data_dir() -> Option<PathBuf> {
    Some(crate::reframe::data_root()?.join("cameras"))
}

/// File name from a serial number: only letters, digits, '-' and '_' are kept.
fn file_name(serial: &str) -> Option<String> {
    let safe: String =
        serial.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    (!safe.is_empty() && serial.chars().any(|c| c.is_ascii_alphanumeric())).then(|| format!("{safe}.json"))
}

/// Measurement of the camera `serial` saved in `folder`.
pub fn load_in(folder: &Path, serial: &str) -> Option<Measurement> {
    let path = folder.join(file_name(serial)?);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("cameras: could not read {}: {e}", path.display());
            return None;
        }
    };
    match serde_json::from_str::<Measurement>(&text) {
        Ok(m) if m.version <= VERSION && m.serial == serial && m.back_rotation_deg.iter().all(|a| a.is_finite()) => {
            Some(m)
        }
        Ok(_) => {
            eprintln!("cameras: {} not valid for this camera, ignored", path.display());
            None
        }
        Err(e) => {
            eprintln!("cameras: {} not valid ({e}), ignored", path.display());
            None
        }
    }
}

/// Saves a measurement in `folder`.
pub fn save_in(folder: &Path, m: &Measurement) -> Result<(), String> {
    let name = file_name(&m.serial).ok_or_else(|| tr!("error-serial-invalid"))?;
    std::fs::create_dir_all(folder).map_err(|e| tr!("error-create-path", path = folder.display().to_string(), error = e.to_string()))?;
    let path = folder.join(name);
    let text = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text + "\n")
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|e| tr!("error-write-path", path = path.display().to_string(), error = e.to_string()))
}

/// Answers already read from the default folder: `Lenses::from_trailer` is called often
/// (the exporter calls it for every frame), the file is read once.
static CACHE: Mutex<Option<HashMap<String, Option<Measurement>>>> = Mutex::new(None);

/// Measurement of the camera `serial` in the default folder (cached).
pub fn cached(serial: &str) -> Option<Measurement> {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get_or_insert_with(HashMap::new)
        .entry(serial.to_string())
        .or_insert_with(|| data_dir().and_then(|d| load_in(&d, serial)))
        .clone()
}

/// Saves a measurement in the default folder and updates the cache.
pub fn save(m: &Measurement) -> Result<(), String> {
    let folder = data_dir().ok_or_else(|| tr!("error-data-folder"))?;
    save_in(&folder, m)?;
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(m.serial.clone(), Some(m.clone()));
    Ok(())
}

/// "2026-12-21" from Unix seconds (UTC).
pub fn format_date(unix: u64) -> String {
    // civil from days (H. Hinnant's public-domain algorithm)
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod test {
    use super::*;

    fn temp_folder(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("gyrex-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn save_and_load() {
        let folder = temp_folder("cameras");
        let m = Measurement::new("IXSE2123456", "Insta360 ONE X2", [0.5, 0.4, 1.2], 11, 3.5, 2.5, "VID_1.insv");
        assert_eq!(load_in(&folder, "IXSE2123456"), None);
        save_in(&folder, &m).unwrap();
        assert_eq!(load_in(&folder, "IXSE2123456"), Some(m));
        assert_eq!(load_in(&folder, "OTHER"), None);
        // no temporary file left behind
        assert!(std::fs::read_dir(&folder).unwrap().all(|e| e.unwrap().path().extension().unwrap() == "json"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Measurements of several videos are averaged with the frames as weights.
    #[test]
    fn combined_videos() {
        let a = Measurement::new("S", "M", [0.6, 0.1, 1.2], 20, 10.0, 8.0, "VID_a.insv");
        let b = Measurement::new("S", "M", [0.4, 0.5, 1.3], 30, 12.0, 9.0, "VID_b.insv");
        assert!(a.wants_more() && a.has_video("VID_a.insv") && !a.has_video("VID_b.insv"));
        let c = a.combined_with(&b);
        assert_eq!((c.videos(), c.frames), (2, 50));
        let expect = [0.6 * 0.4 + 0.4 * 0.6, 0.1 * 0.4 + 0.5 * 0.6, 1.2 * 0.4 + 1.3 * 0.6];
        for k in 0..3 {
            assert!((c.back_rotation_deg[k] - expect[k]).abs() < 1e-6, "{c:?}");
        }
        // the same video measured again replaces its part
        let b2 = Measurement::new("S", "M", [0.4, 0.5, 1.3], 30, 12.0, 9.0, "VID_b.insv");
        assert_eq!(c.combined_with(&b2).videos(), 2);
        let d = c.combined_with(&Measurement::new("S", "M", [0.5, 0.3, 1.25], 25, 11.0, 9.0, "VID_c.insv"));
        assert!(!d.wants_more());
    }

    #[test]
    fn broken_file_is_no_measurement() {
        let folder = temp_folder("cameras-broken");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ABC.json"), "{ not json").unwrap();
        assert_eq!(load_in(&folder, "ABC"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn unsafe_serial() {
        assert_eq!(file_name("../etc/passwd").unwrap(), "___etc_passwd.json");
        assert!(file_name("").is_none());
        assert!(file_name("///").is_none());
    }

    #[test]
    fn dates() {
        assert_eq!(format_date(0), "1970-01-01");
        assert_eq!(format_date(1_782_000_000), "2026-06-21");
        assert_eq!(format_date(1_798_000_000), "2026-12-23");
    }
}
