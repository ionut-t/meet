use std::collections::HashSet;

use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime};

use super::{Entry, Rule};

/// Everything meet knows about: one-off entries and recurring rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schedule {
    pub one_offs: Vec<Entry>,
    pub rules: Vec<Rule>,
}

impl Schedule {
    /// The entries that overlap `[from, to)`, sorted by start. An entry with
    /// no duration counts as overlapping when it starts inside the range.
    ///
    /// A one-off that names a rule as its series replaces that rule's
    /// occurrence on the day it starts: that's the file `meet open` makes
    /// for one day's standup. Its time and title may differ, so one day can
    /// be moved or renamed without touching the rest.
    pub fn between(&self, from: NaiveDateTime, to: NaiveDateTime) -> Vec<Entry> {
        let taken: HashSet<(&str, NaiveDate)> = self
            .one_offs
            .iter()
            .filter_map(|e| Some((e.series.as_deref()?, e.start.date())))
            .collect();

        let mut out: Vec<Entry> = self
            .one_offs
            .iter()
            .filter(|e| e.overlaps(from, to))
            .cloned()
            .collect();

        // Start a day early so an entry that began yesterday and is still
        // running is included.
        let mut day = from
            .date()
            .checked_sub_days(Days::new(1))
            .unwrap_or(from.date());

        while day.and_time(NaiveTime::MIN) < to {
            for rule in self.rules.iter().filter(|r| r.occurs_on(day)) {
                let e = rule.on(day);
                let replaced = e
                    .series
                    .as_deref()
                    .is_some_and(|id| taken.contains(&(id, day)));
                if e.overlaps(from, to) && !replaced {
                    out.push(e);
                }
            }

            match day.succ_opt() {
                Some(next) => day = next,
                None => break,
            }
        }

        out.sort_by_key(|e| e.start); // stable: one-offs first on a tie
        out
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Datelike, NaiveDate, TimeDelta};

    use super::*;
    use crate::meeting::{Rule, parse_rule};

    /// December 2026: the 7th is a Monday.
    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn between_expands_rules_and_merges_one_offs() {
        let s = Schedule {
            rules: vec![
                parse_rule("mon-fri 10:00 15m standup").unwrap(),
                parse_rule("daily 23:30 1h late call").unwrap(),
            ],
            one_offs: vec![
                Entry {
                    start: at(8, 9, 0),
                    title: "deadline".into(),
                    ..Default::default()
                },
                Entry {
                    start: at(9, 11, 0),
                    duration: TimeDelta::hours(1),
                    title: "other day".into(),
                    ..Default::default()
                },
            ],
        };

        // Tuesday the 8th, 00:10: yesterday's late call is still running.
        let got = s.between(at(8, 0, 10), at(9, 0, 0));
        let titles: Vec<&str> = got.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["late call", "deadline", "standup", "late call"]);
        assert_eq!(got[0].start, at(7, 23, 30));

        // Saturday the 12th: no standup.
        let got = s.between(at(12, 0, 0), at(12, 23, 0));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "late call");

        // A no-duration entry is gone once it has started.
        let deadline = Schedule {
            one_offs: s.one_offs[..1].to_vec(),
            ..Default::default()
        };
        assert!(deadline.between(at(8, 9, 1), at(9, 0, 0)).is_empty());
    }

    #[test]
    fn every_other_week_skips_the_off_weeks() {
        // Tuesdays and Thursdays every other week, counted from Thursday the
        // 10th: on that Thursday (not the Tuesday before it), off the week of
        // the 14th, on again the week of the 21st.
        let s = Schedule {
            rules: vec![Rule {
                weeks: 2,
                from: Some(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()),
                ..parse_rule("tue,thu 15:00 30m 1:1").unwrap()
            }],
            ..Default::default()
        };
        let days: Vec<u32> = s
            .between(at(1, 0, 0), at(31, 0, 0))
            .iter()
            .map(|e| e.start.day())
            .collect();
        assert_eq!(days, [10, 22, 24]);

        // Without from, every week.
        let weekly = Schedule {
            rules: vec![parse_rule("tue 15:00 1:1").unwrap()],
            ..Default::default()
        };
        assert_eq!(weekly.between(at(1, 0, 0), at(31, 0, 0)).len(), 5);
    }

    #[test]
    fn day_file_replaces_its_series_occurrence() {
        let standup = Rule {
            id: Some("standup.md".into()),
            ..parse_rule("mon-fri 10:00 15m standup").unwrap()
        };
        let s = Schedule {
            rules: vec![standup],
            one_offs: vec![
                // The 8th's standup, moved and renamed for that day only.
                Entry {
                    start: at(8, 10, 30),
                    duration: TimeDelta::minutes(15),
                    title: "standup (demo day)".into(),
                    path: Some("x.md".into()),
                    series: Some("standup.md".into()),
                    ..Default::default()
                },
                // Same start and title on the 9th, but not linked: both show.
                Entry {
                    start: at(9, 10, 0),
                    title: "standup".into(),
                    ..Default::default()
                },
            ],
        };

        let got = s.between(at(8, 0, 0), at(10, 0, 0));
        let summary: Vec<(NaiveDateTime, &str)> =
            got.iter().map(|e| (e.start, e.title.as_str())).collect();
        assert_eq!(
            summary,
            [
                (at(8, 10, 30), "standup (demo day)"),
                (at(9, 10, 0), "standup"),
                (at(9, 10, 0), "standup"),
            ]
        );
        assert_eq!(
            got[2].series.as_deref(),
            Some("standup.md"),
            "the 9th's rule occurrence"
        );
    }
}
