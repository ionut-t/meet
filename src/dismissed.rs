//! Meetings hidden from the status bar with `meet dismiss`. Only the bar
//! reads this: the meeting files are left alone, so a dismissed meeting
//! still runs its full length in them.
//!
//! One line per dismissed meeting, its start and then what it is:
//!
//! ```text
//! 08-12-2026 10:00 standup.md
//! 08-12-2026 15:00 08-12-2026-1500-design-review.md
//! ```
//!
//! The start has a set number of spaces, so the rest of the line is the
//! name, spaces and all.
//!
//! A day of a recurring meeting is named by its series, so it stays
//! dismissed when `meet open` later writes a file for it, and the next day's
//! occurrence, with its own start, still shows.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use chrono::{NaiveDateTime, TimeDelta};

use crate::meeting::{Entry, format};

/// Lines older than this are dropped when the file is next written. Long
/// enough for a meeting that runs past midnight.
const KEEP: TimeDelta = TimeDelta::days(2);

type Key = (NaiveDateTime, String);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dismissed {
    keys: HashSet<Key>,
}

impl Dismissed {
    /// Reads the dismissed meetings from `path`. A missing file holds none,
    /// and a line that doesn't read back is skipped.
    pub fn load(path: &Path) -> io::Result<Dismissed> {
        let data = match fs::read_to_string(path) {
            Ok(data) => data,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Dismissed::default()),
            Err(err) => return Err(err),
        };

        let keys = data
            .lines()
            .filter_map(|line| {
                let (start, id) = split_start(line)?;
                let start = NaiveDateTime::parse_from_str(start, format::START).ok()?;
                Some((start, id.to_string())).filter(|(_, id)| !id.is_empty())
            })
            .collect();

        Ok(Dismissed { keys })
    }

    pub fn contains(&self, e: &Entry) -> bool {
        self.keys.contains(&key(e))
    }

    /// Adds `e` to the dismissed meetings in `path`.
    pub fn dismiss(path: &Path, e: &Entry, now: NaiveDateTime) -> io::Result<()> {
        let mut d = Dismissed::load(path)?;
        d.keys.insert(key(e));
        d.save(path, now)
    }

    /// Takes `e` out of the dismissed meetings in `path`, so it shows again.
    pub fn restore(path: &Path, e: &Entry, now: NaiveDateTime) -> io::Result<()> {
        let mut d = Dismissed::load(path)?;
        d.keys.remove(&key(e));
        d.save(path, now)
    }

    /// Writes the dismissed meetings to `path`, dropping the ones that are
    /// long over. The file is replaced in one step, so the status bar never
    /// reads it half written.
    fn save(mut self, path: &Path, now: NaiveDateTime) -> io::Result<()> {
        self.keys.retain(|(start, _)| *start >= now - KEEP);

        let mut keys: Vec<&Key> = self.keys.iter().collect();
        keys.sort();
        let content: String = keys
            .iter()
            .map(|(start, id)| format!("{} {id}\n", start.format(format::START)))
            .collect();

        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }

        let tmp = path.with_extension("tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, path)
    }
}

/// What names `e` on its day: its series for a day of a recurring meeting,
/// else its file's name, else its title. Line breaks would break the line,
/// so they become spaces.
fn key(e: &Entry) -> Key {
    let id = e
        .series
        .clone()
        .or_else(|| {
            e.path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| e.title.clone())
        .replace(['\r', '\n'], " ");

    (e.start, id)
}

/// Splits a line after its start, at the space that follows the start's
/// own spaces: `08-12-2026 10:00 my notes.md` → (`08-12-2026 10:00`,
/// `my notes.md`).
fn split_start(line: &str) -> Option<(&str, &str)> {
    let spaces_in_start = format::START.matches(' ').count();
    let (at, _) = line.match_indices(' ').nth(spaces_in_start)?;
    Some((&line[..at], &line[at + 1..]))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::NaiveDate;
    use tempfile::TempDir;

    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn standup(day: u32) -> Entry {
        Entry {
            start: at(day, 10, 0),
            duration: TimeDelta::minutes(15),
            title: "standup".into(),
            series: Some("standup.md".into()),
            ..Default::default()
        }
    }

    #[test]
    fn missing_file_dismisses_nothing() {
        let dir = TempDir::new().unwrap();
        let d = Dismissed::load(&dir.path().join("nope")).unwrap();
        assert!(!d.contains(&standup(8)));
    }

    #[test]
    fn dismisses_one_day_of_a_series() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("meet").join("dismissed");
        Dismissed::dismiss(&path, &standup(8), at(8, 10, 5)).unwrap();

        let d = Dismissed::load(&path).unwrap();
        assert!(d.contains(&standup(8)));
        assert!(!d.contains(&standup(9)), "the next day still shows");

        // The day file `meet open` writes is the same meeting.
        let opened = Entry {
            path: Some(PathBuf::from("/m/08-12-2026-1000-standup.md")),
            ..standup(8)
        };
        assert!(d.contains(&opened));

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "08-12-2026 10:00 standup.md\n"
        );
    }

    #[test]
    fn one_off_is_named_by_its_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("dismissed");
        let review = |file: &str| Entry {
            start: at(8, 15, 0),
            duration: TimeDelta::minutes(45),
            title: "review".into(),
            path: Some(PathBuf::from(file)),
            ..Default::default()
        };
        Dismissed::dismiss(&path, &review("/m/a.md"), at(8, 15, 5)).unwrap();

        let d = Dismissed::load(&path).unwrap();
        assert!(d.contains(&review("/m/a.md")));
        assert!(!d.contains(&review("/m/b.md")), "same time, other meeting");
    }

    #[test]
    fn restores_one_day() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("dismissed");
        Dismissed::dismiss(&path, &standup(7), at(8, 10, 5)).unwrap();
        Dismissed::dismiss(&path, &standup(8), at(8, 10, 5)).unwrap();
        Dismissed::restore(&path, &standup(8), at(8, 10, 6)).unwrap();

        let d = Dismissed::load(&path).unwrap();
        assert!(!d.contains(&standup(8)));
        assert!(d.contains(&standup(7)), "other days stay dismissed");
    }

    #[test]
    fn name_may_have_spaces() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("dismissed");
        let e = Entry {
            start: at(8, 15, 0),
            duration: TimeDelta::minutes(45),
            title: "design review".into(),
            path: Some(PathBuf::from("/m/my  notes.md")),
            ..Default::default()
        };
        Dismissed::dismiss(&path, &e, at(8, 15, 5)).unwrap();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "08-12-2026 15:00 my  notes.md\n"
        );
        assert!(Dismissed::load(&path).unwrap().contains(&e));
    }

    #[test]
    fn drops_old_lines_and_bad_ones() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("dismissed");
        fs::write(
            &path,
            "01-12-2026 10:00 standup.md\n\
             garbage\n\
             07-12-2026 10:00 standup.md\n",
        )
        .unwrap();

        let d = Dismissed::load(&path).unwrap();
        assert!(d.contains(&standup(7)));

        Dismissed::dismiss(&path, &standup(8), at(8, 10, 5)).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "07-12-2026 10:00 standup.md\n08-12-2026 10:00 standup.md\n"
        );
    }
}
