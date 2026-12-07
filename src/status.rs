//! The one-line summary for the tmux status bar. It runs every few seconds,
//! so it must stay cheap: no TUI or styling dependencies.

use chrono::{Days, NaiveDateTime, NaiveTime, TimeDelta};

use crate::dismissed::Dismissed;
use crate::meeting::{Entry, Schedule};

/// Goes in front of the line in the tmux status bar.
pub const ICON: &str = "󰃰";

/// Which kind of moment a [`Status`] describes; the tmux bar colours each
/// one differently.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    /// Nothing to show.
    #[default]
    Idle,
    /// The next meeting, a minute or more away.
    Upcoming,
    /// The next meeting starts within the minute, or one with no duration
    /// falls in this minute.
    Starting,
    /// A meeting is on.
    Underway,
    /// meet couldn't read its files.
    Problem,
}

impl State {
    /// Colours from Catppuccin Mocha, the theme of the tmux status bar.
    fn tmux_style(self) -> &'static str {
        match self {
            State::Idle => "",
            State::Upcoming => "#[fg=#fab387]", // peach: needs your attention
            State::Starting => "#[fg=#f38ba8,bold]", // red: go now
            State::Underway => "#[fg=#a6e3a1]", // green: on air
            State::Problem => "#[fg=#f38ba8]",  // red
        }
    }
}

/// One line about the meeting that matters right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub state: State,
}

impl Status {
    /// The status that reports meet couldn't read its files.
    pub fn failed(text: impl Into<String>) -> Status {
        Status {
            text: text.into(),
            state: State::Problem,
        }
    }

    /// Formats the status for the tmux status bar: coloured by state, `#`
    /// made safe (it starts a tmux format), the icon in front and a space
    /// after, to part it from the next segment. The style is reset at the
    /// end so it doesn't leak into that segment. An empty status stays
    /// empty, so the segment takes no room.
    pub fn tmux(&self) -> String {
        if self.text.is_empty() {
            return String::new();
        }
        let text = self.text.replace('#', "##");
        format!("{}{ICON} {text} #[default]", self.state.tmux_style())
    }
}

/// Describes what matters at `now`: the meeting under way, or the next one
/// today. Idle with empty text when there's neither.
///
/// ```text
/// standup in 12m            Upcoming
/// standup in 1m             Starting: the last minute
/// report due now            Starting: no duration, the minute it starts
/// design review · 20m left  Underway
/// ```
///
/// With `within`, the next meeting only counts once it starts within that
/// long; a meeting under way always counts, unless it was dismissed.
pub fn get(
    schedule: &Schedule,
    now: NaiveDateTime,
    within: Option<TimeDelta>,
    dismissed: &Dismissed,
) -> Status {
    let (from, to) = window(now);
    let entries = schedule.between(from, to);

    if let Some(current) = underway(&entries, now, dismissed) {
        return Status {
            text: format!("{} · {} left", current.title, minutes(current.end() - now)),
            state: State::Underway,
        };
    }

    let within = within.filter(|w| *w > TimeDelta::zero());
    for e in &entries {
        let until = e.start - now;
        if until <= TimeDelta::zero() {
            // One with no duration is on for the minute it starts in, which
            // [`window`] reaches back for. One with a duration that started
            // was dismissed, or it would have shown above.
            if !e.has_duration() && until > -TimeDelta::minutes(1) {
                return Status {
                    text: format!("{} now", e.title),
                    state: State::Starting,
                };
            }

            continue;
        }

        if let Some(within) = within
            && until > within
        {
            return Status::default();
        }

        // The count rounds up, so it reads 1m all through the last minute,
        // and the colour says go.
        let state = match until <= TimeDelta::minutes(1) {
            true => State::Starting,
            false => State::Upcoming,
        };

        return Status {
            text: format!("{} in {}", e.title, minutes(until)),
            state,
        };
    }

    Status::default()
}

/// The meeting under way that the bar shows, from `entries` sorted by start.
/// The one that started last wins: when one runs over into the next, the
/// newer one is where you should be. Dismissed ones are passed over.
pub fn underway<'a>(
    entries: &'a [Entry],
    now: NaiveDateTime,
    dismissed: &Dismissed,
) -> Option<&'a Entry> {
    entries
        .iter()
        .rev()
        .find(|e| e.is_underway(now) && !dismissed.contains(e))
}

/// The time range [`get`] looks at: from a minute ago, for an entry with no
/// duration that started this minute, to the end of the day.
pub fn window(now: NaiveDateTime) -> (NaiveDateTime, NaiveDateTime) {
    let midnight = (now.date() + Days::new(1)).and_time(NaiveTime::MIN);
    (now - TimeDelta::minutes(1), midnight)
}

/// Formats `d` rounded up to the minute, so the count reaches 1m in the
/// last minute before the meeting starts: 12m, 1h, 1h05m.
fn minutes(d: TimeDelta) -> String {
    const MINUTE: i64 = 60_000_000_000;
    let nanos = d.num_nanoseconds().unwrap_or(i64::MAX);
    let total = nanos.saturating_add(MINUTE - 1) / MINUTE;

    match (total / 60, total % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m:02}m"),
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveTime};

    use super::*;
    use crate::meeting::{Entry, Rule, Weekdays};

    fn at(hour: u32, minute: u32, second: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 8) // a Tuesday
            .unwrap()
            .and_hms_opt(hour, minute, second)
            .unwrap()
    }

    fn status(text: &str, state: State) -> Status {
        Status {
            text: text.into(),
            state,
        }
    }

    #[test]
    fn describes_the_moment() {
        let s = Schedule {
            rules: vec![Rule {
                days: Weekdays::ALL,
                weeks: 1,
                from: None,
                time: NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
                duration: TimeDelta::minutes(15),
                title: "standup".into(),
                link: None,
                attendees: vec![],
                id: None,
            }],
            one_offs: vec![
                Entry {
                    start: at(10, 10, 0),
                    duration: TimeDelta::hours(1),
                    title: "design review".into(),
                    ..Default::default()
                },
                Entry {
                    start: at(17, 0, 0),
                    title: "deadline".into(),
                    ..Default::default()
                },
            ],
        };

        use State::*;
        let cases = [
            (at(8, 54, 30), "standup in 1h06m", Upcoming),
            (at(9, 0, 0), "standup in 1h", Upcoming),
            (at(9, 48, 0), "standup in 12m", Upcoming),
            (at(9, 59, 0), "standup in 1m", Starting),
            (at(9, 59, 59), "standup in 1m", Starting),
            (at(10, 0, 0), "standup · 15m left", Underway),
            (at(10, 14, 30), "design review · 56m left", Underway), // overlap: the newer one wins
            (at(11, 30, 0), "deadline in 5h30m", Upcoming),
            (at(16, 59, 30), "deadline in 1m", Starting),
            (at(17, 0, 0), "deadline now", Starting),
            (at(17, 0, 59), "deadline now", Starting),
            (at(17, 1, 0), "", Idle),  // nothing left today
            (at(23, 59, 0), "", Idle), // tomorrow's standup isn't shown
        ];
        for (now, text, state) in cases {
            assert_eq!(
                get(&s, now, None, &Dismissed::default()),
                status(text, state),
                "{now}"
            );
        }
    }

    #[test]
    fn formats_for_tmux() {
        assert_eq!(Status::default().tmux(), "");
        assert_eq!(
            status("PR #12 in 5m", State::Upcoming).tmux(),
            format!("#[fg=#fab387]{ICON} PR ##12 in 5m #[default]")
        );
        assert_eq!(
            status("standup now", State::Starting).tmux(),
            format!("#[fg=#f38ba8,bold]{ICON} standup now #[default]")
        );
        assert_eq!(
            status("review · 5m left", State::Underway).tmux(),
            format!("#[fg=#a6e3a1]{ICON} review · 5m left #[default]")
        );
        assert_eq!(
            Status::failed("meet: check x.md").tmux(),
            format!("#[fg=#f38ba8]{ICON} meet: check x.md #[default]")
        );
    }

    #[test]
    fn within_hides_what_is_far_off() {
        let s = Schedule {
            one_offs: vec![
                Entry {
                    start: at(10, 0, 0),
                    duration: TimeDelta::minutes(30),
                    title: "standup".into(),
                    ..Default::default()
                },
                Entry {
                    start: at(10, 30, 0),
                    title: "deadline".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let within = Some(TimeDelta::minutes(10));

        let cases = [
            (at(9, 49, 0), ""),               // 11m away: hidden
            (at(9, 49, 30), ""),              // 10m30s away: still hidden
            (at(9, 50, 0), "standup in 10m"), // exactly 10m: shown
            (at(9, 59, 30), "standup in 1m"),
            (at(10, 15, 0), "standup · 15m left"), // under way: always shown, even with the deadline 15m off
            (at(10, 20, 0), "standup · 10m left"),
            (at(10, 30, 0), "deadline now"),
        ];
        for (now, want) in cases {
            assert_eq!(
                get(&s, now, within, &Dismissed::default()).text,
                want,
                "{now}"
            );
        }
    }
}
