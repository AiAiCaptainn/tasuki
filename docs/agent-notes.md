# Agent notes

Notes that agents keep between sessions (AGENTS.md section 2). Facts about the
environment and the original that are useful but are not design decisions
(those go in plan.md).

## Environment (2026-12-07)

- Rust toolchain on the machine: rustc / cargo 1.99.1.
- rustfmt 1.10.0 and clippy 0.1.99 are installed with the stable
  toolchain.
- `.gitattributes` keeps files LF in the repo, except `*.cmd` (CRLF, which
  batch files need).
- PowerShell script execution is disabled on this machine, so the check
  script is a batch file (`scripts\check.cmd`). Do not use
  `-ExecutionPolicy Bypass`. Run it from Git Bash with
  `cmd //c "scripts\check.cmd"`.
- In Git Bash, `\c` inside `sed`/`printf` strings gets turned into control
  characters. Use the Write/Edit tools for text containing Windows paths.

## Running the bar (development)

- `cargo run -p tasuki -- --data-dir dev-data` (git-ignored folder). Tell
  the human first (AGENTS.md section 5).
- Stop it gracefully with `taskkill //PID <pid>` from Git Bash (no `/F`):
  that sends WM_CLOSE, so the AppBar is removed. Never kill it with `/F`,
  which leaves the reserved space behind until Explorer restarts.
- `taskkill` without `/F` did nothing on 2026-12-08 while the task panel
  was open (probably the panel's window got WM_CLOSE, which egui's
  immediate viewport ignores). Then ask the human to quit from the bar's
  right-click menu instead.
- The log is `dev-data/tasuki.log` (debug level in debug builds).
- On 2026-12-07 the human's desktop already had a 50 px AppBar at the top
  (probably the original bar); Tasuki stacked below it at 125% scaling.
- eframe 0.38: `App::ui(&mut self, ui, frame)` plus optional `logic`; no
  `update`. `Ui::id` is now `scope_id`; `Id::new` is deprecated for
  `Id::unique`. `windows` 0.101: `BOOL` is in `windows::core`.

- Switching the primary monitor off (2026-12-07): Windows **minimises**
  the bar (window rect -32000,-32000) after the display change, leaving its
  AppBar space empty. `appbar::check_position` (every second) restores it
  with `SW_SHOWNOACTIVATE` and re-docks; `SC_MINIMIZE` is refused (though
  Windows minimised it directly, not through `SC_MINIMIZE`). When the
  monitor returns, Windows may also place the bar just below its own space
  for a moment; the same check re-docks it.

## Where things are in the original

Paths are relative to the original repo's `CaptainDesktopStatusBar/` project
folder. Read only (AGENTS.md section 2).

| Feature | File |
| --- | --- |
| Sessions and progress | `ViewModels/DayProgressViewModel.cs` |
| Current task, chores ("watched tasks"), note watching | `ViewModels/TodayTaskViewModel.cs` |
| Clock, rest/sleep times, session sounds trigger | `Views/MainView.axaml.cs` |
| Bar layout | `Views/MainView.axaml` |
| Notes flyout | `Views/TodayTaskLabel.axaml(.cs)`, `ObsidianLauncher.cs` |
| AppBar (the one actually used) | `AppBarHelper2.cs`, `MonitorHelper.cs`, `NativeMethods.cs` |
| Sounds with ducking | `SoundEffects.cs` |
| Performance warnings | `PerformanceMonitor.cs` |
| Startup registration | `../CaptainDesktopStatusBar.Desktop/Program.cs` (Run key), `StartupManager.cs` (unused) |

Not transplanted: `WalkNfo.cs` (fitness) and the community-specific files
(private extension). `PerformanceMonitor.cs` goes to the system monitor
extension. Never open `client_secret.json`.

## Tabler Icons release

`../tabler-icons-3.55.0` (read only; AGENTS.md section 2) is the full
source release:

- `icons/outline/*.svg` (5,525 icons) and `icons/filled/*.svg` (1,373).
- `LICENSE`: MIT, "Copyright (c) 2020-2026 Paweł Kuna".
- Each SVG starts with a metadata comment (tags, category, version), which
  `icons/outline/` searches can use to find an icon by meaning. Strip the
  comment when copying. Icons are 24×24, stroke width 2, `currentColor`.

## Windows AppBar and window quirks (learned in phases 3 to 5)

- `SetWindowCompositionAttribute` acrylic replaces winit's blur-behind
  transparency: extend the DWM frame over the whole window
  (`DwmExtendFrameIntoClientArea`, -1) and strip `WS_CAPTION`/`WS_SYSMENU`
  /min/max styles, or the window is opaque black and grows caption buttons.
- With two AppBars, `ABM_QUERYPOS`/`ABM_SETPOS` trim the top bar beside the
  left one; the top bar overrides left/right with the monitor's.
- When the work area changes, Windows shifts docked windows by the new work
  area's corner. `appbar.rs` corrects moves in `WM_WINDOWPOSCHANGING`.
- egui does not give native handles of extra viewports; `panel.rs` finds
  the panel's window by title with `EnumThreadWindows`.
- Bar positions in `tasuki.log` (debug level) are the quickest way to see
  who moved what.

- Bright one-pixel line along the top of the bar or panel: winit's
  "undecorated shadow" moves the client area down by one pixel
  (WM_NCCALCSIZE), and Windows 11 draws its border there. The AppBar
  subclass answers WM_NCCALCSIZE itself. Check with the log line "window as
  egui sees it": inner should start at y 0.0, not 0.8.

## Release builds leak build paths

A plain `cargo build --release` puts the Cargo home (with the Windows user
name) and the checkout path into `tasuki.exe`: panic locations of registry
crates and the PDB path in the PE debug directory. `scripts/package.py`
builds into `target/package` with `--remap-path-prefix` and
`/PDBALTPATH:%_PDB%`, then refuses to package if any of those folders is
still in the exe. Never hand out a `target/release` build.
