use std::path::PathBuf;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

use super::Weekdays;

/// One timed item on the calendar: a meeting, an appointment or a deadline.
/// Only `start` and `title` are required.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub start: NaiveDateTime,
    /// Zero when unknown; the entry then has no end.
    pub duration: TimeDelta,
    pub title: String,
    pub link: Option<String>,
    pub attendees: Vec<String>,
    /// The file the entry was read from; `None` for an occurrence of a
    /// recurring rule.
    pub path: Option<PathBuf>,
    /// The [`Rule::id`] of the recurring meeting this is one day of: set on
    /// a rule's occurrences, and on the file `meet open` writes for one.
    pub series: Option<String>,
}

impl Entry {
    /// The end of the entry, or its start when its duration is unknown.
    pub fn end(&self) -> NaiveDateTime {
        self.start + self.duration
    }

    pub fn has_duration(&self) -> bool {
        self.duration > TimeDelta::zero()
    }

    /// Whether the entry overlaps `[from, to)`. An entry with no duration
    /// counts when it starts inside the range.
    pub fn overlaps(&self, from: NaiveDateTime, to: NaiveDateTime) -> bool {
        if self.start >= to {
            return false;
        }
        if !self.has_duration() {
            return self.start >= from;
        }
        self.end() > from
    }

    /// Whether the entry is on at `now`. An entry with no duration never is.
    pub fn is_underway(&self, now: NaiveDateTime) -> bool {
        self.has_duration() && self.start <= now && self.end() > now
    }
}

/// A recurring entry: the same clock time on a set of weekdays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub days: Weekdays,
    pub time: NaiveTime,
    pub duration: TimeDelta,
    pub title: String,
    pub link: Option<String>,
    pub attendees: Vec<String>,
    /// Names the rule for its occurrences' [`Entry::series`]: the name of
    /// the file it was read from. `None` until it is saved.
    pub id: Option<String>,
}

impl Rule {
    /// The rule's entry on `date`.
    pub(super) fn on(&self, date: NaiveDate) -> Entry {
        Entry {
            start: date.and_time(self.time),
            duration: self.duration,
            title: self.title.clone(),
            link: self.link.clone(),
            attendees: self.attendees.clone(),
            path: None,
            series: self.id.clone(),
        }
    }
}
