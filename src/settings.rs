//! App settings, kept in `~/.config/gyrex/settings.json` (or `$XDG_CONFIG_HOME/gyrex`).
//! Read at startup, written when something changes and on exit. A missing or broken
//! file is not an error: the defaults are used.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::insta360::stabilization::Mode;
use crate::media::list_order::Sorting;
use crate::theme::Theme;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    /// Colours of the interface.
    pub theme: Theme,
    /// The list of videos at the last exit.
    pub videos: Vec<PathBuf>,
    /// The videos put aside in the archive of the list: reopened in any case.
    pub archived: Vec<PathBuf>,
    /// The order of both.
    pub sorting: Sorting,
    /// Up to version 0.1.8, the folder that the list showed: only read.
    #[serde(skip_serializing)]
    pub last_folder: Option<PathBuf>,
    /// Video open at the last exit (reopened from the beginning).
    pub last_video: Option<PathBuf>,
    /// Reopen the list and the video of the last session at startup.
    pub reopen_last: bool,
    /// Start with the viewing preferences below as they were left; if false, with the defaults.
    pub remember_view: bool,
    /// Where imported videos are copied.
    pub import_destination: Option<PathBuf>,
    /// Last source chosen by hand for importing (camera or microSD folder).
    pub import_source: Option<PathBuf>,
    pub stabilization: Mode,
    pub rolling_shutter: bool,
    pub dynamic_seam: bool,
    /// Shape of the view in the player (`None` = free: the whole window).
    pub view_aspect: Option<crate::export::Aspect>,
    /// 0..1
    pub volume: f32,
    pub muted: bool,
    /// Floating settings panel over the video.
    pub show_panel: bool,
    /// Export with the graphics card instead of the processor.
    pub export_gpu: bool,
    /// The same choice for the export of all the videos.
    pub batch_gpu: bool,
    /// Graphics card that decodes and draws, by PCI address (`None` = chosen by the app).
    pub graphics_card: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            theme: Theme::default(),
            videos: Vec::new(),
            archived: Vec::new(),
            sorting: Sorting::default(),
            last_folder: None,
            last_video: None,
            reopen_last: true,
            remember_view: true,
            import_destination: None,
            import_source: None,
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            view_aspect: None,
            volume: 1.0,
            muted: false,
            show_panel: true,
            export_gpu: false,
            batch_gpu: false,
            graphics_card: None,
        }
    }
}

impl Settings {
    /// Path of the settings file; `None` if neither `XDG_CONFIG_HOME` nor `HOME` is set.
    pub fn path() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(config.join("gyrex").join("settings.json"))
    }

    /// Puts the viewing preferences and the startup options back to their defaults;
    /// language, theme, graphics card and paths (import destination, list with its order, archive and last video) stay as they are.
    pub fn reset_preferences(&mut self) {
        *self = Self {
            language: std::mem::take(&mut self.language),
            theme: self.theme,
            videos: std::mem::take(&mut self.videos),
            archived: std::mem::take(&mut self.archived),
            sorting: self.sorting,
            last_folder: self.last_folder.take(),
            last_video: self.last_video.take(),
            import_destination: self.import_destination.take(),
            import_source: self.import_source.take(),
            graphics_card: self.graphics_card.take(),
            ..Self::default()
        };
    }

    /// Reads the settings; defaults if the file is missing or cannot be read.
    pub fn load() -> Self {
        let Some(path) = Self::path() else { return Self::default() };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                eprintln!("settings: {} not valid ({e}), using the defaults", path.display());
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                eprintln!("settings: could not read {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// Writes the settings (to a temporary file, then renamed: never half a file).
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("unknown configuration folder")?;
        let folder = path.parent().ok_or("invalid configuration path")?;
        std::fs::create_dir_all(folder).map_err(|e| format!("could not create {}: {e}", folder.display()))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text + "\n")
            .and_then(|()| std::fs::rename(&temporary, &path))
            .map_err(|e| format!("could not write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Write and read back; missing fields take their default value.
    #[test]
    fn round_trip_and_defaults() {
        let mut s = Settings::default();
        s.videos = vec!["/tmp/a/v.insv".into(), "/tmp/b/v.insv".into()];
        s.stabilization = Mode::Locked;
        s.volume = 0.4;
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);

        s.view_aspect = Some(crate::export::Aspect::Portrait);
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""view_aspect":"portrait""#));
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);

        let partial: Settings = serde_json::from_str(r#"{ "muted": true }"#).unwrap();
        assert!(partial.muted);
        assert!(partial.reopen_last);
        assert_eq!(partial.stabilization, Mode::Horizon);

        // written by version 0.1.8: the folder is read, then no longer written
        let old: Settings = serde_json::from_str(r#"{ "last_folder": "/tmp/video" }"#).unwrap();
        assert_eq!(old.last_folder, Some("/tmp/video".into()));
        assert!(!serde_json::to_string(&old).unwrap().contains("last_folder"));
    }

    /// Resetting the preferences keeps the language and the paths.
    #[test]
    fn reset_keeps_language_and_paths() {
        let mut s = Settings {
            language: Language::from("en".to_owned()),
            import_destination: Some("/tmp/dest".into()),
            last_video: Some("/tmp/v.insv".into()),
            videos: vec!["/tmp/v.insv".into()],
            archived: vec!["/tmp/w.insv".into()],
            remember_view: false,
            volume: 0.2,
            stabilization: Mode::Off,
            rolling_shutter: false,
            ..Settings::default()
        };
        s.reset_preferences();
        assert_eq!(s.language, Language::from("en".to_owned()));
        assert_eq!(s.import_destination, Some("/tmp/dest".into()));
        assert_eq!(s.last_video, Some("/tmp/v.insv".into()));
        assert_eq!((s.videos.len(), s.archived.len()), (1, 1));
        assert!(s.remember_view);
        assert_eq!(s.volume, 1.0);
        assert_eq!(s.stabilization, Mode::Horizon);
    }
}
