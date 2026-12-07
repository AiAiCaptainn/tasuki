//! The task panel: a second AppBar down the left edge, below the bar,
//! listing the current period notes' tasks with checkboxes (plan.md 6.8).
//!
//! It is an egui viewport (its own native window) that exists only while the
//! panel is open. Its space is reserved once at full width; the slide only
//! changes how much of that space the window covers.

use crate::appbar::{self, Dock};
use crate::backdrop;
use crate::dialogs::find_window;
use crate::notes_watch::Snapshot;
use crate::theme::{ACCENT, DIM, TEXT, hint, strong, task_row};
use eframe::egui::{
    self, Align, Layout, Margin, RichText, ScrollArea, UiBuilder, ViewportBuilder, ViewportId,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tasuki_core::config::Config;
use tasuki_core::notes::Period;
use tasuki_core::task_panel::listed_tasks;
use tasuki_core::tasks::{TaskStatus, parse_tasks};
use windows::Win32::Foundation::HWND;

const TITLE: &str = "Tasuki tasks";
const SLIDE: Duration = Duration::from_millis(160);
/// Indentation per nesting level, in logical pixels.
const INDENT: f32 = 22.0;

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

    /// Applies a changed glass or tint to the open panel.
    pub fn set_appearance(&self, appearance: &tasuki_core::appearance::Appearance) {
        if let Some(hwnd) = self.hwnd {
            backdrop::set_blur(hwnd, appearance);
        }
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
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(18, 16))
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
        ui.label(hint(
            "Choose your notes folder in the settings to see tasks here.",
        ));
        return;
    }
    let body = ui.style().text_styles[&egui::TextStyle::Body].size;
    let mut first = true;
    for (period, (path, content)) in &snapshot.notes {
        if !first {
            ui.add_space(body * 1.4);
        }
        first = false;
        let heading = match period {
            Period::Day => "Today",
            Period::Week => "This week",
            Period::Month => "This month",
            Period::Year => "This year",
        };
        let tasks = content.as_deref().map(parse_tasks).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(strong(heading).size(body * 1.15).color(TEXT));
            // How far through the period's tasks, for a quick sense of it.
            let tickable = tasks
                .iter()
                .filter(|task| matches!(task.status, TaskStatus::Open | TaskStatus::Done));
            let total = tickable.clone().count();
            let done = tickable
                .filter(|task| task.status == TaskStatus::Done)
                .count();
            if total > 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(hint(format!("{done} of {total}")).small());
                });
            }
        });
        ui.add_space(body * 0.2);
        if content.is_none() {
            ui.horizontal(|ui| {
                ui.label(hint("No note yet"));
                let open = ui
                    .add(egui::Button::new(RichText::new("Open").color(ACCENT)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Open (or create) this note");
                if open.clicked() {
                    actions.open_note = Some(*period);
                }
            });
            continue;
        }
        let listed = listed_tasks(&tasks, config.task_panel.hide_done);
        if listed.is_empty() {
            ui.label(hint(if tasks.is_empty() {
                "No tasks"
            } else {
                "All done"
            }));
            continue;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in listed {
            let task = item.task;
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
                    if matches!(task.status, TaskStatus::Open | TaskStatus::Done) {
                        let mut checked = task.status == TaskStatus::Done;
                        if task_row(ui, Some(&mut checked), &task.text, colour).changed() {
                            actions.toggle =
                                Some((path.clone(), task.line, task.raw.clone(), checked));
                        }
                    } else {
                        // Other statuses (`[-]`, `[>]`, ...) are shown but not
                        // ticked from here: Tasuki does not know what they mean.
                        task_row(ui, None, &task.text, colour);
                    }
                });
        }
    }
}
