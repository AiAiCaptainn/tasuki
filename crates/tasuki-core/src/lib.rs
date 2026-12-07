//! Platform-independent logic for Tasuki: configuration, sessions, day
//! periods, date formatting, period-note paths, Markdown tasks and chores.
//!
//! Nothing here touches Win32, the GUI or the clock: callers pass "now" in,
//! so every rule can be unit-tested (plan.md section 4).
