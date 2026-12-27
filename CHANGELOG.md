# Changelog

Notable changes to Tasuki, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## Unreleased

## 0.6.1 (2026-12-27)

### Fixed

- Tooltips on the bar were cut off after about two lines. They now show in
  full, below the bar.

## 0.6.0 (2026-12-27)

### Added

- The task panel is as you left it when Tasuki starts again: open or
  closed, with the same tasks folded.
- Extensions can put a coloured outline around their items, to tell them
  from chores and from each other.

### Changed

- Automatic updates no longer wait for the task panel to be closed, only
  until it has not been used for a minute.
- Extension items that do not all fit on the bar are shortened, widest
  first, instead of running into the middle of the bar.
- For extensions: a click lets the extension bring a window to the front,
  and an extension can start programs that keep running after Tasuki closes
  (see `PROTOCOL.md`).

## 0.5.0 (2026-12-24)

### Added

- In the task panel, **Tab** and **Shift+Tab** nest the task you are typing
  one level deeper or shallower, as in Obsidian. After Enter, the next box
  keeps that depth, so a list of subtasks can be typed in one go (this also
  goes for **Add subtask**).
- Hovering a task in the task panel shows a **+** that adds a subtask to
  it, without going through the right-click menu.

### Fixed

- While dragging a task, the box showing where it will land was indented
  only about half as far as the task would be, so it was hard to tell how
  deep it would nest.

## 0.4.0 (2026-12-22)

### Added

- **Carry unfinished tasks forward** (Settings > Notes, off by default):
  when a day ends, its open tasks are copied to this week's note and marked
  `[>]` in the day's note. Likewise a week's go to this month's note, a
  month's to this quarter's or year's, and a year's to next year's.
- In the task panel, **+** and dragging a task also work on a note that
  does not exist yet: Tasuki creates it from its template first. Undoing
  such a move deletes the note again, if it was not changed since.

## 0.3.1 (2026-12-15)

### Fixed

- After Windows Explorer was restarted (for example from Task Manager), the
  bar and task panel stayed on screen but no longer reserved their space, so
  maximised windows covered them. Tasuki now docks them again when Explorer
  comes back.

## 0.3.0 (2026-12-13)

### Added

- Quarterly notes, as in the Periodic Notes plugin: a **This quarter**
  section in the task panel, and This, Next and Last quarter in the notes
  menu. They are off until you turn them on in Settings or import them from
  Obsidian.
- Templates are filled in the way Periodic Notes fills them:
  `{{yesterday}}` and `{{tomorrow}}` in daily notes, `{{monday:dddd D}}` and
  the other days in weekly notes, `{{month}}`, `{{quarter}}` and `{{year}}`,
  offsets such as `{{date+1d}}`, and times such as `{{time:HH:mm}}`.

### Changed

- `{{date}}` in a template is now the note's name, as in Periodic Notes and
  Obsidian's Daily notes, rather than always `YYYY-MM-DD`.

### Fixed

- After running for more than a day, Tasuki checked for updates over and
  over until GitHub refused it. It now keeps to one check a day, and never
  checks on its own twice within an hour.
- The bar's corners could turn rounded again after the bar was hidden and
  shown, for example when monitors were switched off. Tasuki now applies its
  glass again whenever that happens or the displays change.
- The Today note did nothing in Obsidian vaults without the Daily notes core
  plugin (for example those using Periodic Notes). Tasuki now creates a
  missing note for today from its template, as for other periods.

## 0.2.1 (2026-12-09)

### Fixed

- Opening a note that does not exist yet in Obsidian showed Obsidian's
  "file not found". Tasuki now creates it from the period's template first.
  (A missing daily note for today is still created by Obsidian.)
- The bar and the task panel now have square corners on Windows 11, as
  docked edges of the screen should.

## 0.2.0 (2026-12-08)

### Added

- Task panel editing. Every change is written back to the note:
  - Click a section's heading (Today, This week, This month, This year) to
    open its note, as the bar's notes menu does.
  - Add a task to any section with the **+** beside its heading. Enter adds
    it and opens a box for the next one; Escape cancels.
  - Right-click a task to add a subtask or delete it (with its subtasks).
  - Drag a task to move it, with its subtasks, within a section or to
    another section's note. The other tasks make room as you drag; move
    sideways to nest it under the task above or bring it out a level.
  - Fold tasks that have subtasks.
  - Undo a delete or move from the message at the bottom of the panel, or
    with Ctrl+Z, for a few seconds afterwards.
- If a note changed since the panel showed it (for example, you were
  editing it in Obsidian), Tasuki writes nothing and says so in the panel
  instead of failing silently.
- An installer: `tasuki-<version>-setup.exe` installs Tasuki for your
  account (no administrator rights needed), with a Start menu shortcut, and
  it can be uninstalled from Windows' Settings > Apps.
- Automatic updates. The installed Tasuki checks GitHub once a day, at a
  time picked at random for your computer, and installs new stable releases
  when you are not using the bar. Updates are signed, and Tasuki refuses any
  that are not.
- An **Updates** page in the settings: turn automatic updates off, check
  now, and read what is new in the version you are running.

## 0.1.0 (2026-12-07)

First release.
