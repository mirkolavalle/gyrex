//! Errors made on purpose, to test what happens when a decoder stops.

use std::sync::Mutex;

/// Stream, time from which it fails, how many times.
static FAULTS: Mutex<Vec<(usize, f64, u32)>> = Mutex::new(Vec::new());

pub fn set(faults: &[(usize, f64, u32)]) {
    *FAULTS.lock().unwrap() = faults.to_vec();
}

/// Stream and time where the graphics card, once, stops answering for good.
static BLOCKS: Mutex<Vec<(usize, f64)>> = Mutex::new(Vec::new());

pub fn set_blocks(blocks: &[(usize, f64)]) {
    *BLOCKS.lock().unwrap() = blocks.to_vec();
}

/// Called where the card works: never returns if a block is due.
pub fn block(stream: usize, time: f64) {
    let mut blocks = BLOCKS.lock().unwrap();
    if let Some(i) = blocks.iter().position(|(s, at)| *s == stream && time >= *at) {
        blocks.remove(i);
        drop(blocks);
        println!("the card blocks at {time:.2} s");
        loop {
            std::thread::park();
        }
    }
}

pub fn hit(stream: usize, time: f64) -> bool {
    let mut faults = FAULTS.lock().unwrap();
    let found = faults.iter_mut().find(|(s, at, left)| *s == stream && time >= *at && *left > 0);
    found.map(|f| f.2 -= 1).is_some()
}
