# Tasuki

**Tasuki** (襷) is a bar for the top of your Windows desktop that keeps your
day in view: where you are in today's work sessions, the task you should be
doing, the chores you have been putting off, and the time. It reads your tasks
from Markdown notes, so it works with an [Obsidian](https://obsidian.md) vault
or any folder of notes.

The name comes from the cord tied across the shoulders to hold back kimono
sleeves before work, and from the sash that runners pass along in an ekiden
relay.

> **Status:** early. There are no downloads yet; build it from source (see
> [Building](#building)). It needs Windows 10 or 11.

![The left end of the bar: the task panel button, the current session, the current task and the time left](docs/screenshots/bar-left.png)

![The right end of the bar: two chores, one overdue in yellow, then the date and time](docs/screenshots/bar-right.png)

The screenshots use an invented demo vault; `scripts/demo-vault.py` builds it.

## What it shows

<img src="docs/screenshots/task-panel.png" alt="The task panel, listing today's, this week's, this month's and this year's tasks with checkboxes" width="300" align="right">

From left to right:

- **Task panel button.** Slides out a panel down the left edge of the screen
  with today's, this week's, this month's and this year's tasks. Tick them off
  there and Tasuki writes the change back to the note.
- **Current session and task.** The session you are in, then the first
  unfinished task in today's note, with the step beneath it you are on (for
  example `Write report → Introduction → Find sources`). Click it to open
  today's note. The small arrow beside it opens other notes: tomorrow's, last
  week's, this month's and so on.
- **Time left** in the current session.
- **Session progress.** One bar per session in your day, filling up as the day
  goes on.
- **Chores** that are coming due, turning yellow when overdue. Tasuki notices
  when you tick off a task that mentions the chore, or you can click it and
  mark it done.
- **The date and time.**

Tasuki reserves its strip of the screen the way the Windows taskbar does, so
maximised windows sit below it rather than under it. It has a frosted glass
look with a tint colour of your choice, and it never uses red: anything that
needs your attention is shown in yellow.

It can also:

- play a sound when each session starts and when the last one ends. Windows
  turns other audio down while it plays, as it does for calls (unless you
  have changed that in Windows' sound settings).
- show quiet labels for the evening and the night ("Resting", "Sleep time")
  in place of your sessions and tasks.
- start with Windows.
- run **extensions**: small separate programs that add their own items to the
  bar (see [Extensions](#extensions)).

## Getting started

1. Start `tasuki.exe`. The bar appears at the top of your main monitor.
2. Right-click the bar and choose **Settings**.
3. On **Notes**, pick your notes folder. If it is an Obsidian vault, press
   **Import from Obsidian** to copy the folders, file name formats and
   templates from Obsidian's Daily notes and Periodic Notes settings.
4. On **Sessions**, set up the blocks of your working day. Six example
   sessions from 09:00 to 23:00 are there to start from.
5. Add chores, sounds and the rest when you like. Changes apply as you make
   them.

To quit, right-click the bar and choose **Quit Tasuki**.

![The settings window, open on the Sessions page](docs/screenshots/settings.png)

## Notes and tasks

Tasuki looks for one note per day, week, month and year, named by date the
same way Obsidian is (for example `2026-12-07.md` and `2026-W50.md`), with
the same date format codes. Each period can have its own folder, format and
template, and any of them can be turned off.

A task is a list item with a checkbox, as in Obsidian:

```markdown
- [ ] Write report
    - [x] Outline
    - [ ] Introduction
        - [ ] Find sources
- [ ] Book dentist
```

Indented tasks are steps of the task above them. `*`, `+` and numbered lists
work too. Tasks marked with anything other than a space or `x` (such as
`[-]` or `[>]`) are shown but left alone.

Notes open in Obsidian by default, or in whatever app opens `.md` files. In
that case Tasuki creates a missing note from its template first.

## Extensions

An extension is any program that Tasuki starts and talks to over its standard
input and output, one JSON message per line. It can put items on the bar,
change them and hear when they are clicked. Add one on the **Extensions**
page of the settings. Tasuki shows whether each is running, restarts any that
crash, and ends them when it quits.

To write one, see
[crates/tasuki-extension-api/PROTOCOL.md](crates/tasuki-extension-api/PROTOCOL.md).
Extensions can be written in any language; Rust ones can use the
`tasuki-extension-api` crate for the message types.

## Your data

- Settings are kept in `%APPDATA%\Tasuki\config.toml`, and chores you mark
  done by hand in `chores-done.toml` next to it. Start Tasuki with
  `--data-dir <folder>` to keep them somewhere else.
- Your notes stay where they are. Tasuki only reads them, except to tick a
  task you tick in the panel, and (when not using Obsidian) to create a
  missing note you asked it to open.
- Tasuki makes no network connections.

## Building

You need Windows 10 or 11 and [Rust](https://rustup.rs) 1.99 or later.

```bat
cargo build --release
```

The program is `target\release\tasuki.exe`. Before committing, run
`scripts\check.cmd`, which checks formatting, runs Clippy and runs the tests.
The same checks run on GitHub for every push.

To make a download, run `python scripts/package.py` (Python 3.10 or later).
It builds the release and writes `dist\tasuki-<version>-windows-x64.zip`
with the program, this README, the licence and `THIRD-PARTY-LICENSES.txt`,
which carries the licence of every crate built into the program. After
changing `assets/tasuki.svg`, run `cargo run --example make_icon` to remake
the icon embedded in `tasuki.exe`.

[plan.md](plan.md) describes the design, and [tasks.md](tasks.md) tracks
progress.

## Licence

MIT, see [LICENSE](LICENSE). Icons are from
[Tabler Icons](https://tabler.io/icons) (MIT); see [NOTICE.md](NOTICE.md).
