# Tasuki: plan

The design of record. Agents update it as decisions are made (see
[AGENTS.md](AGENTS.md)). Work items live in [tasks.md](tasks.md).

**Tasuki** (襷) is the cord tied across the shoulders to hold back kimono
sleeves before work (*tasuki o kakeru*: to roll up your sleeves), and the sash
passed between runners in an ekiden relay, as the day passes from session to
session.

## 1. What it is

A Windows desktop **AppBar** docked to the top of the main monitor that keeps
the day in view: which work session you are in and how far through it, the
current task from today's note, chores that are becoming due, items from
extensions, and the date and time. A button on the left slides out a second,
left-docked AppBar listing the tasks for today, this week, this month and this
year, with checkboxes.

Everything specific to one person (sessions, chores, note locations, sounds,
labels) is user configuration, edited in a settings GUI.

## 2. Decisions

| Date | Decision |
| --- | --- |
| 2026-12-07 | Language: Rust (stable). Platform: Windows 10/11 only. |
| 2026-12-07 | GUI: **egui** (via eframe) draws every window. AppBar docking, DPI and monitor handling use Win32 directly through Microsoft's `windows` crate. |
| 2026-12-07 | Task source: **Markdown period notes** (daily, weekly, monthly, yearly) with `- [ ]` / `- [x]` checkboxes. Each period has its own folder, date format and template, compatible with Obsidian's Daily Notes and Periodic Notes settings. "Due this week" means the tasks in this week's note. Ticking a box writes back to the file. |
| 2026-12-07 | Chores count as done when a ticked note task contains one of the chore's keywords, **or** when the user marks the chore done on the bar. |
| 2026-12-07 | Transplanted in addition to the notes: session-change sounds, rest/sleep-time display (with neutral, configurable labels), open-notes flyout. |
| 2026-12-07 | **Performance warnings become an extension** in its own public sibling repo, not part of the base bar. |
| 2026-12-07 | Not transplanted: fitness/walks (and its Google Health API use); community-specific features, which go to a private extension. |
| 2026-12-07 | Licence: **MIT**. |
| 2026-12-07 | Extensions run **out of process** and talk newline-delimited JSON (6.10). |
| 2026-12-07 | Name: **Tasuki**. Executable `tasuki.exe`. No crate of that name on crates.io (human checked, 2026-12-07); names are only reserved by publishing, so it is re-checked before release. |
| 2026-12-07 | One bar, on the **main (primary) monitor** only. |
| 2026-12-07 | Icons: **Tabler Icons** 3.55.0 (MIT), copied from `../tabler-icons-3.55.0` with their licence. |
| 2026-12-07 | Missing period notes opened in Obsidian are **created by Obsidian**, not Tasuki, so its template plugins run. |
| 2026-12-13 | **Quarterly notes** join the periods, as in Periodic Notes (off by default), and templates are filled the way Periodic Notes fills them (its source read with the human's permission). |
| 2026-12-09 | Replaces the above: Obsidian's `open` URI reports "file not found" for a missing note, so **Tasuki creates missing notes from the period's template** before opening them in Obsidian, as the original did. Only today's daily note is still left to Obsidian (`obsidian://daily`). |
| 2026-12-07 | **No red on the bar.** Anything needing attention is yellow, as in the original. |
| 2026-12-07 | The bar looks like the original's glass: acrylic blur under a dark navy tint (colour configurable), 40 px high by default, text sized to the bar, no window border. |
| 2026-12-07 | CI: GitHub Actions, once the repo is published. The agent walks the human through it, as it is their first CI setup. |
| 2026-12-22 | **Carry unfinished tasks forward** (opt-in, off by default): when a period ends, its note's open tasks are copied to the next longer period's current note and marked `[>]` where they were; the year's go to next year's note (6.15). |
| 2026-12-22 | Adding a task to, or dropping one on, a task panel section whose note does not exist yet **creates the note** from its template first (6.8). |
| 2026-12-08 | Work since 0.1.0 counts towards **0.2.0** (not released yet). User-facing changes are recorded in `CHANGELOG.md` (Keep a Changelog style, under "Unreleased") in the same commit as the change. |

## 3. Technology

- Per-monitor DPI awareness v2 is set by winit (through eframe) at start-up,
  so no application manifest is needed for it.
- Menus (the right-click menu, later the notes flyout) are native Win32
  pop-up menus: egui pop-ups cannot leave the bar's few-pixel-tall window.
  The bar's tooltips are small native windows for the same reason
  (`tooltip.rs`).
- Rust stable, edition 2024, **MSRV 1.99** (`rust-version` in the workspace
  `Cargo.toml`). Workspace lints deny `unsafe_op_in_unsafe_fn` and warn on
  `unwrap`/`expect` outside tests and on `unsafe` blocks without a
  `// SAFETY:` comment.
- Windows only.

Dependencies. **Added** ones were approved by the human; the rest are
proposals that still need approval when they are added (AGENTS.md section
8), with licences re-checked then. Cargo keeps its registry cache in the
user's default Cargo home (human, 2026-12-07).

Added (2026-12-07): `chrono` 0.4.45 (clock feature only in the app),
`serde` 1.0.229, `toml` 1.2.3, `eframe` 0.38.0 (glow renderer and
accesskit only; egui's bundled fonts are off and Windows' Segoe UI is
loaded at run time), `windows` 0.101.0, `raw-window-handle` 0.6,
`tracing` 0.1.44, `tracing-subscriber` 0.3.23. The full tree (about 150
crates) is MIT, Apache-2.0, BSD, ISC, Zlib or Unicode-3.0; `self_cell` is
"Apache-2.0 OR GPL-2.0" and is used under Apache-2.0.

Added (2026-12-08, human): `pulldown-cmark` (Markdown release notes) and
`ed25519-dalek` (update signatures).

| Crate | Purpose | Licence |
| --- | --- | --- |
| `windows` | Win32: `SHAppBarMessage`, monitors, DPI, DWM, registry, audio endpoints | MIT OR Apache-2.0 |
| `eframe` / `egui` | Windows and widgets | MIT OR Apache-2.0 |
| `serde`, `serde_json`, `toml` | Configuration, Obsidian settings import, extension protocol | MIT OR Apache-2.0 |
| `chrono` | Dates, ISO and locale weeks, local time | MIT OR Apache-2.0 |
| `notify` | Watching note files | verify at add time |
| `rodio` (or `cpal` + decoder) | Session sounds | MIT OR Apache-2.0 |
| `directories` | Locating the user config folder | MIT OR Apache-2.0 |
| `tracing`, `tracing-subscriber` | Logging | MIT |
| `resvg` (or egui's SVG loader) | Drawing Tabler SVG icons | MIT OR Apache-2.0 |

## 4. Architecture

A Cargo workspace:

```
tasuki/
  crates/
    tasuki-core/   pure logic, no Win32 or GUI: config model, sessions,
                   day periods, date formatting, note date formats,
                   Markdown task parsing and editing, chore evaluation.
                   Takes "now" as a parameter so everything is testable.
    tasuki/        the binary: eframe windows, the Win32 platform layer
                   (appbar, monitor, DPI), note watching, sounds,
                   startup registration, settings GUI, extension host.
    tasuki-extension-api/   protocol types for extensions (added in phase 8)
  assets/icons/    Tabler icons in use, with Tabler's LICENSE
  tests/fixtures/  a dummy notes vault (with .obsidian settings) for tests
```

Threads: the UI runs on the eframe main thread. Note watching, sound playback
and extension I/O run on background threads and send results to the UI over
channels, then request a repaint. The UI repaints at most once a second when
idle (for the clock), not continuously.

## 5. Platform layer (AppBar)

One implementation, used by both the top bar and the task panel:

- Register with `ABM_NEW` and a registered callback message. Subclass the
  window procedure to receive it.
- Position: `ABM_QUERYPOS`, adjust for the edge, `ABM_SETPOS`, then move the
  window to the granted rectangle. The bar's thickness is a logical size
  multiplied by the primary monitor's DPI scale.
- React to `ABN_POSCHANGED` and `ABN_STATECHANGE` (re-position),
  `ABN_FULLSCREENAPP` (drop behind full-screen apps and come back after),
  `WM_DISPLAYCHANGE` and `WM_DPICHANGED` (re-read the primary monitor, which
  may have changed, and re-position).
- No title bar, no resize border, square corners (DWM corner preference),
  not in the taskbar or Alt+Tab, never steals focus.
- **Always unregister** (`ABM_REMOVE`): on normal exit, on window close, on
  Ctrl+C, on `WM_ENDSESSION`, and from a panic hook. A crashed bar must not
  leave reserved space behind. (A process killed outright, for example with
  Task Manager's End task, gets no chance to clean up; Windows then keeps
  the space until Explorer restarts.)
- The positioning request starts from the monitor's full rectangle, not the
  work area, and AppBar notifications are read from wParam.
- Always the top edge of the primary monitor (decision 2026-12-07).

Original bugs **not** to carry over: two competing helper classes; the
window being unregistered through the helper that never registered it; a
hard-coded 1.5 scale fallback; bar heights that disagree (20 vs 40); a
"register" call that unregisters when called twice; a leaked delegate
handle; positioning from the work area (which already excludes the bar);
reading the notification code from lParam instead of wParam.

## 6. Features

### 6.1 Date and time (right end of the bar)

Default format as in the original: `Monday December 7th, 05:56 pm` (weekday,
month, ordinal day, 12-hour time with leading zero, lower-case am/pm).
Setting: 12- or 24-hour clock. Updates every second.

### 6.2 Sessions

- The user configures a list of sessions: name, start time, end time. The
  original's six sessions (09:00 to 23:00 in 2 h 20 min blocks) become the
  default example.
- Centre of the bar: one progress segment per session (empty before it,
  partly filled during it, full after it).
- Left of the bar: the current session's name and the time left in it,
  humanised to two units with minutes as the smallest (`1 hour, 20 minutes`).
- Validation in settings: start before end, no overlaps. Sessions crossing
  midnight are not supported in v1 (rejected with a clear message).
- Original bug fixed: the current session was derived from integer
  percentages, so the first 1% of a session (about a minute and a half)
  counted as "no session", and its start sound played late.

### 6.3 Day periods (rest and sleep)

Three optional time windows, each allowed to cross midnight, each with a
configurable label:

| Window | Original times | Effect | Default label |
| --- | --- | --- | --- |
| Rest | 22:00 to 08:00 | Label replaces the current task; chore lamps hidden | `Resting` |
| Sleep | 23:45 to 06:00 | Label replaces the session progress | `Sleep time` |
| Very late | 01:00 to 06:00 | The sleep label turns yellow | (uses the sleep label) |

The original's "Off-Duty" is the human's personal flair; they can set it as
their own label.

### 6.4 Period notes

Settings: the notes root (vault) folder, then for each period (day, week,
month, quarter, year):

- **enabled**
- **folder**, relative to the root. Periods may share one folder or each
  have their own.
- **format**: a date format in **Moment.js syntax**, the same as Obsidian
  uses. It may contain `/` to put notes in dated subfolders (for example
  `YYYY/MM/YYYY-MM-DD`). Text in `[brackets]` is literal.
- **template** file, optional.

Defaults match Obsidian's own defaults:

| Period | Folder | Format | Example |
| --- | --- | --- | --- |
| Day | (root) | `YYYY-MM-DD` | `2026-12-07.md` |
| Week | (root) | `gggg-[W]ww` | `2026-W50.md` |
| Month | (root) | `YYYY-MM` | `2026-12.md` |
| Quarter (off) | (root) | `YYYY-[Q]Q` | `2026-Q4.md` |
| Year | (root) | `YYYY` | `2026.md` |

Supported format tokens in v1 (English names): `YYYY YY Q M MM MMM MMMM D DD
Do DDD DDDD d dd ddd dddd E e w ww wo gggg gg W WW Wo GGGG GG`, plus
`[literal]` text. An unsupported token is reported in settings, not guessed.
Templates may also show times (`H HH h hh k kk m mm s ss A a`); note names
may not.

Quarterly notes are Periodic Notes' (Obsidian itself has none), so they start
turned off, as in that plugin.
Locale weeks (`w`, `gggg`) use a configurable first day of the week and
first-week rule, defaulting to Moment's English locale (weeks start Sunday;
week 1 contains 1 January). `W`/`GGGG` are ISO weeks.

**Import from Obsidian** (button in settings): reads the vault's Daily Notes
settings (`.obsidian/daily-notes.json`) and, if present, the Periodic Notes
plugin settings (`.obsidian/plugins/periodic-notes/data.json`), and fills in
folder, format and template for each period. Neither file is documented, so
both are read field by field and anything unexpected is skipped (see
`obsidian_import.rs` for the shapes handled: Periodic Notes 0.x and its
1.x calendar sets). Periodic Notes wins for daily notes only when it has
them turned on. This reads the user's vault at runtime, which is the app's
access, not the agent's.

Reading notes: files are read with sharing that tolerates the editor writing
at the same time, retried with back-off on lock errors, and re-read after a
short debounce when the watcher reports a change. At midnight the watcher
switches to the new day's (and, when they change, week's, month's and year's)
files.

Task syntax: lines whose trimmed text starts with a bullet (`-`, `*`, `+`,
`•`, or a number followed by `.` or `)`), then optional spaces, then `[ ]`
(open), `[x]`/`[X]` (done) or `[c]` with another character (another status,
which is neither open nor done), then non-empty text. Indentation defines
nesting; a tab counts as four spaces. Lines in YAML front matter and fenced
code blocks are never tasks. (The original accepted only `-`, `*`, `•` and
lower-case `[x]`.)

### 6.5 Current task (left of the bar)

From today's daily note: the first **top-level** open task, followed by the
first open task at each deeper level beneath it, skipping done tasks and their
subtrees, joined with ` -> `. Example: `Write report -> Introduction -> Find
sources`. "No current task" when there is none. The bar draws the
separator as an arrow (`→`), as the original's font did. While resting, the
rest label replaces the session and task, as in the original.

Clicking it opens today's note.

### 6.6 Open-notes flyout

A small button next to the current task (visible on hover) opens a menu:
Today, This week, This month, This quarter, This year; Tomorrow, Next week,
Next month, Next quarter, Next year; Yesterday, Last week, Last month, Last
quarter, Last year. Disabled periods are left out.

Opening method (setting):

- **Obsidian** (`obsidian://` URI, the default): notes open with
  `obsidian://open?path=<absolute path>` (as the original did). Today's
  daily note, when missing, opens with
  `obsidian://daily?vault=<root folder name>`, which creates it with the
  user's Daily notes template, but only if the vault's
  `.obsidian/core-plugins.json` shows the Daily notes core plugin on (with
  Periodic Notes instead, the URI does nothing). Any other missing note is created by Tasuki
  from the period's template first, as for the default app below: `open`
  shows "file not found" for a missing file (human, 2026-12-09).
- **Default app** for `.md` files: a missing note is created from the
  period's template first.

Templates are filled as Periodic Notes fills them (`templates.rs` lists the
rules, from the plugin's `applyTemplateTransformations`): `{{title}}` and
`{{date}}` are the note's name, `{{time}}` the time; daily notes add
`{{yesterday}}` and `{{tomorrow}}`, weekly notes `{{monday:FORMAT}}` and the
other days, and monthly, quarterly and yearly notes `{{month}}`,
`{{quarter}}` and `{{year}}`. `{{date}}`, `{{time}}` and the period ones take
an offset and a format (`{{date+1d:dddd}}`). Tasuki reads `{{date...}}` and
`{{time...}}` in every note, where the plugin reads them in daily notes only.
Anything else (for example Templater's `<% %>`) is left as it is.

### 6.7 Chores

- Each chore (configured in the settings GUI): name, keywords, "show after"
  days, "overdue after" days.
- Last done = the most recent day on which either a ticked task in that day's
  note contains a keyword (case-insensitive substring), or the user clicked
  the chore's lamp and chose "Done today" (stored in the app's data folder).
- Look-back: a configurable number of days of daily notes (default 60).
- A lamp (the chore's name, as in the original) appears on the right of the
  bar, left of the clock, when days since last done ≥ "show after"; it turns
  yellow when > "overdue after". Tooltip: `Last done 9 days ago` or `Never
  done`. Clicking it offers "Done today", or "Not done today after all" to
  undo a mark made by mistake.
- Original bugs fixed: chores never done showed `9999 days ago`; 60 days were
  loaded but 64 were searched; the vault path came from an environment
  variable and the app crashed without it.
- No default chores ship. The settings GUI starts empty with an example
  placeholder.

### 6.8 Task panel (new)

- A button at the left end of the top bar opens a second AppBar docked to the
  **left** edge, below the top bar; clicking it again (or pressing Escape)
  closes it and releases its space.
- It slides open. The slide animates the window only; the AppBar space is
  claimed once at the final width, so other windows reflow once, not every
  frame.
- Sections **Today**, **This week**, **This month**, **This quarter**,
  **This year**, from
  the matching period notes (disabled periods are left out). Each shows that
  note's tasks with checkboxes, nested by indentation. Done tasks can be
  hidden (setting).
- Ticking or unticking a box rewrites only that line's `[ ]`/`[x]`. Before
  writing, the app re-reads the file and checks the line is unchanged; if the
  file changed, it refreshes and does not write.
- A section whose note does not exist shows "No note yet" and an "Open"
  button (6.6). Its **+** and dropping a task on it still work: Tasuki
  first creates the note from the period's template (human, 2026-12-22),
  as the open-notes menu does; for today's daily note too, so a template
  meant for Obsidian plugins such as Templater is copied unprocessed.
- Whether the panel is open is remembered too, so Tasuki starts with it
  open if it was (human, 2026-12-27), without the panel taking the focus.
  Both are saved as they change, in `task-panel.toml`. A fold is known by its
  period and the texts of the task and those above it, so it outlives edits
  elsewhere in the note and a recurring task stays folded the next day;
  the newest 200 are kept.
- Width is configurable (`[task_panel] width`, logical pixels, default
  360; `hide_done`, default off).
- Tasks with another status (`[-]`, `[>]`, ...) are listed without a
  checkbox: Tasuki does not know what they mean, so it does not change them.
- The panel is an egui viewport that exists only while open; its native
  handle is found by title on the UI thread. It may take focus (for
  Escape and typing new tasks); the bar never does.
- Editing (human, 2026-12-08), all written back to the note:
  - Clicking a section's heading opens its note, as the open-notes menu
    does (6.6).
  - A **+** on each heading adds a task at the end of that note's task list
    (after the last top-level task and its subtasks; at the end of a note
    without tasks). Enter adds it and opens another box below it at the
    same depth; Escape cancels. **Tab** and **Shift+Tab** nest the task
    being typed one level deeper or shallower, as in Obsidian (human,
    2026-12-24), within the limits a dragged task has there (below).
  - Hovering a task shows a **+** at its right end that adds a subtask,
    as Add subtask does (human, 2026-12-24); its room is kept when hidden
    so the text does not reflow.
  - Right-click on a task: **Add subtask** (becomes its first subtask) and
    **Delete**, which takes its subtasks too (the menu says how many).
  - Tasks with subtasks **fold** with an arrow; folds are remembered
    between runs (human, 2026-12-27).
  - **Drag** a task to move it with its subtasks, within a note or to
    another section's note. It lifts out as a card; the other rows part to
    show where it will land. Moving the pointer sideways sets how deep it
    nests: at most one level below the task above it, and no shallower than
    the task below it.
- Edits work on a task's **subtree**: its line and the lines after it that
  are indented more (blank lines inside kept). Moved lines are re-indented
  by level to the target note's style (tabs, Obsidian's default, or its
  space width). New tasks copy the neighbouring bullet (`-`, `*`, `+`; a
  numbered list gets `-`). Like ticking, every edit re-reads the note and
  writes nothing if the lines it touches changed. A move between notes
  writes the target first, so a failure leaves the task in both notes
  rather than neither. Logic in `tasuki-core::task_edit`.
- **Undo and problems** (human, 2026-12-08): after a delete or move, a
  message at the bottom of the panel offers **Undo** (or Ctrl+Z) for 8
  seconds, longer while the pointer is on it. Undo restores each note's
  text from before the change only if every note is still exactly as
  Tasuki wrote it; otherwise it writes nothing and says so. A note Tasuki
  created for a move (a missing target note) is deleted again by Undo. A refused or
  failed edit shows why there, in yellow (for example "The note changed
  since it was shown, so nothing was written."); details go to the log.
  Ticking and adding show no message.

### 6.9 Session sounds

- Optional. Per session: a sound file to play when it starts. One sound for
  "last session ended".
- Played on the default **communications** audio device so Windows ducks
  other audio, as in the original. Falls back to the default device if
  that fails.
- No sounds are bundled; the user picks files (MP3 or WAV).
- When: a session's own sound when it starts; the "session ended" sound
  when the day leaves a session and no other starts straight away (between
  sessions or after the last), as the original's "Melody". Nothing plays
  when Tasuki starts in the middle of a session. Sounds over 60 s are cut
  off.
- How: Media Foundation's Source Reader decodes to PCM; WASAPI shared mode
  (with automatic format conversion) plays it, no new dependency. Settings:
  `[sounds] enabled, session_ended`, and `sound` on each session.

### 6.10 Extensions

Rust has no stable plugin ABI, so extensions run **out of process**:

- The user lists extension executables in settings. The bar starts each one
  and talks to it over stdin/stdout with newline-delimited JSON.
- An extension can publish **bar items** (text, tooltip, colour role such as
  normal or warning, optional icon), update or remove them, and receive click
  events. That covers the performance-warnings extension and the private
  community extension.
- Messages carry a protocol version; unknown messages are ignored. A
  crashing extension is logged and its items removed; the bar keeps running.
- Protocol types live in `tasuki-extension-api` so Rust extensions can share
  them; extensions in other languages just follow the documented JSON.
- Built: messages `hello`/`click`/`shutdown` to the extension,
  `hello`/`set_item`/`remove_item` from it (roles normal, dim, attention; no
  red). Started without a console window, in the program's folder, inside
  a job object that ends it with Tasuki. Restarted after 2 s, 10 s, 1 min,
  then every 5 min; a 5-minute run resets that. At most 20 items of 200
  characters each. Settings: `[[extensions]] enabled, program, args`.
- For extensions that open things (2026-12-27): on a click Tasuki passes on
  its right to bring a window forward (`AllowSetForegroundWindow`), and the
  job lets children break away (`CREATE_BREAKAWAY_FROM_JOB`), or a program
  an extension starts would be killed with Tasuki. An item may have an
  `outline` colour, so extensions' items stand apart from chores. Items that do not fit
  between the centre and the clock are shortened, widest first; chores keep
  their full width.
  Documentation for extension authors:
  `crates/tasuki-extension-api/PROTOCOL.md`.

#### First extension: system monitor (sibling repo, public)

The original's performance warnings, as the extension that proves the
protocol:

- Samples once a second; averages over a configurable window (default 20 s).
- Warnings (each optional, threshold configurable): CPU busy %, GPU busy %,
  free RAM, free VRAM. Shown as one warning item, for example `RAM, VRAM`.
- VRAM from DXGI (`QueryVideoMemoryInfo`), which works for any GPU vendor
  (the original shelled out to `nvidia-smi` every second). GPU busy % from the
  Windows "GPU Engine" performance counters.
- Original state for reference: CPU warning disabled, GPU never implemented
  (always 0), RAM < 8192 MB free, VRAM < 2048 MB free.

#### Claude status (sibling repo `tasuki-claude-status`, 2026-12-27)

An item per open Claude Code tab: working, turn over with a background task
running, or waiting for the user (yellow). It joins `claude agents --json`
(which tabs exist, and whether they are busy or asking something) with Claude
Code's `Stop` hook (background tasks, which the listing leaves out). Design
and findings are in that repo's README and AGENTS.md.

### 6.11 Settings window

An ordinary (non-AppBar) egui window, opened from the bar's right-click menu.
It has only a close button and Tasuki's own icon (`assets/tasuki.svg`).
Its look (and popups') comes from `theme.rs`: dark blue-greys that sit with
the bar's navy, a soft blue accent, yellow only for attention; pages are
cards in a column at most 760 px wide; on/off settings are toggle switches.
Text is Segoe UI Variable (Windows 11), falling back to Segoe UI.
Pages: Sessions, Day periods, Chores, Notes, Sounds, Appearance (height,
tint colour and opacity, blur), Start with Windows, Extensions.

The blur uses `SetWindowCompositionAttribute` (acrylic), looked up at run
time. It is undocumented, but Windows 11's documented system backdrop goes
flat while a window is inactive, and the bar never is. If the call is
missing or refused, the bar paints a plain tint instead. Windows 11's
accent-coloured window border is turned off for the bar. The acrylic replaces
the blur-behind setting winit uses for transparency, so the window frame is
extended over the whole bar (and the caption-button styles removed, or
Windows draws minimise, maximise and close on it). Changes are validated, then saved
and applied immediately: the window edits a copy, and saves it 0.6 s after
the last edit (or when closed) if `Config::sanitize` finds nothing wrong.
Problems are listed in yellow on their page, and the page's name turns
yellow. Saving rewrites `config.toml`, so comments in a hand-edited file
are not kept. Sounds, Start with Windows and Extensions pages come with
those features (phases 7 and 8).

### 6.12 App menu and startup

- Right-click on the bar: Settings, Reload configuration, Quit. (Replaces the
  original's undocumented "press R to restart".)
- **Start with Windows** is an opt-in setting (HKCU `Run` key, value
  `Tasuki`, no elevation). The original wrote the Run key unconditionally on
  every start. The registry is the only record (not `config.toml`); the
  settings page reads it back and offers to re-point an entry that starts
  another copy. A non-default data folder is passed with `--data-dir`.
- Single instance: a second launch exits.

### 6.14 Installation and updates (human, 2026-12-08)

**Installing.** Tasuki installs itself; no installer toolkit. The release's
`tasuki-<version>-setup.exe` is `tasuki.exe` under another name. Started as
`*setup.exe` (or with `--install`), it shows an install window instead of
the bar:

- Per user, no administrator prompt: `%LOCALAPPDATA%\Programs\Tasuki\`
  gets `tasuki.exe`, `LICENSE` and `THIRD-PARTY-LICENSES.txt` (the notices
  are built into the exe by `package.py`). Settings stay in
  `%APPDATA%\Tasuki` (section 7).
- A Start menu shortcut, and an entry in Add/Remove Programs (HKCU
  `...\Uninstall\Tasuki`: name, version, icon, size, location, uninstall
  commands; no modify or repair).
- Options: Start with Windows (on by default; re-points an entry left by a
  zip copy), and start Tasuki when done.
- A Tasuki already running from the install folder is asked to close (its
  bar window gets WM_CLOSE, so the AppBar is released) before the exe is
  replaced.
- Each start of the installed copy brings its Add/Remove Programs entry up
  to date, so an update needs no installer run.

**Uninstalling** (`tasuki.exe --uninstall`, from Add/Remove Programs): asks
first (`--quiet` does not), closes Tasuki, removes the shortcut, the
uninstall entry and a startup entry pointing into the install folder, then
the folder (a hidden `cmd` deletes it once the uninstaller has exited,
since a running exe cannot delete itself). Settings are kept.

**Channels.** `[updates] channel`, only `stable` for now: the newest
published GitHub release that is not a draft or pre-release. A later
`beta` would also take pre-releases (tags such as `v0.3.0-beta.1`).
Versions compare as Semantic Versioning.

**Checking.** Only a release build of the installed copy updates itself,
and only if it was built with a repository (`TASUKI_REPOSITORY`, set from
`github.repository` by the release workflow; the source names no account).
With `[updates] automatic = true` (default), it checks once a day at a time
of day picked at random once per installation (`updates.toml` in the data
folder, with the last check). A computer that was off at that time checks
after a random 1 to 60 minutes once Tasuki runs. Requests go through
WinHTTP (system proxy and certificates, no new dependency) to the GitHub
releases API, unauthenticated, with a `Tasuki/<version>` user agent.

**Downloading.** The release's `tasuki-<version>-setup.exe` and its
`.sig` go to the data folder's `updates\`. The signature is Ed25519 over
the exe, made in the release workflow with a private key kept as a GitHub
secret (`TASUKI_SIGNING_KEY`); the public key is `assets/release-key.pub`.
A missing, wrong or unverifiable signature means no update.

**Switching.** Once downloaded, Tasuki renames its running exe to
`tasuki.old.exe`, puts the new one in its place and restarts when idle:
the settings closed, and the pointer away from the bar and the task panel for
a minute. The panel may be open, as it is again after the restart (human,
2026-12-27), but not while a task is dragged or half typed. The new process (started with `--after <pid>`) waits for the old
one to exit before docking; the old exe is deleted on the next start.
A failure puts the old exe back.

**Settings, Updates page:** automatic updates on/off, the channel (Stable
only for now), the last check and its result, **Check now**, and when one is
found **Download and install** (restarts at once: the user asked). Below,
the release notes of the running version: its `CHANGELOG.md` section, built
into the exe and drawn from Markdown (`pulldown-cmark`, our own renderer
in the settings theme).

**Releasing.** `python scripts/release.py <version>` (from a clean `main`):
sets the version, turns `## Unreleased` into `## <version> (<date>)` in
`CHANGELOG.md`, commits and tags `v<version>`. The human pushes the tag;
`.github/workflows/release.yml` then checks, builds (`package.py`: the zip,
the setup exe, its signature, the release notes), and publishes a GitHub
release with that changelog section as its text (a pre-release if the
version has a `-` suffix).

### 6.15 Carrying unfinished tasks forward (human, 2026-12-22)

- Setting `[notes] carry_forward`, **off** by default (it changes notes on
  its own): "Carry unfinished tasks forward" on the Notes page.
- When a period ends, the open tasks left in its note are **copied** to the
  end of the task list of the next longer period's **current** note: a
  day's to this week's, a week's to this month's (or this quarter's), and
  so on, skipping periods that are turned off. The longest period turned on
  carries into its own next note, so a year's go to next year's note. A
  missing target note is created from its template.
- In the old note each carried open task is marked **`[>]`** (the
  bullet-journal sign for a task moved on), so the note still shows what was
  planned and nothing is carried twice. The panel lists `[>]` tasks without
  a checkbox (6.8).
- What is carried: each open task with its whole subtree (done subtasks
  included, re-indented to the target note's style). An open task under a
  done one is carried on its own; one under a task with another mark (`[-]`,
  `[>]`, ...) stays.
- When: `carry-forward.toml` in the data folder holds the last day it ran
  for, moved to today each day whether the setting is on or not, so turning
  it on never sweeps old notes. After days without Tasuki, every note that
  ended meanwhile is carried (at most a year back). A failure is logged and
  retried ten minutes later. The target is written first, as with moves.
- Logic in `tasuki-core::carry_forward`; files in `task_write.rs` and
  `carry_forward.rs`.

### 6.13 Icons

Tabler Icons 3.55.0 (MIT, Paweł Kuna), outline style, copied as SVG from
`../tabler-icons-3.55.0/icons/outline/` into `assets/icons/` only as each
one is used, with Tabler's `LICENSE` beside them and an entry in `NOTICE.md`.
The source SVGs start with a metadata comment and draw with
`stroke="currentColor"`; the icon loader sets the colour from the theme.

## 7. Configuration and data

- `config.toml` and `chores-done.toml` (manual chore history) in
  `%APPDATA%\Tasuki\`. Chore history is keyed by chore name, so renaming a
  chore in settings must carry its history over to the new name.
- `carry-forward.toml`: the last day unfinished tasks were carried for
  (6.15).
- `task-panel.toml`: whether the task panel is open, and its folded tasks
  (6.8).
- `updates.toml` (the updater's time of day and last check) and
  `updates\` (a downloaded update until it is installed), see 6.14.
- `--data-dir <path>` overrides it. During development, agents always run
  with `--data-dir dev-data` (git-ignored) and the dummy vault.
- Invalid values are reported in the UI and their defaults used; the app
  never crashes on a bad config file.
- The config file is watched and reloaded when it changes.

## 8. Testing

- `tasuki-core`: unit tests for every rule above, with fixed "now" values,
  including midnight crossings, ISO and locale week boundaries (for example
  the last days of December and first days of January), every supported
  format token, and the task-parsing edge cases (tabs, `•` bullets, `[X]`,
  CRLF, empty lines inside nests).
- Note reading, writing and Obsidian settings import: tests against
  `tests/fixtures/` and temporary copies under `tmp/`.
- The Win32 and UI layers are checked by the human on a real desktop
  (AGENTS.md section 5).
- Every commit: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, `cargo test`.

## 9. Open questions

None at present.
