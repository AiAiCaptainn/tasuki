//! Platform-independent logic for Tasuki: configuration, sessions, day
//! periods, date formatting, period-note paths, Markdown tasks and chores.
//!
//! Nothing here touches Win32, the GUI or the clock: callers pass "now" in,
//! so every rule can be unit-tested (plan.md section 4).

pub mod appearance;
pub mod carry_forward;
pub mod chores;
pub mod clock;
pub mod config;
pub mod day_periods;
pub mod duration;
pub mod english;
pub mod extensions;
pub mod moment;
pub mod notes;
pub mod obsidian;
pub mod obsidian_import;
pub mod panel_state;
pub mod sessions;
pub mod sounds;
pub mod task_edit;
pub mod task_panel;
pub mod tasks;
pub mod templates;
pub mod time_of_day;
pub mod updates;
pub mod version;
