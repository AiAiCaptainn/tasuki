//! The settings window (plan.md 6.11): an ordinary window, opened from the
//! bar's menu, that edits a copy of the settings. Valid changes are saved
//! and applied shortly after the last edit; problems are shown in yellow and
//! nothing is saved until they are fixed.

use crate::autostart::Autostart;
use crate::dialogs::{self, Pick};
use crate::markdown;
use crate::sound;
use crate::theme::{
    self, ACCENT, ATTENTION, CONTROL_BORDER, DIM, INPUT, SIDEBAR, TEXT, button, card, field, hint,
    icon_button, icons, strong, toggle,
};
use crate::updater::{self, Status, Updater};
use chrono::{NaiveDate, NaiveTime, Timelike, Weekday};
use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, CornerRadius, DragValue, FontId, IconData, ImageSource,
    Layout, Margin, RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, ViewportBuilder,
    ViewportCommand, ViewportId, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
use tasuki_core::updates::Channel;

const TITLE: &str = "Tasuki settings";
/// How long after the last edit a valid change is saved.
const SAVE_AFTER: Duration = Duration::from_millis(600);
/// Pages are easier to read when lines do not run the full width of a large
/// window.
const MAX_CONTENT_WIDTH: f32 = 760.0;
const TIME_WIDTH: f32 = 64.0;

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
    Updates,
}

impl Page {
    const ALL: [Self; 9] = [
        Self::Sessions,
        Self::DayPeriods,
        Self::Chores,
        Self::Notes,
        Self::Sounds,
        Self::Appearance,
        Self::Startup,
        Self::Extensions,
        Self::Updates,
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
            Self::Updates => "Updates",
        }
    }

    fn icon(self) -> ImageSource<'static> {
        match self {
            Self::Sessions => icons::sessions(),
            Self::DayPeriods => icons::rest(),
            Self::Chores => icons::chores(),
            Self::Notes => icons::notes(),
            Self::Sounds => icons::sounds(),
            Self::Appearance => icons::appearance(),
            Self::Startup => icons::startup(),
            Self::Extensions => icons::extensions(),
            Self::Updates => icons::updates(),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Sessions => {
                "Your day in blocks. The bar shows the session you are in, the time left in it \
                 and how far through the day you are. Sessions must be in order and must not \
                 overlap."
            }
            Self::DayPeriods => {
                "Quieter labels for the evening and the night, shown on the bar in place of \
                 your sessions and tasks."
            }
            Self::Chores => {
                "A chore appears on the bar once it is due, and turns yellow when overdue. It \
                 counts as done on a day whose daily note has a ticked task containing one of \
                 its keywords, or when you click it on the bar and choose \"Done today\"."
            }
            Self::Notes => {
                "Tasuki reads tasks from your daily, weekly, monthly and yearly notes, for \
                 example in an Obsidian vault."
            }
            Self::Sounds => {
                "Sounds play on Windows' communications device, so other audio is turned down \
                 while they play, as during a call. Tasuki comes with no sounds: choose your \
                 own MP3 or WAV files."
            }
            Self::Appearance => "How the bar and the task panel look.",
            Self::Startup => "Start Tasuki when you sign in to Windows.",
            Self::Extensions => {
                "Extensions are separate programs that add items to the bar. Tasuki starts \
                 them, and starts them again if they stop. Only add programs you trust: they \
                 run as you."
            }
            Self::Updates => "Keep Tasuki up to date with new releases from GitHub.",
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
            Self::Updates => &["updates"],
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
    icon: Option<Arc<IconData>>,
    /// The running version's release notes, parsed once.
    release_notes: Vec<markdown::Block>,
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
            icon: theme::app_icon().map(Arc::new),
            release_notes: updater::release_notes()
                .map(markdown::parse)
                .unwrap_or_default(),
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

    pub fn is_open(&self) -> bool {
        self.open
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
        updater: &Updater,
    ) -> Option<Config> {
        if !self.open {
            return None;
        }
        self.extension_statuses = extension_statuses.to_vec();
        let id = ViewportId::from_hash_of("tasuki-settings");
        let mut builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([900.0, 640.0])
            .with_min_inner_size([760.0, 460.0])
            // A settings window has nothing to minimise or maximise for.
            .with_minimize_button(false)
            .with_maximize_button(false);
        if let Some(icon) = &self.icon {
            builder = builder.with_icon(icon.clone());
        }
        if std::mem::take(&mut self.focus) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let closed = ctx.show_viewport_immediate(id, builder, |ui, _class| {
            let close = ui.input(|input| input.viewport().close_requested());
            self.contents(ui, today, updater);
            close
        });
        if self.hwnd.is_none() {
            self.hwnd = dialogs::find_window(TITLE);
            if let Some(hwnd) = self.hwnd {
                crate::backdrop::title_bar_colours(
                    hwnd,
                    rgb(SIDEBAR),
                    rgb(TEXT),
                    rgb(CONTROL_BORDER),
                );
            }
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

    fn contents(&mut self, ui: &mut egui::Ui, today: NaiveDate, updater: &Updater) {
        theme::settings_style(ui.style_mut());
        let before = self.draft.clone();

        egui::Panel::left("settings-pages")
            .exact_size(220.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(SIDEBAR)
                    .inner_margin(Margin::symmetric(12, 18)),
            )
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 32,
                            right: 32,
                            top: 22,
                            bottom: 28,
                        })
                        .show(ui, |ui| {
                            // Follow the window's width, up to a readable maximum.
                            ui.set_width(ui.available_width().min(MAX_CONTENT_WIDTH));
                            self.page_contents(ui, today, updater);
                        });
                });
            });

        if self.draft != before {
            self.last_edit = Instant::now();
            self.save_error = None;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Settings").heading());
        });
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for page in Page::ALL {
            let attention = self
                .problems
                .iter()
                .any(|p| page.sections().contains(&p.section.as_str()));
            if nav_item(ui, page, self.page == page, attention).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(2.0);
            self.status(ui);
        });
    }

    fn status(&self, ui: &mut egui::Ui) {
        let (source, colour, text) = if let Some(error) = &self.save_error {
            (icons::attention(), ATTENTION, error.as_str())
        } else if !self.problems.is_empty() {
            (
                icons::attention(),
                ATTENTION,
                "Not saved yet: fix the problems shown in yellow.",
            )
        } else if self.draft != self.saved {
            (icons::saved(), DIM, "Saving…")
        } else {
            (icons::saved(), DIM, "All changes saved")
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.add(theme::icon(source, colour));
            ui.label(RichText::new(text).color(colour).small());
        });
    }

    fn page_contents(&mut self, ui: &mut egui::Ui, today: NaiveDate, updater: &Updater) {
        ui.label(RichText::new(self.page.title()).heading().color(TEXT));
        ui.add_space(2.0);
        ui.label(hint(self.page.description()));
        for problem in self
            .problems
            .iter()
            .filter(|p| self.page.sections().contains(&p.section.as_str()))
        {
            ui.horizontal_wrapped(|ui| {
                ui.add(theme::icon(icons::attention(), ATTENTION));
                ui.label(RichText::new(&problem.message).color(ATTENTION));
            });
        }
        ui.add_space(14.0);
        match self.page {
            Page::Sessions => sessions_page(ui, &mut self.draft.sessions),
            Page::DayPeriods => self.day_periods_page(ui),
            Page::Chores => self.chores_page(ui),
            Page::Notes => self.notes_page(ui, today),
            Page::Sounds => self.sounds_page(ui),
            Page::Appearance => self.appearance_page(ui),
            Page::Startup => self.startup_page(ui),
            Page::Extensions => self.extensions_page(ui),
            Page::Updates => self.updates_page(ui, updater),
        }
    }

    fn day_periods_page(&mut self, ui: &mut egui::Ui) {
        let periods = &mut self.draft.day_periods;
        for (name, explanation, period) in [
            (
                "Rest",
                "The label replaces the session and the current task, and chores are hidden.",
                &mut periods.rest,
            ),
            (
                "Sleep",
                "The label replaces the session progress.",
                &mut periods.sleep,
            ),
        ] {
            card(ui, |ui| {
                toggle(ui, &mut period.window.enabled, strong(name));
                ui.label(hint(explanation));
                ui.add_enabled_ui(period.window.enabled, |ui| {
                    window_times(ui, name, &mut period.window);
                    field(ui, "Label on the bar", |ui| {
                        text_box(ui, &mut period.label, 240.0, "")
                    });
                });
            });
            ui.add_space(12.0);
        }
        let late = &mut periods.very_late;
        card(ui, |ui| {
            toggle(ui, &mut late.enabled, strong("Very late"));
            ui.label(hint(
                "The sleep label turns yellow, as a nudge to go to bed.",
            ));
            ui.add_enabled_ui(late.enabled, |ui| window_times(ui, "very-late", late));
        });
    }

    fn chores_page(&mut self, ui: &mut egui::Ui) {
        let chores = &mut self.draft.chores;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Search daily notes from the last");
                ui.add(
                    DragValue::new(&mut chores.lookback_days)
                        .range(1..=ChoreSettings::MAX_LOOKBACK_DAYS),
                );
                ui.label("days");
            });
        });
        ui.add_space(12.0);
        if self.keywords.len() != chores.list.len() {
            self.keywords = keyword_texts(chores);
        }
        let mut remove = None;
        for (index, (chore, keywords)) in chores.list.iter_mut().zip(&mut self.keywords).enumerate()
        {
            ui.push_id(("chore", index), |ui| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let reserve = theme::room_for_icon_buttons(ui, 1);
                        flexible_text(ui, &mut chore.name, "name", reserve);
                        if icon_button(ui, icons::remove(), "Remove this chore").clicked() {
                            remove = Some(index);
                        }
                    });
                    field(ui, "Keywords", |ui| {
                        if flexible_text(ui, keywords, "water the plants, watered", 0.0).changed() {
                            chore.keywords = split_keywords(keywords);
                        }
                    });
                    field(ui, "Due after", |ui| {
                        ui.add(DragValue::new(&mut chore.show_after_days).range(0..=3650));
                        ui.label("days, overdue after");
                        ui.add(DragValue::new(&mut chore.overdue_after_days).range(0..=3650));
                        ui.label("days");
                    });
                });
            });
            ui.add_space(12.0);
        }
        if let Some(index) = remove {
            chores.list.remove(index);
            self.keywords.remove(index);
        }
        if chores.list.is_empty() {
            ui.label(hint(
                "No chores yet. For example: \"Plants\", with the keywords \"water the plants, \
                 watered\".",
            ));
            ui.add_space(6.0);
        }
        if button(ui, icons::add(), "Add chore").clicked() {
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

        card(ui, |ui| {
            ui.label(strong("Notes folder"));
            ui.horizontal(|ui| {
                let mut text = notes
                    .root
                    .as_ref()
                    .map(|root| root.display().to_string())
                    .unwrap_or_default();
                let reserve = theme::room_for_icon_buttons(ui, 1);
                if flexible_text(ui, &mut text, "for example D:\\Notes", reserve).changed() {
                    let text = text.trim();
                    notes.root = (!text.is_empty()).then(|| PathBuf::from(text));
                }
                if icon_button(ui, icons::folder(), "Choose the notes folder").clicked()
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
            let import = ui.add_enabled(root.is_some(), egui::Button::new("Import from Obsidian"));
            if import.clicked()
                && let Some(root) = &root
            {
                self.import_report = import_from_obsidian(notes, root);
            }
            ui.label(hint(
                "Copies the folders, names and templates from Obsidian's Daily notes and                  Periodic Notes settings.",
            ));
            for line in &self.import_report {
                ui.label(hint(line));
            }
        });
        ui.add_space(12.0);

        card(ui, |ui| {
            ui.label(strong("Opening notes"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut notes.open_with, OpenWith::Obsidian, "In Obsidian");
                ui.selectable_value(
                    &mut notes.open_with,
                    OpenWith::DefaultApp,
                    "In the default app for .md files",
                );
            });
            ui.label(hint(match notes.open_with {
                OpenWith::Obsidian => "Obsidian creates missing notes itself, with your templates.",
                OpenWith::DefaultApp => {
                    "Tasuki creates a missing note from its template before opening it."
                }
            }));
        });
        ui.add_space(12.0);

        card(ui, |ui| {
            toggle(
                ui,
                &mut notes.carry_forward,
                strong("Carry unfinished tasks forward"),
            );
            ui.label(hint(
                "When a day, week, month, quarter or year ends, its open tasks are copied to the \
                 next longer period's note and marked [>] where they were. The year's go to next \
                 year's note.",
            ));
        });
        ui.add_space(12.0);

        let root = notes.root.clone();
        for period in Period::ALL {
            ui.push_id(("period", period_name(period)), |ui| {
                card(ui, |ui| {
                    let enabled = &mut notes.period_mut(period).enabled;
                    toggle(
                        ui,
                        enabled,
                        strong(format!("{} notes", period_name(period))),
                    );
                    if !*enabled {
                        return;
                    }
                    let note = notes.period_mut(period);
                    ui.add_space(2.0);
                    field(ui, "Folder", |ui| {
                        let reserve = theme::room_for_icon_buttons(ui, 1);
                        flexible_text(ui, &mut note.folder, "the notes folder itself", reserve);
                        if icon_button(ui, icons::folder(), "Choose a folder").clicked()
                            && let Some(root) = &root
                            && let Some(folder) =
                                dialogs::pick(owner, Pick::Folder, Some(&root.join(&note.folder)))
                        {
                            set_relative(root, &folder, &mut note.folder);
                        }
                    });
                    field(ui, "File name", |ui| {
                        text_box(ui, &mut note.format, 200.0, "");
                        ui.label(hint("date format"));
                    });
                    field(ui, "Template", |ui| {
                        let reserve = theme::room_for_icon_buttons(ui, 1);
                        flexible_text(ui, &mut note.template, "none", reserve);
                        if icon_button(ui, icons::folder(), "Choose a template note").clicked()
                            && let Some(root) = &root
                            && let Some(file) = dialogs::pick(owner, Pick::Note, Some(root))
                        {
                            set_relative(root, &file, &mut note.template);
                        }
                    });
                    if period == Period::Week {
                        let rule = &mut notes.week_rule;
                        field(ui, "Weeks start on", |ui| {
                            ComboBox::from_id_salt("first-day")
                                .selected_text(weekday_name(rule.first_day))
                                .show_ui(ui, |ui| {
                                    for day in [Weekday::Mon, Weekday::Sun, Weekday::Sat] {
                                        ui.selectable_value(
                                            &mut rule.first_day,
                                            day,
                                            weekday_name(day),
                                        );
                                    }
                                });
                        });
                        field(ui, "Week 1", |ui| {
                            ui.label("has at least");
                            ui.add(DragValue::new(&mut rule.min_days_in_first_week).range(1..=7));
                            ui.label("days of January");
                        });
                        ui.label(hint(
                            "For the w and gggg codes, as Obsidian's are: Sunday and 1 unless \
                             changed. ISO weeks (W and GGGG) always start on Monday.",
                        ));
                    }
                    ui.add_space(2.0);
                    ui.label(note_preview(notes, period, today, root.as_deref()));
                });
            });
            ui.add_space(12.0);
        }
        ui.label(hint(
            "File names use the same date codes as Obsidian (Moment.js), such as YYYY-MM-DD. \
             A / puts notes in dated folders.",
        ));
    }

    fn sounds_page(&mut self, ui: &mut egui::Ui) {
        let owner = self.hwnd;
        let config = &mut self.draft;
        card(ui, |ui| {
            toggle(
                ui,
                &mut config.sounds.enabled,
                strong("Play session sounds"),
            );
            ui.label(hint(
                "A session's sound plays when it starts. The last one plays when a session ends \
                 and no other starts straight away.",
            ));
        });
        ui.add_space(12.0);
        ui.add_enabled_ui(config.sounds.enabled, |ui| {
            card(ui, |ui| {
                for (index, session) in config.sessions.iter_mut().enumerate() {
                    field(ui, RichText::new(&session.name), |ui| {
                        sound_file(ui, owner, ("session-sound", index), &mut session.sound);
                    });
                }
                if !config.sessions.is_empty() {
                    ui.separator();
                }
                field(ui, "A session ends", |ui| {
                    sound_file(ui, owner, "ended-sound", &mut config.sounds.session_ended);
                });
            });
        });
    }

    fn updates_page(&mut self, ui: &mut egui::Ui, updater: &Updater) {
        let unsupported = updater::unsupported();
        let settings = &mut self.draft.updates;
        card(ui, |ui| {
            ui.add_enabled_ui(unsupported.is_none(), |ui| {
                toggle(ui, &mut settings.automatic, strong("Update automatically"));
            });
            ui.label(hint(
                "Once a day, at a time picked for this computer, Tasuki looks for a new \
                 release on GitHub. It downloads it, checks it was made by Tasuki's release \
                 process, and restarts into it when you are not using the bar.",
            ));
            field(ui, "Channel", |ui| {
                ComboBox::from_id_salt("update-channel")
                    .selected_text(settings.channel.label())
                    .show_ui(ui, |ui| {
                        for channel in Channel::ALL {
                            ui.selectable_value(&mut settings.channel, channel, channel.label());
                        }
                    });
            });
        });
        ui.add_space(12.0);

        let current = updater::current_version();
        let status = updater.status();
        card(ui, |ui| {
            ui.label(strong(format!("Tasuki {current}")).color(TEXT));
            if let Some(reason) = unsupported {
                ui.label(hint(reason));
            }
            let (text, colour) = match &status {
                Status::Idle => (
                    match updater.last_check() {
                        Some(at) => format!("Last checked {}.", at.format("%-d %B %Y, %H:%M")),
                        None => "Not checked yet.".to_owned(),
                    },
                    DIM,
                ),
                Status::Checking => ("Checking for updates…".to_owned(), DIM),
                Status::UpToDate => ("Tasuki is up to date.".to_owned(), TEXT),
                Status::Available(update) => (
                    format!("Tasuki {} is available.", update.release.version),
                    TEXT,
                ),
                Status::Downloading {
                    version,
                    received,
                    total,
                } => {
                    let percent = if *total > 0 {
                        format!(" {}%", (*received as u64 * 100 / total).min(100))
                    } else {
                        String::new()
                    };
                    (format!("Downloading Tasuki {version}…{percent}"), DIM)
                }
                Status::Ready { version, now, .. } => (
                    if *now {
                        format!("Installing Tasuki {version} and restarting…")
                    } else {
                        format!(
                            "Tasuki {version} is ready. It is installed the next time you \
                             leave the bar and task panel alone for a minute."
                        )
                    },
                    TEXT,
                ),
                Status::Failed(error) => (error.clone(), ATTENTION),
            };
            ui.label(RichText::new(text).color(colour));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let busy = matches!(
                    status,
                    Status::Checking | Status::Downloading { .. } | Status::Ready { .. }
                );
                let can_check = crate::install::repository().is_some() && !busy;
                if ui
                    .add_enabled(can_check, egui::Button::new("Check now"))
                    .clicked()
                {
                    updater.check_now();
                }
                if let Status::Available(update) = &status {
                    if unsupported.is_none()
                        && button(ui, icons::updates(), "Download and install").clicked()
                    {
                        updater.install();
                    }
                    if !update.release.page.is_empty() && ui.link("Release page").clicked() {
                        crate::menu::shell_open(update.release.page.as_ref());
                    }
                }
            });
        });
        ui.add_space(12.0);

        card(ui, |ui| {
            ui.label(strong(format!("What's new in {current}")).color(TEXT));
            ui.add_space(6.0);
            if self.release_notes.is_empty() {
                ui.label(hint("There are no release notes for this version."));
            } else {
                markdown::show(ui, &self.release_notes);
            }
        });
    }

    fn startup_page(&mut self, ui: &mut egui::Ui) {
        let ours = self.autostart.command().map(str::to_owned);
        let entry = self.autostart_entry.clone();
        card(ui, |ui| match (&entry, &ours) {
            (Err(error), _) => {
                ui.label(RichText::new(error).color(ATTENTION));
            }
            (_, Err(error)) => {
                ui.label(RichText::new(*error).color(ATTENTION));
            }
            (Ok(entry), Ok(ours)) => {
                let mut enabled = entry.is_some();
                if toggle(ui, &mut enabled, strong("Start with Windows")).changed() {
                    if let Err(error) = self.autostart.set(enabled) {
                        self.save_error = Some(error);
                    }
                    self.autostart_entry = Autostart::registered();
                }
                ui.label(hint(
                    "This adds an entry for your account only. It can also be turned off in \
                     Task Manager, under Startup apps.",
                ));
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
                        ui.label(hint(format!("Runs {ours}")).small());
                    }
                }
                if ours.contains(r"\target\") {
                    ui.label(
                        hint("This is a development build; an installed copy would normally be used.")
                            .small(),
                    );
                }
            }
        });
    }

    fn extensions_page(&mut self, ui: &mut egui::Ui) {
        let owner = self.hwnd;
        let list = &mut self.draft.extensions;
        if self.extension_args.len() != list.len() {
            self.extension_args = list.iter().map(|e| join_args(&e.args)).collect();
        }
        let saved = self.saved.extensions.clone();
        let mut remove = None;
        for (index, (extension, args)) in list.iter_mut().zip(&mut self.extension_args).enumerate()
        {
            ui.push_id(("extension", index), |ui| {
                card(ui, |ui| {
                    let program = PathBuf::from(extension.program.trim());
                    let name = program
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "New extension".to_owned());
                    ui.horizontal(|ui| {
                        toggle(ui, &mut extension.enabled, strong(name));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, icons::remove(), "Remove this extension").clicked() {
                                remove = Some(index);
                            }
                        });
                    });
                    field(ui, "Program", |ui| {
                        let reserve = theme::room_for_icon_buttons(ui, 1);
                        flexible_text(ui, &mut extension.program, "path to the program", reserve);
                        if icon_button(ui, icons::folder(), "Choose the program").clicked() {
                            let start = program.parent().filter(|dir| dir.is_dir());
                            if let Some(file) = dialogs::pick(owner, Pick::Program, start) {
                                extension.program = file.display().to_string();
                            }
                        }
                    });
                    field(ui, "Arguments", |ui| {
                        if flexible_text(ui, args, "none", 0.0).changed() {
                            extension.args = split_args(args);
                        }
                    });
                    let status = if !extension.program.trim().is_empty() && !program.is_file() {
                        RichText::new("Program not found.").color(ATTENTION)
                    } else if saved.get(index) != Some(extension) {
                        hint("Starts when the change is saved.")
                    } else {
                        match self.extension_statuses.get(index) {
                            Some(status) if status.starts_with("Running") || status == "Off." => {
                                hint(status)
                            }
                            Some(status) => RichText::new(status).color(ATTENTION),
                            None => RichText::new(""),
                        }
                    };
                    ui.label(status);
                });
            });
            ui.add_space(12.0);
        }
        if let Some(index) = remove {
            list.remove(index);
            self.extension_args.remove(index);
        }
        if list.is_empty() {
            ui.label(hint("No extensions yet."));
            ui.add_space(6.0);
        }
        if button(ui, icons::add(), "Add extension").clicked() {
            list.push(ExtensionConfig::default());
            self.extension_args.push(String::new());
        }
    }

    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        let config = &mut self.draft;
        card(ui, |ui| {
            ui.label(strong("Bar"));
            field(ui, "Height", |ui| {
                ui.add(
                    Slider::new(
                        &mut config.appearance.height,
                        Appearance::MIN_HEIGHT..=Appearance::MAX_HEIGHT,
                    )
                    .suffix(" px"),
                );
            });
            field(ui, "Glass", |ui| {
                toggle(
                    ui,
                    &mut config.appearance.blur,
                    "Blur what is behind the bar",
                );
            });
            field(ui, "Tint colour", |ui| {
                let tint = config.appearance.tint;
                let mut rgb = [tint.r, tint.g, tint.b];
                if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                    config.appearance.tint = Colour::rgb(rgb[0], rgb[1], rgb[2]);
                }
            });
            field(ui, "Tint strength", |ui| {
                ui.add(
                    Slider::new(&mut config.appearance.opacity, 0.0..=1.0)
                        .custom_formatter(|value, _| format!("{:.0} %", value * 100.0))
                        .custom_parser(|text| {
                            let text = text.trim().trim_end_matches('%').trim();
                            text.parse::<f64>().ok().map(|percent| percent / 100.0)
                        }),
                );
            });
            field(ui, "Clock", |ui| {
                ui.selectable_value(&mut config.clock, ClockStyle::TwelveHour, "12-hour");
                ui.selectable_value(&mut config.clock, ClockStyle::TwentyFourHour, "24-hour");
            });
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(strong("Task panel"));
            field(ui, "Width", |ui| {
                ui.add(
                    Slider::new(
                        &mut config.task_panel.width,
                        TaskPanelSettings::MIN_WIDTH..=TaskPanelSettings::MAX_WIDTH,
                    )
                    .suffix(" px"),
                );
            });
            field(ui, "Ticked tasks", |ui| {
                toggle(ui, &mut config.task_panel.hide_done, "Hide them");
            });
        });
    }
}

/// One page in the sidebar: icon and name, highlighted when selected and
/// yellow when the page has problems.
fn nav_item(ui: &mut egui::Ui, page: Page, selected: bool, attention: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let fill = if selected {
        ACCENT.gamma_multiply(0.16)
    } else if response.hovered() {
        Color32::from_white_alpha(8)
    } else {
        Color32::TRANSPARENT
    };
    let colour = if attention {
        ATTENTION
    } else if selected {
        ACCENT
    } else {
        TEXT
    };
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 20.0, rect.center().y),
            vec2(18.0, 18.0),
        );
        egui::Image::new(page.icon())
            .tint(colour)
            .paint_at(ui, icon_rect);
        ui.painter().text(
            egui::pos2(rect.left() + 40.0, rect.center().y),
            Align2::LEFT_CENTER,
            page.title(),
            FontId::proportional(14.0),
            colour,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn sessions_page(ui: &mut egui::Ui, sessions: &mut Vec<Session>) {
    enum Action {
        Remove(usize),
        Up(usize),
    }
    let mut action = None;
    if !sessions.is_empty() {
        card(ui, |ui| {
            let gap = ui.spacing().item_spacing.x;
            let name_width = (ui.available_width()
                - 2.0 * (TIME_WIDTH + gap)
                - theme::room_for_icon_buttons(ui, 2))
            .clamp(140.0, 360.0);
            ui.horizontal(|ui| {
                for (text, width, align) in [
                    ("Name", name_width, Align::Min),
                    ("Starts", TIME_WIDTH, Align::Center),
                    ("Ends", TIME_WIDTH, Align::Center),
                ] {
                    theme::fixed_label(ui, width, hint(text).small(), align);
                }
            });
            for (index, session) in sessions.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    text_box(ui, &mut session.name, name_width, "name");
                    time_edit(ui, ("session-start", index), &mut session.start);
                    time_edit(ui, ("session-end", index), &mut session.end);
                    ui.add_enabled_ui(index > 0, |ui| {
                        if icon_button(ui, icons::up(), "Move up").clicked() {
                            action = Some(Action::Up(index));
                        }
                    });
                    if icon_button(ui, icons::remove(), "Remove this session").clicked() {
                        action = Some(Action::Remove(index));
                    }
                });
            }
        });
        ui.add_space(12.0);
    }
    match action {
        Some(Action::Remove(index)) => {
            sessions.remove(index);
        }
        Some(Action::Up(index)) => sessions.swap(index - 1, index),
        None => {}
    }
    if button(ui, icons::add(), "Add session").clicked() {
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

/// Fills in the notes settings from the vault's Obsidian settings, and
/// returns what happened, for the page to show.
fn import_from_obsidian(notes: &mut tasuki_core::notes::NotesSettings, root: &Path) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
    let report = obsidian_import::import(
        notes,
        read(DAILY_NOTES_FILE).as_deref(),
        read(PERIODIC_NOTES_FILE).as_deref(),
    );
    if report.found_anything {
        return report.messages;
    }
    let mut messages =
        vec!["No Obsidian note settings were found in this folder's .obsidian folder.".to_owned()];
    messages.extend(
        report
            .messages
            .into_iter()
            .filter(|m| !m.contains("left as it was")),
    );
    messages
}

/// Where today's (this week's...) note is, and whether it exists yet.
fn note_preview(
    notes: &tasuki_core::notes::NotesSettings,
    period: Period,
    today: NaiveDate,
    root: Option<&Path>,
) -> RichText {
    match notes.note_path(period, today) {
        Ok(Some(path)) => {
            let shown = root
                .and_then(|root| dialogs::relative_to(root, &path))
                .unwrap_or_else(|| path.display().to_string());
            let missing = if path.exists() {
                ""
            } else {
                " (not created yet)"
            };
            hint(format!("{}: {shown}{missing}", current_name(period))).small()
        }
        Ok(None) => hint(if root.is_none() {
            "Choose the notes folder first."
        } else {
            "Off."
        })
        .small(),
        Err(error) => RichText::new(error.to_string()).color(ATTENTION),
    }
}

/// Stores `chosen` relative to the notes folder, as the settings expect.
fn set_relative(root: &Path, chosen: &Path, setting: &mut String) {
    match dialogs::relative_to(root, chosen) {
        Some(relative) => *setting = relative,
        None => tracing::info!("{} is outside the notes folder", chosen.display()),
    }
}

/// A sound file: its name in a box (the full path in the tooltip), with
/// buttons to choose, play and clear it.
fn sound_file(
    ui: &mut egui::Ui,
    owner: Option<windows::Win32::Foundation::HWND>,
    id: impl egui::AsIdSalt,
    path: &mut String,
) {
    ui.push_id(id, |ui| {
        let file = PathBuf::from(path.trim());
        let set = !path.trim().is_empty();
        let button = ui.spacing().interact_size.y;
        let width = (ui.available_width() - theme::room_for_icon_buttons(ui, 3)).max(100.0);
        let (text, colour) = if !set {
            ("No sound".to_owned(), DIM)
        } else if file.is_file() {
            (file_name(&file), TEXT)
        } else {
            (format!("{} (not found)", file_name(&file)), ATTENTION)
        };
        let response = egui::Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(1.0, CONTROL_BORDER))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 0))
            .show(ui, |ui| {
                // Less the frame's margin and border.
                ui.set_width(width - 18.0);
                ui.set_height(button - 2.0);
                ui.add(
                    egui::Label::new(RichText::new(text).color(colour))
                        .truncate()
                        .selectable(false),
                );
            })
            .response;
        if set {
            response.on_hover_text(path.trim());
        }
        if icon_button(ui, icons::folder(), "Choose a sound").clicked() {
            let start = file.parent().filter(|dir| dir.is_dir());
            if let Some(chosen) = dialogs::pick(owner, Pick::Sound, start) {
                *path = chosen.display().to_string();
            }
        }
        ui.add_enabled_ui(set && file.is_file(), |ui| {
            if icon_button(ui, icons::play(), "Play").clicked() {
                sound::play(file.clone());
            }
        });
        ui.add_enabled_ui(set, |ui| {
            if icon_button(ui, icons::remove(), "No sound").clicked() {
                path.clear();
            }
        });
    });
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The height of one-line text boxes, to line up with buttons.
fn box_height(ui: &egui::Ui) -> f32 {
    ui.spacing()
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Body) + 8.0)
}

/// A one-line text box of a fixed width. (`desired_width` is not enough in
/// a grid: the cell is only as wide as the column was last frame, so boxes
/// start narrow and stay narrow.)
fn text_box(ui: &mut egui::Ui, text: &mut String, width: f32, hint: &str) -> egui::Response {
    let height = box_height(ui);
    ui.add_sized(
        [width, height],
        TextEdit::singleline(text)
            .hint_text(hint)
            .margin(Margin::symmetric(8, 4))
            .align(Align2::LEFT_CENTER),
    )
}

/// A one-line text box filling the row, less `reserve` for what follows it.
fn flexible_text(ui: &mut egui::Ui, text: &mut String, hint: &str, reserve: f32) -> egui::Response {
    let width = (ui.available_width() - reserve).max(120.0);
    text_box(ui, text, width, hint)
}

/// "From [time] to [time]" for a time window.
fn window_times(ui: &mut egui::Ui, id: &str, window: &mut TimeWindow) {
    field(ui, "From", |ui| {
        time_edit(ui, (id, 0), &mut window.start);
        ui.label("to");
        time_edit(ui, (id, 1), &mut window.end);
    });
}

/// A time as one `HH:MM` box. Typing a full time applies it straight away;
/// anything else is tidied up (or put back) when the box loses focus.
fn time_edit(ui: &mut egui::Ui, id: impl egui::AsIdSalt, time: &mut NaiveTime) {
    let id = ui.make_persistent_id(id);
    let shown = || format!("{:02}:{:02}", time.hour(), time.minute());
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_else(shown);
    let height = box_height(ui);
    let valid = parse_time(&text).is_some();
    let mut edit = TextEdit::singleline(&mut text)
        .id(id)
        .char_limit(5)
        .align(Align2::CENTER_CENTER)
        .margin(Margin::symmetric(4, 4));
    if !valid {
        edit = edit.text_color(ATTENTION);
    }
    let response = ui
        .add_sized([TIME_WIDTH, height], edit)
        .on_hover_text("24-hour time, such as 09:30");
    if response.changed()
        && text.len() >= 4
        && let Some(new) = parse_time(&text)
    {
        *time = new;
    }
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        if response.lost_focus()
            && let Some(new) = parse_time(&text)
        {
            *time = new;
        }
        ui.data_mut(|data| data.remove::<String>(id));
    }
}

/// Reads `9`, `09`, `930`, `0930`, `9:30` or `09:30` as a time of day.
fn parse_time(text: &str) -> Option<NaiveTime> {
    let text = text.trim();
    let (hours, minutes) = match text.split_once(':') {
        Some((hours, minutes)) => (hours, minutes),
        None if text.len() <= 2 => (text, "0"),
        None if text.len() <= 4 => text.split_at(text.len() - 2),
        None => return None,
    };
    let all_digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    if !all_digits(hours) || !all_digits(minutes) || minutes.len() > 2 {
        return None;
    }
    NaiveTime::from_hms_opt(hours.parse().ok()?, minutes.parse().ok()?, 0)
}

fn rgb(colour: Color32) -> [u8; 3] {
    [colour.r(), colour.g(), colour.b()]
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
        Period::Quarter => "Quarterly",
        Period::Year => "Yearly",
    }
}

fn current_name(period: Period) -> &'static str {
    match period {
        Period::Day => "Today's note",
        Period::Week => "This week's note",
        Period::Month => "This month's note",
        Period::Quarter => "This quarter's note",
        Period::Year => "This year's note",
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

    #[test]
    fn times_can_be_typed_loosely() {
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        assert_eq!(parse_time("09:30"), t(9, 30));
        assert_eq!(parse_time("9:30"), t(9, 30));
        assert_eq!(parse_time("930"), t(9, 30));
        assert_eq!(parse_time("2300"), t(23, 0));
        assert_eq!(parse_time("7"), t(7, 0));
        assert_eq!(parse_time(" 18 "), t(18, 0));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("9:5x"), None);
        assert_eq!(parse_time("9:"), None);
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("12345"), None);
    }
}
