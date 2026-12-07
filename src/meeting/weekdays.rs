use std::fmt;

use chrono::Weekday;

use super::ParseError;

/// A set of days of the week, one bit per day counted from Sunday.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Weekdays(u8);

impl Weekdays {
    pub const ALL: Weekdays = Weekdays(0b111_1111);

    /// Whether `day` is in the set.
    pub fn has(self, day: Weekday) -> bool {
        self.0 & (1 << day.num_days_from_sunday()) != 0
    }

    fn with(self, day: Weekday) -> Weekdays {
        Weekdays(self.0 | 1 << day.num_days_from_sunday())
    }
}

/// Writes the set the way [`parse_weekdays`] reads it: `daily`, `weekdays`,
/// `weekends`, or day names and ranges from Monday on (`mon,wed-fri`).
impl fmt::Display for Weekdays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MON_FRI: Weekdays = Weekdays(0b011_1110);
        const SAT_SUN: Weekdays = Weekdays(0b100_0001);
        match *self {
            Weekdays::ALL => return f.write_str("daily"),
            MON_FRI => return f.write_str("weekdays"),
            SAT_SUN => return f.write_str("weekends"),
            _ => {}
        }

        let short = |day: Weekday| NAMES[day.num_days_from_sunday() as usize].0;
        let week = [
            Weekday::Mon,
            Weekday::Tue,
            Weekday::Wed,
            Weekday::Thu,
            Weekday::Fri,
            Weekday::Sat,
            Weekday::Sun,
        ];

        let mut parts = Vec::new();
        let mut i = 0;
        while i < week.len() {
            if !self.has(week[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i + 1 < week.len() && self.has(week[i + 1]) {
                i += 1;
            }
            match i - start {
                0 => parts.push(short(week[start]).to_string()),
                // Two days read better as a list than as a range.
                1 => parts.push(format!("{},{}", short(week[start]), short(week[i]))),
                _ => parts.push(format!("{}-{}", short(week[start]), short(week[i]))),
            }
            i += 1;
        }
        f.write_str(&parts.join(","))
    }
}

const NAMES: [(&str, &str, Weekday); 7] = [
    ("sun", "sunday", Weekday::Sun),
    ("mon", "monday", Weekday::Mon),
    ("tue", "tuesday", Weekday::Tue),
    ("wed", "wednesday", Weekday::Wed),
    ("thu", "thursday", Weekday::Thu),
    ("fri", "friday", Weekday::Fri),
    ("sat", "saturday", Weekday::Sat),
];

/// Reads a lowercase short day name: mon, tue, ...
fn short_day(name: &str) -> Option<Weekday> {
    NAMES
        .iter()
        .find(|(short, _, _)| *short == name)
        .map(|n| n.2)
}

/// Reads a lowercase day name, short or full: mon or monday.
pub(super) fn day_name(name: &str) -> Option<Weekday> {
    NAMES
        .iter()
        .find(|(short, full, _)| *short == name || *full == name)
        .map(|n| n.2)
}

/// Reads a day spec: a comma-separated list of day names (mon, tue, ...)
/// and ranges (mon-fri, or fri-mon across the weekend), or one of daily,
/// weekdays and weekends.
pub fn parse_weekdays(spec: &str) -> Result<Weekdays, ParseError> {
    let lower = spec.to_lowercase();
    match lower.as_str() {
        "daily" => return Ok(Weekdays::ALL),
        "weekdays" => return parse_weekdays("mon-fri"),
        "weekends" => return parse_weekdays("sat,sun"),
        _ => {}
    }

    let unknown = |day: &str| ParseError::UnknownWeekday {
        day: day.to_string(),
        spec: spec.to_string(),
    };

    let mut days = Weekdays::default();
    for part in lower.split(',') {
        let (first, last) = match part.split_once('-') {
            Some((first, last)) => (first, Some(last)),
            None => (part, None),
        };

        let from = short_day(first).ok_or_else(|| unknown(first))?;
        let Some(last) = last else {
            days = days.with(from);
            continue;
        };
        let to = short_day(last).ok_or_else(|| unknown(last))?;
        let mut day = from;

        loop {
            days = days.with(day);
            if day == to {
                break;
            }
            day = day.succ();
        }
    }

    Ok(days)
}

/// Reads a whole `every` spec, as in a recurring meeting's file: a day spec
/// (`tue`), every other week (`other tue`) or every few weeks
/// (`3 weeks mon,thu`). Returns how many weeks apart it repeats, and on
/// which days.
pub fn parse_every(spec: &str) -> Result<(u32, Weekdays), ParseError> {
    let words: Vec<&str> = spec.split_whitespace().collect();
    match parse_every_words(&words)? {
        (weeks, days, used) if used == words.len() => Ok((weeks, days)),
        _ => Err(ParseError::BadEvery(spec.to_string())),
    }
}

/// Reads an `every` spec from the start of `words`, as [`parse_every`]
/// does, and says how many words it took.
pub(super) fn parse_every_words(words: &[&str]) -> Result<(u32, Weekdays, usize), ParseError> {
    let bad = || ParseError::BadEvery(words[..words.len().min(3)].join(" "));
    match words {
        [other, days, ..] if other.eq_ignore_ascii_case("other") => {
            Ok((2, parse_weekdays(days)?, 2))
        }
        [n, unit, days, ..] if ["week", "weeks"].contains(&unit.to_lowercase().as_str()) => {
            let digits = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
            let weeks = n
                .parse()
                .ok()
                .filter(|&w| digits && w > 0)
                .ok_or_else(bad)?;
            Ok((weeks, parse_weekdays(days)?, 3))
        }
        [days, ..] => Ok((1, parse_weekdays(days)?, 1)),
        [] => Err(bad()),
    }
}

/// Writes what [`parse_every`] reads: `tue`, `other tue`, `3 weeks tue`.
pub fn format_every(weeks: u32, days: Weekdays) -> String {
    match weeks {
        1 => days.to_string(),
        2 => format!("other {days}"),
        n => format!("{n} weeks {days}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Weekday::*;

    #[test]
    fn parses_specs() {
        let cases: &[(&str, &[Weekday])] = &[
            ("mon", &[Mon]),
            ("mon-fri", &[Mon, Tue, Wed, Thu, Fri]),
            ("weekdays", &[Mon, Tue, Wed, Thu, Fri]),
            ("fri-mon", &[Fri, Sat, Sun, Mon]),
            ("mon,wed,fri", &[Mon, Wed, Fri]),
            ("Tue,Thu", &[Tue, Thu]),
            ("weekends", &[Sat, Sun]),
            ("daily", &[Sun, Mon, Tue, Wed, Thu, Fri, Sat]),
        ];
        for (spec, want) in cases {
            let days = parse_weekdays(spec).unwrap();
            for (_, _, day) in NAMES {
                assert_eq!(want.contains(&day), days.has(day), "{spec} {day}");
            }
        }
    }

    #[test]
    fn writes_what_it_reads() {
        for (spec, want) in [
            ("mon-fri", "weekdays"),
            ("sat,sun", "weekends"),
            ("sun-sat", "daily"),
            ("mon,wed,fri", "mon,wed,fri"),
            ("tue-thu", "tue-thu"),
            ("mon,tue", "mon,tue"),
            ("fri-mon", "mon,fri-sun"),
        ] {
            assert_eq!(parse_weekdays(spec).unwrap().to_string(), want, "{spec}");
        }

        // Every non-empty set reads back as itself.
        for bits in 1..=0b111_1111 {
            let days = Weekdays(bits);
            assert_eq!(parse_weekdays(&days.to_string()), Ok(days), "{days}");
        }
    }

    #[test]
    fn reads_and_writes_every() {
        let tue = parse_weekdays("tue").unwrap();
        for (spec, weeks, written) in [
            ("tue", 1, "tue"),
            ("other tue", 2, "other tue"),
            ("Other  tue", 2, "other tue"),
            ("2 weeks tue", 2, "other tue"),
            ("3 weeks tue", 3, "3 weeks tue"),
            ("1 week tue", 1, "tue"),
        ] {
            assert_eq!(parse_every(spec), Ok((weeks, tue)), "{spec}");
            assert_eq!(format_every(weeks, tue), written, "{spec}");
        }
        for bad in [
            "",
            "other",
            "2 weeks",
            "0 weeks tue",
            "-2 weeks tue",
            "+2 weeks tue",
            "x weeks tue",
            "99999999999 weeks tue",
            "2 days tue",
            "tue other",
            "other tue thu",
        ] {
            assert!(parse_every(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rejects_bad_specs() {
        for bad in ["", "monday", "mon-", "mon,,fri", "xyz-fri"] {
            assert!(parse_weekdays(bad).is_err(), "{bad:?}");
        }
    }
}
