//! Graphics cards that stop answering without any error: a call to the driver never returns, and
//! nothing can interrupt it. The thread that made it is left behind, and until it ends the card is
//! not used for other videos: they go to another card, or to the CPU.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::hwdecode::DecodeOn;

/// A call that takes longer will not end (the usual ones take some milliseconds).
pub const LIMIT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });

/// How long to leave to a card that has just failed: the system may be starting it again.
pub const RESET: Duration = Duration::from_millis(200);

/// How many times each card is stuck.
static STUCK: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

pub fn is_stuck(card: DecodeOn) -> bool {
    STUCK[card as usize].load(Ordering::Relaxed) > 0
}

/// Whether the card that draws, the window included, has once stopped answering.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// The card that draws does not answer.
pub fn drawing_stopped() {
    DRAWING.store(true, Ordering::Relaxed);
}

/// Whether closing the window could wait for ever for the card that draws it.
pub fn is_drawing_stuck() -> bool {
    DRAWING.load(Ordering::Relaxed)
}

/// Whether some thread is still waiting for a card: the program cannot end in the usual way.
pub fn any() -> bool {
    is_stuck(DecodeOn::Chosen) || is_stuck(DecodeOn::Other) || is_drawing_stuck()
}

/// Leaves behind the threads that wait for `card`. When they end, if they do, it can be used again.
pub fn leave(card: DecodeOn, threads: Vec<JoinHandle<()>>) {
    eprintln!("the graphics card does not answer: going on without it");
    STUCK[card as usize].fetch_add(1, Ordering::Relaxed);
    let wait = move || {
        for t in threads {
            let _ = t.join();
        }
        STUCK[card as usize].fetch_sub(1, Ordering::Relaxed);
        eprintln!("the graphics card answers again");
    };
    // without this thread the card stays unused, nothing worse
    let _ = thread::Builder::new().name("stuck".into()).spawn(wait);
}

/// Runs `work`, which uses `card`, in a thread of its own. `None` if the card does not answer.
pub fn within_limit<T: Send + 'static>(card: DecodeOn, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (send, done) = mpsc::sync_channel(1);
    let thread = thread::Builder::new().name("card".into()).spawn(move || {
        // nobody listens any more if it took too long
        let _ = send.send(work());
    });
    let result = done.recv_timeout(LIMIT);
    if matches!(result, Err(mpsc::RecvTimeoutError::Timeout)) {
        leave(card, thread.into_iter().collect());
    }
    result.ok()
}

/// Since when a thread has been waiting for the card, for those who wait for that thread.
#[derive(Default)]
pub struct Watch(Mutex<Option<Instant>>);

impl Watch {
    pub fn during<T>(&self, call: impl FnOnce() -> T) -> T {
        self.start();
        let result = call();
        self.end();
        result
    }

    /// For what cannot be written as a call, up to `end`.
    pub fn start(&self) {
        self.set(Some(Instant::now()));
    }

    pub fn end(&self) {
        self.set(None);
    }

    fn set(&self, since: Option<Instant>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = since;
    }

    pub fn expired(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() > LIMIT)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_stuck_card_is_left_and_taken_back() {
        let (release, wait) = mpsc::channel::<()>();
        let start = Instant::now();
        assert_eq!(within_limit(DecodeOn::Other, || 7), Some(7));
        assert!(start.elapsed() < LIMIT && !is_stuck(DecodeOn::Other));
        assert_eq!(within_limit(DecodeOn::Other, move || wait.recv().is_ok()), None);
        assert!(is_stuck(DecodeOn::Other) && any());
        release.send(()).unwrap();
        while is_stuck(DecodeOn::Other) {
            assert!(start.elapsed() < LIMIT * 3);
            thread::yield_now();
        }
    }

    #[test]
    fn only_a_long_call_expires() {
        let watch = Watch::default();
        assert!(!watch.expired());
        watch.during(|| assert!(!watch.expired()));
        watch.set(Instant::now().checked_sub(LIMIT * 2));
        assert!(watch.expired());
        watch.during(|| ());
        assert!(!watch.expired());
    }
}
