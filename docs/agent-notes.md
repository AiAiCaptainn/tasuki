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
