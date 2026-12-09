# Changelog

Notable changes to Tasuki, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## Unreleased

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
