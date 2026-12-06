//! Loads and saves meet's schedule. [`Store`] is the seam where sync between
//! machines can go later; [`Files`] is the only implementation.

mod markdown;

use std::error::Error as StdError;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{Days, NaiveDate, NaiveDateTime, TimeDelta};
use thiserror::Error;

use crate::meeting::{Entry, Rule, Schedule, format};

pub use markdown::FormatError;
use markdown::Item;

/// Reads the schedule and records new one-off entries and recurring rules.
pub trait Store {
    /// The recurring rules and the one-off entries that may overlap
    /// `[from, to)`; `None` leaves that end open. It may return entries
    /// outside the range, so filter with [`Schedule::between`].
    ///
    /// Whatever parsed is returned even when something didn't, alongside a
    /// [`FileError`] for each bad file or line, so one typo doesn't hide the
    /// rest of the day.
    fn load(
        &self,
        from: Option<NaiveDateTime>,
        to: Option<NaiveDateTime>,
    ) -> (Schedule, Vec<FileError>);

    /// Saves a one-off entry and returns where it went.
    fn add(&self, entry: &Entry) -> Result<PathBuf, AddError>;

    /// Saves a recurring rule and returns where it went. The rule's id is
    /// ignored: the store gives it one.
    fn add_rule(&self, rule: &Rule) -> Result<PathBuf, AddError>;
}

/// A file that couldn't be read.
#[derive(Debug)]
pub struct FileError {
    pub path: PathBuf,
    pub source: Box<dyn StdError + Send + Sync>,
}

impl FileError {
    fn new(path: &Path, source: impl Into<Box<dyn StdError + Send + Sync>>) -> FileError {
        FileError {
            path: path.to_path_buf(),
            source: source.into(),
        }
    }

    /// The file's name: `standup.md`.
    pub fn short_location(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.source)
    }
}

impl StdError for FileError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(self.source.as_ref())
    }
}

#[derive(Debug, Error)]
pub enum AddError {
    #[error(transparent)]
    Format(#[from] FormatError),
    #[error("{}: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },
}

/// Keeps every meeting in its own markdown file in `meetings_dir`: one-offs
/// named by date and time, recurring meetings by title alone. A missing
/// directory counts as empty.
#[derive(Debug, Clone)]
pub struct Files {
    pub meetings_dir: PathBuf,
}

impl Store for Files {
    fn load(
        &self,
        from: Option<NaiveDateTime>,
        to: Option<NaiveDateTime>,
    ) -> (Schedule, Vec<FileError>) {
        let mut schedule = Schedule::default();
        let mut errors = Vec::new();

        match self.meeting_files(from, to) {
            Ok(names) => {
                for name in names {
                    match markdown::read_file(&self.meetings_dir.join(name)) {
                        Ok(Item::OneOff(entry)) => schedule.one_offs.push(entry),
                        Ok(Item::Recurring(rule)) => schedule.rules.push(rule),
                        Err(err) => errors.push(err),
                    }
                }
            }
            Err(err) => errors.push(err),
        }
        (schedule, errors)
    }

    fn add(&self, entry: &Entry) -> Result<PathBuf, AddError> {
        let content = markdown::format_meeting(entry)?;
        self.create(&markdown::file_name(entry), &content)
    }

    fn add_rule(&self, rule: &Rule) -> Result<PathBuf, AddError> {
        let content = markdown::format_rule(rule)?;
        self.create(&markdown::rule_file_name(rule), &content)
    }
}

impl Files {
    /// Writes `content` to a new file named `base.md` in `meetings_dir`, or
    /// `base-2.md` and so on when that is taken. Never overwrites.
    fn create(&self, base: &str, content: &str) -> Result<PathBuf, AddError> {
        let io_err = |path: &Path| {
            let path = path.to_path_buf();
            move |source| AddError::Io { path, source }
        };

        fs::create_dir_all(&self.meetings_dir).map_err(io_err(&self.meetings_dir))?;

        let mut n = 1;
        loop {
            let name = match n {
                1 => format!("{base}.md"),
                n => format!("{base}-{n}.md"),
            };
            n += 1;
            let path = self.meetings_dir.join(name);
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(io_err(&path)(err)),
            };

            if let Err(err) = file
                .write_all(content.as_bytes())
                .and_then(|()| file.flush())
            {
                drop(file);
                let _ = fs::remove_file(&path); // best effort: the write error matters more
                return Err(io_err(&path)(err));
            }

            return Ok(path);
        }
    }

    /// The `.md` files in `meetings_dir` that may hold an entry overlapping
    /// `[from, to)`. A file whose name starts with a date is skipped without
    /// being opened when that date is out of range, which keeps status fast
    /// however many past meetings pile up. The date before `from` still
    /// counts, for an entry that runs past midnight.
    fn meeting_files(
        &self,
        from: Option<NaiveDateTime>,
        to: Option<NaiveDateTime>,
    ) -> Result<Vec<String>, FileError> {
        let dir = &self.meetings_dir;
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(FileError::new(dir, err)),
        };

        let first = from.map(|from| {
            let date = from.date();
            date.checked_sub_days(Days::new(1)).unwrap_or(date)
        });

        // to is exclusive: a range ending at midnight doesn't reach the next
        // day.
        let last = to.map(|to| (to - TimeDelta::nanoseconds(1)).date());

        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|err| FileError::new(dir, err))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue; // not UTF-8: not one of ours
            };

            if name.starts_with('.') || !name.ends_with(".md") {
                continue;
            }

            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }

            if let Some(date) = date_prefix(&name)
                && (first.is_some_and(|first| date < first) || last.is_some_and(|last| date > last))
            {
                continue;
            }

            names.push(name);
        }

        names.sort();
        Ok(names)
    }
}

/// The date a file name starts with: `08-12-2026-1500-design-review.md`.
///
/// It counts only when it is written exactly as meet writes it, so a name
/// chrono would read loosely (`8-12-2026-…`) is treated as undated and
/// always opened, never wrongly skipped.
fn date_prefix(name: &str) -> Option<NaiveDate> {
    let (date, rest) = NaiveDate::parse_and_remainder(name, format::DATE).ok()?;
    let prefix = &name[..name.len() - rest.len()];
    (date.format(format::DATE).to_string() == prefix).then_some(date)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use tempfile::TempDir;

    use super::*;

    fn files() -> (TempDir, Files) {
        let dir = TempDir::new().unwrap();
        let files = Files {
            meetings_dir: dir.path().join("meetings"),
        };
        (dir, files)
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn load_all(f: &Files) -> (Schedule, Vec<FileError>) {
        f.load(None, None)
    }

    #[test]
    fn date_prefix_is_strict() {
        let dec8 = NaiveDate::from_ymd_opt(2026, 12, 8);
        assert_eq!(date_prefix("08-12-2026-1500-design-review.md"), dec8);
        assert_eq!(date_prefix("08-12-2026.md"), dec8);
        for name in [
            "8-12-2026-x.md",
            "31-02-2026-x.md",
            "2026-12-08-x.md",
            "undated.md",
            "",
        ] {
            assert_eq!(date_prefix(name), None, "{name:?}");
        }
    }

    #[test]
    fn missing_is_empty() {
        let (_dir, f) = files();
        let (s, errors) = load_all(&f);
        assert!(errors.is_empty());
        assert_eq!(s, Schedule::default());
    }

    #[test]
    fn loads_a_meeting() {
        let (_dir, f) = files();
        let path = f.meetings_dir.join("08-12-2026-1500-design-review.md");
        write(
            &path,
            "---
start: 08-12-2026 15:00
duration: 45m
link: https://meet.example/a#b
attendees: [ana, bob]
tags: [whatever]
---

Some text before the heading.

# design review

## agenda
- item
",
        );

        let (s, errors) = load_all(&f);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            s.one_offs,
            [Entry {
                start: at(8, 15, 0),
                duration: TimeDelta::minutes(45),
                title: "design review".into(),
                link: Some("https://meet.example/a#b".into()),
                attendees: vec!["ana".into(), "bob".into()],
                path: Some(path),
                series: None,
            }]
        );
    }

    #[test]
    fn title_key_wins_over_heading() {
        let (_dir, f) = files();
        write(
            &f.meetings_dir.join("x.md"),
            "---\ntitle: from key\nstart: 08-12-2026 09:00\n---\n# from heading\n",
        );
        let (s, errors) = load_all(&f);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(s.one_offs[0].title, "from key");
    }

    #[test]
    fn bad_meeting_files_do_not_hide_good_ones() {
        let cases = [
            ("no-frontmatter.md", "# hi\n"),
            ("unclosed.md", "---\nstart: 08-12-2026 09:00\n# hi\n"),
            ("no-start.md", "---\nduration: 1h\n---\n# hi\n"),
            ("bad-start.md", "---\nstart: 08-12-2026\n---\n# hi\n"),
            (
                "bad-duration.md",
                "---\nstart: 08-12-2026 09:00\nduration: 90\n---\n# hi\n",
            ),
            ("no-title.md", "---\nstart: 08-12-2026 09:00\n---\nnotes\n"),
            ("bad-yaml.md", "---\nstart: [\n---\n# hi\n"),
        ];
        for (name, content) in cases {
            let (_dir, f) = files();
            write(
                &f.meetings_dir.join("08-12-2026-0900-ok.md"),
                "---\nstart: 08-12-2026 09:00\n---\n# ok\n",
            );
            write(&f.meetings_dir.join(name), content);

            let (s, errors) = load_all(&f);
            assert_eq!(s.one_offs.len(), 1, "{name}: the good file still loads");
            assert_eq!(errors.len(), 1, "{name}: {errors:?}");
            assert_eq!(errors[0].short_location(), name);
        }
    }

    #[test]
    fn skips_other_files() {
        let (_dir, f) = files();
        write(
            &f.meetings_dir.join("a.md"),
            "---\nstart: 08-12-2026 09:00\n---\n# ok\n",
        );
        write(&f.meetings_dir.join(".hidden.md"), "junk");
        write(&f.meetings_dir.join("notes.txt"), "junk");
        write(&f.meetings_dir.join("sub").join("b.md"), "junk");

        let (s, errors) = load_all(&f);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(s.one_offs.len(), 1);
    }

    #[test]
    fn skips_dated_files_out_of_range() {
        let (_dir, f) = files();
        // Broken on purpose: an error proves the file was opened.
        for name in [
            "01-12-2026-0900-old.md",
            "07-12-2026-2330-yesterday.md",
            "08-12-2026-0900-today.md",
            "09-12-2026-0900-tomorrow.md",
            "undated.md",
        ] {
            write(&f.meetings_dir.join(name), "broken");
        }

        let (_, errors) = f.load(Some(at(8, 10, 0)), Some(at(9, 0, 0)));
        let opened: Vec<String> = errors.iter().map(FileError::short_location).collect();
        assert_eq!(
            opened,
            [
                "07-12-2026-2330-yesterday.md", // the day before stays, for meetings past midnight
                "08-12-2026-0900-today.md",
                "undated.md", // files without a date are always read
            ]
        );
    }

    #[test]
    fn loads_recurring_meetings() {
        let (_dir, f) = files();
        write(
            &f.meetings_dir.join("standup.md"),
            "---\nevery: mon-fri\nstart: 10:00\nduration: 15m\nlink: https://meet.example/s\n---\n# standup\n",
        );
        write(
            &f.meetings_dir.join("broken.md"),
            "---\nevery: someday\nstart: 9:00\n---\n# broken\n",
        );
        write(
            &f.meetings_dir.join("dated.md"),
            "---\nevery: mon\nstart: 08-12-2026 09:00\n---\n# dated\n",
        );

        // Undated, so read whatever the range.
        let (s, errors) = f.load(Some(at(8, 10, 0)), Some(at(9, 0, 0)));
        assert_eq!(s.one_offs, []);
        assert_eq!(
            s.rules,
            [Rule {
                id: Some("standup.md".into()),
                ..crate::meeting::parse_rule("mon-fri 10:00 15m standup https://meet.example/s")
                    .unwrap()
            }]
        );
        let bad: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(
            bad[0].ends_with("broken.md: unknown day \"someday\" in \"someday\""),
            "{bad:?}"
        );
        assert!(
            bad[1].ends_with("dated.md: bad start \"08-12-2026 09:00\": want HH:MM, as it recurs"),
            "{bad:?}"
        );
    }

    #[test]
    fn add_writes_a_file_that_loads_back() {
        let (_dir, f) = files();
        let mut e = Entry {
            start: at(8, 15, 0),
            duration: TimeDelta::minutes(90),
            title: "Design review: Q1 / plans".into(),
            link: Some("https://meet.example/a b: #c".into()),
            attendees: vec!["ana".into()],
            path: None,
            series: Some("standup.md".into()),
        };

        let path = f.add(&e).unwrap();
        assert_eq!(
            path,
            f.meetings_dir
                .join("08-12-2026-1500-design-review-q1-plans.md")
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "---
start: 08-12-2026 15:00
duration: 1h30m
link: 'https://meet.example/a b: #c'
attendees: [ana]
series: standup.md
---

# Design review: Q1 / plans

"
        );

        let (s, errors) = load_all(&f);
        assert!(errors.is_empty(), "{errors:?}");
        e.path = Some(path);
        assert_eq!(s.one_offs, [e]);
    }

    #[test]
    fn add_rule_writes_a_file_that_loads_back() {
        let (_dir, f) = files();
        let rule = crate::meeting::parse_rule(
            "mon-fri 9:30 15m Standup: team https://meet.example/s @ana",
        )
        .unwrap();

        let path = f.add_rule(&rule).unwrap();
        assert_eq!(path, f.meetings_dir.join("standup-team.md"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "---
every: weekdays
start: 09:30
duration: 15m
link: https://meet.example/s
attendees: [ana]
---

# Standup: team

"
        );

        let (s, errors) = load_all(&f);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            s.rules,
            [Rule {
                id: Some("standup-team.md".into()),
                ..rule
            }]
        );
    }

    #[test]
    fn add_rule_does_not_overwrite() {
        let (_dir, f) = files();
        let rule = crate::meeting::parse_rule("mon 10:00 sync").unwrap();
        let first = f.add_rule(&rule).unwrap();
        let second = f.add_rule(&rule).unwrap();
        assert_eq!(first.file_name().unwrap(), "sync.md");
        assert_eq!(second.file_name().unwrap(), "sync-2.md");
    }

    #[test]
    fn add_rule_rejects_bad_rules() {
        let rule = crate::meeting::parse_rule("fri 16:00 retro").unwrap();
        let cases = [
            (
                "two-line title",
                Rule {
                    title: "a\nb".into(),
                    ..rule.clone()
                },
            ),
            (
                "no days",
                Rule {
                    days: Default::default(),
                    ..rule.clone()
                },
            ),
            (
                "time mid-minute",
                Rule {
                    time: chrono::NaiveTime::from_hms_opt(16, 0, 30).unwrap(),
                    ..rule.clone()
                },
            ),
        ];
        for (name, rule) in cases {
            let (_dir, f) = files();
            assert!(f.add_rule(&rule).is_err(), "{name}");
            assert!(!f.meetings_dir.exists(), "{name}: nothing written");
        }
    }

    #[test]
    fn add_does_not_overwrite() {
        let (_dir, f) = files();
        let e = Entry {
            start: at(8, 15, 0),
            title: "sync".into(),
            ..Default::default()
        };

        let first = f.add(&e).unwrap();
        let second = f.add(&e).unwrap();
        assert_eq!(first.file_name().unwrap(), "08-12-2026-1500-sync.md");
        assert_eq!(second.file_name().unwrap(), "08-12-2026-1500-sync-2.md");
    }

    #[test]
    fn add_rejects_bad_entries() {
        let start = at(8, 15, 0);
        let entry = |title: &str| Entry {
            start,
            title: title.into(),
            ..Default::default()
        };
        let cases = [
            ("empty title", entry(" ")),
            ("two-line title", entry("a\nb")),
            (
                "partial minute",
                Entry {
                    duration: TimeDelta::seconds(90),
                    ..entry("x")
                },
            ),
            (
                "start mid-minute",
                Entry {
                    start: start + TimeDelta::seconds(1),
                    ..entry("x")
                },
            ),
        ];
        for (name, e) in cases {
            let (_dir, f) = files();
            assert!(f.add(&e).is_err(), "{name}");
            assert!(!f.meetings_dir.exists(), "{name}: nothing written");
        }
    }
}
