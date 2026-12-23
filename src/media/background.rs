//! Frames for the work done beside playback: preview while dragging, timeline thumbnails, lens
//! measurement, library thumbnails. Every open decoder takes a lot of memory (with the X5 about
//! 450 MB per lens, on any graphics card), so this work shares one reader per video
//! (`FrameServer`), and only one reader at a time is open in the whole app (`Turn`). If the camera
//! left a small copy of the video beside it, the frames come from there, which is much quicker;
//! only the lens measurement needs the original.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::media::video::{Frame, KeyframeReader};
use crate::tr;

/// Who asks for a frame, the most urgent first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority {
    /// Preview while the timeline is dragged.
    Drag,
    /// First thumbnails of the timeline, spread over what it shows.
    Timeline,
    /// Thumbnails of the library.
    Library,
    /// The other thumbnails of the timeline.
    TimelineRest,
    /// Rotation between the lenses: nobody sees it, so it comes last.
    Measure,
}

const PRIORITIES: usize = 5;

/// How long an unused reader stays open, in case other frames are asked.
const IDLE: Duration = Duration::from_secs(2);
/// The same when somebody else waits for the turn: enough for who asks one frame after another.
const IDLE_WANTED: Duration = Duration::from_millis(200);
/// The lens measurement starts only when nobody else has asked for frames for this long, so it does
/// not slip in between one thumbnail and the next.
const QUIET: Duration = Duration::from_millis(50);
/// How often an unused reader checks whether somebody waits for the turn.
const CHECK: Duration = Duration::from_millis(50);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // the data stays consistent even if a thread panicked while holding it
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets one user at a time through, the most urgent first.
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

struct GateState {
    busy: bool,
    /// How many wait, for each priority.
    waiting: [usize; PRIORITIES],
}

/// The turn to keep a background reader open.
static READERS: Gate = Gate::new();

/// Held while a background reader is open; the next one passes when it is dropped.
pub struct Turn(&'static Gate);

impl Turn {
    /// Waits for the turn.
    pub fn wait(priority: Priority) -> Self {
        READERS.enter(priority)
    }

    /// For who opens one reader after another: keeps the turn, unless somebody more urgent waits.
    pub fn renew(turn: &mut Option<Self>, priority: Priority) {
        if READERS.wanted().is_some_and(|other| other < priority) {
            *turn = None;
        }
        turn.get_or_insert_with(|| Self::wait(priority));
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        lock(&self.0.state).busy = false;
        self.0.changed.notify_all();
    }
}

impl Gate {
    const fn new() -> Self {
        Self { state: Mutex::new(GateState { busy: false, waiting: [0; PRIORITIES] }), changed: Condvar::new() }
    }

    fn enter(&'static self, priority: Priority) -> Turn {
        let p = priority as usize;
        let mut s = lock(&self.state);
        s.waiting[p] += 1;
        while s.busy || s.waiting[..p].iter().any(|n| *n > 0) {
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        s.waiting[p] -= 1;
        s.busy = true;
        Turn(self)
    }

    /// The most urgent one that waits, if any.
    fn wanted(&self) -> Option<Priority> {
        use Priority::*;
        let s = lock(&self.state);
        [Drag, Timeline, Library, TimelineRest, Measure].into_iter().find(|p| s.waiting[*p as usize] > 0)
    }
}

type Answer = Result<Option<Frame>, String>;

struct Request {
    t: f64,
    reply: Box<dyn FnOnce(Answer) + Send>,
}

#[derive(Default)]
struct Queue {
    /// At most one per priority: a newer one takes the place of the older.
    requests: [Option<Request>; PRIORITIES],
    closed: bool,
}

impl Queue {
    fn most_urgent(&self) -> Option<Priority> {
        use Priority::*;
        [Drag, Timeline, Library, TimelineRest, Measure].into_iter().find(|p| self.requests[*p as usize].is_some())
    }

    fn take(&mut self) -> Option<Request> {
        self.requests.iter_mut().find_map(Option::take)
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

/// Closes the server when the last `FrameServer` is dropped.
struct Handle(Arc<Shared>);

impl Drop for Handle {
    fn drop(&mut self) {
        lock(&self.0.queue).closed = true;
        self.0.changed.notify_all();
    }
}

/// Decodes the keyframes of one video for everybody who needs them, in its own thread, the most
/// urgent request first. The reader is opened when it is needed and closed when it is not used.
#[derive(Clone)]
pub struct FrameServer(Arc<Handle>);

impl FrameServer {
    /// `small` looks for the small copy of the video (`video::proxy`); called in the server's thread.
    pub fn start(path: &Path, small: impl FnOnce() -> Option<PathBuf> + Send + 'static) -> Result<Self, String> {
        let shared = Arc::<Shared>::default();
        let (server, path) = (Self(Arc::new(Handle(Arc::clone(&shared)))), path.to_path_buf());
        thread::Builder::new()
            .name("keyframes".into())
            .spawn(move || serve(&shared, &path, small()))
            .map_err(|e| tr!("error-decode-thread", error = e.to_string()))?;
        Ok(server)
    }

    /// Asks for the keyframe at or before second `t`. A request of the same priority not yet
    /// served is forgotten.
    fn ask(&self, priority: Priority, t: f64, reply: impl FnOnce(Answer) + Send + 'static) {
        let shared = &self.0.0;
        lock(&shared.queue).requests[priority as usize] = Some(Request { t, reply: Box::new(reply) });
        shared.changed.notify_all();
    }

    /// Waits for the keyframe at or before second `t`. Only one thread for each priority.
    pub fn keyframe(&self, priority: Priority, t: f64) -> Answer {
        let (send, receive) = mpsc::channel();
        self.ask(priority, t, move |answer| {
            let _ = send.send(answer);
        });
        receive.recv().unwrap_or(Ok(None))
    }
}

/// The thread of a `FrameServer`.
fn serve(shared: &Shared, path: &Path, mut small: Option<PathBuf>) {
    // the reader is dropped before its turn; `true` = it reads the small copy
    let mut open: Option<(KeyframeReader, Turn, bool)> = None;
    let mut used = Instant::now();
    // last frame for somebody more urgent than the lens measurement
    let mut urgent: Option<Instant> = None;
    loop {
        let mut queue = lock(&shared.queue);
        if queue.closed {
            return;
        }
        let Some(priority) = queue.most_urgent() else {
            if open.is_none() {
                drop(shared.changed.wait(queue));
                continue;
            }
            drop(shared.changed.wait_timeout(queue, CHECK));
            let limit = if READERS.wanted().is_some() { IDLE_WANTED } else { IDLE };
            if used.elapsed() >= limit {
                open = None;
            }
            continue;
        };
        if let Some(left) = urgent.and_then(|u| QUIET.checked_sub(u.elapsed()))
            && priority == Priority::Measure
        {
            drop(shared.changed.wait_timeout(queue, left));
            continue;
        }
        if open.is_some() && READERS.wanted().is_some_and(|other| other < priority) {
            drop(queue);
            open = None;
            continue;
        }
        let from_small = small.is_some() && priority != Priority::Measure;
        if open.as_ref().is_some_and(|(_, _, is_small)| *is_small != from_small) {
            drop(queue);
            open = None;
            continue;
        }
        if open.is_none() {
            // meanwhile a more urgent request may arrive, or the video be closed
            drop(queue);
            let turn = Turn::wait(priority);
            if lock(&shared.queue).closed {
                return;
            }
            let file = small.as_deref().filter(|_| from_small).unwrap_or(path);
            match KeyframeReader::open(file) {
                Ok(reader) => open = Some((reader, turn, from_small)),
                Err(e) if from_small => {
                    eprintln!("small copy not used: {e}");
                    small = None;
                }
                Err(e) => {
                    if let Some(r) = lock(&shared.queue).take() {
                        (r.reply)(Err(e));
                    }
                }
            }
            used = Instant::now();
            continue;
        }
        let request = queue.take();
        drop(queue);
        if let (Some(r), Some((reader, _, is_small))) = (request, &mut open) {
            let answer = reader.keyframe(r.t);
            if *is_small && !matches!(answer, Ok(Some(_))) {
                // from now on the original, this request included (unless a newer one has come)
                eprintln!("small copy not used: {}", answer.err().unwrap_or_default());
                (small, open) = (None, None);
                lock(&shared.queue).requests[priority as usize].get_or_insert(r);
                continue;
            }
            let failed = answer.is_err();
            (r.reply)(answer);
            used = Instant::now();
            if failed {
                // the decoder may be unusable from now on: the next request opens another
                open = None;
            }
            if priority != Priority::Measure {
                urgent = Some(used);
            }
        }
    }
}

/// Quick preview while dragging the progress bar: only the keyframe at or before the requested
/// time (in the X2 files there is one every ~0.53 s). Of the requests that arrive while it is
/// busy only the latest counts.
pub struct Scrubber {
    server: FrameServer,
    wake: Arc<dyn Fn() + Send + Sync>,
    sender: mpsc::Sender<Frame>,
    frames: Receiver<Frame>,
}

impl Scrubber {
    /// `wake` is called for every ready frame.
    pub fn new(server: FrameServer, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, frames) = mpsc::channel();
        Self { server, wake: Arc::new(wake), sender, frames }
    }

    /// Asks for the frame at second `t` (from the start of the video).
    pub fn request(&self, t: f64) {
        let (wake, sender) = (Arc::clone(&self.wake), self.sender.clone());
        self.server.ask(Priority::Drag, t, move |answer| match answer {
            Ok(Some(f)) => {
                if sender.send(f).is_ok() {
                    wake();
                }
            }
            Ok(None) => {}
            Err(e) => eprintln!("scrubbing: {e}"),
        });
    }

    /// The most recent frame ready, if any (older ones are discarded).
    pub fn latest(&self) -> Option<Frame> {
        self.frames.try_iter().last()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_most_urgent_enters_first() {
        static GATE: Gate = Gate::new();
        let first = GATE.enter(Priority::Measure);
        let (send, receive) = mpsc::channel();
        let waiting: Vec<_> = [Priority::Library, Priority::Measure, Priority::TimelineRest, Priority::Drag, Priority::Timeline]
            .into_iter()
            .map(|p| {
                let send = send.clone();
                thread::spawn(move || {
                    let _turn = GATE.enter(p);
                    send.send(p).unwrap();
                })
            })
            .collect();
        while lock(&GATE.state).waiting != [1; PRIORITIES] {
            thread::yield_now();
        }
        assert_eq!(GATE.wanted(), Some(Priority::Drag));
        assert!(receive.try_recv().is_err(), "one at a time");
        drop(first);
        waiting.into_iter().for_each(|t| t.join().unwrap());
        let order: Vec<_> = receive.try_iter().collect();
        assert_eq!(order, [Priority::Drag, Priority::Timeline, Priority::Library, Priority::TimelineRest, Priority::Measure]);
        assert_eq!(GATE.wanted(), None);
    }

    #[test]
    fn a_newer_request_replaces_the_older() {
        let mut queue = Queue::default();
        let request = |t| Some(Request { t, reply: Box::new(|_| {}) });
        queue.requests[Priority::Measure as usize] = request(1.0);
        queue.requests[Priority::Drag as usize] = request(2.0);
        queue.requests[Priority::Drag as usize] = request(3.0);
        assert_eq!(queue.most_urgent(), Some(Priority::Drag));
        let served: Vec<_> = std::iter::from_fn(|| queue.take()).map(|r| r.t).collect();
        assert_eq!(served, [3.0, 1.0]);
    }

    /// A file that cannot be opened must give an error to who asks, and free the turn.
    #[test]
    fn errors_reach_who_asks() {
        let server = FrameServer::start(Path::new("/does/not/exist.insv"), || Some("/no/copy.insv".into())).unwrap();
        for _ in 0..2 {
            assert!(server.keyframe(Priority::Timeline, 0.0).is_err());
        }
        assert!(server.keyframe(Priority::Measure, 0.0).is_err());
    }

    /// The preview must deliver the keyframe at or before the requested time, quickly.
    /// `GYREX_VIDEO=… cargo test scrubber -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scrubber() {
        crate::media::video::init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let (wake_send, wake_receive) = mpsc::channel();
        let video = PathBuf::from(&path);
        let server = FrameServer::start(Path::new(&path), move || crate::media::video::proxy(&video)).unwrap();
        let scrubber = Scrubber::new(server, move || {
            let _ = wake_send.send(());
        });
        for t in [10.0, 10.3, 20.0, 5.0, 15.7] {
            let start = Instant::now();
            scrubber.request(t);
            wake_receive.recv().unwrap();
            let f = scrubber.latest().unwrap();
            println!("preview at {t} s: keyframe at {:.3} s, in {:.0} ms", f.time, start.elapsed().as_secs_f64() * 1000.0);
            assert!(f.time <= t + 0.001 && t - f.time < 2.0, "keyframe out of place");
        }
    }

    /// A small copy that cannot be read is given up: every frame comes from the original.
    /// `GYREX_VIDEO=… cargo test unreadable_copy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn unreadable_copy() {
        crate::media::video::init().unwrap();
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let expected = KeyframeReader::open(&path).unwrap().keyframe(5.0).unwrap().unwrap();
        // a file that does not open and, if given, one that opens but has damaged images
        let damaged = std::env::var_os("GYREX_DAMAGED").map(PathBuf::from);
        for small in [Some("/no/copy.insv".into()), damaged].into_iter().flatten() {
            let server = FrameServer::start(&path, move || Some(small)).unwrap();
            for priority in [Priority::Timeline, Priority::Measure] {
                let f = server.keyframe(priority, 5.0).unwrap().unwrap();
                assert_eq!((f.width, f.time), (expected.width, expected.time));
            }
        }
    }
}
