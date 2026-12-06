use std::path::Path;

use chrono::NaiveDateTime;

use super::Error;
use crate::dismissed::Dismissed;
use crate::status;
use crate::store::Store;

const LONG_ABOUT: &str = "\
Hide the meeting under way from the status bar, for the rest of it.

It hides the one meet status shows, and only once it has started. The
meeting's file is left as it is, and a recurring meeting is hidden for
today only. When meetings overlap, dismiss again to hide the next one.

With --undo, the dismissed meeting under way shows again: the one that
started last, when there are several, so undo again for the next one.

Bound to a key in tmux, refreshing the bar at once:

  bind M run-shell 'meet dismiss && tmux refresh-client -S'";

#[derive(clap::Args)]
#[command(about = "Hide the meeting under way from the status bar", long_about = LONG_ABOUT)]
pub struct Args {
    /// Show the dismissed meeting under way again
    #[arg(long)]
    pub undo: bool,
}

pub fn run(
    store: &impl Store,
    dismissed: &Path,
    now: NaiveDateTime,
    undo: bool,
) -> Result<(), Error> {
    let (from, to) = status::window(now);
    let (schedule, errors) = store.load(Some(from), Some(to));
    for err in &errors {
        eprintln!("meet: {err}");
    }

    let entries = schedule.between(from, to);
    let current = Dismissed::load(dismissed)?;

    if undo {
        let entry = entries
            .iter()
            .rev()
            .find(|e| e.is_underway(now) && current.contains(e))
            .ok_or(Error::NothingDismissed)?;
        Dismissed::restore(dismissed, entry, now)?;
    } else {
        let entry = status::underway(&entries, now, &current).ok_or(Error::NothingUnderway)?;
        Dismissed::dismiss(dismissed, entry, now)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;
    use tempfile::TempDir;

    use super::super::status;
    use super::super::tests::{at, test_store};
    use super::*;
    use crate::meeting::Entry;

    fn status_line(f: &impl Store, dismissed: &Path, now: NaiveDateTime) -> String {
        let mut out = Vec::new();
        status::run(&mut out, f, dismissed, now, false, None).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn hides_the_meeting_under_way_for_today() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        assert_eq!(
            status_line(&f, &dismissed, at(10, 5)),
            "standup · 10m left\n"
        );
        run(&f, &dismissed, at(10, 5), false).unwrap();
        assert_eq!(status_line(&f, &dismissed, at(10, 5)), "");

        // The meeting's files are untouched: no day file was written.
        let names: Vec<_> = std::fs::read_dir(&f.meetings_dir).unwrap().collect();
        assert_eq!(names.len(), 1);

        // Tomorrow's standup still shows.
        let tomorrow = at(10, 5) + TimeDelta::days(1);
        assert_eq!(
            status_line(&f, &dismissed, tomorrow),
            "standup · 10m left\n"
        );
    }

    #[test]
    fn only_once_started() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        let err = run(&f, &dismissed, at(9, 55), false).unwrap_err();
        assert!(matches!(err, Error::NothingUnderway), "{err}");
        assert!(!dismissed.exists(), "nothing written");
        assert_eq!(status_line(&f, &dismissed, at(9, 55)), "standup in 5m\n");
    }

    #[test]
    fn falls_through_to_what_comes_next() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        f.add(&Entry {
            start: at(10, 10),
            duration: TimeDelta::minutes(60),
            title: "design review".into(),
            ..Default::default()
        })
        .unwrap();
        f.add(&Entry {
            start: at(11, 30),
            duration: TimeDelta::minutes(30),
            title: "retro".into(),
            ..Default::default()
        })
        .unwrap();
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        // Overlap: the review shows, then the standup under it, then the
        // next meeting.
        let now = at(10, 12);
        run(&f, &dismissed, now, false).unwrap();
        assert_eq!(status_line(&f, &dismissed, now), "standup · 3m left\n");
        run(&f, &dismissed, now, false).unwrap();
        assert_eq!(status_line(&f, &dismissed, now), "retro in 1h18m\n");

        let err = run(&f, &dismissed, now, false).unwrap_err();
        assert!(matches!(err, Error::NothingUnderway), "{err}");

        // The next meeting shows once it starts.
        assert_eq!(
            status_line(&f, &dismissed, at(11, 30)),
            "retro · 30m left\n"
        );
    }

    #[test]
    fn undo_shows_it_again() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        f.add(&Entry {
            start: at(10, 10),
            duration: TimeDelta::minutes(60),
            title: "design review".into(),
            ..Default::default()
        })
        .unwrap();
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        let err = run(&f, &dismissed, at(10, 12), true).unwrap_err();
        assert!(matches!(err, Error::NothingDismissed), "{err}");

        let now = at(10, 12);
        run(&f, &dismissed, now, false).unwrap();
        run(&f, &dismissed, now, false).unwrap();
        assert_eq!(status_line(&f, &dismissed, now), "");

        // The later start comes back first, then the one under it.
        run(&f, &dismissed, now, true).unwrap();
        assert_eq!(
            status_line(&f, &dismissed, now),
            "design review · 58m left\n"
        );
        run(&f, &dismissed, now, true).unwrap();
        run(&f, &dismissed, now, false).unwrap();
        assert_eq!(status_line(&f, &dismissed, now), "standup · 3m left\n");
    }

    #[test]
    fn undo_is_only_for_what_is_under_way() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        run(&f, &dismissed, at(10, 5), false).unwrap();
        let err = run(&f, &dismissed, at(10, 20), true).unwrap_err();
        assert!(matches!(err, Error::NothingDismissed), "{err}");
    }

    #[test]
    fn stays_hidden_when_opened() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup"]);
        let state = TempDir::new().unwrap();
        let dismissed = state.path().join("dismissed");

        run(&f, &dismissed, at(10, 5), false).unwrap();
        // What `meet open` does: write today's file for the standup.
        let (schedule, _) = f.load(None, None);
        let today = schedule.between(at(0, 0), at(23, 59));
        f.add(&today[0]).unwrap();

        assert_eq!(status_line(&f, &dismissed, at(10, 6)), "");
    }
}
