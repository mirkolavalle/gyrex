//! Colour adjustments of a video (View → Color adjustments…): saturation, contrast, shadows.
//! Applied by the 360 shader, so the player, the export preview and the export match; the
//! file is never modified. Saved per video in `~/.local/share/gyrex/color/`, one JSON file
//! named as the keyframes' one; no adjustment = no file.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::reframe::{data_root, read_edit, write_edit};

/// Each value goes from -1 to 1; 0 = as in the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorAdjust {
    pub saturation: f32,
    pub contrast: f32,
    /// > 0 lightens the dark parts, < 0 darkens them.
    pub shadows: f32,
}

impl ColorAdjust {
    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }

    /// Values as the shader expects them.
    pub fn uniforms(&self) -> [f32; 4] {
        [self.saturation, self.contrast, self.shadows, 0.0]
    }

    /// Values from a file edited by hand stay within the limits.
    fn limited(self) -> Self {
        let l = |x: f32| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 };
        Self { saturation: l(self.saturation), contrast: l(self.contrast), shadows: l(self.shadows) }
    }
}

pub fn load(video: &Path) -> ColorAdjust {
    data_root().map(|d| load_in(&d.join("color"), video)).unwrap_or_default()
}

pub fn save(video: &Path, color: &ColorAdjust) -> Result<(), String> {
    save_in(&data_root().ok_or("unknown data folder")?.join("color"), video, color)
}

fn load_in(folder: &Path, video: &Path) -> ColorAdjust {
    read_edit(folder, video).map(ColorAdjust::limited).unwrap_or_default()
}

fn save_in(folder: &Path, video: &Path, color: &ColorAdjust) -> Result<(), String> {
    write_edit(folder, video, (!color.is_neutral()).then_some(color))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::reframe::file_in;

    #[test]
    fn saved_per_video() {
        let base = std::env::temp_dir().join(format!("gyrex-test-color-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let video = base.join("VID_TEST_00_001.insv");
        std::fs::write(&video, [0u8; 100]).unwrap();
        let folder = base.join("color");

        assert!(load_in(&folder, &video).is_neutral());
        let c = ColorAdjust { saturation: -0.25, contrast: 0.1, shadows: -0.4 };
        save_in(&folder, &video, &c).unwrap();
        assert_eq!(load_in(&folder, &video), c);
        // out of range or missing values
        let path = file_in(&folder, &video).unwrap();
        std::fs::write(&path, r#"{ "saturation": 7 }"#).unwrap();
        assert_eq!(load_in(&folder, &video), ColorAdjust { saturation: 1.0, ..Default::default() });
        // back to neutral: no file
        save_in(&folder, &video, &ColorAdjust::default()).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
