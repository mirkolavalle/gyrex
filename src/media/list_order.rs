//! The order of the list of videos: by one of their properties, or as arranged by hand.

use std::cmp::{Ordering, Reverse};

use serde::{Deserialize, Serialize};

use super::library::Entry;

/// What the videos are sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Name,
    Date,
    Duration,
    Size,
    /// Arranged by dragging: new videos go at the end.
    Hand,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sorting {
    pub by: SortBy,
    pub descending: bool,
}

impl Sorting {
    pub fn sort(self, entries: &mut [Entry]) {
        if self.by != SortBy::Hand {
            entries.sort_by(|a, b| self.compare(a, b));
        }
    }

    /// Videos that are equal go by name; those of which the property is not known go last.
    fn compare(self, a: &Entry, b: &Entry) -> Ordering {
        let names = || a.path.file_name().cmp(&b.path.file_name()).then_with(|| a.path.cmp(&b.path));
        let directed = |o: Ordering| if self.descending { o.reverse() } else { o };
        let known = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => directed(a.cmp(&b)),
            _ => Reverse(a.is_some()).cmp(&Reverse(b.is_some())),
        };
        let milliseconds = |e: &Entry| e.duration.map(|d| (d * 1000.0) as i64);
        match self.by {
            SortBy::Name | SortBy::Hand => directed(names()),
            SortBy::Date => known(a.recorded, b.recorded).then_with(names),
            SortBy::Duration => known(milliseconds(a), milliseconds(b)).then_with(names),
            SortBy::Size => directed(a.bytes.cmp(&b.bytes)).then_with(names),
        }
    }
}
