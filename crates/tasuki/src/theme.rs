//! Tasuki's look outside the bar itself: colours, widget styling and a few
//! small widgets (toggle switches, cards, icon buttons) shared by the
//! settings window and the task panel.
//!
//! The colours are dark blue-greys that sit with the bar's default navy
//! tint, with a soft blue accent. Yellow stays reserved for things that need
//! attention, and there is no red (plan.md 2).

use crate::fonts;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, IconData, ImageSource, Layout, Margin,
    Response, RichText, Sense, Shadow, Stroke, TextStyle, Vec2, Visuals, vec2,
};

pub const BACKGROUND: Color32 = Color32::from_rgb(0x11, 0x15, 0x1D);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x10, 0x17);
pub const CARD: Color32 = Color32::from_rgb(0x17, 0x1C, 0x27);
pub const CARD_BORDER: Color32 = Color32::from_rgb(0x22, 0x29, 0x37);
pub const INPUT: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x14);
pub const CONTROL: Color32 = Color32::from_rgb(0x22, 0x29, 0x37);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(0x2C, 0x35, 0x47);
pub const CONTROL_BORDER: Color32 = Color32::from_rgb(0x2B, 0x33, 0x44);
pub const TEXT: Color32 = Color32::from_rgb(0xE4, 0xE8, 0xF0);
pub const DIM: Color32 = Color32::from_rgb(0x8C, 0x95, 0xA8);
pub const ACCENT: Color32 = Color32::from_rgb(0x7A, 0xA7, 0xFF);
/// Text drawn on the accent colour.
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0B, 0x12, 0x20);
pub use crate::bar::ATTENTION;

const RADIUS: u8 = 6;

/// The app's visuals, for every window. The bar and the task panel paint
/// their own backgrounds, so this mostly shows in the settings window,
/// popups and tooltips.
pub fn visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = CARD;
    visuals.window_stroke = Stroke::new(1.0, CARD_BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.extreme_bg_color = INPUT;
    visuals.text_edit_bg_color = Some(INPUT);
    visuals.faint_bg_color = CARD;
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = ATTENTION;
    // No red: errors are shown in the attention colour too.
    visuals.error_fg_color = ATTENTION;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.slider_trailing_fill = true;

    let radius = CornerRadius::same(RADIUS);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = CARD;
    widgets.noninteractive.weak_bg_fill = CARD;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, CARD_BORDER);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.noninteractive.corner_radius = radius;
    for (state, fill, border) in [
        (&mut widgets.inactive, CONTROL, CONTROL_BORDER),
        (
            &mut widgets.hovered,
            CONTROL_HOVER,
            Color32::from_rgb(0x3A, 0x45, 0x5C),
        ),
        (&mut widgets.active, CONTROL_HOVER, ACCENT),
        (&mut widgets.open, CONTROL_HOVER, CONTROL_BORDER),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.5, TEXT);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    visuals
}

/// Text sizes and spacing for the settings window.
pub fn settings_style(style: &mut egui::Style) {
    let body = FontFamily::Proportional;
    style.text_styles = [
        (TextStyle::Small, FontId::new(12.0, body.clone())),
        (TextStyle::Body, FontId::new(14.0, body.clone())),
        (TextStyle::Button, FontId::new(14.0, body)),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Heading,
            FontId::new(24.0, FontFamily::Name(fonts::DISPLAY.into())),
        ),
    ]
    .into();
    let spacing = &mut style.spacing;
    spacing.item_spacing = vec2(8.0, 10.0);
    spacing.button_padding = vec2(12.0, 5.0);
    spacing.interact_size = vec2(40.0, 30.0);
    spacing.indent = 24.0;
    spacing.slider_width = 200.0;
    spacing.combo_height = 300.0;
}

/// Semibold text.
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(fonts::SEMIBOLD.into()))
}

/// Grey explanatory text.
pub fn hint(text: impl Into<String>) -> RichText {
    RichText::new(text).color(DIM)
}

/// A rounded panel that groups related settings.
pub fn card<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    const MARGIN: i8 = 16;
    const BORDER: f32 = 1.0;
    // The frame adds its margin and border outside the contents, so the
    // contents get the room left after them. (Taking the full available
    // width made each card wider than the page, and each card after it
    // wider again.)
    let width = (ui.available_width() - 2.0 * (f32::from(MARGIN) + BORDER)).max(0.0);
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(BORDER, CARD_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(MARGIN))
        .show(ui, |ui| {
            ui.set_width(width);
            contents(ui)
        })
        .inner
}

/// A label in a box of a fixed width, aligned within it.
pub fn fixed_label(ui: &mut egui::Ui, width: f32, text: impl Into<RichText>, align: Align) {
    let height = ui.text_style_height(&TextStyle::Small);
    ui.allocate_ui_with_layout(
        vec2(width, height),
        Layout::left_to_right(Align::Center).with_main_align(align),
        |ui| {
            ui.set_width(width);
            ui.label(text.into());
        },
    );
}

/// The width of the label column in [`field`] rows.
pub const LABEL_WIDTH: f32 = 130.0;

/// One labelled row: the label in a fixed-width column, then the controls.
pub fn field<R>(
    ui: &mut egui::Ui,
    label: impl Into<RichText>,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            vec2(LABEL_WIDTH, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(label.into().color(DIM));
            },
        );
        contents(ui)
    })
    .inner
}

/// An on/off switch, with a label to its right that also toggles it.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, label: impl Into<RichText>) -> Response {
    let label: RichText = label.into();
    let size = vec2(34.0, 18.0);
    let text = (!label.is_empty()).then(|| {
        egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Body,
        )
    });
    let text_width = text.as_ref().map_or(0.0, |text| text.size().x + 10.0);
    let height = ui.spacing().interact_size.y.max(size.y);
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(size.x + text_width, height), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let track = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - size.y / 2.0),
            size,
        );
        let off_fill = if response.hovered() {
            CONTROL_HOVER
        } else {
            CONTROL
        };
        let fill = lerp_colour(off_fill, ACCENT, how_on);
        let painter = ui.painter();
        painter.rect(
            track,
            CornerRadius::same(9),
            fill,
            Stroke::new(1.0, lerp_colour(CONTROL_BORDER, ACCENT, how_on)),
            egui::StrokeKind::Inside,
        );
        let radius = size.y / 2.0 - 3.5;
        let x = egui::lerp(
            (track.left() + size.y / 2.0)..=(track.right() - size.y / 2.0),
            how_on,
        );
        let knob = lerp_colour(DIM, ON_ACCENT, how_on);
        painter.circle_filled(egui::pos2(x, track.center().y), radius, knob);
        if let Some(text) = text {
            let colour = if ui.is_enabled() { TEXT } else { DIM };
            let pos = egui::pos2(track.right() + 10.0, rect.center().y - text.size().y / 2.0);
            painter.galley(pos, text, colour);
        }
    }
    response
}

/// A task with its checkbox, or a dash for a task Tasuki cannot tick.
/// The text wraps under itself, not under the box, and the whole row is
/// clickable. Returns the row's response; `checked` flips when clicked.
/// A `draggable` row also senses dragging and right-clicks, which the
/// caller handles.
pub fn task_row(
    ui: &mut egui::Ui,
    checked: Option<&mut bool>,
    text: &str,
    colour: Color32,
    draggable: bool,
) -> Response {
    let line_height = ui.text_style_height(&TextStyle::Body);
    let box_size = (line_height * 0.8).round();
    let gap = (line_height * 0.5).round();
    let padding = 3.0;
    let width = ui.available_width();
    let galley = egui::WidgetText::from(RichText::new(text).color(colour)).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (width - box_size - gap).max(20.0),
        TextStyle::Body,
    );
    let height = galley.size().y.max(box_size) + 2.0 * padding;
    let sense = if draggable {
        Sense::click_and_drag()
    } else if checked.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), sense);
    let hovered = response.hovered() && checked.is_some();
    if let Some(checked) = checked {
        if response.clicked() {
            *checked = !*checked;
            response.mark_changed();
        }
        let on = *checked;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, text)
        });
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if ui.is_rect_visible(rect) {
            paint_check_box(ui, rect, box_size, line_height, padding, on, hovered);
        }
    } else if ui.is_rect_visible(rect) {
        let centre = egui::pos2(
            rect.left() + box_size / 2.0,
            rect.top() + padding + line_height / 2.0,
        );
        ui.painter().hline(
            (centre.x - box_size * 0.3)..=(centre.x + box_size * 0.3),
            centre.y,
            Stroke::new(1.5, DIM),
        );
    }
    if ui.is_rect_visible(rect) {
        if hovered {
            ui.painter().rect_filled(
                rect.expand2(vec2(6.0, 0.0)),
                CornerRadius::same(6),
                Color32::from_white_alpha(8),
            );
        }
        let text_pos = egui::pos2(rect.left() + box_size + gap, rect.top() + padding);
        ui.painter().galley(text_pos, galley, colour);
    }
    response
}

fn paint_check_box(
    ui: &egui::Ui,
    row: egui::Rect,
    size: f32,
    line_height: f32,
    padding: f32,
    on: bool,
    hovered: bool,
) {
    let centre = egui::pos2(
        row.left() + size / 2.0,
        row.top() + padding + line_height / 2.0,
    );
    let rect = egui::Rect::from_center_size(centre, Vec2::splat(size));
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, CornerRadius::same(4), ACCENT);
        let point = |x: f32, y: f32| egui::pos2(rect.left() + x * size, rect.top() + y * size);
        painter.line(
            vec![point(0.24, 0.52), point(0.43, 0.70), point(0.76, 0.32)],
            Stroke::new((size * 0.13).max(1.5), ON_ACCENT),
        );
    } else {
        let border = if hovered { ACCENT } else { CHECK_BORDER };
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.5, border),
            egui::StrokeKind::Inside,
        );
    }
}

/// The border of an empty checkbox.
pub const CHECK_BORDER: Color32 = Color32::from_rgb(0x6B, 0x74, 0x88);

/// The fill of an ordinary [`pill`] on the bar.
pub const PILL: Color32 = Color32::from_rgba_premultiplied(16, 16, 16, 16);
/// The fill of a [`pill`] that needs attention.
pub const ATTENTION_PILL: Color32 = Color32::from_rgba_premultiplied(37, 33, 13, 40);

/// A short label in a rounded, lightly filled box, for items on the bar.
pub fn pill(ui: &mut egui::Ui, text: RichText, fill: Color32, clickable: bool) -> Response {
    pill_within(ui, text, fill, clickable, f32::INFINITY, None)
}

/// The space inside a [`pill`] around text `height` high.
fn pill_padding(height: f32) -> Vec2 {
    vec2((height * 0.45).round(), (height * 0.1).round())
}

/// How wide a [`pill`] with this text is when nothing limits it.
pub fn pill_width(ui: &egui::Ui, text: &str) -> f32 {
    let size = egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Body,
        )
        .size();
    size.x + 2.0 * pill_padding(size.y).x
}

/// A [`pill`] at most `max_width` wide; text that does not fit ends in "…".
/// `outline` is the colour of a thin line around it.
pub fn pill_within(
    ui: &mut egui::Ui,
    text: RichText,
    fill: Color32,
    clickable: bool,
    max_width: f32,
    outline: Option<Color32>,
) -> Response {
    let padding = pill_padding(ui.text_style_height(&TextStyle::Body));
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        // Half a pixel of slack, so rounding never shortens text that fits.
        (max_width - 2.0 * padding.x + 0.5).max(1.0),
        TextStyle::Body,
    );
    let padding = pill_padding(galley.size().y);
    let size = galley.size() + 2.0 * padding;
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let fill = if clickable && response.hovered() {
            fill.gamma_multiply(1.8)
        } else {
            fill
        };
        let radius = CornerRadius::same((size.y / 2.0) as u8);
        ui.painter().rect_filled(rect, radius, fill);
        if let Some(colour) = outline {
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.0, colour),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter()
            .galley(rect.min + padding, galley, Color32::PLACEHOLDER);
    }
    response
}

fn lerp_colour(from: Color32, to: Color32, t: f32) -> Color32 {
    from.lerp_to_gamma(to, t)
}

/// An icon at text size, tinted.
pub fn icon(source: ImageSource<'static>, colour: Color32) -> egui::Image<'static> {
    egui::Image::new(source)
        .tint(colour)
        .fit_to_exact_size(Vec2::splat(ICON_SIZE))
}

const ICON_SIZE: f32 = 16.0;

/// A small square button showing only an icon.
///
/// It is exactly [`icon_button_width`] wide: rows leave that much room for
/// it, and a wider button would push past the edge of its card.
pub fn icon_button(ui: &mut egui::Ui, source: ImageSource<'static>, tooltip: &str) -> Response {
    let size = icon_button_width(ui);
    let colour = if ui.is_enabled() { TEXT } else { DIM };
    let padding = ((size - ICON_SIZE) / 2.0).max(0.0);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(padding, padding);
        ui.add(egui::Button::image(icon(source, colour)).min_size(vec2(size, size)))
    })
    .inner
    .on_hover_text(tooltip)
}

/// The width (and height) of an [`icon_button`].
pub fn icon_button_width(ui: &egui::Ui) -> f32 {
    ui.spacing().interact_size.y
}

/// The room to leave in a row for `count` icon buttons after a box.
pub fn room_for_icon_buttons(ui: &egui::Ui, count: usize) -> f32 {
    count as f32 * (icon_button_width(ui) + ui.spacing().item_spacing.x)
}

/// A button with an icon before its text.
pub fn button(ui: &mut egui::Ui, source: ImageSource<'static>, text: &str) -> Response {
    let colour = if ui.is_enabled() { TEXT } else { DIM };
    ui.add(egui::Button::image_and_text(icon(source, colour), text))
}

/// The icons used outside the bar (Tabler Icons, see NOTICE.md).
pub mod icons {
    use eframe::egui::{ImageSource, include_image};

    macro_rules! icons {
        ($($name:ident => $file:literal),* $(,)?) => {
            $(
                pub fn $name() -> ImageSource<'static> {
                    include_image!(concat!("../../../assets/icons/", $file))
                }
            )*
        };
    }

    icons! {
        sessions => "clock-hour-4.svg",
        rest => "moon.svg",
        chores => "checklist.svg",
        notes => "notes.svg",
        sounds => "volume.svg",
        appearance => "palette.svg",
        startup => "power.svg",
        extensions => "puzzle.svg",
        folder => "folder-open.svg",
        play => "player-play.svg",
        remove => "trash.svg",
        up => "arrow-up.svg",
        add => "plus.svg",
        saved => "check.svg",
        attention => "alert-triangle.svg",
        updates => "refresh.svg",
    }
}

/// Tasuki's own icon, for its windows' title bars and the taskbar.
pub fn app_icon() -> Option<IconData> {
    let svg = include_bytes!("../../../assets/tasuki.svg");
    let size = egui::SizeHint::Size {
        width: 64,
        height: 64,
        maintain_aspect_ratio: true,
    };
    match egui_extras::image::load_svg_bytes_with_size(svg, size, &Default::default()) {
        Ok(image) => Some(IconData {
            rgba: image
                .pixels()
                .iter()
                .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                .collect(),
            width: image.resolution()[0] as u32,
            height: image.resolution()[1] as u32,
        }),
        Err(error) => {
            tracing::warn!("could not draw the app icon: {error}");
            None
        }
    }
}
