//! meet's command line.

mod add;
mod dismiss;
mod open;
mod status;

use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use chrono::Local;
use clap::{Parser, Subcommand};
use thiserror::Error;

use crate::meeting::ParseError;
use crate::paths::{self, NoHomeDir};
use crate::store::{AddError, FileError, Files};

#[derive(Parser)]
#[command(name = "meet", version)]
#[command(about = "Meetings in the terminal and the tmux status bar")]
#[command(subcommand_required = true, disable_help_subcommand = true)]
pub struct Cli {
    /// Directory of meeting files [default: $XDG_DATA_HOME/meet/meetings]
    #[arg(long, global = true, value_name = "DIR")]
    meetings: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Add(add::Args),
    Dismiss(dismiss::Args),
    Open(open::Args),
    Status(status::Args),
}

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    NoHomeDir(#[from] NoHomeDir),
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error(transparent)]
    Add(#[from] AddError),
    #[error("{}", join_lines(.0))]
    Load(Vec<FileError>),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{editor}: {source}")]
    Editor { editor: String, source: io::Error },
    #[error("{editor}: {status}")]
    EditorFailed { editor: String, status: ExitStatus },
    #[error("no meetings today")]
    NoMeetings,
    #[error("no meeting today matches {0:?}")]
    NoMatch(String),
    #[error("nothing on now or later today: name one, e.g. meet open standup")]
    NothingLeft,
    #[error("no meeting under way: only one that has started can be dismissed")]
    NothingUnderway,
    #[error("no dismissed meeting under way to show again")]
    NothingDismissed,
}

fn join_lines(errors: &[FileError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

impl Cli {
    /// The file store, using the default paths for any flag left out.
    fn store(&self) -> Result<Files, NoHomeDir> {
        Ok(Files {
            meetings_dir: match &self.meetings {
                Some(dir) => dir.clone(),
                None => paths::meetings()?,
            },
        })
    }
}

/// Parses the command line and runs the command.
pub fn run() -> Result<(), Error> {
    let cli = Cli::parse();
    let store = cli.store()?;
    let now = Local::now().naive_local();
    let mut stdout = io::stdout().lock();

    match cli.command {
        Command::Add(args) => add::run(&mut stdout, &store, &args, now),
        Command::Dismiss(args) => dismiss::run(&store, &paths::dismissed()?, now, args.undo),
        Command::Open(args) => open::run(&store, &args.words, now, open::in_editor),
        Command::Status(args) => status::run(
            &mut stdout,
            &store,
            &paths::dismissed()?,
            now,
            args.tmux,
            args.within,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::{NaiveDate, NaiveDateTime};
    use clap::CommandFactory;
    use tempfile::TempDir;

    use super::*;
    use crate::meeting::parse_rule;
    use crate::store::Store;

    #[test]
    fn cli_is_well_formed() {
        Cli::command().debug_assert();
    }

    /// Tuesday 8 December 2026.
    pub(super) fn at(hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 8)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    /// A dismissed file that doesn't exist: nothing is dismissed.
    pub(super) fn no_dismissed() -> PathBuf {
        PathBuf::from("/nonexistent/meet/dismissed")
    }

    /// A store in a temporary directory, holding these recurring meetings,
    /// written as `meet add --every` writes them.
    pub(super) fn test_store(rules: &[&str]) -> (TempDir, Files) {
        let dir = TempDir::new().unwrap();
        let files = Files {
            meetings_dir: dir.path().join("meetings"),
        };
        for rule in rules {
            files.add_rule(&parse_rule(rule).unwrap()).unwrap();
        }
        (dir, files)
    }
}
