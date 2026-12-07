//! The settings window (plan.md 6.11): an ordinary window, opened from the
//! bar's menu, that edits a copy of the settings. Valid changes are saved
//! and applied shortly after the last edit; problems are shown in yellow and
//! nothing is saved until they are fixed.

use crate::autostart::Autostart;
use crate::bar::ATTENTION;
use crate::dialogs::{self, Pick};
use crate::sound;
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
use tasuki_core::extensions::{ExtensionConfig, join_args, split_args};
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
    Sounds,
    Appearance,
    Startup,
    Extensions,
}

impl Page {
    const ALL: [Self; 8] = [
        Self::Sessions,
        Self::DayPeriods,
        Self::Chores,
        Self::Notes,
        Self::Sounds,
        Self::Appearance,
        Self::Startup,
        Self::Extensions,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::DayPeriods => "Rest and sleep",
            Self::Chores => "Chores",
            Self::Notes => "Notes",
            Self::Sounds => "Sounds",
            Self::Appearance => "Appearance",
            Self::Startup => "Start with Windows",
            Self::Extensions => "Extensions",
        }
    }

    /// The config sections whose problems this page shows.
    fn sections(self) -> &'static [&'static str] {
        match self {
            Self::Sessions => &["sessions"],
            Self::DayPeriods => &["day_periods"],
            Self::Chores => &["chores"],
            Self::Notes => &["notes"],
            Self::Sounds => &["sounds"],
            Self::Appearance => &["appearance", "task_panel", "clock"],
            Self::Startup => &[],
            Self::Extensions => &["extensions"],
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
    autostart: Autostart,
    /// The startup entry as last read from the registry.
    autostart_entry: Result<Option<String>, String>,
    /// Argument text per extension, so quotes and spaces can be typed.
    extension_args: Vec<String>,
    /// How each saved extension is doing (from the host).
    extension_statuses: Vec<String>,
}

impl SettingsWindow {
    pub fn new(config: &Config, autostart: Autostart) -> Self {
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
            autostart,
            autostart_entry: Ok(None),
            extension_args: Vec::new(),
            extension_statuses: Vec::new(),
        };
        window.reset(config);
        window
    }

    fn reset(&mut self, config: &Config) {
        self.draft = config.clone();
        self.saved = config.clone();
        self.keywords = keyword_texts(&config.chores);
        self.extension_args = config
            .extensions
            .iter()
            .map(|e| join_args(&e.args))
            .collect();
        self.problems.clear();
        self.import_report.clear();
        self.save_error = None;
    }

    /// Opens the window (or brings it to the front).
    pub fn open(&mut self, config: &Config) {
        if !self.open {
            self.reset(config);
            self.autostart_entry = Autostart::registered();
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
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        today: NaiveDate,
        extension_statuses: &[String],
    ) -> Option<Config> {
        if !self.open {
            return None;
        }
        self.extension_statuses = extension_statuses.to_vec();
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
                    Page::Sounds => self.sounds_page(ui),
                    Page::Appearance => self.appearance_page(ui),
                    Page::Startup => self.startup_page(ui),
                    Page::Extensions => self.extensions_page(ui),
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
                    ui.add_enabled_ui(period.window.enabled, |ui| {
                        text_box(ui, &mut period.label, 220.0, "")
                    });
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
                    text_box(ui, &mut chore.name, 180.0, "name");
                    if text_box(ui, keywords, 280.0, "keyword, another keyword").changed() {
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
        // One block per period: the fields wrap in a narrow window, and the
        // long "Current note" line does not widen a column.
        for period in Period::ALL {
            ui.add_space(8.0);
            let note = notes.period_mut(period);
            ui.checkbox(
                &mut note.enabled,
                RichText::new(period_name(period)).strong(),
            );
            ui.indent(("period", period_name(period)), |ui| {
                ui.add_enabled_ui(note.enabled, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label("Folder");
                        text_box(ui, &mut note.folder, 170.0, "top folder");
                        if ui
                            .small_button("…")
                            .on_hover_text("Choose a folder")
                            .clicked()
                            && let Some(root) = &root
                            && let Some(folder) =
                                dialogs::pick(owner, Pick::Folder, Some(&root.join(&note.folder)))
                        {
                            match dialogs::relative_to(root, &folder) {
                                Some(relative) => note.folder = relative,
                                None => tracing::info!(
                                    "{} is outside the notes folder",
                                    folder.display()
                                ),
                            }
                        }
                        ui.add_space(8.0);
                        ui.label("Name format");
                        text_box(ui, &mut note.format, 150.0, "");
                        ui.add_space(8.0);
                        ui.label("Template");
                        text_box(ui, &mut note.template, 170.0, "none");
                        if ui
                            .small_button("…")
                            .on_hover_text("Choose a template note")
                            .clicked()
                            && let Some(root) = &root
                            && let Some(file) = dialogs::pick(owner, Pick::Note, Some(root))
                        {
                            match dialogs::relative_to(root, &file) {
                                Some(relative) => note.template = relative,
                                None => {
                                    tracing::info!("{} is outside the notes folder", file.display())
                                }
                            }
                        }
                    });
                });
            });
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
            ui.indent(("preview", period_name(period)), |ui| ui.label(preview));
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Name formats use Moment.js tokens, as in Obsidian; `/` makes subfolders.",
            )
            .color(DIM),
        );
    }

    fn sounds_page(&mut self, ui: &mut egui::Ui) {
        let owner = self.hwnd;
        let config = &mut self.draft;
        ui.label(
            RichText::new(
                "A sound can play when a session starts, and when a session ends with no \
                 other starting straight away. Sounds play on Windows' communications \
                 device, so other audio is turned down while they play (as during a call). \
                 Tasuki comes with no sounds: choose your own MP3 or WAV files.",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        ui.checkbox(&mut config.sounds.enabled, "Play session sounds");
        ui.add_space(8.0);
        ui.add_enabled_ui(config.sounds.enabled, |ui| {
            Grid::new("sounds")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    for (index, session) in config.sessions.iter_mut().enumerate() {
                        ui.label(format!("{} starts", session.name));
                        sound_file(ui, owner, ("session-sound", index), &mut session.sound);
                        ui.end_row();
                    }
                    ui.label("A session ends");
                    sound_file(ui, owner, "ended-sound", &mut config.sounds.session_ended);
                    ui.end_row();
                });
        });
    }

    fn startup_page(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(
                "Start Tasuki when you sign in to Windows. This adds an entry for your \
                 account only; it can also be turned off in Task Manager's Startup apps.",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        let ours = self.autostart.command().map(str::to_owned);
        let entry = self.autostart_entry.clone();
        match (&entry, &ours) {
            (Err(error), _) => {
                ui.label(RichText::new(error).color(ATTENTION));
            }
            (_, Err(error)) => {
                ui.label(RichText::new(*error).color(ATTENTION));
            }
            (Ok(entry), Ok(ours)) => {
                let mut enabled = entry.is_some();
                if ui.checkbox(&mut enabled, "Start with Windows").changed() {
                    if let Err(error) = self.autostart.set(enabled) {
                        self.save_error = Some(error);
                    }
                    self.autostart_entry = Autostart::registered();
                }
                ui.add_space(6.0);
                match entry {
                    Some(entry) if entry != ours => {
                        ui.label(
                            RichText::new(format!(
                                "The entry starts a different copy of Tasuki: {entry}"
                            ))
                            .color(ATTENTION),
                        );
                        if ui.button("Start this copy instead").clicked() {
                            if let Err(error) = self.autostart.set(true) {
                                self.save_error = Some(error);
                            }
                            self.autostart_entry = Autostart::registered();
                        }
                    }
                    _ => {
                        ui.label(RichText::new(format!("Runs: {ours}")).color(DIM));
                    }
                }
                if ours.contains(r"\target\") {
                    ui.label(
                        RichText::new(
                            "This is a development build; an installed copy would normally be used.",
                        )
                        .color(DIM),
                    );
                }
            }
        }
    }

    fn extensions_page(&mut self, ui: &mut egui::Ui) {
        let owner = self.hwnd;
        let list = &mut self.draft.extensions;
        ui.label(
            RichText::new(
                "Extensions are separate programs that add items to the bar, such as the \
                 system monitor. Tasuki starts them, and starts them again if they stop. \
                 Only add programs you trust: they run as you.",
            )
            .color(DIM),
        );
        ui.add_space(8.0);
        if self.extension_args.len() != list.len() {
            self.extension_args = list.iter().map(|e| join_args(&e.args)).collect();
        }
        let saved = self.saved.extensions.clone();
        let mut remove = None;
        for (index, (extension, args)) in list.iter_mut().zip(&mut self.extension_args).enumerate()
        {
            ui.push_id(("extension", index), |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut extension.enabled, "");
                    ui.label("Program");
                    text_box(ui, &mut extension.program, 360.0, "path to the program");
                    if ui.button("Browse…").clicked() {
                        let current = PathBuf::from(extension.program.trim());
                        let start = current.parent().filter(|dir| dir.is_dir());
                        if let Some(file) = dialogs::pick(owner, Pick::Program, start) {
                            extension.program = file.display().to_string();
                        }
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(index);
                    }
                });
                ui.indent("details", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Arguments");
                        if text_box(ui, args, 360.0, "none").changed() {
                            extension.args = split_args(args);
                        }
                    });
                    let program = PathBuf::from(extension.program.trim());
                    let status = if !extension.program.trim().is_empty() && !program.is_file() {
                        RichText::new("Program not found.").color(ATTENTION)
                    } else if saved.get(index) != Some(extension) {
                        RichText::new("Starts when the change is saved.").color(DIM)
                    } else {
                        match self.extension_statuses.get(index) {
                            Some(status) if status.starts_with("Running") || status == "Off." => {
                                RichText::new(status).color(DIM)
                            }
                            Some(status) => RichText::new(status).color(ATTENTION),
                            None => RichText::new(""),
                        }
                    };
                    ui.label(status);
                });
            });
            ui.add_space(8.0);
        }
        if let Some(index) = remove {
            list.remove(index);
            self.extension_args.remove(index);
        }
        if list.is_empty() {
            ui.label(RichText::new("No extensions yet.").color(DIM));
        }
        if ui.button("Add extension").clicked() {
            list.push(ExtensionConfig::default());
            self.extension_args.push(String::new());
        }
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
                text_box(ui, &mut session.name, 200.0, "name");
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
        sessions.push(Session::new(
            next_name("Session", sessions.iter().map(|s| s.name.as_str())),
            start,
            end,
        ));
    }
}

/// A sound file's path with Browse and Play buttons.
fn sound_file(
    ui: &mut egui::Ui,
    owner: Option<windows::Win32::Foundation::HWND>,
    id: impl egui::AsIdSalt,
    path: &mut String,
) {
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            text_box(ui, path, 360.0, "no sound");
            if ui.button("Browse…").clicked() {
                let current = PathBuf::from(path.trim());
                let start = current.parent().filter(|dir| dir.is_dir());
                if let Some(file) = dialogs::pick(owner, Pick::Sound, start) {
                    *path = file.display().to_string();
                }
            }
            let file = PathBuf::from(path.trim());
            if ui
                .add_enabled(!path.trim().is_empty(), egui::Button::new("Play"))
                .clicked()
            {
                sound::play(file.clone());
            }
            if !path.trim().is_empty() && !file.is_file() {
                ui.label(RichText::new("File not found").color(ATTENTION));
            }
        });
    });
}

/// A one-line text box of a fixed width. (`desired_width` is not enough in
/// a grid: the cell is only as wide as the column was last frame, so boxes
/// start narrow and stay narrow.)
fn text_box(ui: &mut egui::Ui, text: &mut String, width: f32, hint: &str) -> egui::Response {
    let height = ui
        .spacing()
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Body) + 8.0);
    ui.add_sized([width, height], TextEdit::singleline(text).hint_text(hint))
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
