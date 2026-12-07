//! The bar window (plan.md sections 5 and 6).

use crate::{appbar, backdrop, bar, menu, settings_file::SettingsFile};
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};
use tasuki_core::config::{Config, ConfigIssue};
use windows::Win32::Foundation::HWND;

const MENU_OPEN_SETTINGS: u32 = 1;
const MENU_RELOAD: u32 = 2;
const MENU_QUIT: u32 = 3;

pub struct TasukiApp {
    config: Config,
    issues: Vec<ConfigIssue>,
    settings: SettingsFile,
    hwnd: Option<HWND>,
    appbar_tried: bool,
    /// Whether the acrylic blur is on (then the tint comes from Windows,
    /// not from our background).
    blurred: bool,
    last_position_check: Instant,
    /// What egui last reported about the window, for diagnostics.
    last_viewport: String,
}

impl TasukiApp {
    pub fn new(settings: SettingsFile, config: Config, issues: Vec<ConfigIssue>) -> Self {
        Self {
            config,
            issues,
            settings,
            hwnd: None,
            appbar_tried: false,
            blurred: false,
            last_position_check: Instant::now(),
            last_viewport: String::new(),
        }
    }

    fn apply(&mut self, config: Config, issues: Vec<ConfigIssue>) {
        if config.appearance.height != self.config.appearance.height {
            appbar::set_height(config.appearance.height);
        }
        let old = self.config.appearance;
        let new = config.appearance;
        if (new.blur, new.opacity, new.tint) != (old.blur, old.opacity, old.tint)
            && let Some(hwnd) = self.hwnd
        {
            self.blurred = backdrop::set_blur(hwnd, &new);
        }
        self.config = config;
        self.issues = issues;
    }

    fn show_menu(&mut self, ctx: &egui::Context) {
        let Some(hwnd) = self.hwnd else { return };
        let items = [
            menu::Item::Command {
                id: MENU_OPEN_SETTINGS,
                label: "Open settings file",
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
            // Until the settings window exists (phase 6), open the file in
            // the user's editor; changes are picked up when it is saved.
            Some(MENU_OPEN_SETTINGS) => menu::open_file(self.settings.path()),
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
                    if let Err(error) = appbar::register(hwnd, self.config.appearance.height) {
                        tracing::error!("could not dock the bar: {error}");
                    }
                    backdrop::hide_frame(hwnd);
                    self.blurred = backdrop::set_blur(hwnd, &self.config.appearance);
                }
                None => tracing::error!("could not get the bar's window handle"),
            }
        }
        if self.last_position_check.elapsed() >= Duration::from_secs(1) {
            self.last_position_check = Instant::now();
            appbar::check_position();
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
        if let Some((config, issues)) = self.settings.reload_if_changed() {
            self.apply(config, issues);
        }
        // The clock shows minutes; once a second keeps it on time cheaply.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = chrono::Local::now().naive_local();
        let actions = bar::show(ui, &self.config, &self.issues, now);
        if actions.task_panel_clicked {
            tracing::info!("task panel button clicked (the panel arrives in phase 5)");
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
        appbar::remove();
    }
}
