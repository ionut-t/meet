use std::io::Write;

use chrono::NaiveDateTime;

use super::Error;
use crate::meeting::{Entry, Rule, format_every, parse_add, parse_rule, resolve_day};
use crate::store::Store;

const LONG_ABOUT: &str = "\
Add a one-off meeting. The day defaults to today; it can also be
tomorrow, a weekday (mon, monday) or a date (08-12-2026). The duration goes
straight after the time. A word starting with https:// is the link and a
word starting with @ is an attendee.

  meet add 15:00 45m design review
  meet add tomorrow 9:30 1:1 with Bob @bob
  meet add fri 11:00 1h planning https://teams.microsoft.com/...

Open it afterwards with meet open.

With --every it adds a recurring meeting instead, on the given days at the
same time each week. The days are a list or a range of mon, tue, ...: mon,
mon-fri, fri-mon, mon,wed,fri, or one of daily, weekdays and weekends.

  meet add --every mon-fri 10:00 15m standup
  meet add --every tue,thu 15:00 30m 1:1 with manager

Put other before the days to repeat it every other week, or N weeks to
repeat it every N weeks. The weeks are counted from its next day, or from
the day given with --from (today, tomorrow, a weekday or a date), which is
also the first day it can fall on.

  meet add --every other tue 15:00 30m 1:1 with manager
  meet add --every 3 weeks fri --from 18-12-2026 16:00 1h retro

Each recurring meeting gets its own file next to the others, named after
its title (standup.md). Edit the file to change the meeting; delete it to
stop it.";

const USAGE: &str = "\
meet add [day] <HH:MM> [duration] <title> [link] [@attendee...]
       meet add --every [other | <N> weeks] <DAYS> [--from DAY] <HH:MM> [duration] <title> [link] [@attendee...]";

#[derive(clap::Args)]
#[command(about = "Add a meeting", long_about = LONG_ABOUT)]
#[command(override_usage = USAGE)]
pub struct Args {
    /// Add a recurring meeting on these days, e.g. mon-fri, tue,thu or other tue
    #[arg(long, value_name = "DAYS")]
    pub every: Option<String>,

    /// With --every: the first day, which the weeks are counted from
    #[arg(long, value_name = "DAY", requires = "every")]
    pub from: Option<String>,

    #[arg(required = true, num_args = 2.., value_name = "WORDS")]
    pub words: Vec<String>,
}

pub fn run(
    w: &mut impl Write,
    store: &impl Store,
    args: &Args,
    now: NaiveDateTime,
) -> Result<(), Error> {
    if let Some(days) = &args.every {
        // `other` and `N weeks` take words past --every's own value, so
        // they are read with the rest of the line.
        let mut rule = parse_rule(&format!("{days} {}", args.words.join(" ")))?;
        rule.from = match &args.from {
            Some(day) => Some(resolve_day(day, rule.time, now)?),
            None if rule.weeks > 1 => rule.first_day_after(now),
            None => None,
        };

        store.add_rule(&rule)?;
        writeln!(w, "added {} · {}", rule.title, describe_rule(&rule))?;
        return Ok(());
    }

    let entry = parse_add(&args.words, now)?;
    store.add(&entry)?;
    writeln!(w, "added {} · {}", entry.title, describe_time(&entry))?;
    Ok(())
}

/// When an entry is, for confirmations: `Tue 8 Dec 15:00–15:45`.
fn describe_time(entry: &Entry) -> String {
    let mut start = entry.start.format("%a %-d %b %H:%M").to_string();

    if entry.has_duration() {
        start += &format!("–{}", entry.end().format("%H:%M"));
    }

    start
}

/// When a rule repeats, for confirmations: `weekdays 10:00–10:15`, or
/// `every other tue 15:00–15:30, from Tue 8 Dec`.
fn describe_rule(rule: &Rule) -> String {
    let every = format_every(rule.weeks, rule.days);
    let mut when = match rule.weeks {
        1 => every,
        _ => format!("every {every}"),
    };
    when += &format!(" {}", rule.time.format("%H:%M"));

    if rule.duration > chrono::TimeDelta::zero() {
        when += &format!("–{}", (rule.time + rule.duration).format("%H:%M"));
    }
    if let Some(from) = rule.from {
        when += &format!(", from {}", from.format("%a %-d %b"));
    }

    when
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::status;
    use super::super::tests::{at, no_dismissed, test_store};
    use super::*;

    fn args(every: Option<&str>, words: &str) -> Args {
        Args {
            every: every.map(String::from),
            from: None,
            words: words.split(' ').map(String::from).collect(),
        }
    }

    fn add(f: &crate::store::Files, args: &Args) -> Result<String, Error> {
        let mut out = Vec::new();
        run(&mut out, f, args, at(9, 0))?;
        Ok(String::from_utf8(out).unwrap())
    }

    #[test]
    fn every_adds_a_recurring_meeting() {
        let (_dir, f) = test_store(&["tue 15:00 1:1 with manager"]);

        let out = add(&f, &args(Some("mon-fri"), "9:50 15m standup @ana")).unwrap();
        assert_eq!(out, "added standup · weekdays 09:50–10:05\n");
        let out = add(&f, &args(Some("tue,thu"), "23:30 1h late call")).unwrap();
        assert_eq!(out, "added late call · tue,thu 23:30–00:30\n");

        let mut names: Vec<_> = fs::read_dir(&f.meetings_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["1-1-with-manager.md", "late-call.md", "standup.md"]);
        assert_eq!(
            fs::read_to_string(f.meetings_dir.join("standup.md")).unwrap(),
            "---\nevery: weekdays\nstart: 09:50\nduration: 15m\nattendees: [ana]\n---\n\n# standup\n\n"
        );

        // It shows up straight away (the 8th is a Tuesday).
        let mut out = Vec::new();
        status::run(&mut out, &f, &no_dismissed(), at(9, 48), false, None).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "standup in 2m\n");
    }

    #[test]
    fn every_other_week() {
        let (_dir, f) = test_store(&[]);
        let with_from = |every: &str, words: &str, from: &str| Args {
            from: Some(from.into()),
            ..args(Some(every), words)
        };

        // It's Tuesday the 8th, 09:00: the count starts with today's.
        let out = add(&f, &args(Some("other"), "tue 15:00 30m 1:1")).unwrap();
        assert_eq!(
            out,
            "added 1:1 · every other tue 15:00–15:30, from Tue 8 Dec\n"
        );
        assert_eq!(
            fs::read_to_string(f.meetings_dir.join("1-1.md")).unwrap(),
            "---\nevery: other tue\nstart: 15:00\nfrom: 08-12-2026\nduration: 30m\n---\n\n# 1:1\n\n"
        );

        // Today's has started: the count starts next week.
        let out = add(&f, &args(Some("other tue"), "8:30 sync")).unwrap();
        assert_eq!(out, "added sync · every other tue 08:30, from Tue 15 Dec\n");

        // Every few weeks, from a day given.
        let out = add(
            &f,
            &with_from("3", "weeks fri 16:00 1h retro", "18-12-2026"),
        )
        .unwrap();
        assert_eq!(
            out,
            "added retro · every 3 weeks fri 16:00–17:00, from Fri 18 Dec\n"
        );

        // A start day alone keeps it weekly.
        let out = add(&f, &with_from("mon-fri", "10:00 15m standup", "tomorrow")).unwrap();
        assert_eq!(
            out,
            "added standup · weekdays 10:00–10:15, from Wed 9 Dec\n"
        );

        // Today's 1:1 shows; next week's doesn't.
        let mut out = Vec::new();
        status::run(&mut out, &f, &no_dismissed(), at(14, 50), false, None).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "1:1 in 10m\n");
        let (s, errors) = f.load(None, None);
        assert!(errors.is_empty(), "{errors:?}");
        let day = |d: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 12, d)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
        };
        let titles: Vec<String> = s
            .between(day(15), day(16))
            .into_iter()
            .map(|e| e.title)
            .collect();
        assert_eq!(titles, ["sync", "standup"]);
    }

    #[test]
    fn every_other_week_parses_from_the_command_line() {
        use clap::Parser;

        let cli = super::super::Cli::try_parse_from([
            "meet", "add", "--every", "other", "tue", "15:00", "1:1",
        ])
        .unwrap();
        let super::super::Command::Add(args) = cli.command else {
            panic!("not add");
        };
        let (_dir, f) = test_store(&[]);
        let out = add(&f, &args).unwrap();
        assert_eq!(out, "added 1:1 · every other tue 15:00, from Tue 8 Dec\n");

        let one_off =
            super::super::Cli::try_parse_from(["meet", "add", "--from", "tue", "15:00", "x"]);
        assert!(one_off.is_err(), "--from needs --every");
    }

    #[test]
    fn every_other_week_rejects_bad_input() {
        let (_dir, f) = test_store(&[]);
        for (every, words, from) in [
            ("0", "weeks tue 15:00 1:1", None),
            ("x", "weeks tue 15:00 1:1", None),
            ("other", "15:00 1:1", None),
            ("tue", "15:00 1:1", Some("someday")),
        ] {
            let a = Args {
                from: from.map(String::from),
                ..args(Some(every), words)
            };
            assert!(add(&f, &a).is_err(), "{every} {words} {from:?}");
        }
        assert!(!f.meetings_dir.exists(), "nothing written");
    }

    #[test]
    fn every_rejects_bad_input() {
        let (_dir, f) = test_store(&[]);
        for (days, words) in [
            ("someday", "10:00 standup"),
            ("monday", "10:00 standup"), // full names aren't day specs
            ("mon", "tomorrow 10:00 standup"),
            ("mon", "10:00 15m"),
        ] {
            let err = add(&f, &args(Some(days), words));
            assert!(err.is_err(), "{days} {words}");
        }
        assert!(!f.meetings_dir.exists(), "nothing written");
    }

    #[test]
    fn every_parses_from_the_command_line() {
        use clap::Parser;

        let cli = super::super::Cli::try_parse_from([
            "meet", "add", "--every", "mon-fri", "10:00", "15m", "standup",
        ])
        .unwrap();
        let super::super::Command::Add(args) = cli.command else {
            panic!("not add");
        };
        assert_eq!(args.every.as_deref(), Some("mon-fri"));
        assert_eq!(args.words, ["10:00", "15m", "standup"]);
    }

    #[test]
    fn adds_and_confirms() {
        let (_dir, f) = test_store(&[]);
        let mut out = Vec::new();
        run(
            &mut out,
            &f,
            &args(None, "tomorrow 15:00 45m design review"),
            at(10, 0),
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "added design review · Wed 9 Dec 15:00–15:45\n"
        );

        let names: Vec<_> = fs::read_dir(&f.meetings_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["09-12-2026-1500-design-review.md"]);
    }
}
