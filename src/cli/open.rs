use std::env;
use std::path::Path;
use std::process::Command;

use chrono::{NaiveDateTime, NaiveTime, TimeDelta};

use super::Error;
use crate::meeting::Entry;
use crate::store::Store;

const LONG_ABOUT: &str = "\
Open today's meeting in $VISUAL or $EDITOR (nvim when neither is set).

With no words it opens the meeting under way, or else the next one today.
With words it opens today's meeting whose title contains them all.

A recurring meeting's days have no file of their own until you open one:
the first open writes a file for that day, linked to the recurring meeting
by its series key. It then stands in for that day only, so you can keep
notes in it, or move or rename that one day.";

#[derive(clap::Args)]
#[command(about = "Open a meeting's file in your editor", long_about = LONG_ABOUT)]
pub struct Args {
    /// Words from the meeting's title
    #[arg(value_name = "TITLE WORDS")]
    pub words: Vec<String>,
}

pub fn run(
    store: &impl Store,
    words: &[String],
    now: NaiveDateTime,
    edit: impl FnOnce(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    let from = now.date().and_time(NaiveTime::MIN);
    let to = from + TimeDelta::days(1);

    let (schedule, errors) = store.load(Some(from), Some(to));
    for err in &errors {
        eprintln!("meet: {err}");
    }

    let today = schedule.between(from, to);
    let entry = pick(&today, now, &words.join(" "))?;
    let path = match &entry.path {
        Some(path) => path.clone(),
        None => store.add(entry)?,
    };

    edit(&path)
}

/// Chooses the entry to open from today's entries: the one under way (the
/// latest to start, when they overlap), else the next one, else, when the
/// user named one, the last that has passed. With a query, only entries
/// whose title contains every word count.
fn pick<'a>(entries: &'a [Entry], now: NaiveDateTime, query: &str) -> Result<&'a Entry, Error> {
    let query_lower = query.to_lowercase();
    let words: Vec<&str> = query_lower.split_whitespace().collect();
    let matches: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            let title = e.title.to_lowercase();
            words.iter().all(|w| title.contains(w))
        })
        .collect();

    if matches.is_empty() {
        return Err(match words.is_empty() {
            true => Error::NoMeetings,
            false => Error::NoMatch(query.to_string()),
        });
    }

    if let Some(current) = matches.iter().rev().find(|e| e.is_underway(now)) {
        return Ok(current);
    }

    if let Some(next) = matches.iter().find(|e| e.start >= now) {
        return Ok(next);
    }

    match (words.is_empty(), matches.last()) {
        (false, Some(last)) => Ok(last),
        _ => Err(Error::NothingLeft),
    }
}

/// The editor to use: `$VISUAL`, then `$EDITOR`, then nvim. Unset and blank
/// variables are skipped.
fn editor_command<'a>(visual: Option<&'a str>, editor: Option<&'a str>) -> &'a str {
    [visual, editor]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty())
        .unwrap_or("nvim")
}

pub fn in_editor(path: &Path) -> Result<(), Error> {
    let visual = env::var("VISUAL").ok();
    let editor = env::var("EDITOR").ok();
    run_editor(editor_command(visual.as_deref(), editor.as_deref()), path)
}

/// Runs `editor` on `path` and waits for it to exit.
fn run_editor(editor: &str, path: &Path) -> Result<(), Error> {
    let status = shell_command(editor, path)
        .status()
        .map_err(|source| Error::Editor {
            editor: editor.to_string(),
            source,
        })?;

    if !status.success() {
        return Err(Error::EditorFailed {
            editor: editor.to_string(),
            status,
        });
    }

    Ok(())
}

#[cfg(unix)]
fn shell_command(editor: &str, path: &Path) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("{editor} \"$@\""))
        .arg("sh") // $0
        .arg(path);
    cmd
}

#[cfg(not(unix))]
fn shell_command(editor: &str, path: &Path) -> Command {
    let mut fields = editor.split_whitespace();
    let mut cmd = Command::new(fields.next().unwrap_or("nvim"));
    cmd.args(fields).arg(path);
    cmd
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::super::status;
    use super::super::tests::{at, no_dismissed, test_store};
    use super::*;

    #[test]
    fn picks_the_right_entry() {
        let entry = |hour, minute, duration, title: &str| Entry {
            start: at(hour, minute),
            duration: TimeDelta::minutes(duration),
            title: title.into(),
            ..Default::default()
        };
        let entries = [
            entry(9, 0, 30, "Planning"),
            entry(10, 0, 15, "standup"),
            entry(10, 10, 60, "design review"),
            entry(17, 0, 0, "report due"),
        ];

        let cases = [
            (at(8, 0), "", "Planning"),                     // next
            (at(9, 15), "", "Planning"),                    // under way
            (at(10, 12), "", "design review"),              // overlap: the later start
            (at(10, 12), "stand", "standup"),               // named, under way
            (at(11, 30), "", "report due"),                 // next, no duration
            (at(11, 30), "planning", "Planning"),           // named, passed; case ignored
            (at(11, 30), "review design", "design review"), // all words, any order
        ];
        for (now, query, want) in cases {
            let got = pick(&entries, now, query).unwrap();
            assert_eq!(got.title, want, "{now} {query:?}");
        }

        let err = pick(&entries, at(18, 0), "").unwrap_err().to_string();
        assert!(err.contains("nothing on now or later today"), "{err}");
        let err = pick(&entries, at(8, 0), "retro").unwrap_err().to_string();
        assert!(err.contains(r#""retro""#), "{err}");
        let err = pick(&[], at(8, 0), "").unwrap_err().to_string();
        assert!(err.contains("no meetings today"), "{err}");
    }

    #[test]
    fn recurring_creates_one_file() {
        let (_dir, f) = test_store(&["mon-fri 10:00 15m standup https://meet.example/s"]);

        let mut opened: Vec<PathBuf> = Vec::new();
        let mut edit = |path: &Path| {
            opened.push(path.to_path_buf());
            Ok(())
        };
        run(&f, &[], at(9, 50), &mut edit).unwrap();
        run(&f, &["standup".into()], at(10, 5), &mut edit).unwrap();

        assert_eq!(opened.len(), 2);
        assert_eq!(opened[0], opened[1], "the second open reuses the file");
        assert_eq!(opened[0].file_name().unwrap(), "08-12-2026-1000-standup.md");
        let data = fs::read_to_string(&opened[0]).unwrap();
        assert!(data.contains("link: https://meet.example/s"), "{data}");
        assert!(data.contains("series: standup.md"), "{data}");

        // Status shows the standup once, not twice.
        let mut out = Vec::new();
        status::run(&mut out, &f, &no_dismissed(), at(9, 50), false, None).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "standup in 10m\n");
    }

    #[test]
    fn one_off_uses_its_file() {
        let (_dir, f) = test_store(&[]);
        let path = f
            .add(&Entry {
                start: at(15, 0),
                title: "review".into(),
                ..Default::default()
            })
            .unwrap();

        let mut opened = None;
        run(&f, &[], at(14, 0), |p| {
            opened = Some(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(opened, Some(path));
    }

    #[test]
    fn editor_falls_back() {
        assert_eq!(editor_command(None, None), "nvim");
        assert_eq!(editor_command(Some(""), Some(" ")), "nvim");
        assert_eq!(editor_command(Some(""), Some("code -w")), "code -w");
        assert_eq!(editor_command(Some("vim"), Some("code -w")), "vim");
    }

    #[cfg(unix)]
    #[test]
    fn editor_may_be_quoted_and_have_arguments() {
        use std::os::unix::fs::PermissionsExt;

        // An editor whose path has a space, which records its arguments.
        let dir = tempfile::TempDir::new().unwrap();
        let bin = dir.path().join("Sublime Text.app");
        fs::create_dir(&bin).unwrap();
        let script = bin.join("subl");
        fs::write(
            &script,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$(dirname \"$0\")/args\"\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        // The file's path goes through untouched, $ and spaces included.
        let file = dir.path().join("notes $HOME.md");
        run_editor(&format!("\"{}\" -w", script.display()), &file).unwrap();

        let args = fs::read_to_string(bin.join("args")).unwrap();
        assert_eq!(args, format!("-w\n{}\n", file.display()));
    }

    #[cfg(unix)]
    #[test]
    fn editor_failure_is_reported() {
        let err = run_editor("false", Path::new("x.md")).unwrap_err();
        assert!(matches!(err, Error::EditorFailed { .. }), "{err}");
    }
}
