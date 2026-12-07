//! Drawing the top bar (plan.md 6.1 to 6.3): left, centre and right areas.
//!
//! Behaviour from: original MainView.axaml (session and task on the left,
//! session progress or "sleep time" in the centre, warnings and the date on
//! the right).

use chrono::NaiveDateTime;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, Vec2, pos2, vec2,
};
use tasuki_core::clock::format_date_time;
use tasuki_core::config::{Config, ConfigIssue};
use tasuki_core::duration::humanize;
use tasuki_core::sessions::{self, Session};

/// Text colours on the dark bar.
const TEXT: Color32 = Color32::from_gray(230);
const DIM: Color32 = Color32::from_gray(150);
const WARNING: Color32 = Color32::from_rgb(255, 170, 90);
const ALERT: Color32 = Color32::from_rgb(255, 110, 100);

/// Session progress colours.
const TRACK: Color32 = Color32::from_gray(70);
const DONE: Color32 = Color32::from_gray(150);
const CURRENT: Color32 = Color32::from_gray(235);

/// Width of the session progress in logical pixels.
const PROGRESS_WIDTH: f32 = 320.0;
/// Space between the three areas and at the bar's ends.
const GAP: f32 = 12.0;

/// What the user did on the bar this frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Actions {
    pub task_panel_clicked: bool,
    pub menu_requested: bool,
}

/// Draws the whole bar for the time `now`.
pub fn show(
    ui: &mut egui::Ui,
    config: &Config,
    issues: &[ConfigIssue],
    now: NaiveDateTime,
) -> Actions {
    let mut actions = Actions::default();
    let bar = ui.max_rect();
    let background = ui.interact(bar, egui::Id::unique("tasuki-bar"), Sense::click());
    actions.menu_requested = background.secondary_clicked();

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
                let colour = if state.very_late { ALERT } else { TEXT };
                ui.centered_and_justified(|ui| ui.label(RichText::new(label).color(colour)));
            }
            None => session_progress(ui, &config.sessions, time),
        },
    );

    // Left: task panel button, then the session and time left (or the rest
    // label).
    let left = Rect::from_min_max(
        pos2(bar.left() + GAP / 2.0, bar.top()),
        pos2(centre.left() - GAP, bar.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            actions.task_panel_clicked = task_panel_button(ui);
            if let Some(label) = state.rest_label {
                ui.add(egui::Label::new(RichText::new(label).color(DIM)).truncate());
            } else if let Some(session) = sessions::current(&config.sessions, time) {
                ui.add(egui::Label::new(RichText::new(&session.name).color(TEXT)).truncate());
                let left = humanize(session.time_left(time));
                ui.add(egui::Label::new(RichText::new(left).color(DIM)).truncate());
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
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(RichText::new(format_date_time(now, config.clock)).color(TEXT));
            if !issues.is_empty() {
                let details = issues
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.label(RichText::new("Settings problem").color(WARNING))
                    .on_hover_text(details);
            }
        },
    );

    actions
}

/// The button that opens the task panel (phase 5).
fn task_panel_button(ui: &mut egui::Ui) -> bool {
    let size = (ui.available_height() * 0.6).clamp(12.0, 24.0);
    let icon = egui::Image::new(egui::include_image!("../../../assets/icons/list-check.svg"))
        .tint(TEXT)
        .fit_to_exact_size(Vec2::splat(size));
    ui.add(egui::Button::image(icon).frame(false))
        .on_hover_text("Tasks")
        .clicked()
}

/// One segment per session, each as wide as the session is long, filled as
/// far as the session has got. Hovering shows its name and times.
fn session_progress(ui: &mut egui::Ui, sessions: &[Session], time: chrono::NaiveTime) {
    if sessions.is_empty() {
        return;
    }
    let area = ui.max_rect();
    let height = (area.height() * 0.3).clamp(4.0, 10.0);
    let gap = 4.0;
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
        if session.contains(time) {
            painter.rect_stroke(
                track,
                radius,
                Stroke::new(1.0, CURRENT),
                StrokeKind::Outside,
            );
        }
        let hover = Rect::from_min_max(
            pos2(track.left(), area.top()),
            pos2(track.right(), area.bottom()),
        );
        ui.interact(hover, egui::Id::unique(("session", i)), Sense::hover())
            .on_hover_text(format!(
                "{}: {} to {}",
                session.name,
                session.start.format("%H:%M"),
                session.end.format("%H:%M")
            ));
        x += width + gap;
    }
}
