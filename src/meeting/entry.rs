use std::path::PathBuf;

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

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

/// A recurring entry: the same clock time on a set of weekdays, every week
/// or every few weeks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub days: Weekdays,
    /// Every how many weeks it repeats: 1 for every week, 2 for every other.
    pub weeks: u32,
    /// The first day it can fall on. With `weeks` above 1, the weeks are
    /// counted from the one this day is in, so it is on that week.
    pub from: Option<NaiveDate>,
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
    /// Whether the rule falls on `date`. Weeks start on Monday.
    pub fn occurs_on(&self, date: NaiveDate) -> bool {
        if !self.days.has(date.weekday()) {
            return false;
        }

        let Some(from) = self.from else {
            return true;
        };

        if date < from {
            return false;
        }

        let weeks = (monday(date) - monday(from)) / 7;
        weeks % i64::from(self.weeks.max(1)) == 0
    }

    /// The first day on or after `now`'s whose occurrence hasn't started by
    /// `now`, ignoring `weeks` and `from`: where a new rule's count starts.
    /// `None` when the rule has no days.
    pub fn first_day_after(&self, now: NaiveDateTime) -> Option<NaiveDate> {
        now.date()
            .iter_days()
            .take(8)
            .find(|d| self.days.has(d.weekday()) && d.and_time(self.time) > now)
    }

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

/// The Monday of `date`'s week, as a day number.
fn monday(date: NaiveDate) -> i64 {
    i64::from(date.num_days_from_ce()) - i64::from(date.weekday().num_days_from_monday())
}
