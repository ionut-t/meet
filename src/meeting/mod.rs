//! meet's data model: timed entries, the recurring rules that produce them,
//! and the plain-text line format both are stored in.
//!
//! All times are wall-clock times in the local time zone, the way they are
//! written in the files.

mod add;
mod entry;
pub mod format;
mod line;
mod schedule;
mod weekdays;

pub use add::{parse_add, resolve_day};
pub use entry::{Entry, Rule};
pub use line::{ParseError, format_duration, parse_clock, parse_duration, parse_rule};
pub use schedule::Schedule;
pub use weekdays::{Weekdays, format_every, parse_every};
