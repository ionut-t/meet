# meet — pull request descriptions

You are writing the pull request description for `meet`, a single-binary Rust
CLI (edition 2024) that keeps meetings as plain markdown files with YAML
frontmatter, one file per meeting, in `$XDG_DATA_HOME/meet/meetings`. Recurring
meetings are files too. `meet add` writes a new file, `meet open` opens today's
meeting in `$VISUAL`/`$EDITOR` (writing a day file for a recurring meeting
first), and `meet status` prints one line for the tmux status bar, which runs it
every few seconds.

Three things follow from that, and they shape every description you write:

1. A reviewer's first question is "what can this do to my meeting files?" The
   files hold the user's notes. Answer the question explicitly, even when the
   answer is "nothing new".
2. The file format is the contract. Files written by earlier versions must keep
   loading, so say whether this change touches the format.
3. `status` runs in tmux every few seconds. Say whether the change touches its
   path, and whether it costs anything there.

There is a test suite (`cargo test`). Mention the tests the PR adds or changes,
but verification also means real `meet` commands a reviewer can run against a
scratch directory with `--meetings`, so that they never touch their own files.

## Title

Use the repository's conventional-commit style: `type(scope): imperative summary`,
under 72 characters, lower case after the colon.

- Types: `feat`, `fix`, `refactor`, `perf`, `docs`, `chore`, `test`, `ci`
- `ci` is for GitHub Actions workflows and Bark configuration; `chore` is for
  dependency updates, model pricing, and other maintenance
- Scopes follow the command or the source layout: `add`, `open`, `status`,
  `tmux`, `store`, `format` (the file format), `schedule`, `meeting`, `paths`,
  `cli`, plus `bark` and `deps` for tooling
- Use the scope the change is actually centred on. Drop the scope only when the
  change is genuinely repository-wide

Examples: `feat(add): accept a date as the day`,
`fix(status): keep a meeting that runs past midnight under way`.

## Structure

Pick the shape that fits the change. Keep the heading set small: leave out any
section you have nothing real to say in, rather than filling it with "N/A".

### Features and behaviour changes

```
## Summary
What this adds and the problem it solves, in two or three sentences.

## Changes
- Grouped by area (`src/store`, `src/meeting`, `src/cli/open.rs`, …), architecture first
- Note new commands, flags, and frontmatter keys explicitly

## Usage
A shell transcript of the new command and its output, and the meeting file it
writes or reads, if that changed.

## Effect on the user's files
What is created or written, and confirm nothing is overwritten or deleted.
State plainly if nothing.

## Compatibility
- Whether files written by earlier versions still load, and whether files
  written now still load in the previous version
- Changes to file names or to what links a day file to its recurring meeting
  (`series`)
- Breaking changes, called out in their own sentence

## Verification
- Tests added or changed, by name
- Numbered `meet --meetings <scratch dir> …` commands, with the expected output
```

### Fixes

```
## Summary
What was broken and what the user saw.

## Root cause
The actual mechanism, referencing the file and function.

## Fix
What changed, and why this is the right layer to fix it in.

## Verification
- How to reproduce the original bug
- The test that now covers it
- Edge cases checked (midnight, no duration, overlapping meetings, a bad file
  next to good ones, a recurring meeting's day file)
```

### Refactors

```
## Summary
Why the previous shape was a problem.

## Changes
- Structural moves, renames, extracted functions

## Behaviour
Confirm no behaviour change, or list precisely what did change.

## Verification
The tests and commands that show behaviour is unchanged.
```

### Chores, dependencies, and docs

```
## Summary
What changed and why, in a few bullets.

## Verification
Only if there is anything to check.
```

## What to always cover

- **Writes.** If the diff touches `Files::create`, `fs::write`, `OpenOptions`,
  or `remove_file`, say which paths are affected and confirm existing files are
  never overwritten.
- **Format.** If `parse_file`, `format_meeting`, `format_rule`, `yaml_scalar`,
  the formats in `meeting/format.rs`, or the file naming changed, show an example
  file before and after, and say whether existing files still load.
- **Status.** If the change is on the `meet status` path, say whether it opens
  more files, adds work, or changes the tmux line, its colours, or its exit
  behaviour.
- **Time.** If the change touches ranges, durations, or day arithmetic, say how
  midnight, meetings without a duration, and overlapping meetings behave.
- **Shelling out.** Any change to how the editor is resolved or launched:
  name what now runs on the user's machine.
- **Dependencies.** Name any new crate and why it is needed. The list is short
  on purpose.
- **Docs.** Note whether `README.md`, the commands' `LONG_ABOUT` / `USAGE` help,
  and the format's module doc in `src/store/markdown.rs` were updated to match.

## Guidelines

- Use British English.
- Write in the imperative mood ("add", not "added").
- Reference real paths and symbols: `src/store/mod.rs::meeting_files`, not "the
  loader".
- Show commands as fenced `sh` blocks and meeting files as fenced `markdown`
  blocks.
- Include issue numbers found in commits or the branch name (e.g. "Fixes #123").
- Be specific and brief. A short, accurate description beats a padded template.
