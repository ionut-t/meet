//! A recurring rule as one line, the way `meet add --every` takes it:
//!
//! ```text
//! [other | <N> weeks] <days> <HH:MM> [duration] <title words> [link] [@attendee ...]
//! ```
//!
//! `other` repeats it every other week and `<N> weeks` every N weeks.
//! The optional duration goes straight after the time (45m, 1h, 1h30m). A word
//! starting with http:// or https:// is the link and a word starting with @
//! is an attendee; every other word is part of the title.

use chrono::{NaiveTime, TimeDelta};
use thiserror::Error;

use super::Rule;
use super::weekdays::parse_every_words;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("want: <days> <HH:MM> [duration] <title>")]
    RuleShape,
    #[error("want: [day] <HH:MM> [duration] <title>")]
    AddShape,
    #[error("unknown day {day:?} in {spec:?}")]
    UnknownWeekday { day: String, spec: String },
    #[error("unknown day {0:?}: want today, tomorrow, a weekday or DD-MM-YYYY")]
    UnknownDay(String),
    #[error("missing time: want HH:MM")]
    MissingTime,
    #[error("bad time {0:?}: want HH:MM")]
    BadTime(String),
    #[error("bad duration {0:?}: want e.g. 45m, 1h or 1h30m")]
    BadDuration(String),
    #[error("bad repeat {0:?}: want days, other <days> or <N> weeks <days>, e.g. other tue")]
    BadEvery(String),
    #[error("missing title")]
    MissingTitle,
    #[error("more than one link")]
    TwoLinks,
}

/// Reads a recurring line.
pub fn parse_rule(line: &str) -> Result<Rule, ParseError> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    if fields.len() < 3 {
        return Err(ParseError::RuleShape);
    }

    let (weeks, days, used) = parse_every_words(&fields)?;
    let [clock, rest @ ..] = &fields[used..] else {
        return Err(ParseError::RuleShape);
    };

    if rest.is_empty() {
        return Err(ParseError::RuleShape);
    }

    let time = parse_clock(clock)?;
    let tail = parse_tail(rest)?;

    Ok(Rule {
        days,
        weeks,
        from: None,
        time,
        duration: tail.duration,
        title: tail.title,
        link: tail.link,
        attendees: tail.attendees,
        id: None,
    })
}

/// What follows the time in a rule or a `meet add`.
pub(super) struct Tail {
    pub duration: TimeDelta,
    pub title: String,
    pub link: Option<String>,
    pub attendees: Vec<String>,
}

pub(super) fn parse_tail(fields: &[&str]) -> Result<Tail, ParseError> {
    let (duration, rest) = match fields.split_first() {
        Some((first, rest)) => match parse_duration(first) {
            Ok(duration) => (duration, rest),
            Err(_) => (TimeDelta::zero(), fields),
        },
        None => (TimeDelta::zero(), fields),
    };

    let mut link = None;
    let mut attendees = Vec::new();
    let mut title = Vec::new();
    for &field in rest {
        if field.starts_with("https://") || field.starts_with("http://") {
            if link.is_some() {
                return Err(ParseError::TwoLinks);
            }

            link = Some(field.to_string());
        } else if let Some(name) = field.strip_prefix('@').filter(|n| !n.is_empty()) {
            attendees.push(name.to_string());
        } else {
            title.push(field);
        }
    }

    if title.is_empty() {
        return Err(ParseError::MissingTitle);
    }

    Ok(Tail {
        duration,
        title: title.join(" "),
        link,
        attendees,
    })
}

/// Reads a 24-hour time: 9:30 or 09:30.
pub fn parse_clock(s: &str) -> Result<NaiveTime, ParseError> {
    let bad = || ParseError::BadTime(s.to_string());
    let (h, m) = s.split_once(':').ok_or_else(bad)?;
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());

    if !(1..=2).contains(&h.len()) || m.len() != 2 || !digits(h) || !digits(m) {
        return Err(bad());
    }

    let hour = h.parse().map_err(|_| bad())?;
    let minute = m.parse().map_err(|_| bad())?;

    NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(bad)
}

/// Reads 45m, 1h or 1h30m. Zero is not a duration.
pub fn parse_duration(s: &str) -> Result<TimeDelta, ParseError> {
    let bad = || ParseError::BadDuration(s.to_string());
    let mut rest = s;
    let mut minutes: i64 = 0;

    for (unit, per) in [('h', 60), ('m', 1)] {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();

        if digits > 0 && rest[digits..].starts_with(unit) {
            let n: i64 = rest[..digits].parse().map_err(|_| bad())?;
            minutes = n
                .checked_mul(per)
                .and_then(|n| minutes.checked_add(n))
                .ok_or_else(bad)?;
            rest = &rest[digits + 1..];
        }
    }

    if !rest.is_empty() || minutes <= 0 {
        return Err(bad());
    }

    TimeDelta::try_minutes(minutes).ok_or_else(bad)
}

/// Writes `d` the way [`parse_duration`] reads it, rounded to the minute.
pub fn format_duration(d: TimeDelta) -> String {
    let total = (d.num_seconds() + 30).div_euclid(60);
    let (h, m) = (total / 60, total % 60);

    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m}m"),
    }
}

#[cfg(test)]
mod tests {
    use chrono::Weekday;

    use super::*;

    #[test]
    fn parses_rules() {
        let r = parse_rule("tue     15:00 1:1 with manager").unwrap();
        assert_eq!(r.title, "1:1 with manager");
        assert_eq!(r.duration, TimeDelta::zero());
        assert_eq!(r.time, NaiveTime::from_hms_opt(15, 0, 0).unwrap());
        assert!(r.days.has(Weekday::Tue));

        let r = parse_rule("mon-fri 9:30 15m standup https://meet.example/abc @ana @bob").unwrap();
        assert_eq!(r.title, "standup");
        assert_eq!(r.duration, TimeDelta::minutes(15));
        assert_eq!(r.time, NaiveTime::from_hms_opt(9, 30, 0).unwrap());
        assert_eq!(r.link.as_deref(), Some("https://meet.example/abc"));
        assert_eq!(r.attendees, ["ana", "bob"]);
    }

    #[test]
    fn rejects_bad_rules() {
        for bad in [
            "mon 15:00",                       // no title
            "mon 15:00 45m @ana",              // no title, only an attendee
            "someday 15:00 x",                 // bad days
            "mon 24:00 x",                     // bad hour
            "mon 15:7 x",                      // bad minute
            "mon 15:00 x https://a https://b", // two links
        ] {
            assert!(parse_rule(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn parses_every_few_weeks() {
        let r = parse_rule("other tue 15:00 30m 1:1 with manager").unwrap();
        assert_eq!((r.weeks, r.days.to_string().as_str()), (2, "tue"));
        assert_eq!(r.title, "1:1 with manager");

        let r = parse_rule("3 weeks mon,thu 9:00 planning").unwrap();
        assert_eq!((r.weeks, r.days.to_string().as_str()), (3, "mon,thu"));
        assert_eq!(r.title, "planning");

        let r = parse_rule("tue 15:00 other things").unwrap();
        assert_eq!((r.weeks, r.title.as_str()), (1, "other things"));

        for bad in [
            "other tue 15:00",
            "2 weeks tue 15:00",
            "other 15:00 x",
            "0 weeks tue 15:00 x",
        ] {
            assert!(parse_rule(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn durations_round_trip() {
        for (s, want) in [
            ("45m", TimeDelta::minutes(45)),
            ("1h", TimeDelta::hours(1)),
            ("1h30m", TimeDelta::minutes(90)),
        ] {
            let got = parse_duration(s).unwrap();
            assert_eq!(got, want, "{s}");
            assert_eq!(format_duration(got), s);
        }
        for bad in ["", "0m", "45", "1.5h", "30s", "1:1", "m", "30m1h"] {
            assert!(parse_duration(bad).is_err(), "{bad:?}");
        }
    }
}
