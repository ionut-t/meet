//! A meeting file is markdown with YAML frontmatter. The title comes from
//! the frontmatter or else from the first `#` heading, and the rest of the
//! body is free-form notes. Unknown keys are ignored.
//!
//! A one-off meeting has a date and time:
//!
//! ```text
//! ---
//! start: 08-12-2026 15:00
//! duration: 45m
//! link: https://…
//! attendees: [ana, bob]
//! ---
//!
//! # design review
//! ```
//!
//! A recurring one has `every` and a time only. The file that `meet open`
//! writes for one of its days names it in `series`:
//!
//! ```text
//! ---                            ---
//! every: weekdays                start: 08-12-2026 10:00
//! start: 10:00                   duration: 15m
//! duration: 15m                  series: standup.md
//! ---                            ---
//!
//! # standup                      # standup
//! ```
//!
//! `every` can also repeat it every other week (`every: other tue`) or every
//! few weeks (`every: 3 weeks tue`). That needs `from`, the first day it
//! falls on, as the weeks are counted from that one. `from` on its own is
//! the first day a weekly meeting can fall on:
//!
//! ```text
//! ---
//! every: other tue
//! start: 15:00
//! from: 08-12-2026
//! ---
//! ```

use std::fs;
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use thiserror::Error;
use yaml_serde::{Mapping, Value};

use super::FileError;
use crate::meeting::{
    Entry, ParseError, Rule, format, format_duration, format_every, parse_clock, parse_duration,
    parse_every,
};

const FENCE: &str = "---";

/// Why a meeting couldn't be read from, or written to, its file.
#[derive(Debug, Error)]
pub enum FormatError {
    #[error("no frontmatter: the file must start with ---")]
    NoFrontmatter,
    #[error("frontmatter has no closing ---")]
    Unclosed,
    #[error("frontmatter: {0}")]
    Yaml(#[from] yaml_serde::Error),
    #[error("frontmatter: want key: value lines")]
    NotMapping,
    #[error("frontmatter: {key} must be {want}")]
    BadValue {
        key: &'static str,
        want: &'static str,
    },
    #[error("frontmatter has no start")]
    NoStart,
    #[error("bad start {start:?}: want {want}")]
    BadStart { start: String, want: &'static str },
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("every: {0} needs from: add from: DD-MM-YYYY, a day it falls on")]
    EveryWithoutFrom(String),
    #[error("no title: add a # heading or a title key")]
    NoTitle,

    #[error("the title must be one non-empty line")]
    BadTitle,
    #[error("duration {0} isn't a whole number of minutes")]
    PartialMinute(TimeDelta),
    #[error("start must be on the minute")]
    StartMidMinute,
    #[error("the meeting would not read back the same")]
    NoRoundTrip,
}

/// What a meeting file holds.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Item {
    OneOff(Entry),
    Recurring(Rule),
}

/// Reads a meeting file. A one-off remembers its path; a recurring meeting
/// takes its file name as its id.
pub(super) fn read_file(path: &Path) -> Result<Item, FileError> {
    let data = fs::read_to_string(path).map_err(|err| FileError::new(path, err))?;
    let item = parse_file(&data).map_err(|err| FileError::new(path, err))?;

    Ok(match item {
        Item::OneOff(entry) => Item::OneOff(Entry {
            path: Some(path.to_path_buf()),
            ..entry
        }),
        Item::Recurring(rule) => Item::Recurring(Rule {
            id: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            ..rule
        }),
    })
}

fn parse_file(data: &str) -> Result<Item, FormatError> {
    let (front, body) = split_frontmatter(data)?;
    let front = Front::parse(front)?;

    let start = front.text("start")?.ok_or(FormatError::NoStart)?;
    let duration = match front.text("duration")? {
        Some(duration) => parse_duration(&duration)?,
        None => TimeDelta::zero(),
    };
    let title = front
        .text("title")?
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| first_heading(body))
        .ok_or(FormatError::NoTitle)?;
    let link = front.text("link")?;
    let attendees = front.list("attendees")?;

    let Some(every) = front.text("every")? else {
        let start = NaiveDateTime::parse_from_str(&start, format::START).map_err(|_| {
            FormatError::BadStart {
                start,
                want: "DD-MM-YYYY HH:MM",
            }
        })?;
        return Ok(Item::OneOff(Entry {
            start,
            duration,
            title,
            link,
            attendees,
            path: None,
            series: front.text("series")?,
        }));
    };

    let time = parse_clock(&start).map_err(|_| FormatError::BadStart {
        start,
        want: "HH:MM, as it recurs",
    })?;

    let (weeks, days) = parse_every(&every)?;

    let from = front
        .text("from")?
        .map(|from| {
            NaiveDate::parse_from_str(&from, format::DATE).map_err(|_| FormatError::BadValue {
                key: "from",
                want: "a date, DD-MM-YYYY",
            })
        })
        .transpose()?;

    if weeks > 1 && from.is_none() {
        return Err(FormatError::EveryWithoutFrom(every));
    }

    Ok(Item::Recurring(Rule {
        days,
        weeks,
        from,
        time,
        duration,
        title,
        link,
        attendees,
        id: None,
    }))
}

/// The frontmatter's keys. Empty frontmatter has none.
struct Front(Option<Mapping>);

impl Front {
    fn parse(front: &str) -> Result<Front, FormatError> {
        if front.trim().is_empty() {
            return Ok(Front(None));
        }
        match yaml_serde::from_str(front)? {
            Value::Mapping(map) => Ok(Front(Some(map))),
            Value::Null => Ok(Front(None)),
            _ => Err(FormatError::NotMapping),
        }
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.0.as_ref()?.get(key).filter(|v| !v.is_null())
    }

    /// A key's value as text, `None` when missing or empty. Like Go's YAML
    /// decoding into a string, numbers and booleans count as their text, so
    /// `duration: 90` reports a bad duration, not a type error.
    fn text(&self, key: &'static str) -> Result<Option<String>, FormatError> {
        self.get(key)
            .map(|v| {
                scalar(v).ok_or(FormatError::BadValue {
                    key,
                    want: "a single value",
                })
            })
            .transpose()
            .map(|s| s.filter(|s| !s.is_empty()))
    }

    fn list(&self, key: &'static str) -> Result<Vec<String>, FormatError> {
        let bad = || FormatError::BadValue {
            key,
            want: "a list of names",
        };
        match self.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Sequence(items)) => {
                items.iter().map(|v| scalar(v).ok_or_else(bad)).collect()
            }
            Some(_) => Err(bad()),
        }
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn split_frontmatter(data: &str) -> Result<(&str, &str), FormatError> {
    let is_fence = |line: &str| line.trim_end_matches([' ', '\r']) == FENCE;

    let data = data.strip_prefix('\u{feff}').unwrap_or(data);
    let (first, rest) = data.split_once('\n').unwrap_or((data, ""));
    if !is_fence(first) {
        return Err(FormatError::NoFrontmatter);
    }

    let mut i = 0;
    loop {
        let (line, next) = match rest[i..].find('\n') {
            Some(end) => (&rest[i..i + end], Some(i + end + 1)),
            None => (&rest[i..], None),
        };

        if is_fence(line) {
            return Ok((&rest[..i], next.map_or("", |n| &rest[n..])));
        }

        i = next.ok_or(FormatError::Unclosed)?;
    }
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
}

/// The file for a one-off entry.
pub(super) fn format_meeting(e: &Entry) -> Result<String, FormatError> {
    if e.start.second() != 0 || e.start.nanosecond() != 0 {
        return Err(FormatError::StartMidMinute);
    }
    let want = Entry {
        title: checked_title(&e.title)?,
        link: e.link.clone().filter(|l| !l.is_empty()),
        series: e.series.clone().filter(|s| !s.is_empty()),
        path: None,
        ..e.clone()
    };

    let mut keys = format!("start: {}\n", want.start.format(format::START));
    keys += &common_keys(want.duration, want.link.as_deref(), &want.attendees)?;
    if let Some(series) = &want.series {
        keys += &format!("series: {}\n", yaml_scalar(series, false));
    }

    let content = file(&keys, &want.title);
    match parse_file(&content) {
        Ok(Item::OneOff(back)) if back == want => Ok(content),
        _ => Err(FormatError::NoRoundTrip),
    }
}

/// The file for a recurring meeting.
pub(super) fn format_rule(r: &Rule) -> Result<String, FormatError> {
    if r.time.second() != 0 || r.time.nanosecond() != 0 {
        return Err(FormatError::StartMidMinute);
    }
    let want = Rule {
        title: checked_title(&r.title)?,
        link: r.link.clone().filter(|l| !l.is_empty()),
        id: None,
        ..r.clone()
    };

    let mut keys = format!(
        "every: {}\nstart: {}\n",
        format_every(want.weeks, want.days),
        want.time.format("%H:%M")
    );

    if let Some(from) = want.from {
        keys += &format!("from: {}\n", from.format(format::DATE));
    }

    keys += &common_keys(want.duration, want.link.as_deref(), &want.attendees)?;

    let content = file(&keys, &want.title);
    match parse_file(&content) {
        Ok(Item::Recurring(back)) if back == want => Ok(content),
        _ => Err(FormatError::NoRoundTrip),
    }
}

fn checked_title(title: &str) -> Result<String, FormatError> {
    let title = title.trim();
    if title.is_empty() || title.contains(['\r', '\n']) {
        return Err(FormatError::BadTitle);
    }
    Ok(title.to_string())
}

/// The keys both kinds of file share: `duration`, `link` and `attendees`.
fn common_keys(
    duration: TimeDelta,
    link: Option<&str>,
    attendees: &[String],
) -> Result<String, FormatError> {
    if duration < TimeDelta::zero()
        || duration.subsec_nanos() != 0
        || duration.num_seconds() % 60 != 0
    {
        return Err(FormatError::PartialMinute(duration));
    }

    let mut keys = String::new();
    if duration > TimeDelta::zero() {
        keys += &format!("duration: {}\n", format_duration(duration));
    }
    if let Some(link) = link {
        keys += &format!("link: {}\n", yaml_scalar(link, false));
    }
    if !attendees.is_empty() {
        let names: Vec<String> = attendees.iter().map(|a| yaml_scalar(a, true)).collect();
        keys += &format!("attendees: [{}]\n", names.join(", "));
    }
    Ok(keys)
}

fn file(keys: &str, title: &str) -> String {
    format!("{FENCE}\n{keys}{FENCE}\n\n# {title}\n\n")
}

/// Writes `s` as a YAML scalar: plain when that reads back as the same
/// string, single-quoted otherwise. In a flow sequence (`flow`), `:` also
/// needs quotes.
fn yaml_scalar(s: &str, flow: bool) -> String {
    let safe = |c: char| c.is_alphanumeric() || "-_./?=&%+~@".contains(c) || (!flow && c == ':');
    let plain = s.starts_with(char::is_alphanumeric)
        && s.chars().all(safe)
        && !s.ends_with(':')
        && yaml_serde::from_str::<Value>(s).ok() == Some(Value::String(s.to_string()));

    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}

/// The name for a one-off's file, without `.md`:
/// `06-12-2026-1500-design-review`.
pub(super) fn file_name(e: &Entry) -> String {
    let mut name = e.start.format(format::FILE_STAMP).to_string();
    let slug = slugify(&e.title);

    if !slug.is_empty() {
        name.push('-');
        name.push_str(&slug);
    }

    name
}

/// The name for a recurring meeting's file, without `.md`: `standup`. It
/// has no date, so it is read whatever the day; a title that would start it
/// with one gets `every-` in front.
pub(super) fn rule_file_name(r: &Rule) -> String {
    let slug = slugify(&r.title);
    if slug.is_empty() {
        return "every".to_string();
    }
    if super::date_prefix(&slug).is_some() {
        return format!("every-{slug}");
    }
    slug
}

fn slugify(s: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;

    for c in s.to_lowercase().chars() {
        if !c.is_alphanumeric() {
            dash = true;
            continue;
        }

        if dash && !slug.is_empty() {
            slug.push('-');
        }

        dash = false;
        slug.push(c);

        if slug.len() >= 50 {
            break;
        }
    }

    slug
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("1:1 with Bob"), "1-1-with-bob");
        assert_eq!(slugify("  Café — review!  "), "café-review");
        assert_eq!(slugify("!!!"), "");
        assert!(slugify("a very long title that goes on and on and on and on and on").len() <= 50);
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(
            yaml_scalar("https://meet.example/s", false),
            "https://meet.example/s"
        );
        assert_eq!(
            yaml_scalar("https://meet.example/s", true),
            "'https://meet.example/s'"
        );
        assert_eq!(yaml_scalar("ana", true), "ana");
        assert_eq!(yaml_scalar("true", false), "'true'");
        assert_eq!(yaml_scalar("123", false), "'123'");
        assert_eq!(yaml_scalar("it's", false), "'it''s'");
    }

    #[test]
    fn recurring_file_names_never_look_dated() {
        let rule = |title: &str| Rule {
            title: title.into(),
            ..crate::meeting::parse_rule("mon 10:00 x").unwrap()
        };
        assert_eq!(rule_file_name(&rule("Standup")), "standup");
        assert_eq!(
            rule_file_name(&rule("08-12-2026 kickoff")),
            "every-08-12-2026-kickoff"
        );
        assert_eq!(rule_file_name(&rule("!!!")), "every");
    }

    #[test]
    fn reads_both_kinds() {
        let recurring = parse_file(
            "---\nevery: mon,wed\nstart: 9:30\nduration: 30m\nattendees: [ana]\n---\n# sync\n",
        )
        .unwrap();
        let Item::Recurring(rule) = recurring else {
            panic!("{recurring:?}");
        };
        assert_eq!(rule.days.to_string(), "mon,wed");
        assert_eq!(rule.time.format("%H:%M").to_string(), "09:30");
        assert_eq!(
            (rule.title.as_str(), rule.attendees.as_slice()),
            ("sync", &["ana".to_string()][..])
        );

        assert_eq!((rule.weeks, rule.from), (1, None));

        let day = parse_file("---\nstart: 08-12-2026 10:00\nseries: standup.md\n---\n# standup\n")
            .unwrap();
        let Item::OneOff(entry) = day else {
            panic!("{day:?}");
        };
        assert_eq!(entry.series.as_deref(), Some("standup.md"));
    }

    #[test]
    fn every_few_weeks_round_trips() {
        let rule = Rule {
            weeks: 2,
            from: NaiveDate::from_ymd_opt(2026, 12, 8),
            ..crate::meeting::parse_rule("tue 15:00 30m 1:1").unwrap()
        };
        let content = format_rule(&rule).unwrap();
        assert_eq!(
            content,
            "---\nevery: other tue\nstart: 15:00\nfrom: 08-12-2026\nduration: 30m\n---\n\n# 1:1\n\n"
        );
        assert_eq!(parse_file(&content).unwrap(), Item::Recurring(rule.clone()));

        // A start day alone, every week.
        let from_only = Rule {
            weeks: 1,
            ..rule.clone()
        };
        assert!(
            format_rule(&from_only)
                .unwrap()
                .starts_with("---\nevery: tue\nstart: 15:00\nfrom: 08-12-2026\n")
        );

        // Every few weeks.
        let three = Rule {
            weeks: 3,
            ..rule.clone()
        };
        let content = format_rule(&three).unwrap();
        assert!(
            content.starts_with("---\nevery: 3 weeks tue\n"),
            "{content}"
        );
        assert_eq!(parse_file(&content).unwrap(), Item::Recurring(three));

        // Weeks with nothing to count from can't be written or read.
        let no_from = Rule { from: None, ..rule };
        assert!(format_rule(&no_from).is_err());
        for bad in [
            "---\nevery: other tue\nstart: 15:00\n---\n# x\n",
            "---\nevery: 0 weeks tue\nstart: 15:00\nfrom: 08-12-2026\n---\n# x\n",
            "---\nevery: other\nstart: 15:00\nfrom: 08-12-2026\n---\n# x\n",
            "---\nevery: tue\nstart: 15:00\nfrom: 2026-12-08\n---\n# x\n",
        ] {
            assert!(parse_file(bad).is_err(), "{bad:?}");
        }
    }
}
