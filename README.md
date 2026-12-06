# meet

Meetings in the terminal and the tmux status bar. Meetings are plain markdown files.

## Install

```sh
cargo install --git https://github.com/ionut-t/meet
```

## Usage

```sh
meet add 15:00 45m design review
meet add tomorrow 9:30 1:1 with Bob @bob
meet add --every mon-fri 10:00 15m standup

meet open              # open the current or next meeting in $EDITOR
meet status            # standup in 12m
```

See `meet <command> --help` for more.

## tmux

```tmux
set -g status-right '#(meet status --tmux --within 10m)'
```

## Files

Each meeting is a markdown file in `~/.local/share/meet/meetings`:

```markdown
---
start: 08-12-2026 15:00
duration: 45m
---

# design review

Notes go here.
```

A recurring meeting has `every: mon-fri` and a time-only `start: 10:00`.

## License

[MIT](LICENSE)
