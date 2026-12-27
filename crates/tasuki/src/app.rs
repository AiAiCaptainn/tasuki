//! The bar window (plan.md sections 5 and 6).

use crate::autostart::Autostart;
use crate::carry_forward::CarryForward;
use crate::extension_host::ExtensionHost;
use crate::history_file::HistoryFile;
use crate::notes_watch::{NotesWatch, Snapshot};
use crate::panel::TaskPanel;
use crate::panel_file::PanelFile;
use crate::settings_window::SettingsWindow;
use crate::tooltip::Tooltip;
use crate::updater::{self, Updater};
use crate::{appbar, backdrop, bar, menu, note_open, settings_file::SettingsFile, task_write};
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tasuki_core::chores::ChoreHistory;
use tasuki_core::config::{Config, ConfigIssue};
use tasuki_core::notes::{NOTE_MENU, Period};
use tasuki_core::sounds::{self, SessionSlot};
use windows::Win32::Foundation::HWND;

const MENU_SETTINGS: u32 = 1;
const MENU_RELOAD: u32 = 2;
const MENU_QUIT: u32 = 3;
/// Open-notes menu ids: this base plus the entry's index in `NOTE_MENU`.
const MENU_NOTES: u32 = 100;
const MENU_CHORE_DONE: u32 = 200;
const MENU_CHORE_UNDO: u32 = 201;
/// An automatic update waits until the pointer has been away from the bar
/// and the task panel this long (and the settings are closed).
const IDLE_BEFORE_UPDATE: Duration = Duration::from_secs(60);

pub struct TasukiApp {
    config: Config,
    issues: Vec<ConfigIssue>,
    settings: SettingsFile,
    hwnd: Option<HWND>,
    appbar_tried: bool,
    /// Whether the acrylic blur is on (then the tint comes from Windows,
    /// not from our background).
    blurred: bool,
    /// The blur still has to be applied again once the window shows (see
    /// [`backdrop::is_visible`]).
    blur_after_show: bool,
    last_position_check: Instant,
    /// What egui last reported about the window, for diagnostics.
    last_viewport: String,
    notes: NotesWatch,
    history: ChoreHistory,
    history_file: HistoryFile,
    carry_forward: CarryForward,
    panel: TaskPanel,
    panel_file: PanelFile,
    tooltip: Tooltip,
    settings_window: SettingsWindow,
    /// The session the day was in last frame (`None` before the first).
    last_slot: Option<SessionSlot>,
    extensions: ExtensionHost,
    updater: Updater,
    /// When the pointer was last over the bar.
    last_pointer: Instant,
}

impl TasukiApp {
    pub fn new(
        ctx: &egui::Context,
        data_dir: &Path,
        custom_data_dir: bool,
        settings: SettingsFile,
        config: Config,
        issues: Vec<ConfigIssue>,
    ) -> Self {
        let (history_file, history) = HistoryFile::open(data_dir);
        let (panel_file, panel_state) = PanelFile::open(data_dir);
        let notes = NotesWatch::start(
            ctx.clone(),
            config.notes.clone(),
            config.chores.clone(),
            history.clone(),
        );
        Self {
            notes,
            history,
            history_file,
            carry_forward: CarryForward::open(data_dir),
            panel: TaskPanel::new(panel_state),
            panel_file,
            tooltip: Tooltip::default(),
            settings_window: SettingsWindow::new(
                &config,
                Autostart::new(custom_data_dir.then_some(data_dir)),
            ),
            last_slot: None,
            extensions: ExtensionHost::new(ctx.clone(), &config.extensions),
            updater: Updater::start(ctx.clone(), data_dir, config.updates),
            last_pointer: Instant::now(),
            config,
            issues,
            settings,
            hwnd: None,
            appbar_tried: false,
            blurred: false,
            blur_after_show: true,
            last_position_check: Instant::now(),
            last_viewport: String::new(),
        }
    }

    fn apply(&mut self, config: Config, issues: Vec<ConfigIssue>) {
        if config.appearance.height != self.config.appearance.height {
            appbar::set_thickness(appbar::Dock::Top, config.appearance.height);
        }
        let old = self.config.appearance;
        let new = config.appearance;
        if (new.blur, new.opacity, new.tint) != (old.blur, old.opacity, old.tint)
            && let Some(hwnd) = self.hwnd
        {
            self.blurred = backdrop::set_blur(hwnd, &new);
            self.panel.set_appearance(&new);
        }
        if (config.notes != self.config.notes) || (config.chores != self.config.chores) {
            self.notes
                .set_settings(config.notes.clone(), config.chores.clone());
        }
        self.settings_window.settings_reloaded(&config);
        if config.extensions != self.config.extensions {
            self.extensions.set_config(&config.extensions);
        }
        if config.updates != self.config.updates {
            self.updater.set_settings(config.updates);
        }
        if config.task_panel.width != self.config.task_panel.width {
            self.panel.set_width(config.task_panel.width);
        }
        self.config = config;
        self.issues = issues;
    }

    /// Shows notes Tasuki just wrote without waiting for them to be read
    /// again.
    fn show_written(&self, change: &task_write::Change) {
        for note in &change.notes {
            self.notes.note_written(&note.path, note.after.clone());
        }
    }

    /// Creates the current period note a task is about to be added or moved
    /// to, if it does not exist yet, from its template. Returns its path if
    /// it was created.
    fn create_target_note(
        &self,
        snapshot: &Snapshot,
        edit: &task_write::TaskEdit,
        today: chrono::NaiveDate,
    ) -> Result<Option<PathBuf>, task_write::Failure> {
        let path = match edit {
            task_write::TaskEdit::Add { path, .. } => path,
            task_write::TaskEdit::Move { to, .. } => to,
            task_write::TaskEdit::Toggle { .. } | task_write::TaskEdit::Delete { .. } => {
                return Ok(None);
            }
        };
        if path.exists() {
            return Ok(None);
        }
        let Some(period) = snapshot
            .notes
            .iter()
            .find(|(_, (note, _))| note == path)
            .map(|(period, _)| *period)
        else {
            // Not a current note (the day changed meanwhile, say): writing
            // to it fails with a message as usual.
            return Ok(None);
        };
        note_open::create_note(&self.config.notes, period, today, path)
            .map(|()| Some(path.clone()))
            .map_err(|error| {
                task_write::Failure::new(
                    "Could not create the note.",
                    format!("could not create {}: {error}", path.display()),
                )
            })
    }

    /// Switches to a downloaded update: at once if the user asked for it,
    /// otherwise when nobody is using the bar (plan.md 6.14).
    fn switch_to_update(&mut self, ctx: &egui::Context) {
        let Some((exe, now)) = self.updater.ready() else {
            return;
        };
        // The panel may be open: it is again after the restart.
        let idle = !self.panel.in_use(IDLE_BEFORE_UPDATE)
            && !self.settings_window.is_open()
            && self.last_pointer.elapsed() >= IDLE_BEFORE_UPDATE;
        if !now && !idle {
            // Look again when the pointer has been away long enough.
            ctx.request_repaint_after(Duration::from_secs(5));
            return;
        }
        match updater::switch_to(&exe) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => self.updater.switch_failed(error),
        }
    }

    /// Plays a sound when the session changes (never on start-up).
    fn play_session_sound(&mut self, time: chrono::NaiveTime) {
        let slot = sounds::slot(&self.config.sessions, time);
        if let Some(before) = self.last_slot.replace(slot)
            && let Some(path) =
                sounds::sound_for_change(&self.config.sounds, &self.config.sessions, before, slot)
        {
            crate::sound::play(path);
        }
    }

    fn show_note_menu(&self, today: chrono::NaiveDate) {
        let Some(hwnd) = self.hwnd else { return };
        let mut items = Vec::new();
        for (group_index, group) in NOTE_MENU.iter().enumerate() {
            let entries: Vec<_> = group
                .iter()
                .enumerate()
                .filter(|(_, entry)| self.config.notes.period(entry.period).enabled)
                .collect();
            if entries.is_empty() {
                continue;
            }
            if !items.is_empty() {
                items.push(menu::Item::Separator);
            }
            for (index, entry) in entries {
                items.push(menu::Item::Command {
                    id: MENU_NOTES + (group_index * group.len() + index) as u32,
                    label: entry.label,
                });
            }
        }
        let chosen = menu::show(hwnd, &items)
            .and_then(|id| id.checked_sub(MENU_NOTES))
            .and_then(|index| NOTE_MENU.as_flattened().get(index as usize));
        if let Some(entry) = chosen {
            note_open::open(&self.config.notes, entry.period, entry.offset, today);
        }
    }

    /// "Done today" (or undoing it) for the chore at `index`.
    fn show_chore_menu(&mut self, snapshot: &Snapshot, index: usize, today: chrono::NaiveDate) {
        let (Some(hwnd), Some((name, _))) = (self.hwnd, snapshot.chores.get(index)) else {
            return;
        };
        let marked = self.history.is_marked(name, today);
        let item = if marked {
            menu::Item::Command {
                id: MENU_CHORE_UNDO,
                label: "Not done today after all",
            }
        } else {
            menu::Item::Command {
                id: MENU_CHORE_DONE,
                label: "Done today",
            }
        };
        match menu::show(hwnd, &[item]) {
            Some(MENU_CHORE_DONE) => self.history.mark_done(name, today),
            Some(MENU_CHORE_UNDO) => self.history.unmark(name, today),
            _ => return,
        }
        self.history_file.save(&self.history);
        self.notes.set_history(self.history.clone());
    }

    fn show_menu(&mut self, ctx: &egui::Context) {
        let Some(hwnd) = self.hwnd else { return };
        let items = [
            menu::Item::Command {
                id: MENU_SETTINGS,
                label: "Settings",
            },
            menu::Item::Command {
                id: MENU_RELOAD,
                label: "Reload settings",
            },
            menu::Item::Separator,
            menu::Item::Command {
                id: MENU_QUIT,
                label: "Quit Tasuki",
            },
        ];
        match menu::show(hwnd, &items) {
            Some(MENU_SETTINGS) => self.settings_window.open(&self.config),
            Some(MENU_RELOAD) => {
                let (config, issues) = self.settings.reload_now();
                self.apply(config, issues);
            }
            Some(MENU_QUIT) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }
}

fn window_handle(frame: &eframe::Frame) -> Option<HWND> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

impl eframe::App for TasukiApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.appbar_tried {
            self.appbar_tried = true;
            self.hwnd = window_handle(frame);
            match self.hwnd {
                Some(hwnd) => {
                    if let Err(error) =
                        appbar::register(appbar::Dock::Top, hwnd, self.config.appearance.height)
                    {
                        tracing::error!("could not dock the bar: {error}");
                    }
                    backdrop::hide_frame(hwnd);
                    self.blurred = backdrop::set_blur(hwnd, &self.config.appearance);
                }
                None => tracing::error!("could not get the bar's window handle"),
            }
        }
        if appbar::take_backdrop_refresh(appbar::Dock::Top) {
            self.blur_after_show = true;
        }
        if self.blur_after_show
            && let Some(hwnd) = self.hwnd
            && backdrop::is_visible(hwnd)
        {
            self.blur_after_show = false;
            self.blurred = backdrop::set_blur(hwnd, &self.config.appearance);
        }
        if self.last_position_check.elapsed() >= Duration::from_secs(1) {
            self.last_position_check = Instant::now();
            appbar::check_position(appbar::Dock::Top);
            self.panel.check_position();
        }
        let viewport = ctx.input(|input| {
            let info = input.viewport();
            format!(
                "outer {:?}, inner {:?}, scale {:?}, monitor {:?}",
                info.outer_rect, info.inner_rect, info.native_pixels_per_point, info.monitor_size
            )
        });
        if viewport != self.last_viewport {
            tracing::debug!("window as egui sees it: {viewport}");
            self.last_viewport = viewport;
        }
        self.extensions.update();
        if ctx.input(|input| input.pointer.has_pointer()) {
            self.last_pointer = Instant::now();
        }
        self.switch_to_update(ctx);
        if let Some((config, issues)) = self.settings.reload_if_changed() {
            self.apply(config, issues);
        }
        // The clock shows minutes; once a second keeps it on time cheaply.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = chrono::Local::now().naive_local();
        self.play_session_sound(now.time());
        let snapshot = self.notes.snapshot();
        let extension_items = self.extensions.items();
        let actions = bar::show(
            ui,
            &self.config,
            &self.issues,
            &snapshot,
            &extension_items,
            self.panel.is_open(),
            now,
        );
        // Before any menu opens, so a click takes the tooltip away first.
        if let Some(hwnd) = self.hwnd {
            self.tooltip.update(ui.ctx(), hwnd, actions.tooltip.clone());
        }
        let today = now.date();
        if actions.open_today_note {
            note_open::open(&self.config.notes, Period::Day, 0, today);
        }
        if actions.note_menu_requested {
            self.show_note_menu(today);
        }
        if let Some(index) = actions.chore_clicked {
            self.show_chore_menu(&snapshot, index, today);
        }
        if let Some((extension, item, button)) = actions.extension_clicked {
            self.extensions.click(extension, &item, button);
        }

        if self.carry_forward.update(&self.config.notes, today) {
            self.notes.refresh_now();
        }

        let panel = self.panel.show(ui.ctx(), &self.config, &snapshot);
        if let Some(edit) = panel.edit {
            let result = self
                .create_target_note(&snapshot, &edit, today)
                .and_then(|created| {
                    let mut change = task_write::apply(&edit)?;
                    if let Some(path) = created {
                        change.created(&path);
                    }
                    Ok(change)
                });
            match result {
                Ok(change) => {
                    self.show_written(&change);
                    self.panel.edited(&edit, change);
                }
                Err(failure) => {
                    tracing::warn!("could not change a task: {failure}");
                    self.panel.refused(&failure);
                }
            }
            // After a refused change too: the note changed, so show it as it is.
            self.notes.refresh_now();
        }
        if let Some(change) = panel.undo {
            match task_write::undo(&change) {
                Ok(undone) => {
                    self.show_written(&undone);
                    self.panel.undone();
                }
                Err(failure) => {
                    tracing::warn!("could not undo a task change: {failure}");
                    self.panel.refused(&failure);
                }
            }
            self.notes.refresh_now();
        }
        if let Some(period) = panel.open_note {
            note_open::open(&self.config.notes, period, 0, today);
        }
        if panel.close {
            self.panel.close();
        }

        let statuses = self.extensions.statuses();
        if let Some(config) = self
            .settings_window
            .show(ui.ctx(), today, &statuses, &self.updater)
        {
            let result = self.settings.save(&config);
            let saved = result.is_ok();
            self.settings_window.save_result(result);
            if saved {
                self.apply(config, Vec::new());
            }
        }
        if actions.task_panel_clicked {
            self.panel.toggle();
        }
        if let Some(state) = self.panel.state_to_save() {
            self.panel_file.save(state);
        }
        if actions.menu_requested {
            self.show_menu(ui.ctx());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.blurred {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            // Windows blends the window with premultiplied alpha.
            let appearance = self.config.appearance;
            let alpha = appearance.opacity;
            let channel = |value: u8| f32::from(value) / 255.0 * alpha;
            let tint = appearance.tint;
            [channel(tint.r), channel(tint.g), channel(tint.b), alpha]
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        appbar::remove_all();
        self.extensions.stop_all();
    }
}
