//! The date and time formats meet reads and writes, in one place. The date
//! is written once, in `date!`, and every other format is built from it,
//! so changing it changes them all.

/// Expands to the date format as a literal, so `concat!` can build on it.
macro_rules! date {
    () => {
        "%d-%m-%Y"
    };
}

/// A date: `meet add 08-12-2026 …` and the start of a file name.
pub const DATE: &str = date!();

/// A meeting's start, in a file's frontmatter: `start: 08-12-2026 15:00`.
pub const START: &str = concat!(date!(), " %H:%M");

/// The start of a meeting's file name: `08-12-2026-1500`.
pub const FILE_STAMP: &str = concat!(date!(), "-%H%M");

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveDateTime};

    use super::*;

    #[test]
    fn formats_read_back_what_they_write() {
        let t = NaiveDate::from_ymd_opt(2026, 12, 8)
            .unwrap()
            .and_hms_opt(15, 0, 0)
            .unwrap();

        for format in [START, FILE_STAMP] {
            let s = t.format(format).to_string();
            assert!(s.starts_with(&t.format(DATE).to_string()), "{format}: {s}");
            assert_eq!(NaiveDateTime::parse_from_str(&s, format), Ok(t), "{format}");
        }
    }
}
