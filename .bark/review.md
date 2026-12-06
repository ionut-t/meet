# meet — review guide

`meet` is a single-binary Rust CLI (edition 2024) that keeps meetings as plain
markdown files with YAML frontmatter, one file per meeting, in
`$XDG_DATA_HOME/meet/meetings`. Recurring meetings are files too (`standup.md`,
with `every:` and a time-only `start:`). There is no index or extra state file.
It has three commands: `add` writes a new file, `open` picks today's meeting and
opens it in `$VISUAL`/`$EDITOR` (writing a day file for a recurring meeting
first), and `status` prints one line for the tmux status bar, which runs it every
few seconds.

The meeting files hold the user's own notes. Prioritise findings that could lose
or corrupt them, and findings that break the file format's round trip, above
everything else. Next in priority comes anything that slows down `status` or
makes it noisy.

There is no async, no threading, no `unsafe`, and no public library API: do not
raise findings about those, about `#[non_exhaustive]`, or about `# Errors` doc
sections.

## The user's files (highest priority)

- Flag any write that can replace an existing file. `Files::create` opens with
  `create_new(true)` and moves on to `-2.md`, `-3.md` when a name is taken. A new
  write path must keep that guarantee, so flag `fs::write`, `File::create`, or
  `OpenOptions` without `create_new` aimed at the meetings directory
- Flag any code that rewrites an existing meeting file in place: the body below
  the frontmatter is free-form notes that meet does not model, so a
  parse-then-serialise rewrite drops them, along with unknown keys and comments
- Flag any `remove_file` / `remove_dir_all` outside the clean-up of a file
  `create` itself just failed to write
- Flag `create_dir_all` or writes that happen before the content has been
  formatted and validated. A rejected `meet add` must leave nothing on disk (the
  tests assert `!meetings_dir.exists()`)
- Flag any return to a shared file for recurring meetings (a `recurring.md` or
  similar). Every meeting, recurring or not, is its own file

## File format and round trip

- Flag new frontmatter keys that are written in `format_meeting` /
  `format_rule` / `common_keys` but not read in `parse_file`, or the reverse
- Flag any weakening of the round-trip check: `format_meeting` and
  `format_rule` parse their own output and fail with `NoRoundTrip` if it reads
  back differently. That check must stay
- Flag values written into YAML without `yaml_scalar`, and `yaml_scalar`
  changes that would emit a plain scalar YAML reads as something else (`true`,
  `123`, `null`, a trailing `:`, a `:` inside a flow sequence)
- Flag changes that make unknown keys or a missing title key an error. Unknown
  keys are ignored on purpose, and the title falls back to the first `# ` heading
- Flag date or time format strings written inline (`"%d-%m-%Y"`, `"%H:%M"` for
  a start) instead of the constants in `meeting/format.rs`, which keep the
  `date!` macro the single source of truth
- Flag changes that stop existing files from loading: a renamed key, a
  stricter parser, a changed `every:` spelling. Users' files are the schema, and
  `Weekdays`' `Display` must keep writing what `parse_weekdays` reads
- Flag lost tolerance in `split_frontmatter`, which accepts a BOM, `\r\n`, and
  trailing spaces after the `---` fence

## File names and loading

- Flag one-off file names that do not start with `format::FILE_STAMP`.
  `meeting_files` skips dated files outside the range without opening them, and
  that relies on the name's date being the meeting's date
- Flag recurring file names that could start with a date. `rule_file_name`
  prefixes `every-` for this reason, because a dated-looking recurring file would
  be skipped on most days
- Flag loosening of `date_prefix`: it accepts a date only when it is written
  exactly as meet writes it, so a loosely parsed name is read rather than wrongly
  skipped
- Flag range filtering that drops the day before `from`. Meetings that run past
  midnight depend on it in both `meeting_files` and `Schedule::between`
- Flag `Store::load` changes that bail out with `?` on the first bad file.
  Whatever parsed is returned alongside a `FileError` per bad file, so one typo
  does not hide the rest of the day
- Flag new files in the meetings directory that would be read as meetings:
  loading takes every non-hidden `.md` file that is not a directory

## Recurring meetings and series

- Flag anything that changes what a `Rule::id` is. It is the recurring file's
  name, and the day files `meet open` writes refer to it in `series:`, so renaming
  or re-deriving it orphans existing day files
- Flag changes to `Schedule::between` that break the replacement rule: a one-off
  whose `series` names a rule replaces that rule's occurrence on the date the
  one-off starts, even if it was moved or renamed, and only then
- Flag `meet open` paths that write a second day file for the same occurrence.
  The second open must find the first file (see `recurring_creates_one_file`)

## Time semantics

- Flag `Local::now()` anywhere but `cli::run`. Everything else takes `now` as a
  parameter so the tests can fix it
- Flag mixing time-zone-aware and naive types. All times are local wall-clock
  `NaiveDateTime`, as written in the files
- Flag off-by-one errors on ranges: `[from, to)` is half-open, `to` at midnight
  does not reach the next day, and an entry with no duration overlaps only when it
  starts inside the range and is never "under way"
- Flag changes to the overlap rule (the meeting under way that started last
  wins) and to the rounding in `status::minutes`, which rounds up so the countdown
  reaches "now" exactly at the start
- Flag weekday arithmetic in `resolve_day` that gets "today but already passed"
  wrong: it means next week, not today

## `meet status` and tmux

- Flag anything that makes `status` slower: new dependencies on its path,
  opening files the date-prefix filter would skip, extra directory scans, network
  or subprocess calls. It runs every few seconds
- Flag tmux output that skips `Status::tmux`. Text must have `#` doubled, must
  end with `#[default]` so the style does not leak, and must be empty when idle so
  the segment takes no room
- Flag `--tmux` paths that print to stderr or exit non-zero. tmux drops stderr,
  so problems become a `Status::failed` line on stdout with a clean exit
- Flag more than one line of output from `status`

## Shelling out

- Flag any change to `shell_command` that interpolates the file path into the
  `sh -c` string. The editor string is interpolated (it may carry quotes and
  arguments), but the path must stay a positional `"$@"` argument
- Flag editor resolution that stops skipping blank `$VISUAL` / `$EDITOR` or
  drops the `nvim` fallback
- Flag an editor's non-zero exit that is not surfaced (`EditorFailed`)

## Input parsing

- Flag grammar changes to `meet add` that make a word ambiguous. The first word
  is a day unless it parses as a clock, the duration must follow the time
  directly, `http(s)://` words are links, and `@name` words are attendees.
  Titles like `1:1 with Bob` must keep working
- Flag parsing that treats one quoted argument differently from several
  arguments: words are split on whitespace across all of them
- Flag `--every` and one-off parsing drifting apart. Both share `parse_tail`

## Error handling

- Flag `.unwrap()` and `.expect()` in non-test code, and indexing or slicing
  that can panic on user input
- Flag `let _ =` or `.ok()` that discards an error the user needs to see. The
  one documented best-effort `remove_file` in `Files::create` is the exception
- Flag new error types that bypass the `thiserror` enums (`cli::Error`,
  `ParseError`, `FormatError`, `AddError`) or bring in `anyhow` / `eyre`
- Flag error messages that break house style: lower case, no trailing full
  stop, the file path via `.display()`, and a `want: …` hint where the input had a
  shape. `main` adds the `meet:` prefix, so messages must not
- Flag output written to stdout that should go to stderr, and failures that
  print a message but still exit zero (outside `status --tmux`)

## Paths

- Flag uses of `dirs::data_dir()` / `dirs::config_dir()`. meet follows XDG on
  every platform, macOS included, through `paths::xdg`
- Flag commands that call `paths::meetings()` directly instead of using the
  store built in `Cli::store`, which honours the global `--meetings` flag
- Flag paths built with `format!` where `PathBuf::join` is correct

## Tests

- There is a test suite. Flag new behaviour, parsing rules, or format keys
  without a test, and changed behaviour whose tests were edited to match without
  the reason being clear
- Flag tests that touch the real data directory, read the clock, or depend on
  the machine's time zone. Use `TempDir`, `Files { meetings_dir }`, and the fixed
  `at(…)` helpers (Tuesday 8 December 2026)
- Flag tests that would pass if the code were wrong: for example asserting only
  `is_err()` where the exact message is the point, or not checking that nothing
  was written
- Prefer the table-driven style the suite already uses over near-duplicate test
  functions

## Rust hygiene

- Flag unnecessary `.clone()` where borrowing works, `String` parameters that
  should be `&str`, and `Vec<T>` that should be `&[T]`
- Flag nested `match` / `if let` that an edition-2024 `let` chain or let-else
  would flatten. The codebase already uses both
- Flag new dependencies, especially heavy ones. The dependency list is short on
  purpose
- Flag logic entangled with I/O that could be a pure function next to the
  existing ones (`pick`, `status::get`, `Schedule::between`)

## CLI surface and docs

- Flag new commands or flags whose clap doc comment, `LONG_ABOUT`, or `USAGE`
  is missing or out of date. Those are the user-facing help
- Flag behaviour or format changes not reflected in `README.md` and in the
  module doc of `store/markdown.rs`, which documents the file format
- Flag confirmation output that departs from the existing shape:
  `added <title> · <when>`

## Style

- Use British English in review comments.
- Anchor each finding to the concrete file it affects, and say what breaks
  rather than only which rule it violates.
