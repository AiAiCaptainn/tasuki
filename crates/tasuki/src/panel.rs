//! The task panel: a second AppBar down the left edge, below the bar,
//! listing the current period notes' tasks with checkboxes (plan.md 6.8).
//!
//! It is an egui viewport (its own native window) that exists only while the
//! panel is open. Its space is reserved once at full width; the slide only
//! changes how much of that space the window covers.
//!
//! Tasks can be added, folded, dragged to another place (or another note)
//! and deleted. Dragging lifts the task (with its subtasks) out of the list
//! as a card that follows the pointer; the rows part to show where it will
//! land, indented to the level it will take, which follows the pointer's
//! horizontal movement.

use crate::appbar::{self, Dock};
use crate::backdrop;
use crate::dialogs::find_window;
use crate::menu;
use crate::notes_watch::Snapshot;
use crate::task_write::{Change, Failure, TaskEdit};
use crate::theme::{
    ACCENT, ATTENTION, CARD, CHECK_BORDER, DIM, TEXT, hint, icon, icons, strong, task_row,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, UiBuilder, Vec2, ViewportBuilder, ViewportId, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tasuki_core::config::Config;
use tasuki_core::notes::Period;
use tasuki_core::panel_state::PanelState;
use tasuki_core::task_edit::{Placement, TaskRef};
use tasuki_core::task_panel::{
    DropAt, RowShape, drop_at, drop_depths, indent_new_task, listed_tasks, parent_row,
};
use tasuki_core::tasks::{Task, TaskStatus, parse_tasks};
use windows::Win32::Foundation::HWND;

const TITLE: &str = "Tasuki tasks";
const SLIDE: Duration = Duration::from_millis(160);
/// Indentation per nesting level, in logical pixels.
const INDENT: f32 = 22.0;
/// How long the rows take to part for a dragged task, in seconds.
const GAP_TIME: f32 = 0.14;
/// Keep repainting this long after dragging, so the rows settle.
const SETTLE: Duration = Duration::from_millis(400);

/// How long a change stays undoable, and a problem stays shown (longer
/// while the pointer is on it).
const UNDO_FOR: Duration = Duration::from_secs(8);
const PROBLEM_FOR: Duration = Duration::from_secs(6);

const MENU_ADD_SUBTASK: u32 = 1;
const MENU_DELETE: u32 = 2;

/// What the user did in the panel this frame.
#[derive(Debug, Default)]
pub struct PanelActions {
    /// A change to write to a note.
    pub edit: Option<TaskEdit>,
    /// Open this period's note (its heading, or its "Open" button).
    pub open_note: Option<Period>,
    /// Undo this change ("Undo" or Ctrl+Z).
    pub undo: Option<Change>,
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
    /// The blur still has to be applied again once the window shows (see
    /// [`backdrop::is_visible`]).
    blur_after_show: bool,
    ui: Interaction,
    /// What was last handed out to be saved.
    saved: PanelState,
}

/// A row, identified across frames: its note's period and the texts of the
/// task and its ancestors. Line numbers change as the note is edited; this
/// mostly does not.
type RowKey = (Period, Vec<String>);

/// What the panel remembers between frames.
#[derive(Debug, Default)]
struct Interaction {
    /// What is kept between runs. Its `open` is only brought up to date in
    /// [`TaskPanel::state_to_save`].
    kept: PanelState,
    /// A row was folded or unfolded this frame.
    folds_changed: bool,
    /// When the pointer was last over the panel.
    last_pointer: Option<Instant>,
    drag: Option<Drag>,
    /// Counts drags, so each starts its gap animations afresh.
    drag_serial: u64,
    /// The gaps a dragged task can drop into, as laid out last frame.
    slots: Vec<Slot>,
    editor: Option<Editor>,
    /// A right-click to answer with a menu once the frame is drawn.
    context: Option<ContextRequest>,
    /// Repaint until then, for animations that are still running.
    settle_until: Option<Instant>,
    /// A message at the bottom of the panel.
    notice: Option<Notice>,
}

impl Interaction {
    /// Opens a box for a new first subtask of the row `key` (at `depth`),
    /// unfolding it so the box shows where the subtask will go.
    fn add_subtask(&mut self, period: Period, path: &Path, key: RowKey, depth: usize) {
        self.folds_changed |= self.kept.unfold(key.0, &key.1);
        self.editor = Some(Editor {
            period,
            path: path.to_owned(),
            after: Some(key),
            depth: depth + 1,
            text: String::new(),
            focus: true,
        });
    }
}

/// A short message at the bottom of the panel: a change that can be undone,
/// or why a change was refused.
#[derive(Debug)]
struct Notice {
    text: String,
    /// A problem, shown in yellow (no red in Tasuki).
    attention: bool,
    undo: Option<Change>,
    until: Instant,
}

/// A task being dragged.
#[derive(Debug)]
struct Drag {
    period: Period,
    path: PathBuf,
    task: TaskRef,
    status: TaskStatus,
    text: String,
    /// Visible subtasks carried along.
    carried: usize,
    /// Its depth where it was picked up.
    depth: usize,
    /// Where the pointer holds the card, from its top left corner.
    grab: Vec2,
    size: Vec2,
    /// The pointer's x when picked up: moving right nests deeper.
    start_x: f32,
    target: Option<Target>,
    /// Picked up this frame: last frame's slots still include it.
    fresh: bool,
}

/// Where a dragged task would land: a gap in a section, and a depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    period: Period,
    slot: usize,
    depth: usize,
}

/// A gap a dragged task can drop into.
#[derive(Debug, Clone, Copy)]
struct Slot {
    period: Period,
    index: usize,
    /// Its top, as it would be with no gaps open, so that opening one does
    /// not move the others.
    y: f32,
    /// The depths allowed there.
    depths: (usize, usize),
}

/// A new task being typed.
#[derive(Debug)]
struct Editor {
    period: Period,
    path: PathBuf,
    /// Shown after this row (`None`: at the end of the section). Where the
    /// task goes follows from this and `depth`, as for a dropped task.
    after: Option<RowKey>,
    /// Its nesting depth, changed with Tab and Shift+Tab.
    depth: usize,
    text: String,
    focus: bool,
}

#[derive(Debug)]
struct ContextRequest {
    period: Period,
    path: PathBuf,
    task: TaskRef,
    key: RowKey,
    depth: usize,
    /// Tasks nested under it, which a delete takes too.
    subtasks: usize,
}

impl TaskPanel {
    /// The panel as it was left: open if `kept` says so, without taking
    /// the focus (Tasuki may be starting with Windows).
    pub fn new(kept: PanelState) -> Self {
        Self {
            state: if kept.open {
                State::Opening(Instant::now())
            } else {
                State::Closed
            },
            hwnd: None,
            blur_after_show: false,
            saved: kept.clone(),
            ui: Interaction {
                kept,
                ..Interaction::default()
            },
        }
    }

    /// The state to save, if it changed since the last call. Call it after
    /// the frame's clicks have been handled.
    pub fn state_to_save(&mut self) -> Option<&PanelState> {
        let open = matches!(self.state, State::Opening(_) | State::Open);
        // Checked every frame, so nothing is compared or copied for long
        // lists unless something changed.
        if open == self.saved.open && !std::mem::take(&mut self.ui.folds_changed) {
            return None;
        }
        self.ui.kept.open = open;
        self.saved = self.ui.kept.clone();
        Some(&self.saved)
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

    /// Reports a change written to the notes. Deletes and moves can be
    /// undone for a few seconds.
    pub fn edited(&mut self, edit: &TaskEdit, change: Change) {
        let text = match edit {
            TaskEdit::Delete { .. } => "Task deleted",
            TaskEdit::Move { .. } => "Task moved",
            // Easily put back by hand: no message.
            TaskEdit::Toggle { .. } | TaskEdit::Add { .. } => return,
        };
        self.ui.notice = Some(Notice {
            text: text.to_owned(),
            attention: false,
            undo: Some(change),
            until: Instant::now() + UNDO_FOR,
        });
    }

    /// Reports a change that was refused or failed.
    pub fn refused(&mut self, failure: &Failure) {
        self.ui.notice = Some(Notice {
            text: failure.summary.to_owned(),
            attention: true,
            undo: None,
            until: Instant::now() + PROBLEM_FOR,
        });
    }

    /// Clears the message after an undo.
    pub fn undone(&mut self) {
        self.ui.notice = None;
    }

    pub fn is_open(&self) -> bool {
        self.state != State::Closed
    }

    /// Whether closing the panel now would get in the user's way: the
    /// pointer was over it less than `quiet` ago, a task is being dragged, or
    /// a new one is half typed (however long ago: it would be lost).
    pub fn in_use(&self, quiet: Duration) -> bool {
        self.is_open()
            && (self.ui.last_pointer.is_some_and(|at| at.elapsed() < quiet)
                || self.ui.drag.is_some()
                || self
                    .ui
                    .editor
                    .as_ref()
                    .is_some_and(|editor| !editor.text.trim().is_empty()))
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
                self.ui.drag = None;
                self.ui.editor = None;
                self.ui.notice = None;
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
        let interaction = &mut self.ui;
        let mut actions = ctx.show_viewport_immediate(
            ViewportId::from_hash_of("tasuki-task-panel"),
            builder,
            |ui, _class| contents(ui, config, snapshot, width, interaction),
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
                self.blur_after_show = true;
            }
        }
        if appbar::take_backdrop_refresh(Dock::Left) {
            self.blur_after_show = true;
        }
        if self.blur_after_show
            && let Some(hwnd) = self.hwnd
            && backdrop::is_visible(hwnd)
        {
            self.blur_after_show = false;
            backdrop::set_blur(hwnd, &config.appearance);
        }
        appbar::set_reveal(Dock::Left, reveal);
        if let Some(request) = self.ui.context.take() {
            self.context_menu(request, &mut actions);
            ctx.request_repaint();
        }
        if self.ui.drag.is_some() {
            self.ui.settle_until = Some(Instant::now() + SETTLE);
        }
        if let Some(notice) = &self.ui.notice {
            // Wake up to take it away.
            ctx.request_repaint_after(notice.until.saturating_duration_since(Instant::now()));
        }
        let settling = self
            .ui
            .settle_until
            .is_some_and(|until| Instant::now() < until);
        if matches!(self.state, State::Opening(_) | State::Closing(_))
            || self.hwnd.is_none()
            || settling
        {
            ctx.request_repaint();
        }
        actions
    }

    /// The right-click menu of a task: add a subtask, or delete it.
    fn context_menu(&mut self, request: ContextRequest, actions: &mut PanelActions) {
        let Some(hwnd) = self.hwnd else { return };
        let delete = match request.subtasks {
            0 => "Delete".to_owned(),
            1 => "Delete with its subtask".to_owned(),
            n => format!("Delete with its {n} subtasks"),
        };
        let items = [
            menu::Item::Command {
                id: MENU_ADD_SUBTASK,
                label: "Add subtask",
            },
            menu::Item::Separator,
            menu::Item::Command {
                id: MENU_DELETE,
                label: &delete,
            },
        ];
        match menu::show(hwnd, &items) {
            Some(MENU_ADD_SUBTASK) => {
                self.ui
                    .add_subtask(request.period, &request.path, request.key, request.depth);
            }
            Some(MENU_DELETE) => {
                actions.edit = Some(TaskEdit::Delete {
                    path: request.path,
                    task: request.task,
                });
            }
            _ => {}
        }
    }
}

/// The panel's contents, laid out at full width and anchored to the right
/// edge of the window, so they slide in with it.
fn contents(
    ui: &mut egui::Ui,
    config: &Config,
    snapshot: &Snapshot,
    width: f32,
    state: &mut Interaction,
) -> PanelActions {
    let mut actions = PanelActions::default();
    let (escape, pointer, down) = ui.input(|input| {
        (
            input.key_pressed(egui::Key::Escape),
            input.pointer.latest_pos(),
            input.pointer.primary_down(),
        )
    });
    if ui.input(|input| input.pointer.has_pointer()) {
        state.last_pointer = Some(Instant::now());
    }
    // Escape backs out of the innermost thing going on.
    if escape && state.drag.take().is_none() && state.editor.take().is_none() {
        actions.close = true;
    }
    if state
        .notice
        .as_ref()
        .is_some_and(|n| Instant::now() >= n.until)
    {
        state.notice = None;
    }
    // Ctrl+Z undoes the last change, unless a new task is being typed (its
    // box has its own undo).
    let undo_key = state.editor.is_none()
        && state.notice.as_ref().is_some_and(|n| n.undo.is_some())
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
    if undo_key {
        actions.undo = state.notice.take().and_then(|n| n.undo);
    }
    let dropping = state.drag.is_some() && !down;
    if let Some(drag) = &mut state.drag {
        choose_target(drag, &state.slots, pointer);
    }
    state.slots.clear();

    let window = ui.max_rect();
    let area = Rect::from_min_max(
        pos2(window.right() - width, window.top()),
        window.right_bottom(),
    );
    let text_size = (config.appearance.height as f32 * 0.36).clamp(9.0, 28.0);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        set_text_size(ui, text_size);
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink(false)
                    // Dragging moves tasks, not the list.
                    .scroll_source(
                        egui::scroll_area::ScrollSource::MOUSE_WHEEL
                            | egui::scroll_area::ScrollSource::SCROLL_BAR,
                    )
                    .show(ui, |ui| {
                        // One animated depth for the placeholder, wherever it is.
                        // (Animating it per gap made every other gap pull it
                        // back to 0, so it showed about half the real depth.)
                        let gap_depth = state.drag.as_ref().map_or(0.0, |drag| {
                            ui.ctx().animate_value_with_time(
                                Id::unique(("tasuki-gap-depth", state.drag_serial)),
                                drag.target.map_or(drag.depth, |t| t.depth) as f32,
                                GAP_TIME,
                            )
                        });
                        let mut frame = Frame {
                            config,
                            state: &mut *state,
                            actions: &mut actions,
                            dropping,
                            gaps: 0.0,
                            gap_depth,
                        };
                        frame.sections(ui, snapshot);
                        if let (Some(_), Some(pointer)) = (&state.drag, pointer) {
                            scroll_near_edges(ui, pointer);
                        }
                    });
            });
    });
    if dropping {
        state.drag = None;
    }
    if let (Some(drag), Some(pointer)) = (&state.drag, pointer) {
        drag_card(ui.ctx(), drag, pointer, text_size);
    }
    show_notice(ui.ctx(), state, area, text_size, &mut actions);
    actions
}

/// The message at the bottom of the panel, floating over the list, with
/// "Undo" when the change can be undone.
fn show_notice(
    ctx: &egui::Context,
    state: &mut Interaction,
    area: Rect,
    text_size: f32,
    actions: &mut PanelActions,
) {
    let Some(notice) = &mut state.notice else {
        return;
    };
    let margin = 12.0;
    let mut undo = false;
    let mut dismiss = false;
    let shown = egui::Area::new(Id::unique("tasuki-panel-notice"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(area.left() + margin, area.bottom() - margin))
        .show(ctx, |ui| {
            set_text_size(ui, text_size);
            let border = if notice.attention { ATTENTION } else { ACCENT };
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, border.gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .shadow(egui::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(100),
                })
                .show(ui, |ui| {
                    ui.set_width(area.width() - 2.0 * margin - 24.0);
                    let colour = if notice.attention { ATTENTION } else { TEXT };
                    // In a row, so the layout below is only as tall as its
                    // contents.
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close = ui
                                .add(egui::Button::new(RichText::new("✕").color(DIM)).frame(false))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Dismiss");
                            dismiss = close.clicked();
                            if notice.undo.is_some() {
                                let button = ui
                                    .add(
                                        egui::Button::new(strong("Undo").color(ACCENT))
                                            .frame(false),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Undo (Ctrl+Z)");
                                undo = button.clicked();
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&notice.text).color(colour))
                                        .wrap(),
                                );
                            });
                        })
                    });
                });
        })
        .response;
    // Stays while the pointer is on it, so it can be read.
    if shown.contains_pointer() {
        let wanted = Instant::now() + Duration::from_secs(2);
        notice.until = notice.until.max(wanted);
    }
    if undo {
        actions.undo = state.notice.take().and_then(|n| n.undo);
    } else if dismiss {
        state.notice = None;
    }
}

fn set_text_size(ui: &mut egui::Ui, size: f32) {
    for font in ui.style_mut().text_styles.values_mut() {
        font.size = size;
    }
}

/// Picks the gap nearest the dragged card, from last frame's layout, and
/// the depth from how far the pointer has moved sideways.
fn choose_target(drag: &mut Drag, slots: &[Slot], pointer: Option<Pos2>) {
    if std::mem::take(&mut drag.fresh) {
        return;
    }
    let Some(pointer) = pointer else { return };
    let centre = pointer.y - drag.grab.y + drag.size.y / 2.0;
    // Where the card's centre would be if it dropped into each gap.
    let distance = |slot: &Slot| (slot.y + drag.size.y / 2.0 - centre).abs();
    let Some(slot) = slots
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    else {
        return;
    };
    let wanted = drag.depth as f32 + (pointer.x - drag.start_x) / INDENT;
    let depth = (wanted.round().max(0.0) as usize).clamp(slot.depths.0, slot.depths.1);
    drag.target = Some(Target {
        period: slot.period,
        slot: slot.index,
        depth,
    });
}

/// Scrolls the list while a dragged task is held near its top or bottom.
fn scroll_near_edges(ui: &mut egui::Ui, pointer: Pos2) {
    let clip = ui.clip_rect();
    let edge = 36.0;
    let speed = 10.0;
    if pointer.y < clip.top() + edge {
        ui.scroll_with_delta(vec2(0.0, speed));
    } else if pointer.y > clip.bottom() - edge {
        ui.scroll_with_delta(vec2(0.0, -speed));
    }
}

/// The card that follows the pointer while a task is dragged.
fn drag_card(ctx: &egui::Context, drag: &Drag, pointer: Pos2, text_size: f32) {
    egui::Area::new(Id::unique("tasuki-drag-card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pointer - drag.grab - vec2(8.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            set_text_size(ui, text_size);
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.55)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 1))
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                })
                .show(ui, |ui| {
                    ui.set_width(drag.size.x);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut checked = drag.status == TaskStatus::Done;
                    let tickable = matches!(drag.status, TaskStatus::Open | TaskStatus::Done);
                    let colour = if drag.status == TaskStatus::Open {
                        TEXT
                    } else {
                        DIM
                    };
                    task_row(
                        ui,
                        tickable.then_some(&mut checked),
                        &drag.text,
                        colour,
                        false,
                    );
                    if drag.carried > 0 {
                        let what = if drag.carried == 1 {
                            "1 subtask".to_owned()
                        } else {
                            format!("{} subtasks", drag.carried)
                        };
                        ui.label(hint(format!("and {what}")).small());
                        ui.add_space(3.0);
                    }
                });
        });
}

/// A task as the panel shows it this frame.
#[derive(Debug)]
struct Row<'a> {
    depth: usize,
    task: &'a Task,
    key: RowKey,
    folded: bool,
    /// Tasks listed under it (folded or not).
    descendants: usize,
}

/// The rows of one note: the listed tasks without those inside folded
/// rows.
fn rows<'a>(period: Period, tasks: &'a [Task], hide_done: bool, kept: &PanelState) -> Vec<Row<'a>> {
    let listed = listed_tasks(tasks, hide_done);
    let mut rows = Vec::new();
    let mut chain: Vec<String> = Vec::new();
    let mut hidden_below: Option<usize> = None;
    for (i, item) in listed.iter().enumerate() {
        chain.truncate(item.depth);
        chain.push(item.task.text.clone());
        if let Some(depth) = hidden_below {
            if item.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        let descendants = listed[i + 1..]
            .iter()
            .take_while(|next| next.depth > item.depth)
            .count();
        let key = (period, chain.clone());
        let is_folded = descendants > 0 && kept.is_folded(key.0, &key.1);
        if is_folded {
            hidden_below = Some(item.depth);
        }
        rows.push(Row {
            depth: item.depth,
            task: item.task,
            key,
            folded: is_folded,
            descendants,
        });
    }
    rows
}

/// Tasks nested under `task` in the note, hidden ones included: what a
/// delete takes with it.
fn subtasks(tasks: &[Task], task: &Task) -> usize {
    tasks
        .iter()
        .skip_while(|other| other.line <= task.line)
        .take_while(|other| other.indent > task.indent)
        .count()
}

/// One frame of the list.
struct Frame<'a> {
    config: &'a Config,
    state: &'a mut Interaction,
    actions: &'a mut PanelActions,
    /// The dragged task is let go this frame.
    dropping: bool,
    /// The height of the gaps opened so far this frame.
    gaps: f32,
    /// How deep the drop placeholder is drawn, animated.
    gap_depth: f32,
}

impl Frame<'_> {
    fn sections(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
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
            let tasks = content.as_deref().map(parse_tasks).unwrap_or_default();
            self.heading(ui, *period, path, content.is_some(), &tasks);
            ui.add_space(body * 0.2);
            // A missing note still takes new and dropped tasks: it is
            // created from its template first.
            self.section(ui, *period, path, content.is_some(), &tasks);
        }
    }

    /// "No note yet", with a button to open (and so create) it.
    fn no_note(&mut self, ui: &mut egui::Ui, period: Period) {
        ui.horizontal(|ui| {
            ui.label(hint("No note yet"));
            let open = ui
                .add(egui::Button::new(RichText::new("Open").color(ACCENT)).frame(false))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open (or create) this note");
            if open.clicked() {
                self.actions.open_note = Some(period);
            }
        });
    }

    /// The section's heading (click to open the note), its count, and a
    /// button to add a task.
    fn heading(
        &mut self,
        ui: &mut egui::Ui,
        period: Period,
        path: &Path,
        exists: bool,
        tasks: &[Task],
    ) {
        let body = ui.style().text_styles[&egui::TextStyle::Body].size;
        let heading = match period {
            Period::Day => "Today",
            Period::Week => "This week",
            Period::Month => "This month",
            Period::Quarter => "This quarter",
            Period::Year => "This year",
        };
        ui.horizontal(|ui| {
            // Opens the note as the bar's open-notes menu does (plan.md 6.6).
            let galley = egui::WidgetText::from(strong(heading).size(body * 1.15)).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Body,
            );
            let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
            let colour = if response.hovered() { ACCENT } else { TEXT };
            ui.painter().galley(rect.min, galley, colour);
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open this note");
            if response.clicked() {
                self.actions.open_note = Some(period);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let add = ui
                    .add(egui::Button::image(icon(icons::add(), DIM)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if exists {
                        "Add a task"
                    } else {
                        "Add a task (creates the note)"
                    });
                if add.clicked() {
                    self.state.editor = Some(Editor {
                        period,
                        path: path.to_owned(),
                        after: None,
                        depth: 0,
                        text: String::new(),
                        focus: true,
                    });
                }
                // How far through the period's tasks, for a quick sense of it.
                let tickable = tasks
                    .iter()
                    .filter(|task| matches!(task.status, TaskStatus::Open | TaskStatus::Done));
                let total = tickable.clone().count();
                let done = tickable
                    .filter(|task| task.status == TaskStatus::Done)
                    .count();
                if total > 0 {
                    ui.label(hint(format!("{done} of {total}")).small());
                }
            });
        });
    }

    /// One note's tasks, with the gaps a dragged task can drop into. A note
    /// that does not `exist` has none, but can still be dropped on.
    fn section(
        &mut self,
        ui: &mut egui::Ui,
        period: Period,
        path: &Path,
        exists: bool,
        tasks: &[Task],
    ) {
        let hide_done = self.config.task_panel.hide_done;
        let all = rows(period, tasks, hide_done, &self.state.kept);

        // While dragging, the dragged task and its subtree leave the list.
        let mut origin = None;
        let mut remaining: Vec<&Row<'_>> = Vec::with_capacity(all.len());
        let mut skip_below = None;
        for row in &all {
            if let Some(depth) = skip_below {
                if row.depth > depth {
                    continue;
                }
                skip_below = None;
            }
            let dragged = self.state.drag.as_ref().is_some_and(|drag| {
                drag.period == period
                    && drag.task.line == row.task.line
                    && drag.task.raw == row.task.raw
            });
            if dragged {
                origin = Some((remaining.len(), row.depth));
                skip_below = Some(row.depth);
                continue;
            }
            remaining.push(row);
        }
        if origin.is_none() && self.state.drag.as_ref().is_some_and(|d| d.period == period) {
            // The note changed under the drag: the task is gone.
            self.state.drag = None;
        }
        let dragging = self.state.drag.is_some();
        let shapes: Vec<RowShape> = remaining.iter().map(|r| (r.depth, r.folded)).collect();
        if let Some(editor) = &mut self.state.editor
            && editor.period == period
            && editor
                .after
                .as_ref()
                .is_some_and(|key| !remaining.iter().any(|row| &row.key == key))
        {
            // Its row went (edited elsewhere, or hidden): keep the box, at
            // the end.
            editor.after = None;
        }

        if self.dropping {
            self.drop_here(period, path, &remaining, &shapes, origin);
        }

        let typing_here = self
            .state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.period == period);
        if !exists && !dragging {
            if !typing_here {
                self.no_note(ui, period);
            }
        } else if remaining.is_empty() && !dragging {
            ui.label(hint(if tasks.is_empty() {
                "No tasks"
            } else {
                "All done"
            }));
        }
        let gap_height = self.state.drag.as_ref().map_or(0.0, |drag| drag.size.y);
        ui.spacing_mut().item_spacing.y = 0.0;
        for slot in 0..=remaining.len() {
            if dragging {
                self.gap(ui, period, slot, &shapes, gap_height);
            }
            if let Some(row) = remaining.get(slot) {
                self.row(ui, period, path, row, tasks, slot);
                let editor_here = self.state.editor.as_ref().is_some_and(|editor| {
                    editor.period == period && editor.after.as_ref() == Some(&row.key)
                });
                if editor_here {
                    self.editor(ui, &remaining, &shapes, slot + 1);
                }
            }
        }
        if remaining.is_empty() && dragging {
            ui.label(hint("Drop here"));
        }
        let editor_at_end = self
            .state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.period == period && editor.after.is_none());
        if editor_at_end {
            self.editor(ui, &remaining, &shapes, remaining.len());
        }
    }

    /// Turns letting go of a dragged task over this section into a change.
    fn drop_here(
        &mut self,
        period: Period,
        path: &Path,
        remaining: &[&Row<'_>],
        shapes: &[RowShape],
        origin: Option<(usize, usize)>,
    ) {
        let Some(drag) = &self.state.drag else { return };
        let Some(target) = drag.target.filter(|target| target.period == period) else {
            return;
        };
        // Let go where it was picked up: nothing to do.
        if origin == Some((target.slot, target.depth)) {
            return;
        }
        let placement = placement(remaining, shapes, target.slot, target.depth);
        self.actions.edit = Some(TaskEdit::Move {
            from: drag.path.clone(),
            task: drag.task.clone(),
            to: path.to_owned(),
            placement,
        });
    }

    /// A gap a dragged task can drop into: open (with a placeholder showing
    /// where and how deep it will land) when it is the target.
    fn gap(
        &mut self,
        ui: &mut egui::Ui,
        period: Period,
        slot: usize,
        shapes: &[RowShape],
        height: f32,
    ) {
        let Some(drag) = &self.state.drag else { return };
        let serial = self.state.drag_serial;
        let target = drag.target.filter(|t| t.period == period && t.slot == slot);
        let top = ui.cursor().top();
        self.state.slots.push(Slot {
            period,
            index: slot,
            y: top - self.gaps,
            depths: drop_depths(shapes, slot),
        });
        let ctx = ui.ctx().clone();
        let open = ctx.animate_bool_with_time(
            Id::unique(("tasuki-gap", serial, period, slot)),
            target.is_some(),
            GAP_TIME,
        );
        let depth = self.gap_depth;
        if open <= 0.0 {
            return;
        }
        let size = vec2(ui.available_width(), height * open);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.gaps += rect.height();
        let left = rect.left() + chevron_width(ui) + depth * INDENT;
        let placeholder = Rect::from_min_max(
            pos2(left.min(rect.right() - 40.0) - 6.0, rect.top() + 2.0),
            pos2(rect.right(), rect.bottom() - 2.0),
        );
        if placeholder.height() > 4.0 {
            ui.painter().rect(
                placeholder,
                CornerRadius::same(6),
                Color32::from_white_alpha((10.0 * open) as u8),
                Stroke::new(1.0, ACCENT.gamma_multiply(0.6 * open)),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// One task: fold arrow, checkbox and text. Click ticks it, dragging
    /// moves it, right-click offers more.
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        period: Period,
        path: &Path,
        row: &Row<'_>,
        tasks: &[Task],
        slot: usize,
    ) {
        let task = row.task;
        let colour = match task.status {
            TaskStatus::Open => TEXT,
            _ => DIM,
        };
        // Deep nesting stops at half the width.
        let indent = (row.depth as f32 * INDENT).min(ui.available_width() / 2.0);
        let line_height = ui.text_style_height(&egui::TextStyle::Body);
        let chevron = chevron_width(ui);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(indent);
            let sense = if row.descendants > 0 {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (rect, fold) = ui.allocate_exact_size(vec2(chevron, line_height + 6.0), sense);
            if row.descendants > 0 {
                let fold = fold
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if row.folded {
                        "Show subtasks"
                    } else {
                        "Hide subtasks"
                    });
                paint_chevron(ui, rect, line_height, row.folded, fold.hovered());
                if fold.clicked() {
                    let (period, task) = &row.key;
                    if !self.state.kept.unfold(*period, task) {
                        self.state.kept.fold(*period, task.clone());
                    }
                    self.state.folds_changed = true;
                }
            }

            let tickable = matches!(task.status, TaskStatus::Open | TaskStatus::Done);
            let mut checked = task.status == TaskStatus::Done;
            // Room on the right for the "add a subtask" button, kept even
            // when it is hidden so the text does not reflow on hover.
            let button = line_height + 6.0;
            let text_width = (ui.available_width() - button).max(40.0);
            // Other statuses (`[-]`, `[>]`, ...) are shown but not ticked
            // from here: Tasuki does not know what they mean.
            let response = ui
                .allocate_ui(vec2(text_width, 0.0), |ui| {
                    task_row(
                        ui,
                        tickable.then_some(&mut checked),
                        &task.text,
                        colour,
                        self.state.drag.is_none(),
                    )
                })
                .inner;
            let (slot_rect, _) =
                ui.allocate_exact_size(vec2(button, line_height + 6.0), Sense::hover());
            let row_rect = response.rect.union(slot_rect);
            if self.state.drag.is_none() && ui.rect_contains_pointer(row_rect) {
                let add = ui
                    .put(
                        slot_rect,
                        egui::Button::image(icon(icons::add(), DIM)).frame(false),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Add a subtask");
                if add.clicked() {
                    self.state
                        .add_subtask(period, path, row.key.clone(), row.depth);
                }
            }
            if response.changed() {
                self.actions.edit = Some(TaskEdit::Toggle {
                    path: path.to_owned(),
                    task: TaskRef::from(task),
                    done: checked,
                });
            }
            if response.secondary_clicked() {
                self.state.context = Some(ContextRequest {
                    period,
                    path: path.to_owned(),
                    task: TaskRef::from(task),
                    key: row.key.clone(),
                    depth: row.depth,
                    subtasks: subtasks(tasks, task),
                });
            }
            if response.drag_started() {
                let press = ui
                    .input(|input| input.pointer.press_origin())
                    .unwrap_or(response.rect.min);
                self.state.editor = None;
                self.state.drag_serial += 1;
                self.state.drag = Some(Drag {
                    period,
                    path: path.to_owned(),
                    task: TaskRef::from(task),
                    status: task.status,
                    text: task.text.clone(),
                    carried: row.descendants,
                    depth: row.depth,
                    grab: press - response.rect.min,
                    size: response.rect.size(),
                    start_x: press.x,
                    target: Some(Target {
                        period,
                        slot,
                        depth: row.depth,
                    }),
                    fresh: true,
                });
            }
        });
    }

    /// The box a new task is typed into, in gap `slot` of the section's
    /// `rows`. Enter adds it and opens another below it at the same depth;
    /// Tab and Shift+Tab nest it deeper or shallower, as in Obsidian; Escape
    /// or an empty box cancels; clicking away adds what was typed.
    fn editor(&mut self, ui: &mut egui::Ui, rows: &[&Row<'_>], shapes: &[RowShape], slot: usize) {
        let Some(mut editor) = self.state.editor.take() else {
            return;
        };
        let line_height = ui.text_style_height(&egui::TextStyle::Body);
        let indent = (editor.depth as f32 * INDENT).min(ui.available_width() / 2.0);
        let chevron = chevron_width(ui);
        let response = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent + chevron);
                let box_size = (line_height * 0.8).round();
                let gap = (line_height * 0.5).round();
                let (rect, _) =
                    ui.allocate_exact_size(vec2(box_size + gap, line_height + 6.0), Sense::hover());
                let check = Rect::from_min_size(
                    pos2(
                        rect.left(),
                        rect.top() + 3.0 + (line_height - box_size) / 2.0,
                    ),
                    Vec2::splat(box_size),
                );
                ui.painter().rect_stroke(
                    check,
                    CornerRadius::same(4),
                    Stroke::new(1.5, CHECK_BORDER),
                    egui::StrokeKind::Inside,
                );
                ui.add(
                    egui::TextEdit::singleline(&mut editor.text)
                        .id_salt("tasuki-new-task")
                        .hint_text("New task")
                        .frame(egui::Frame::NONE)
                        .margin(Margin::symmetric(0, 3))
                        .desired_width(f32::INFINITY)
                        // Tab nests the task instead of moving the focus on.
                        .lock_focus(true),
                )
            })
            .inner;
        if std::mem::take(&mut editor.focus) {
            response.request_focus();
        }
        if response.has_focus() {
            // Shift+Tab first: a plain Tab pattern matches it too.
            let (outdent, indent) = ui.input_mut(|input| {
                (
                    input.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab),
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                )
            });
            if outdent || indent {
                editor.depth = indent_new_task(shapes, slot, editor.depth, !outdent);
            }
        }
        if !response.lost_focus() {
            self.state.editor = Some(editor);
            return;
        }
        let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
        let text = editor.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        // At the top level at the end of a section, after everything in the
        // note (hidden done tasks included), as before nesting existed.
        let placement = if editor.after.is_none() && editor.depth == 0 {
            Placement::End
        } else {
            placement(rows, shapes, slot, editor.depth)
        };
        if enter && editor.after.is_some() {
            // The next box goes after the new task, which is identified by
            // its text and its parents' texts once the note is read again.
            let mut chain = parent_row(shapes, slot, editor.depth)
                .map(|parent| rows[parent].key.1.clone())
                .unwrap_or_default();
            chain.push(text.clone());
            editor.after = Some((editor.period, chain));
        }
        self.actions.edit = Some(TaskEdit::Add {
            path: editor.path.clone(),
            placement,
            text,
        });
        if enter {
            editor.text.clear();
            editor.focus = true;
            self.state.editor = Some(editor);
        }
    }
}

/// Where a task put into gap `slot` of `rows` at `depth` goes in the note.
fn placement(rows: &[&Row<'_>], shapes: &[RowShape], slot: usize, depth: usize) -> Placement {
    let anchor = |index: usize| TaskRef::from(rows[index].task);
    match drop_at(shapes, slot, depth) {
        DropAt::End => Placement::End,
        DropAt::Before(i) => Placement::Before(anchor(i)),
        DropAt::FirstChildOf(i) => Placement::FirstChildOf(anchor(i)),
        DropAt::After(i) => Placement::After(anchor(i)),
    }
}

/// Room for the fold arrow before each task's checkbox.
fn chevron_width(ui: &egui::Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Body) * 0.9).round()
}

/// The fold arrow: pointing right when folded, down when open.
fn paint_chevron(ui: &egui::Ui, rect: Rect, line_height: f32, folded: bool, hovered: bool) {
    let centre = pos2(rect.center().x - 1.0, rect.top() + 3.0 + line_height / 2.0);
    let s = (line_height * 0.32).round();
    let points = if folded {
        vec![
            centre + vec2(-s / 4.0, -s / 2.0),
            centre + vec2(s / 4.0, 0.0),
            centre + vec2(-s / 4.0, s / 2.0),
        ]
    } else {
        vec![
            centre + vec2(-s / 2.0, -s / 4.0),
            centre + vec2(0.0, s / 4.0),
            centre + vec2(s / 2.0, -s / 4.0),
        ]
    };
    let colour = if hovered { TEXT } else { DIM };
    ui.painter().line(points, Stroke::new(1.5, colour));
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "- [ ] A\n    - [ ] A1\n        - [ ] A1a\n- [ ] B\n    - [x] B1\n";

    fn texts(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter().map(|r| r.task.text.clone()).collect()
    }

    #[test]
    fn an_open_panel_is_in_use_only_while_used() {
        let quiet = Duration::from_secs(60);
        let mut panel = TaskPanel::new(PanelState::default());
        panel.toggle();
        assert!(!panel.in_use(quiet));
        panel.ui.last_pointer = Some(Instant::now());
        assert!(panel.in_use(quiet));
        assert!(!panel.in_use(Duration::ZERO));
        panel.ui.last_pointer = None;
        // An empty box may be left open; typed text must not be lost.
        let key = (Period::Day, vec!["A".to_owned()]);
        panel.ui.add_subtask(Period::Day, Path::new("x.md"), key, 0);
        assert!(!panel.in_use(quiet));
        if let Some(editor) = &mut panel.ui.editor {
            editor.text = "Half a ta".to_owned();
        }
        assert!(panel.in_use(quiet));
    }

    #[test]
    fn state_is_saved_only_when_it_changed() {
        let mut panel = TaskPanel::new(PanelState::default());
        assert!(!panel.is_open());
        assert_eq!(panel.state_to_save(), None);
        panel.toggle();
        let saved = panel.state_to_save().cloned().unwrap();
        assert!(saved.open);
        assert_eq!(panel.state_to_save(), None);
        // The next run starts open, and that alone is no change.
        let mut panel = TaskPanel::new(saved);
        assert!(panel.is_open());
        assert_eq!(panel.state_to_save(), None);
        panel.close();
        assert!(!panel.state_to_save().unwrap().open);
        // Adding a subtask unfolds its parent.
        panel.ui.kept.fold(Period::Day, vec!["A".to_owned()]);
        let key = (Period::Day, vec!["A".to_owned()]);
        panel.ui.add_subtask(Period::Day, Path::new("x.md"), key, 0);
        let saved = panel.state_to_save().unwrap();
        assert!(!saved.is_folded(Period::Day, &["A".to_owned()]));
        assert_eq!(panel.state_to_save(), None);
    }

    #[test]
    fn folded_rows_hide_their_subtasks() {
        let tasks = parse_tasks(NOTE);
        let mut folded = PanelState::default();
        folded.fold(Period::Day, vec!["A".to_owned()]);
        let shown = rows(Period::Day, &tasks, false, &folded);
        assert_eq!(texts(&shown), vec!["A", "B", "B1"]);
        assert!(shown[0].folded);
        assert_eq!(shown[0].descendants, 2);
        // The same key in another note is another row.
        let week = rows(Period::Week, &tasks, false, &folded);
        assert_eq!(week.len(), 5);
        assert_eq!(week[2].key.1, vec!["A", "A1", "A1a"]);
    }

    #[test]
    fn rows_without_subtasks_do_not_fold() {
        let tasks = parse_tasks(NOTE);
        let mut folded = PanelState::default();
        folded.fold(Period::Day, vec!["B".to_owned()]);
        // B's only subtask is done and hidden.
        let shown = rows(Period::Day, &tasks, true, &folded);
        assert_eq!(texts(&shown), vec!["A", "A1", "A1a", "B"]);
        assert!(!shown[3].folded);
    }

    #[test]
    fn delete_counts_hidden_subtasks() {
        let tasks = parse_tasks(NOTE);
        assert_eq!(subtasks(&tasks, &tasks[0]), 2);
        assert_eq!(subtasks(&tasks, &tasks[3]), 1);
        assert_eq!(subtasks(&tasks, &tasks[4]), 0);
    }
}
