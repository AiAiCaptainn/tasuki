//! Drawing the top bar (plan.md 6.1 to 6.3): left, centre and right areas.
//!
//! Behaviour from: original MainView.axaml (session and task on the left,
//! session progress or "sleep time" in the centre, warnings and the date on
//! the right).

use crate::extension_host::Item;
use crate::notes_watch::Snapshot;
use crate::theme::{self, ATTENTION_PILL, PILL};
use crate::tooltip::Tip;
use chrono::NaiveDateTime;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, UiBuilder, Vec2, pos2, vec2,
};
use tasuki_core::chores::ChoreState;
use tasuki_core::clock::format_date_time;
use tasuki_core::config::{Config, ConfigIssue};
use tasuki_core::duration::humanize;
use tasuki_core::sessions::{self, Session};
use tasuki_extension_api::{Button, Role};

/// Text colours on the dark bar.
const TEXT: Color32 = Color32::from_gray(230);
const DIM: Color32 = Color32::from_gray(150);
/// Anything that needs attention. Never red on this bar (human,
/// 2026-12-07); the original used yellow too.
pub const ATTENTION: Color32 = Color32::from_rgb(232, 206, 84);

/// Session progress colours.
const TRACK: Color32 = Color32::from_gray(75);
const DONE: Color32 = Color32::from_gray(155);
const CURRENT: Color32 = Color32::from_gray(235);

/// Width of the session progress in logical pixels.
/// Behaviour from: original MainView.axaml (300 wide).
const PROGRESS_WIDTH: f32 = 300.0;
/// Space at the bar's ends and between the three areas.
/// Behaviour from: original MainView.axaml (20 px margins).
const GAP: f32 = 20.0;
/// Space between items within an area.
const SPACING: f32 = 12.0;
/// Extension items are not shortened below this many times the text size:
/// room for a symbol and a letter or two.
const MIN_ITEM_WIDTH: f32 = 3.0;

/// What the user did on the bar this frame.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Actions {
    pub task_panel_clicked: bool,
    pub menu_requested: bool,
    /// The current task was clicked: open today's note.
    pub open_today_note: bool,
    /// The open-notes button was clicked.
    pub note_menu_requested: bool,
    /// A chore was clicked (its index in the snapshot's chores).
    pub chore_clicked: Option<usize>,
    /// An extension's item was clicked: the extension, the item and the
    /// button.
    pub extension_clicked: Option<(usize, String, Button)>,
    /// The tooltip of what the pointer is on.
    pub tooltip: Option<Tip>,
}

/// Draws the whole bar for the time `now`.
pub fn show(
    ui: &mut egui::Ui,
    config: &Config,
    issues: &[ConfigIssue],
    notes: &Snapshot,
    extension_items: &[(usize, Item)],
    panel_open: bool,
    now: NaiveDateTime,
) -> Actions {
    let mut actions = Actions::default();
    let bar = ui.max_rect();
    // Text scales with the bar: 14.4 pt on the default 40 px bar.
    let text_size = (bar.height() * 0.36).clamp(9.0, 28.0);
    for font in ui.style_mut().text_styles.values_mut() {
        font.size = text_size;
    }
    let background = ui.interact(bar, egui::Id::unique("tasuki-bar"), Sense::click());
    actions.menu_requested = background.secondary_clicked();
    let hovered = ui.rect_contains_pointer(bar);

    let time = now.time();
    let state = config.day_periods.state(time);

    // Centre: session progress, or the sleep label.
    let centre = Rect::from_center_size(bar.center(), vec2(PROGRESS_WIDTH, bar.height()));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(centre)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| match state.sleep_label {
            Some(label) => {
                let colour = if state.very_late { ATTENTION } else { TEXT };
                ui.centered_and_justified(|ui| ui.label(RichText::new(label).color(colour)));
            }
            None => session_progress(ui, &config.sessions, time, &mut actions.tooltip),
        },
    );

    // Left: task panel button, then the session, the current task, the
    // open-notes button and the time left. While resting, the rest label
    // replaces the session and task.
    // Behaviour from: original TodayTaskLabel.axaml ("Off-Duty." replaced
    // the task while resting; the open-notes button showed on hover).
    let left = Rect::from_min_max(
        pos2(bar.left() + GAP, bar.top()),
        pos2(centre.left() - GAP, bar.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            actions.task_panel_clicked = task_panel_button(ui, panel_open, &mut actions.tooltip);
            if let Some(label) = state.rest_label {
                ui.add(egui::Label::new(RichText::new(label).color(DIM)).truncate());
                if notes.has_root {
                    actions.note_menu_requested =
                        note_menu_button(ui, hovered, &mut actions.tooltip);
                }
                return;
            }
            let session = sessions::current(&config.sessions, time);
            if let Some(session) = session {
                theme::pill(ui, RichText::new(&session.name).color(DIM), PILL, false);
            }
            let time_left = session.map(|session| {
                egui::WidgetText::from(RichText::new(humanize(session.time_left(time))).color(DIM))
            });
            if notes.has_root {
                // Leave room for the button and the time left; the task is
                // shortened (with its full text on hover) if it is too long.
                let mut reserved = ui.spacing().interact_size.y + SPACING;
                if let Some(text) = &time_left {
                    let galley = text.clone().into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Body,
                    );
                    reserved += galley.size().x + SPACING;
                }
                let width = (ui.available_width() - reserved).max(0.0);
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    actions.open_today_note = current_task(ui, notes);
                });
                actions.note_menu_requested = note_menu_button(ui, hovered, &mut actions.tooltip);
            }
            if let Some(text) = time_left {
                ui.add(egui::Label::new(text).truncate());
            }
        },
    );

    // Right: the date and time, then settings problems.
    let right = Rect::from_min_max(
        pos2(centre.right() + GAP, bar.top()),
        pos2(bar.right() - GAP, bar.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(right)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            ui.label(RichText::new(format_date_time(now, config.clock)).color(TEXT));
            if !issues.is_empty() {
                let details = issues
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
                let label = ui.label(RichText::new("Settings problem").color(ATTENTION));
                set_tip(&mut actions.tooltip, &label, details);
            }
            // Items share the room the chores leave; when it is short, the
            // widest are shortened first.
            let chores: f32 = notes
                .chores
                .iter()
                .filter(|(_, status)| status.state != ChoreState::Hidden)
                .map(|(name, _)| theme::pill_width(ui, name) + SPACING)
                .sum();
            let widths: Vec<f32> = extension_items
                .iter()
                .map(|(_, item)| theme::pill_width(ui, &item.text))
                .collect();
            let gaps = SPACING * widths.len().saturating_sub(1) as f32;
            let limit = width_limit(&widths, ui.available_width() - chores - gaps)
                .max(MIN_ITEM_WIDTH * text_size);
            // Laid out right to left, so the last item goes first.
            for (extension, item) in extension_items.iter().rev() {
                let (colour, fill) = match item.role {
                    Role::Normal => (TEXT, PILL),
                    Role::Dim => (DIM, PILL),
                    Role::Attention => (ATTENTION, ATTENTION_PILL),
                };
                let response = theme::pill_within(
                    ui,
                    RichText::new(&item.text).color(colour),
                    fill,
                    true,
                    limit,
                    item.outline.map(|c| Color32::from_rgb(c.r, c.g, c.b)),
                );
                set_tip(&mut actions.tooltip, &response, item.tooltip.as_str());
                let button = if response.clicked() {
                    Some(Button::Left)
                } else if response.secondary_clicked() {
                    Some(Button::Right)
                } else {
                    None
                };
                if let Some(button) = button {
                    actions.extension_clicked = Some((*extension, item.id.clone(), button));
                }
            }
            // Laid out right to left, so the last chore goes first.
            for (index, (name, status)) in notes.chores.iter().enumerate().rev() {
                let (colour, fill) = match status.state {
                    ChoreState::Hidden => continue,
                    ChoreState::Due => (TEXT, PILL),
                    ChoreState::Overdue => (ATTENTION, ATTENTION_PILL),
                };
                let response = theme::pill(ui, RichText::new(name).color(colour), fill, true)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                set_tip(&mut actions.tooltip, &response, status.tooltip());
                if response.clicked() {
                    actions.chore_clicked = Some(index);
                }
            }
        },
    );

    actions
}

/// Asks for a tooltip on `response` if the pointer is on it. (Not egui's
/// own: see `tooltip.rs`.)
fn set_tip(tip: &mut Option<Tip>, response: &egui::Response, text: impl Into<String>) {
    if let Some(wanted) = Tip::on_hover(response, text) {
        *tip = Some(wanted);
    }
}

/// The width to limit each item to so that all of them fit in `available`:
/// items narrower than the limit keep their width, and the wider ones share
/// what is left equally. Infinite if everything fits as it is.
fn width_limit(widths: &[f32], available: f32) -> f32 {
    if widths.iter().sum::<f32>() <= available {
        return f32::INFINITY;
    }
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = available.max(0.0);
    for (index, width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - index) as f32;
        if *width > share {
            return share;
        }
        left -= width;
    }
    f32::INFINITY
}

/// The button that opens and closes the task panel; its icon shows which
/// it will do.
fn task_panel_button(ui: &mut egui::Ui, open: bool, tip: &mut Option<Tip>) -> bool {
    let size = (ui.available_height() * 0.45).clamp(12.0, 28.0);
    let source = if open {
        egui::include_image!("../../../assets/icons/layout-sidebar-left-collapse.svg")
    } else {
        egui::include_image!("../../../assets/icons/layout-sidebar-left-expand.svg")
    };
    let icon = egui::Image::new(source)
        .tint(TEXT)
        .fit_to_exact_size(Vec2::splat(size));
    let response = ui.add(egui::Button::image(icon).frame(false));
    set_tip(
        tip,
        &response,
        if open { "Hide tasks" } else { "Show tasks" },
    );
    response.clicked()
}

/// Today's current task, clickable to open today's note. Returns whether it
/// was clicked.
fn current_task(ui: &mut egui::Ui, notes: &Snapshot) -> bool {
    // The original's font drew ` -> ` as an arrow; Segoe UI needs the real one.
    // The arrows are dimmed so the steps stand out.
    let font = ui.style().text_styles[&egui::TextStyle::Body].clone();
    let mut job = egui::text::LayoutJob::default();
    match &notes.current_task {
        Some(chain) => {
            for (index, step) in chain.iter().enumerate() {
                if index > 0 {
                    job.append(
                        " \u{2192} ",
                        0.0,
                        egui::TextFormat::simple(font.clone(), DIM),
                    );
                }
                job.append(step, 0.0, egui::TextFormat::simple(font.clone(), TEXT));
            }
        }
        None => job.append("No current task", 0.0, egui::TextFormat::simple(font, DIM)),
    }
    ui.add(egui::Label::new(job).truncate().sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// The open-notes button: only drawn while the pointer is over the bar, but
/// its space is always kept so nothing shifts. Returns whether it was
/// clicked.
fn note_menu_button(ui: &mut egui::Ui, visible: bool, tip: &mut Option<Tip>) -> bool {
    let size = (ui.available_height() * 0.4).clamp(10.0, 24.0);
    let tint = if visible { DIM } else { Color32::TRANSPARENT };
    let icon = egui::Image::new(egui::include_image!(
        "../../../assets/icons/chevron-down.svg"
    ))
    .tint(tint)
    .fit_to_exact_size(Vec2::splat(size));
    let response = ui.add(egui::Button::image(icon).frame(false));
    set_tip(tip, &response, "Open notes");
    response.clicked()
}

/// One segment per session, each as wide as the session is long, filled as
/// far as the session has got. Hovering shows its name and times.
fn session_progress(
    ui: &mut egui::Ui,
    sessions: &[Session],
    time: chrono::NaiveTime,
    tip: &mut Option<Tip>,
) {
    if sessions.is_empty() {
        return;
    }
    let area = ui.max_rect();
    let height = (area.height() * 0.1).clamp(3.0, 6.0);
    let gap = 6.0;
    let total: f32 = sessions
        .iter()
        .map(|s| (s.end - s.start).num_minutes() as f32)
        .sum();
    if total <= 0.0 {
        return;
    }
    let usable = area.width() - gap * (sessions.len() - 1) as f32;
    let painter = ui.painter();
    let radius = CornerRadius::same((height / 2.0) as u8);
    let mut x = area.left();
    for (i, session) in sessions.iter().enumerate() {
        let minutes = (session.end - session.start).num_minutes() as f32;
        let width = usable * minutes / total;
        let track =
            Rect::from_min_size(pos2(x, area.center().y - height / 2.0), vec2(width, height));
        let progress = session.progress(time);
        let fill = if session.contains(time) {
            CURRENT
        } else {
            DONE
        };
        painter.rect_filled(track, radius, TRACK);
        if progress > 0.0 {
            let done = Rect::from_min_size(track.min, vec2(width * progress, height));
            painter.rect_filled(done, radius, fill);
        }
        let hover = Rect::from_min_max(
            pos2(track.left(), area.top()),
            pos2(track.right(), area.bottom()),
        );
        let response = ui.interact(hover, egui::Id::unique(("session", i)), Sense::hover());
        set_tip(
            tip,
            &response,
            format!(
                "{}: {} to {}",
                session.name,
                session.start.format("%H:%M"),
                session.end.format("%H:%M")
            ),
        );
        x += width + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_that_fit_are_not_limited() {
        assert_eq!(width_limit(&[], 100.0), f32::INFINITY);
        assert_eq!(width_limit(&[40.0, 60.0], 100.0), f32::INFINITY);
    }

    #[test]
    fn wide_items_are_shortened_first() {
        // The 20 keeps its width; the others share the remaining 80.
        assert_eq!(width_limit(&[100.0, 20.0, 60.0], 100.0), 40.0);
        assert_eq!(width_limit(&[50.0, 50.0], 60.0), 30.0);
        // The limited widths fill the space exactly.
        let widths = [10.0, 35.0, 80.0, 200.0];
        let limit = width_limit(&widths, 150.0);
        let total: f32 = widths.iter().map(|w| w.min(limit)).sum();
        assert!((total - 150.0).abs() < 0.01, "{total}");
    }

    #[test]
    fn no_room_at_all_is_not_negative() {
        assert_eq!(width_limit(&[50.0], -10.0), 0.0);
    }
}
