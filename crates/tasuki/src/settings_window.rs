//! The settings window (plan.md 6.11): an ordinary window, opened from the
//! bar's menu, that edits a copy of the settings. Valid changes are saved
//! and applied shortly after the last edit; problems are shown in yellow and
//! nothing is saved until they are fixed.

use crate::bar::ATTENTION;
use crate::dialogs::{self, Pick};
use chrono::{NaiveDate, NaiveTime, Timelike, Weekday};
use eframe::egui::{
    self, Color32, ComboBox, DragValue, Grid, RichText, ScrollArea, Slider, TextEdit,
    ViewportBuilder, ViewportCommand, ViewportId,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tasuki_core::appearance::{Appearance, Colour};
use tasuki_core::chores::{Chore, ChoreSettings};
use tasuki_core::clock::ClockStyle;
use tasuki_core::config::{Config, ConfigIssue};
use tasuki_core::day_periods::TimeWindow;
use tasuki_core::notes::{OpenWith, Period};
use tasuki_core::obsidian_import::{self, DAILY_NOTES_FILE, PERIODIC_NOTES_FILE};
use tasuki_core::sessions::Session;
use tasuki_core::task_panel::TaskPanelSettings;

const TITLE: &str = "Tasuki settings";
/// How long after the last edit a valid change is saved.
const SAVE_AFTER: Duration = Duration::from_millis(600);
const DIM: Color32 = Color32::from_gray(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Sessions,
    DayPeriods,
    Chores,
    Notes,
    Appearance,
}

impl Page {
    const ALL: [Self; 5] = [
        Self::Sessions,
        Self::DayPeriods,
        Self::Chores,
        Self::Notes,
        Self::Appearance,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::DayPeriods => "Rest and sleep",
            Self::Chores => "Chores",
            Self::Notes => "Notes",
            Self::Appearance => "Appearance",
        }
    }

    /// The config sections whose problems this page shows.
    fn sections(self) -> &'static [&'static str] {
        match self {
            Self::Sessions => &["sessions"],
            Self::DayPeriods => &["day_periods"],
            Self::Chores => &["chores"],
            Self::Notes => &["notes"],
            Self::Appearance => &["appearance", "task_panel", "clock"],
        }
    }
}

#[derive(Debug)]
pub struct SettingsWindow {
    open: bool,
    focus: bool,
    page: Page,
    /// The settings being edited.
    draft: Config,
    /// The settings last saved or loaded.
    saved: Config,
    last_edit: Instant,
    /// What is wrong with `draft` (nothing is saved while this is not empty).
    problems: Vec<ConfigIssue>,
    /// Keyword text per chore, so commas can be typed.
    keywords: Vec<String>,
    /// The result of the last "Import from Obsidian".
    import_report: Vec<String>,
    /// The last save error, if any.
    save_error: Option<String>,
    hwnd: Option<windows::Win32::Foundation::HWND>,
}

impl SettingsWindow {
    pub fn new(config: &Config) -> Self {
        let mut window = Self {
            open: false,
            focus: false,
            page: Page::Sessions,
            draft: config.clone(),
            saved: config.clone(),
            last_edit: Instant::now(),
            problems: Vec::new(),
            keywords: Vec::new(),
            import_report: Vec::new(),
            save_error: None,
            hwnd: None,
        };
        window.reset(config);
        window
    }

    fn reset(&mut self, config: &Config) {
        self.draft = config.clone();
        self.saved = config.clone();
        self.keywords = keyword_texts(&config.chores);
        self.problems.clear();
        self.import_report.clear();
        self.save_error = None;
    }

    /// Opens the window (or brings it to the front).
    pub fn open(&mut self, config: &Config) {
        if !self.open {
            self.reset(config);
            self.open = true;
        }
        self.focus = true;
    }

    /// The settings file changed outside the window. Unsaved edits win;
    /// otherwise the window shows the new settings.
    pub fn settings_reloaded(&mut self, config: &Config) {
        if !self.open || self.draft == self.saved {
            self.reset(config);
        } else {
            self.saved = config.clone();
        }
    }

    /// Shows the window while open. Returns settings to save and apply.
    pub fn show(&mut self, ctx: &egui::Context, today: NaiveDate) -> Option<Config> {
        if !self.open {
            return None;
        }
        let id = ViewportId::from_hash_of("tasuki-settings");
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([620.0, 420.0]);
        if std::mem::take(&mut self.focus) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let closed = ctx.show_viewport_immediate(id, builder, |ui, _class| {
            let close = ui.input(|input| input.viewport().close_requested());
            self.contents(ui, today);
            close
        });
        if self.hwnd.is_none() {
            self.hwnd = dialogs::find_window(TITLE);
        }

        let before = self.problems.len();
        let mut check = self.draft.clone();
        self.problems = check.sanitize();
        if self.problems.len() != before {
            ctx.request_repaint();
        }

        if closed {
            self.open = false;
            self.hwnd = None;
            // Keep valid edits made just before closing.
            if self.draft != self.saved && self.problems.is_empty() {
                self.saved = self.draft.clone();
                return Some(self.draft.clone());
            }
            if self.draft != self.saved {
                tracing::info!("settings window closed with problems; those edits were dropped");
            }
            return None;
        }
        if self.draft != self.saved && self.problems.is_empty() {
            let waited = self.last_edit.elapsed();
            if waited >= SAVE_AFTER {
                self.saved = self.draft.clone();
                return Some(self.draft.clone());
            }
            ctx.request_repaint_after(SAVE_AFTER - waited);
        }
        None
    }

    /// The app reports whether saving worked.
    pub fn save_result(&mut self, result: Result<(), String>) {
        self.save_error = result.err();
    }

    fn contents(&mut self, ui: &mut egui::Ui, today: NaiveDate) {
        for (style, font) in &mut ui.style_mut().text_styles {
            if *style != egui::TextStyle::Small {
                font.size = font.size.max(14.0);
            }
        }
        let before = self.draft.clone();

        egui::Panel::left("settings-pages")
            .exact_size(170.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(10.0);
                for page in Page::ALL {
                    let problems = self
                        .problems
                        .iter()
                        .any(|p| page.sections().contains(&p.section.as_str()));
                    let mut text = RichText::new(page.title());
                    if problems {
                        text = text.color(ATTENTION);
                    }
                    if ui.selectable_label(self.page == page, text).clicked() {
                        self.page = page;
                    }
                }
            });
        egui::Panel::bottom("settings-status")
            .exact_size(36.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| self.status(ui));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.heading(self.page.title());
                ui.add_space(6.0);
                for problem in self
                    .problems
                    .iter()
                    .filter(|p| self.page.sections().contains(&p.section.as_str()))
                {
                    ui.label(RichText::new(&problem.message).color(ATTENTION));
                }
                ui.add_space(6.0);
                match self.page {
                    Page::Sessions => sessions_page(ui, &mut self.draft.sessions),
                    Page::DayPeriods => self.day_periods_page(ui),
                    Page::Chores => self.chores_page(ui),
                    Page::Notes => self.notes_page(ui, today),
                    Page::Appearance => self.appearance_page(ui),
                }
            });
        });

        if self.draft != before {
            self.last_edit = Instant::now();
            self.save_error = None;
        }
    }

    fn status(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.save_error {
            ui.label(RichText::new(error).color(ATTENTION));
        } else if !self.problems.is_empty() {
            ui.label(
                RichText::new("Not saved yet: fix the problems shown in yellow.").color(ATTENTION),
            );
        } else if self.draft != self.saved {
            ui.label(RichText::new("Saving…").color(DIM));
        } else {
            ui.label(RichText::new("All changes saved.").color(DIM));
        }
    }

    fn day_periods_page(&mut self, ui: &mut egui::Ui) {
        let periods = &mut self.draft.day_periods;
        ui.label(
            RichText::new(
                "While resting, the bar shows this label instead of the session and task. \
                 At sleep time, it shows this label instead of the session progress.",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        Grid::new("day-periods")
            .num_columns(4)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                ui.label("");
                ui.label("From");
                ui.label("To");
                ui.label("Label on the bar");
                ui.end_row();
                for (name, period) in [("Rest", &mut periods.rest), ("Sleep", &mut periods.sleep)] {
                    ui.checkbox(&mut period.window.enabled, name);
                    ui.add_enabled_ui(period.window.enabled, |ui| {
                        time_edit(ui, (name, 0), &mut period.window.start)
                    });
                    ui.add_enabled_ui(period.window.enabled, |ui| {
                        time_edit(ui, (name, 1), &mut period.window.end)
                    });
                    ui.add_enabled(
                        period.window.enabled,
                        TextEdit::singleline(&mut period.label).desired_width(200.0),
                    );
                    ui.end_row();
                }
                let late = &mut periods.very_late;
                ui.checkbox(&mut late.enabled, "Very late");
                window_times(ui, "very-late", late);
                ui.label(RichText::new("The sleep label turns yellow").color(DIM));
                ui.end_row();
            });
    }

    fn chores_page(&mut self, ui: &mut egui::Ui) {
        let chores = &mut self.draft.chores;
        ui.label(
            RichText::new(
                "A chore appears on the bar once it is due, and turns yellow when overdue. \
                 It counts as done on a day whose daily note has a ticked task containing \
                 one of its keywords, or when you click it on the bar and choose \"Done today\".",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Search daily notes from the last");
            ui.add(
                DragValue::new(&mut chores.lookback_days)
                    .range(1..=ChoreSettings::MAX_LOOKBACK_DAYS),
            );
            ui.label("days");
        });
        ui.add_space(8.0);
        if self.keywords.len() != chores.list.len() {
            self.keywords = keyword_texts(chores);
        }
        let mut remove = None;
        Grid::new("chores")
            .num_columns(5)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.label("Keywords (comma-separated)");
                ui.label("Show after (days)");
                ui.label("Overdue after (days)");
                ui.label("");
                ui.end_row();
                for (index, (chore, keywords)) in
                    chores.list.iter_mut().zip(&mut self.keywords).enumerate()
                {
                    ui.add(TextEdit::singleline(&mut chore.name).desired_width(140.0));
                    if ui
                        .add(TextEdit::singleline(keywords).desired_width(240.0))
                        .changed()
                    {
                        chore.keywords = split_keywords(keywords);
                    }
                    ui.add(DragValue::new(&mut chore.show_after_days).range(0..=3650));
                    ui.add(DragValue::new(&mut chore.overdue_after_days).range(0..=3650));
                    if ui.button("Remove").clicked() {
                        remove = Some(index);
                    }
                    ui.end_row();
                }
            });
        if let Some(index) = remove {
            chores.list.remove(index);
            self.keywords.remove(index);
        }
        if chores.list.is_empty() {
            ui.label(RichText::new("No chores yet. Example: \"Water the plants\", keywords \"water the plants, watered\".").color(DIM));
        }
        ui.add_space(6.0);
        if ui.button("Add chore").clicked() {
            chores.list.push(Chore {
                name: next_name("New chore", chores.list.iter().map(|c| c.name.as_str())),
                ..Chore::default()
            });
            self.keywords.push(String::new());
        }
    }

    fn notes_page(&mut self, ui: &mut egui::Ui, today: NaiveDate) {
        let owner = self.hwnd;
        let notes = &mut self.draft.notes;
        ui.label(
            RichText::new(
                "Tasuki reads tasks from your daily, weekly, monthly and yearly notes, \
                 for example in an Obsidian vault.",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Notes folder");
            let mut text = notes
                .root
                .as_ref()
                .map(|root| root.display().to_string())
                .unwrap_or_default();
            if ui
                .add(
                    TextEdit::singleline(&mut text)
                        .desired_width(380.0)
                        .hint_text("for example D:\\Notes"),
                )
                .changed()
            {
                let text = text.trim();
                notes.root = (!text.is_empty()).then(|| PathBuf::from(text));
            }
            if ui.button("Browse…").clicked()
                && let Some(folder) = dialogs::pick(owner, Pick::Folder, notes.root.as_deref())
            {
                notes.root = Some(folder);
            }
        });
        let root = notes.root.clone();
        if let Some(root) = &root
            && !root.is_dir()
        {
            ui.label(RichText::new("That folder does not exist.").color(ATTENTION));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let import = ui.add_enabled(root.is_some(), egui::Button::new("Import from Obsidian"));
            if import.clicked()
                && let Some(root) = &root
            {
                let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
                let report = obsidian_import::import(
                    notes,
                    read(DAILY_NOTES_FILE).as_deref(),
                    read(PERIODIC_NOTES_FILE).as_deref(),
                );
                self.import_report = if report.found_anything {
                    report.messages
                } else {
                    let mut messages = vec![
                        "No Obsidian note settings were found in this folder's .obsidian folder."
                            .to_owned(),
                    ];
                    messages.extend(
                        report
                            .messages
                            .into_iter()
                            .filter(|m| !m.contains("left as it was")),
                    );
                    messages
                };
            }
            ui.label(
                RichText::new("Reads the Daily notes and Periodic Notes settings.").color(DIM),
            );
        });
        for line in &self.import_report {
            ui.label(RichText::new(line).color(DIM));
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Open notes with");
            ui.radio_value(&mut notes.open_with, OpenWith::Obsidian, "Obsidian");
            ui.radio_value(
                &mut notes.open_with,
                OpenWith::DefaultApp,
                "The default app for .md files",
            );
        });
        ui.label(
            RichText::new(match notes.open_with {
                OpenWith::Obsidian => "Obsidian creates missing notes itself, with your templates.",
                OpenWith::DefaultApp => "Missing notes are created from the template below first.",
            })
            .color(DIM),
        );

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Weeks start on");
            ComboBox::from_id_salt("first-day")
                .selected_text(weekday_name(notes.week_rule.first_day))
                .show_ui(ui, |ui| {
                    for day in [Weekday::Mon, Weekday::Sun, Weekday::Sat] {
                        ui.selectable_value(&mut notes.week_rule.first_day, day, weekday_name(day));
                    }
                });
            ui.label("and week 1 has at least");
            ui.add(DragValue::new(&mut notes.week_rule.min_days_in_first_week).range(1..=7));
            ui.label("days of January");
        });
        ui.label(
            RichText::new("Used for `w`/`gggg` in formats. ISO weeks (`W`/`GGGG`) always start on Monday. Moment's English default: Sunday and 1.")
                .color(DIM),
        );

        ui.add_space(10.0);
        Grid::new("periods")
            .num_columns(4)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("");
                ui.label("Folder");
                ui.label("Name format (Moment.js)");
                ui.label("Template");
                ui.end_row();
                for period in Period::ALL {
                    let note = notes.period_mut(period);
                    ui.checkbox(&mut note.enabled, period_name(period));
                    ui.add_enabled_ui(note.enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut note.folder)
                                    .desired_width(150.0)
                                    .hint_text("top folder"),
                            );
                            if ui
                                .small_button("…")
                                .on_hover_text("Choose a folder")
                                .clicked()
                                && let Some(root) = &root
                                && let Some(folder) = dialogs::pick(
                                    owner,
                                    Pick::Folder,
                                    Some(&root.join(&note.folder)),
                                )
                            {
                                match dialogs::relative_to(root, &folder) {
                                    Some(relative) => note.folder = relative,
                                    None => tracing::info!(
                                        "{} is outside the notes folder",
                                        folder.display()
                                    ),
                                }
                            }
                        });
                    });
                    ui.add_enabled(
                        note.enabled,
                        TextEdit::singleline(&mut note.format).desired_width(150.0),
                    );
                    ui.add_enabled_ui(note.enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut note.template)
                                    .desired_width(150.0)
                                    .hint_text("none"),
                            );
                            if ui
                                .small_button("…")
                                .on_hover_text("Choose a template note")
                                .clicked()
                                && let Some(root) = &root
                                && let Some(file) = dialogs::pick(owner, Pick::Note, Some(root))
                            {
                                match dialogs::relative_to(root, &file) {
                                    Some(relative) => note.template = relative,
                                    None => tracing::info!(
                                        "{} is outside the notes folder",
                                        file.display()
                                    ),
                                }
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("");
                    let preview = match notes.note_path(period, today) {
                        Ok(Some(path)) => {
                            let shown = root
                                .as_deref()
                                .and_then(|root| dialogs::relative_to(root, &path))
                                .unwrap_or_else(|| path.display().to_string());
                            let exists = if path.exists() {
                                ""
                            } else {
                                " (not created yet)"
                            };
                            RichText::new(format!("Current note: {shown}{exists}")).color(DIM)
                        }
                        Ok(None) => RichText::new(if root.is_none() {
                            "Set the notes folder first."
                        } else {
                            "Off."
                        })
                        .color(DIM),
                        Err(error) => RichText::new(error.to_string()).color(ATTENTION),
                    };
                    ui.label(preview);
                    ui.end_row();
                }
            });
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        let config = &mut self.draft;
        Grid::new("appearance")
            .num_columns(2)
            .spacing([16.0, 10.0])
            .show(ui, |ui| {
                ui.label("Bar height");
                ui.add(
                    Slider::new(
                        &mut config.appearance.height,
                        Appearance::MIN_HEIGHT..=Appearance::MAX_HEIGHT,
                    )
                    .suffix(" px"),
                );
                ui.end_row();

                ui.label("Glass (blur behind the bar)");
                ui.checkbox(&mut config.appearance.blur, "");
                ui.end_row();

                ui.label("Tint colour");
                let tint = config.appearance.tint;
                let mut rgb = [tint.r, tint.g, tint.b];
                if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                    config.appearance.tint = Colour::rgb(rgb[0], rgb[1], rgb[2]);
                }
                ui.end_row();

                ui.label("Tint strength");
                ui.add(Slider::new(&mut config.appearance.opacity, 0.0..=1.0));
                ui.end_row();

                ui.label("Clock");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut config.clock, ClockStyle::TwelveHour, "12-hour");
                    ui.radio_value(&mut config.clock, ClockStyle::TwentyFourHour, "24-hour");
                });
                ui.end_row();

                ui.label("Task panel width");
                ui.add(
                    Slider::new(
                        &mut config.task_panel.width,
                        TaskPanelSettings::MIN_WIDTH..=TaskPanelSettings::MAX_WIDTH,
                    )
                    .suffix(" px"),
                );
                ui.end_row();

                ui.label("Task panel");
                ui.checkbox(&mut config.task_panel.hide_done, "Hide ticked tasks");
                ui.end_row();
            });
    }
}

fn sessions_page(ui: &mut egui::Ui, sessions: &mut Vec<Session>) {
    ui.label(
        RichText::new(
            "The day is split into sessions; the bar shows the current one, the time left \
             and everyone's progress. Sessions must be in order and must not overlap.",
        )
        .color(DIM),
    );
    ui.add_space(8.0);
    enum Action {
        Remove(usize),
        Up(usize),
    }
    let mut action = None;
    Grid::new("sessions")
        .num_columns(4)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Name");
            ui.label("Start");
            ui.label("End");
            ui.label("");
            ui.end_row();
            for (index, session) in sessions.iter_mut().enumerate() {
                ui.add(TextEdit::singleline(&mut session.name).desired_width(180.0));
                time_edit(ui, ("session-start", index), &mut session.start);
                time_edit(ui, ("session-end", index), &mut session.end);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(index > 0, egui::Button::new("Move up"))
                        .clicked()
                    {
                        action = Some(Action::Up(index));
                    }
                    if ui.button("Remove").clicked() {
                        action = Some(Action::Remove(index));
                    }
                });
                ui.end_row();
            }
        });
    match action {
        Some(Action::Remove(index)) => {
            sessions.remove(index);
        }
        Some(Action::Up(index)) => sessions.swap(index - 1, index),
        None => {}
    }
    ui.add_space(6.0);
    if ui.button("Add session").clicked() {
        let start = sessions.last().map_or(NaiveTime::MIN, |last| last.end);
        let end = start
            .overflowing_add_signed(chrono::TimeDelta::hours(1))
            .0
            .min(NaiveTime::from_hms_opt(23, 59, 0).unwrap_or(start));
        sessions.push(Session {
            name: next_name("Session", sessions.iter().map(|s| s.name.as_str())),
            start,
            end,
        });
    }
}

/// Start and end of a time window, greyed out when it is off.
fn window_times(ui: &mut egui::Ui, id: &str, window: &mut TimeWindow) {
    ui.add_enabled_ui(window.enabled, |ui| {
        time_edit(ui, (id, 0), &mut window.start)
    });
    ui.add_enabled_ui(window.enabled, |ui| time_edit(ui, (id, 1), &mut window.end));
}

/// Hours and minutes as two drag values (drag, or click and type).
fn time_edit(ui: &mut egui::Ui, id: impl egui::AsIdSalt, time: &mut NaiveTime) {
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let mut hour = time.hour();
            let mut minute = time.minute();
            let two_digits = |value: f64, _| format!("{value:02.0}");
            let changed = ui
                .add(
                    DragValue::new(&mut hour)
                        .range(0..=23)
                        .custom_formatter(two_digits),
                )
                .changed()
                | {
                    ui.label(":");
                    ui.add(
                        DragValue::new(&mut minute)
                            .range(0..=59)
                            .custom_formatter(two_digits),
                    )
                    .changed()
                };
            if changed && let Some(new) = NaiveTime::from_hms_opt(hour, minute, 0) {
                *time = new;
            }
        });
    });
}

fn keyword_texts(chores: &ChoreSettings) -> Vec<String> {
    chores
        .list
        .iter()
        .map(|chore| chore.keywords.join(", "))
        .collect()
}

fn split_keywords(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `base`, or `base 2`, `base 3`... whichever is not taken yet.
fn next_name<'a>(base: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|name| !taken.clone().any(|t| t.eq_ignore_ascii_case(name)))
        .unwrap_or_else(|| base.to_owned())
}

fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

fn period_name(period: Period) -> &'static str {
    match period {
        Period::Day => "Daily",
        Period::Week => "Weekly",
        Period::Month => "Monthly",
        Period::Year => "Yearly",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_split_on_commas() {
        assert_eq!(split_keywords(" a, b ,, c,"), vec!["a", "b", "c"]);
        assert!(split_keywords(" , ").is_empty());
    }

    #[test]
    fn new_names_are_unique() {
        assert_eq!(next_name("Session", ["Session 1"].into_iter()), "Session");
        assert_eq!(
            next_name("Session", ["session", "Session 2"].into_iter()),
            "Session 3"
        );
    }
}
