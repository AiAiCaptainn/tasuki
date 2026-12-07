//! The task panel: a second AppBar down the left edge, below the bar,
//! listing the current period notes' tasks with checkboxes (plan.md 6.8).
//!
//! It is an egui viewport (its own native window) that exists only while the
//! panel is open. Its space is reserved once at full width; the slide only
//! changes how much of that space the window covers.

use crate::appbar::{self, Dock};
use crate::backdrop;
use crate::notes_watch::Snapshot;
use eframe::egui::{
    self, Color32, Margin, RichText, ScrollArea, Sense, UiBuilder, ViewportBuilder, ViewportId,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tasuki_core::config::Config;
use tasuki_core::notes::Period;
use tasuki_core::task_panel::listed_tasks;
use tasuki_core::tasks::{TaskStatus, parse_tasks};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};
use windows::core::BOOL;

const TITLE: &str = "Tasuki tasks";
const SLIDE: Duration = Duration::from_millis(160);
const TEXT: Color32 = Color32::from_gray(230);
const DIM: Color32 = Color32::from_gray(150);
/// Indentation per nesting level, in logical pixels.
const INDENT: f32 = 18.0;

/// What the user did in the panel this frame.
#[derive(Debug, Default)]
pub struct PanelActions {
    /// Tick (`true`) or untick a task: note, line, the line as read.
    pub toggle: Option<(PathBuf, usize, String, bool)>,
    /// Open this period's note (its "Open" button).
    pub open_note: Option<Period>,
    pub close: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Closed,
    Opening(Instant),
    Open,
    Closing(Instant),
}

#[derive(Debug)]
pub struct TaskPanel {
    state: State,
    hwnd: Option<HWND>,
}

impl TaskPanel {
    pub fn new() -> Self {
        Self {
            state: State::Closed,
            hwnd: None,
        }
    }

    pub fn toggle(&mut self) {
        let now = Instant::now();
        self.state = match self.state {
            State::Closed => State::Opening(now),
            // Reverse from where the slide has got to.
            State::Opening(start) => State::Closing(now - (SLIDE.saturating_sub(start.elapsed()))),
            State::Open => State::Closing(now),
            State::Closing(start) => State::Opening(now - (SLIDE.saturating_sub(start.elapsed()))),
        };
    }

    pub fn close(&mut self) {
        if matches!(self.state, State::Opening(_) | State::Open) {
            self.toggle();
        }
    }

    pub fn is_open(&self) -> bool {
        self.state != State::Closed
    }

    /// How far open, 0 to 1, eased.
    fn reveal(&self) -> f32 {
        let progress =
            |start: Instant| (start.elapsed().as_secs_f32() / SLIDE.as_secs_f32()).min(1.0);
        let linear = match self.state {
            State::Closed => 0.0,
            State::Open => 1.0,
            State::Opening(start) => progress(start),
            State::Closing(start) => 1.0 - progress(start),
        };
        // Ease out: quick start, gentle stop.
        1.0 - (1.0 - linear).powi(3)
    }

    /// Re-docks after the width setting changed.
    pub fn set_width(&self, width: u32) {
        appbar::set_thickness(Dock::Left, width);
    }

    /// Keeps the docked window in place. Call it regularly.
    pub fn check_position(&self) {
        if self.state == State::Open {
            appbar::check_position(Dock::Left);
        }
    }

    /// Shows the panel (while open) and returns what the user did in it.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        config: &Config,
        snapshot: &Snapshot,
    ) -> PanelActions {
        // Finish slides.
        match self.state {
            State::Opening(start) if start.elapsed() >= SLIDE => self.state = State::Open,
            State::Closing(start) if start.elapsed() >= SLIDE => {
                self.state = State::Closed;
                appbar::remove(Dock::Left);
                // The window closes when it is no longer shown.
                self.hwnd = None;
            }
            _ => {}
        }
        if self.state == State::Closed {
            return PanelActions::default();
        }

        let width = config.task_panel.width as f32;
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_position([0.0, config.appearance.height as f32])
            .with_inner_size([1.0, 400.0]);
        let reveal = self.reveal();
        let actions = ctx.show_viewport_immediate(
            ViewportId::from_hash_of("tasuki-task-panel"),
            builder,
            |ui, _class| contents(ui, config, snapshot, width),
        );

        if self.hwnd.is_none() {
            self.hwnd = find_window(TITLE);
            if let Some(hwnd) = self.hwnd {
                appbar::set_reveal(Dock::Left, 0.0);
                if let Err(error) = appbar::register(Dock::Left, hwnd, config.task_panel.width) {
                    tracing::error!("could not dock the task panel: {error}");
                }
                backdrop::hide_frame(hwnd);
                backdrop::set_blur(hwnd, &config.appearance);
            }
        }
        appbar::set_reveal(Dock::Left, reveal);
        if matches!(self.state, State::Opening(_) | State::Closing(_)) || self.hwnd.is_none() {
            ctx.request_repaint();
        }
        actions
    }
}

/// The panel's contents, laid out at full width and anchored to the right
/// edge of the window, so they slide in with it.
fn contents(ui: &mut egui::Ui, config: &Config, snapshot: &Snapshot, width: f32) -> PanelActions {
    let mut actions = PanelActions::default();
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        actions.close = true;
    }
    let window = ui.max_rect();
    let area = egui::Rect::from_min_max(
        egui::pos2(window.right() - width, window.top()),
        window.right_bottom(),
    );
    let text_size = (config.appearance.height as f32 * 0.36).clamp(9.0, 28.0);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        for font in ui.style_mut().text_styles.values_mut() {
            font.size = text_size;
        }
        ui.visuals_mut().override_text_color = Some(TEXT);
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    sections(ui, config, snapshot, &mut actions);
                });
            });
    });
    actions
}

fn sections(ui: &mut egui::Ui, config: &Config, snapshot: &Snapshot, actions: &mut PanelActions) {
    if !snapshot.has_root {
        ui.label(
            RichText::new("Set the notes folder in the settings to see tasks here.").color(DIM),
        );
        return;
    }
    let mut first = true;
    for (period, (path, content)) in &snapshot.notes {
        if !first {
            ui.add_space(14.0);
        }
        first = false;
        let heading = match period {
            Period::Day => "Today",
            Period::Week => "This week",
            Period::Month => "This month",
            Period::Year => "This year",
        };
        ui.label(
            RichText::new(heading)
                .strong()
                .size(ui.style().text_styles[&egui::TextStyle::Body].size * 1.1),
        );
        ui.add_space(4.0);
        let Some(content) = content else {
            ui.horizontal(|ui| {
                ui.label(RichText::new("No note").color(DIM));
                if ui.button("Open").clicked() {
                    actions.open_note = Some(*period);
                }
            });
            continue;
        };
        let tasks = parse_tasks(content);
        let listed = listed_tasks(&tasks, config.task_panel.hide_done);
        if listed.is_empty() {
            ui.label(RichText::new("No tasks").color(DIM));
            continue;
        }
        for item in listed {
            let task = item.task;
            let done = task.status == TaskStatus::Done;
            let mut checked = done;
            let colour = match task.status {
                TaskStatus::Open => TEXT,
                _ => DIM,
            };
            // Margins are whole pixels up to 127; deep nesting stops there.
            let indent = (item.depth as f32 * INDENT)
                .min(ui.available_width() / 2.0)
                .min(120.0);
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: indent.round() as i8,
                    ..Margin::ZERO
                })
                .show(ui, |ui| {
                    if task.status == TaskStatus::Open || done {
                        let response =
                            ui.checkbox(&mut checked, RichText::new(&task.text).color(colour));
                        if response.changed() {
                            actions.toggle =
                                Some((path.clone(), task.line, task.raw.clone(), checked));
                        }
                    } else {
                        // Other statuses (`[-]`, `[>]`, ...) are shown but not
                        // ticked from here: Tasuki does not know what they mean.
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("\u{2013} {}", task.text)).color(colour),
                            )
                            .sense(Sense::hover()),
                        );
                    }
                });
        }
    }
}

/// Finds this thread's window with `title`: egui does not hand out the
/// native handles of extra viewports.
fn find_window(title: &str) -> Option<HWND> {
    struct Search {
        title: Vec<u16>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `Search` below, alive for the whole
        // enumeration, which runs on this thread.
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut buffer = [0u16; 64];
        // SAFETY: reads a window title into a buffer of the given size.
        let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        let length = usize::try_from(length).unwrap_or(0);
        if buffer[..length] == search.title[..] {
            search.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        title: title.encode_utf16().collect(),
        found: None,
    };
    // SAFETY: enumerates this thread's windows; `search` outlives the call.
    let _ = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visit),
            LPARAM((&raw mut search) as isize),
        )
    };
    search.found
}
