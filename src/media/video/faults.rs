//! Errors made on purpose, to test what happens when a decoder stops.

use std::sync::Mutex;

/// Stream, time from which it fails, how many times.
static FAULTS: Mutex<Vec<(usize, f64, u32)>> = Mutex::new(Vec::new());

pub fn set(faults: &[(usize, f64, u32)]) {
    *FAULTS.lock().unwrap() = faults.to_vec();
}

pub fn hit(stream: usize, time: f64) -> bool {
    let mut faults = FAULTS.lock().unwrap();
    let found = faults.iter_mut().find(|(s, at, left)| *s == stream && time >= *at && *left > 0);
    found.map(|f| f.2 -= 1).is_some()
}
