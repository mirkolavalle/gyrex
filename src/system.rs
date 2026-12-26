//! What is handed over to the other programs of the system.

use std::ffi::OsStr;

/// Opens a file or a web address with the program chosen in the system.
pub fn open(target: impl AsRef<OsStr>) {
    let mut open = std::process::Command::new("xdg-open");
    if std::env::var_os("APPDIR").is_some() {
        // the libraries of the AppImage are not for the other programs
        open.env_remove("LD_LIBRARY_PATH");
    }
    let _ = open.arg(target).spawn();
}
