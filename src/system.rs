//! What is handed over to the other programs of the system, and its request to quit.

use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// Opens a file or a web address with the program chosen in the system.
pub fn open(target: impl AsRef<OsStr>) {
    let mut open = std::process::Command::new("xdg-open");
    if std::env::var_os("APPDIR").is_some() {
        // the libraries of the AppImage are not for the other programs
        open.env_remove("LD_LIBRARY_PATH");
    }
    let _ = open.arg(target).spawn();
}

/// Where the signal handler writes, to wake the thread of `on_termination`.
static TERMINATION: AtomicI32 = AtomicI32::new(-1);
static TERMINATING: AtomicBool = AtomicBool::new(false);

extern "C" fn terminate(_signal: libc::c_int) {
    let one = 1u64;
    // SAFETY: only calls allowed in a signal handler, and `errno` is given back as it was.
    unsafe {
        let errno = *libc::__errno_location();
        libc::write(TERMINATION.load(Ordering::Relaxed), (&raw const one).cast(), 8);
        *libc::__errno_location() = errno;
    }
}

/// When the system asks to quit (end of the session, shutdown, Ctrl+C in the terminal) calls `quit`, so that
/// everything is saved and no file is left half written, instead of ending at once. Asked again, it ends at once.
pub fn on_termination(quit: impl FnOnce() + Send + 'static) {
    // SAFETY: the descriptor stays open as long as the program, and the handler is set only once it is there.
    unsafe {
        let wake = libc::eventfd(0, libc::EFD_CLOEXEC);
        if wake < 0 {
            return;
        }
        TERMINATION.store(wake, Ordering::Relaxed);
        let thread = std::thread::Builder::new().name("termination".into()).spawn(move || {
            let mut asked = 0u64;
            while libc::read(wake, (&raw mut asked).cast(), 8) != 8 {
                if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    return;
                }
            }
            TERMINATING.store(true, Ordering::Relaxed);
            quit();
        });
        if thread.is_err() {
            return;
        }
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = terminate as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

/// Whether the system asked to quit: there is nobody to answer a question.
pub fn is_terminating() -> bool {
    TERMINATING.load(Ordering::Relaxed)
}
