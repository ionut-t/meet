//! Where meet keeps its files: the meetings in its data directory,
//! `$XDG_DATA_HOME/meet`, and what only the status bar needs in its state
//! directory, `$XDG_STATE_HOME/meet`. It follows XDG on every platform,
//! macOS included.

use std::env;
use std::path::PathBuf;

use thiserror::Error;

const APP: &str = "meet";

#[derive(Debug, Error)]
#[error("can't find your home directory")]
pub struct NoHomeDir;

/// The directory of meeting files, one-off and recurring:
/// `$XDG_DATA_HOME/meet/meetings`, or `~/.local/share/meet/meetings`.
pub fn meetings() -> Result<PathBuf, NoHomeDir> {
    Ok(xdg("XDG_DATA_HOME", &[".local", "share"])?
        .join(APP)
        .join("meetings"))
}

/// The file of meetings dismissed from the status bar:
/// `$XDG_STATE_HOME/meet/dismissed`, or `~/.local/state/meet/dismissed`.
pub fn dismissed() -> Result<PathBuf, NoHomeDir> {
    Ok(xdg("XDG_STATE_HOME", &[".local", "state"])?
        .join(APP)
        .join("dismissed"))
}

/// `$var` when it is an absolute path, as the XDG spec requires, and
/// `~/fallback` otherwise.
fn xdg(var: &str, fallback: &[&str]) -> Result<PathBuf, NoHomeDir> {
    if let Some(dir) = env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(dir);
    }

    let home = dirs::home_dir().ok_or(NoHomeDir)?;
    Ok(fallback.iter().fold(home, |path, part| path.join(part)))
}
