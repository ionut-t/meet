use std::io::Write;
use std::path::Path;

use chrono::{NaiveDateTime, TimeDelta};

use super::Error;
use crate::dismissed::Dismissed;
use crate::status::{self, Status};
use crate::store::Store;

const LONG_ABOUT: &str = "\
Print the meeting under way, or the next one today, on one line.
Prints nothing when there's neither.

With --within, the next meeting only shows once it's that close; a meeting
under way always shows, until you hide it with meet dismiss. For the tmux
status bar:

  set -g status-right '#(meet status --tmux --within 10m)'";

#[derive(clap::Args)]
#[command(about = "Print the current or next meeting on one line", long_about = LONG_ABOUT)]
pub struct Args {
    /// Format for the tmux status bar
    #[arg(long)]
    pub tmux: bool,

    /// Show the next meeting only when it starts within this long, e.g. 10m
    /// [default: any time today]
    #[arg(long, value_name = "DURATION", value_parser = parse_within)]
    pub within: Option<TimeDelta>,
}

fn parse_within(s: &str) -> Result<TimeDelta, String> {
    let d = humantime::parse_duration(s).map_err(|err| err.to_string())?;
    TimeDelta::from_std(d).map_err(|_| format!("{s} is too long"))
}

pub fn run(
    w: &mut impl Write,
    store: &impl Store,
    dismissed: &Path,
    now: NaiveDateTime,
    tmux: bool,
    within: Option<TimeDelta>,
) -> Result<(), Error> {
    let (from, to) = status::window(now);
    let (schedule, errors) = store.load(Some(from), Some(to));

    if tmux && let Some(first) = errors.first() {
        // tmux drops stderr, so a bad line would otherwise go unnoticed.
        // Show the first one where it will be seen, and exit cleanly.
        let failed = Status::failed(format!("meet: check {}", first.short_location()));
        writeln!(w, "{}", failed.tmux())?;
        return Ok(());
    }

    // At worst an unreadable file shows a dismissed meeting again, which
    // you'll see; failing would blank the bar instead.
    let dismissed = Dismissed::load(dismissed).unwrap_or_default();

    // Without --tmux, print what did parse and then report the bad lines.
    let st = status::get(&schedule, now, within, &dismissed);
    let line = if tmux { st.tmux() } else { st.text };
    if !line.is_empty() {
        writeln!(w, "{line}")?;
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(Error::Load(errors))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, no_dismissed, test_store};
    use super::*;
    use crate::meeting::Entry;
    use crate::status::ICON;

    fn status_line(
        store: &impl Store,
        now: NaiveDateTime,
        tmux: bool,
        within: Option<TimeDelta>,
    ) -> (String, Result<(), Error>) {
        let mut out = Vec::new();
        let result = run(&mut out, store, &no_dismissed(), now, tmux, within);
        (String::from_utf8(out).unwrap(), result)
    }

    #[test]
    fn prints_the_next_meeting() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let now = at(9, 48);

        let (out, result) = status_line(&f, now, false, None);
        result.unwrap();
        assert_eq!(out, "standup in 12m\n");

        let (out, result) = status_line(&f, now, true, None);
        result.unwrap();
        assert_eq!(
            out,
            format!("#[fg=#fab387]{ICON} standup in 12m #[default]\n")
        );
    }

    #[test]
    fn one_off_comes_first() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        f.add(&Entry {
            start: at(9, 50),
            duration: TimeDelta::minutes(5),
            title: "prep".into(),
            ..Default::default()
        })
        .unwrap();

        let (out, result) = status_line(&f, at(9, 48), false, None);
        result.unwrap();
        assert_eq!(out, "prep in 2m\n");
    }

    #[test]
    fn nothing_prints_nothing() {
        let (_dir, f) = test_store(&[]);
        let (out, result) = status_line(&f, at(9, 48), true, None);
        result.unwrap();
        assert_eq!(out, "");
    }

    #[test]
    fn bad_file() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        std::fs::write(
            f.meetings_dir.join("oops.md"),
            "---\nevery: mon-fri\nstart: 99:00\n---\n# oops\n",
        )
        .unwrap();

        // tmux: the problem replaces the status, and the exit is clean.
        let (out, result) = status_line(&f, at(9, 48), true, None);
        result.unwrap();
        assert_eq!(
            out,
            format!("#[fg=#f38ba8]{ICON} meet: check oops.md #[default]\n")
        );

        // Plain: the good files still count, then the error.
        let (out, result) = status_line(&f, at(9, 48), false, None);
        assert_eq!(out, "standup in 12m\n");
        let err = result.unwrap_err().to_string();
        assert!(err.contains("oops.md: bad start \"99:00\""), "{err}");
    }

    #[test]
    fn within() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let within = Some(TimeDelta::minutes(10));

        let (out, result) = status_line(&f, at(9, 48), true, within); // 12m away
        result.unwrap();
        assert_eq!(out, "");

        let (out, result) = status_line(&f, at(9, 50), true, within);
        result.unwrap();
        assert_eq!(
            out,
            format!("#[fg=#fab387]{ICON} standup in 10m #[default]\n")
        );
    }

    #[test]
    fn parses_within() {
        assert_eq!(parse_within("10m"), Ok(TimeDelta::minutes(10)));
        assert_eq!(parse_within("1h30m"), Ok(TimeDelta::minutes(90)));
        assert!(parse_within("-5m").is_err());
        assert!(parse_within("soon").is_err());
    }
}
