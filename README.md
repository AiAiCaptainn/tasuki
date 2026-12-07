# Tasuki

**Tasuki** (襷) is a Windows desktop bar that keeps your day in view. It docks
to the top of your main monitor and shows:

- your work sessions for the day and how far through the current one you are;
- the current task from today's note;
- chores that are becoming due;
- the date and time.

A button on the left slides out a task panel with today's, this week's, this
month's and this year's tasks, read from your Markdown notes (compatible with
Obsidian's daily and periodic notes).

The name comes from the cord tied across the shoulders to hold back kimono
sleeves before work, and the sash runners pass along in an ekiden relay.

> **Status:** early development. Nothing to install yet. See
> [plan.md](plan.md) for the design and [tasks.md](tasks.md) for progress.

## Building

Requires Windows 10 or 11 and Rust 1.99 or later.

```bat
cargo build --release
scripts\check.cmd
```

`scripts\check.cmd` runs the checks every commit must pass: formatting,
Clippy lints and tests.

## Licence

MIT. See [LICENSE](LICENSE). Icons are from
[Tabler Icons](https://tabler.io/icons) (MIT).
