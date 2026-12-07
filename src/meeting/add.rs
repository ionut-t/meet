use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime};

use super::line::parse_tail;
use super::weekdays::day_name;
use super::{Entry, ParseError, format, parse_clock};

/// Reads the words of `meet add`:
///
/// ```text
/// [day] <HH:MM> [duration] <title words> [link] [@attendee ...]
/// ```
///
/// `day` is today (the default), tomorrow, a weekday name (mon or monday) or
/// a date (06-12-2026). A weekday means the next one; today counts only when
/// the time hasn't passed yet.
pub fn parse_add<S: AsRef<str>>(args: &[S], now: NaiveDateTime) -> Result<Entry, ParseError> {
    // Words may come one per argument or several in one quoted argument.
    let fields: Vec<&str> = args
        .iter()
        .flat_map(|a| a.as_ref().split_whitespace())
        .collect();

    let Some(&first) = fields.first() else {
        return Err(ParseError::AddShape);
    };

    let (day_word, fields) = match parse_clock(first) {
        Ok(_) => ("today", &fields[..]),
        Err(_) => (first, &fields[1..]),
    };

    let Some((clock, rest)) = fields.split_first() else {
        return Err(ParseError::MissingTime);
    };

    let time = parse_clock(clock)?;
    if rest.is_empty() {
        return Err(ParseError::MissingTitle);
    }

    let tail = parse_tail(rest)?;

    let day = resolve_day(day_word, time, now)?;

    Ok(Entry {
        start: day.and_time(time),
        duration: tail.duration,
        title: tail.title,
        link: tail.link,
        attendees: tail.attendees,
        path: None,
        series: None,
    })
}

/// Reads a day word the way `meet add` does: today, tomorrow, a weekday
/// (the next one, today only if `time` hasn't passed) or a date.
pub fn resolve_day(
    word: &str,
    time: NaiveTime,
    now: NaiveDateTime,
) -> Result<NaiveDate, ParseError> {
    let today = now.date();
    let lower = word.to_lowercase();
    match lower.as_str() {
        "today" => Ok(today),
        "tomorrow" => Ok(today + Days::new(1)),
        _ => {
            if let Ok(date) = NaiveDate::parse_from_str(word, format::DATE) {
                return Ok(date);
            }

            let day = day_name(&lower).ok_or_else(|| ParseError::UnknownDay(word.to_string()))?;
            let mut ahead =
                (7 + day.num_days_from_sunday() - now.weekday().num_days_from_sunday()) % 7;

            if ahead == 0 && today.and_time(time) <= now {
                ahead = 7;
            }

            Ok(today + Days::new(ahead.into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    /// December 2026: the 7th is a Monday.
    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn resolves_days() {
        let now = at(8, 10, 0); // Tuesday 8 December, 10:00
        let jan4 = NaiveDate::from_ymd_opt(2027, 1, 4)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let cases: &[(&[&str], NaiveDateTime)] = &[
            (&["15:00", "review"], at(8, 15, 0)),
            (&["today", "9:00", "review"], at(8, 9, 0)), // past times are allowed
            (&["tomorrow", "9:30", "review"], at(9, 9, 30)),
            (&["fri", "11:00", "review"], at(11, 11, 0)),
            (&["Friday", "11:00", "review"], at(11, 11, 0)),
            (&["tue", "15:00", "review"], at(8, 15, 0)), // later today
            (&["tue", "9:00", "review"], at(15, 9, 0)),  // passed: next week
            (&["mon", "9:00", "review"], at(14, 9, 0)),
            (&["04-01-2027", "9:00", "review"], jan4),
        ];
        for (args, start) in cases {
            let e = parse_add(args, now).unwrap_or_else(|err| panic!("{args:?}: {err}"));
            assert_eq!(e.start, *start, "{args:?}");
        }
    }

    #[test]
    fn one_quoted_argument_works() {
        let e = parse_add(
            &["tomorrow 15:00 45m design review https://x @ana"],
            at(8, 10, 0),
        )
        .unwrap();
        assert_eq!(
            e,
            Entry {
                start: at(9, 15, 0),
                duration: TimeDelta::minutes(45),
                title: "design review".into(),
                link: Some("https://x".into()),
                attendees: vec!["ana".into()],
                path: None,
                series: None,
            }
        );
    }

    #[test]
    fn rejects_bad_args() {
        let bad: &[&[&str]] = &[
            &[],
            &["tomorrow"],
            &["15:00"],
            &["15:00", "45m"],
            &["someday", "15:00", "x"],
            &["monx", "15:00", "x"],
            &["tomorrow", "review", "15:00"],
        ];
        for args in bad {
            assert!(parse_add(args, at(8, 10, 0)).is_err(), "{args:?}");
        }
    }
}
