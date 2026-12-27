# Tasuki: tasks

Work items, in order. Design details are in [plan.md](plan.md); section
numbers refer to it. Tick items when done; a feature is only done after the
human has tested it (AGENTS.md section 5).

## Phase 0: repository setup

- [x] Initialise the repo; add AGENTS.md and .gitignore.
- [x] Write plan.md and tasks.md; settle the first round of open questions.
- [x] Add LICENSE (MIT) and `.gitattributes`.
- [x] Rename the repo folder from `productivity-bar` to `tasuki`.
- [x] Short README.
- [x] Scaffold the Cargo workspace (`tasuki-core`, `tasuki`), edition 2024,
      record the MSRV, add `rustfmt.toml` and clippy settings.
- [x] Add a check script that runs fmt, clippy and tests
      (`scripts\check.cmd`).
- [x] Decide where Cargo's registry cache lives: the user's default Cargo
      home (human, 2026-12-07).

## Phase 1: core logic (`tasuki-core`, fully unit-tested)

- [x] Config model with defaults, validation and error reporting (section 7).
- [x] Sessions: progress per session, current session, time left, humanised
      duration (6.2).
- [x] Day periods with labels, including midnight crossings (6.3).
- [x] Date and time formatting with ordinals and 12/24-hour setting (6.1).
- [x] Moment.js date formats: supported tokens, literals, `/` subfolders,
      ISO and locale weeks (6.4).
- [x] Period note paths for day, week, month and year (6.4).
- [x] Markdown task parser: tasks, nesting, open/done (6.4).
- [x] Current-task chain (6.5).
- [x] Toggle a task line safely, given expected line content (6.8).
- [x] Template placeholder substitution (6.6).
- [x] Chore evaluation from note history and manual history (6.7).
- [x] Dummy notes vaults in `tests/fixtures/`, with separate-folder and
      single-folder layouts.

## Phase 2: platform shell (`tasuki`)

Built 2026-12-07. Tested by the human on 2026-12-07: the bar appears and
docks; right-click > Quit and Ctrl+C both release the space; it steps
behind full-screen video; it follows display scaling changes; after a
fix (Windows minimised it), it moves to the other screen when the primary
monitor is switched off and back when it returns. On hold at the human's
request: signing out with the bar running.

- [x] eframe window: borderless, no taskbar entry, no focus stealing, square
      corners. Per-monitor DPI v2 comes from winit, so no manifest is
      needed.
- [x] AppBar register, position and unregister on the primary monitor (5).
- [x] Handle position, state, full-screen, display and DPI changes (5).
- [x] Guaranteed unregister: exit, close, Ctrl+C, end session, panic (5).
- [x] `--data-dir`, config loading, reload on change and from the menu,
      logging to `tasuki.log`.
- [x] Single instance per data folder.
- [x] Native right-click menu: Reload settings, Quit.
- [x] Icon loading: moved to phase 3 (done there).

## Phase 3: top bar

Built and tested by the human 2026-12-07.

- [x] Icons: `egui_extras` (svg only, approved), `scripts/copy-tabler-icon.py`
      copies icons with Tabler's licence and updates `NOTICE.md` (6.13).
- [x] Layout: left, centre and right areas.
- [x] Task panel button (left end); the panel itself is phase 5.
- [x] Date and time (6.1).
- [x] Session progress, current session and time left (6.2). Segments are
      as wide as their sessions; hovering shows name and times.
- [x] Rest, sleep and very-late displays (6.3).
- [x] Right-click menu: Open settings file (until the settings window in
      phase 6), Reload settings, Quit (6.12).
- [x] After the human's first look (2026-12-07): no red (yellow instead),
      40 px default height with text sized to it, wider margins, thin
      progress lines, acrylic blur, no window border.
- [x] Second look: glass across the whole bar (frame extended), no
      caption buttons, configurable tint colour (navy by default).

## Phase 4: notes

Built and tested on the human's desktop 2026-12-07 (host and system
monitor: item shown and removed, status, restart after a kill, ends with
Tasuki).

- [x] Watch the current period notes and switch at midnight (6.4): a
      background thread polls modification times (current notes every 2 s,
      older daily notes once a minute), retries locked files.
- [x] Current task label; click opens today's note (6.5).
- [x] Open-notes flyout: Obsidian creates missing notes; template creation
      only for the default-app method (6.6). *(test: what Obsidian does with
      a missing note other than today's)*
- [x] Chores on the right with tooltips and "Done today" / undo (6.7);
      marks saved in `chores-done.toml`.

## Phase 5: task panel (new)

Built and tested by the human 2026-12-07 (docking, ticking, closing).
Escape not yet confirmed.

- [x] Left-docked AppBar below the top bar, toggled from the button (6.8).
      The AppBar code handles two docks; the top bar keeps the full width.
- [x] Slide animation that claims AppBar space once.
- [x] Today, week, month and year sections with nested checkboxes; "No
      note" with an Open button; `hide_done` setting.
- [x] Write-back with change detection (keeps a BOM and line endings;
      refuses non-UTF-8 notes).

## Phase 6: settings window

Built and tested by the human 2026-12-07 (after layout fixes: fixed-width
text boxes, note periods as wrapping blocks).

- [x] Settings window shell, validation and save (6.11): an egui viewport;
      edits a copy, checks it with `Config::sanitize`, saves 0.6 s after
      the last valid edit (and on close), problems shown in yellow.
- [x] Pages: Sessions, Rest and sleep, Chores, Appearance (with clock and
      task panel).
- [x] Notes page, with "Import from Obsidian" (6.4); `.obsidian` settings
      added to the fixture vaults. Windows' folder and file pickers.
- [x] Pages: Sounds, Start with Windows (phase 7). Extensions page comes
      with phase 8.

## Phase 7: remaining transplanted features

Built and tested by the human 2026-12-07 (sounds with ducking, a real
session change, the Run entry in Task Manager).

- [x] Session sounds on the communications device (6.9): Media Foundation
      decodes, WASAPI plays; falls back to the default device. Sounds page
      with Browse and Play.
- [x] Start with Windows, opt-in (6.12): HKCU Run key, read back from the
      registry; Start with Windows page.

## Phase 8: extensions

Built and tested on the human's desktop 2026-12-07 (host and system
monitor: item shown and removed, status, restart after a kill, ends with
Tasuki).

- [x] `tasuki-extension-api` protocol types and documentation (6.10):
      `crates/tasuki-extension-api`, `PROTOCOL.md`.
- [x] Extension host: start, read, write, restart with back-off, crash
      handling, job object so extensions end with Tasuki.
- [x] Bar items from extensions on the right of the bar; clicks sent back.
- [x] Extensions page in the settings window, with each one's status.
- [x] System monitor extension in its own sibling repo
      (`../tasuki-system-monitor`): CPU (GetSystemTimes), RAM
      (GlobalMemoryStatusEx), VRAM (DXGI dedicated memory minus the "GPU
      Adapter Memory" counter), GPU (busiest "GPU Engine" counter), averaged
      over a window; thresholds as arguments (6.10).

- [x] Claude status extension (`../tasuki-claude-status`), with the host
      changes it needs: items shortened to fit, clicks may bring a window
      forward, children may break away from the job, outlines (6.10).
      Built and tested by the human 2026-12-27.

## Phase 9: release (human-led)

- [x] README text for people finding the repo on GitHub.
- [x] Visual polish, so the bar, panel and settings look less like a
      programmer's UI (the human's wish, 2026-12-07). First pass tested
      by the human 2026-12-07 (all settings pages, no line along the top): theme (`theme.rs`), Segoe UI Variable,
      settings window redone with a sidebar, cards, toggle switches and
      icon buttons, an app icon, close button only, the sidebar icon on the
      bar, and caption buttons kept off the bar (`WM_STYLECHANGING`).
      Second pass tested by the human 2026-12-07: dark right-click menu,
      task panel (semibold headings, "3 of 7" counts, accent checkboxes,
      text wrapping under itself, quieter missing notes), and pills for the
      session, chores and extension items on the bar, with dimmed arrows in
      the current task.
- [x] README screenshots taken against the dummy vault, after the polish
      (`scripts/demo-vault.py`, images in `docs/screenshots/`).
- [x] Teach the human how GitHub Actions CI works, then set it up together
      (fmt, clippy, tests on `windows-latest`): `.github/workflows/ci.yml`
      runs `scripts\check.cmd` on Rust 1.99. Extensions stay local only for
      now, so they have no CI.
- [x] See the first CI run go green once the repo is on GitHub (green on
      2026-12-07).
- [x] Re-check the name is still free on crates.io just before publishing
      (free on 2026-12-07, checked again the same day before publishing).
- [x] Release build and packaging, including the third-party licence
      notices of every bundled crate. Zip tested by the human 2026-12-07
      (runs, icon shows, Start with Windows re-pointed): `scripts/package.py` (LTO release build with
      build paths remapped and checked, zip with README, LICENSE and
      THIRD-PARTY-LICENSES.txt), icon and version details embedded by
      `crates/tasuki/build.rs` without a build crate,
      `cargo run --example make_icon` remakes `assets/tasuki.ico`. A zip,
      not an installer, for the first release.
- [x] Publish to GitHub (human only): published 2026-12-07.

## Wishlist for v1 (the human, 2026-12-07)

To be planned in plan.md as each is started. Work since 0.1.0 counts
towards 0.2.0 (human, 2026-12-08); user-facing changes go in
[CHANGELOG.md](CHANGELOG.md) as they are made.

- [x] Task panel editing (plan.md 6.8), built and tested by the human
      2026-12-08: headings open their note; add a task per
      section and a subtask from the right-click menu; drag to rearrange,
      nest or move between notes (card with animated gap); fold tasks with
      subtasks; right-click > Delete. Undo for deletes and moves, and a
      yellow message when an edit is refused.
- [ ] Choose a custom font in the settings.
- [x] Task panel: Tab and Shift+Tab nest a new task while typing it, as in
      Obsidian (plan.md 6.8), built and tested by the human 2026-12-24.
- [x] Task panel: a **+** on hover adds a subtask; the drop placeholder is
      indented to the real depth (it showed about half), built and tested
      by the human 2026-12-24.
- [x] Carry unfinished tasks forward (plan.md 6.15), built and tested by
      the human 2026-12-22.
- [x] Task panel: **+** and dropping a task work on a note that does not
      exist yet, creating it from its template (plan.md 6.8), built and
      tested by the human 2026-12-22.
- [x] Task panel: open or closed, and folded tasks, are remembered between
      runs (plan.md 6.8), built and tested by the human 2026-12-27.
- [ ] An open task panel no longer holds back automatic updates (plan.md
      6.14). Built 2026-12-27; to be tested with a real update.
- [x] Bar tooltips in full: they were cut off after two lines (found by the
      human 2026-12-27). Built and tested by the human the same day.
- [ ] An installer and auto-updater (v0.1.0 shipped as a zip): see
      phase 10.
- [x] README: replace "There are no downloads yet" with a link to the
      Releases page (done with phase 10).

## Phase 10: installing and updating (plan.md 6.14)

- [x] Core: versions, release list, channel choice, check schedule,
      changelog sections; `[updates]` settings.
- [x] Install, uninstall and the Add/Remove Programs entry; install window.
- [x] WinHTTP download, signature check, switching and restarting.
- [x] Settings: Updates page with release notes drawn from Markdown.
- [x] Release script, release workflow, packaging of the setup exe.
- [ ] The human: make the signing key and its GitHub secret.
- [ ] Tested by the human: install, uninstall, an update from one release
      to the next.
