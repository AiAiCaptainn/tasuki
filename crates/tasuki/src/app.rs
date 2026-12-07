//! The bar window (plan.md sections 5 and 6). Phase 2 shows only the clock;
//! the full layout comes in phase 3.

use crate::{appbar, menu, settings_file::SettingsFile};
use eframe::egui::{self, Align, Color32, Layout, Sense};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};
use tasuki_core::clock::format_date_time;
use tasuki_core::config::{Config, ConfigIssue};
use windows::Win32::Foundation::HWND;

const MENU_RELOAD: u32 = 1;
const MENU_QUIT: u32 = 2;

pub struct TasukiApp {
    config: Config,
    issues: Vec<ConfigIssue>,
    settings: SettingsFile,
    hwnd: Option<HWND>,
    appbar_tried: bool,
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
            last_position_check: Instant::now(),
            last_viewport: String::new(),
        }
    }

    fn apply(&mut self, config: Config, issues: Vec<ConfigIssue>) {
        if config.appearance.height != self.config.appearance.height {
            appbar::set_height(config.appearance.height);
        }
        self.config = config;
        self.issues = issues;
    }

    fn show_menu(&mut self, ctx: &egui::Context) {
        let Some(hwnd) = self.hwnd else { return };
        let items = [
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
                }
                None => tracing::error!("could not get the bar's window handle"),
            }
        }
        if self.last_position_check.elapsed() >= Duration::from_secs(2) {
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
        ui.visuals_mut().override_text_color = Some(Color32::from_gray(230));
        let background = ui.interact(
            ui.max_rect(),
            egui::Id::unique("tasuki-bar"),
            Sense::click(),
        );

        let now = chrono::Local::now().naive_local();
        let clock = format_date_time(now, self.config.clock);
        ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            ui.label("Tasuki");
            if !self.issues.is_empty() {
                let tooltip = self
                    .issues
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.colored_label(Color32::from_rgb(255, 170, 90), "Settings problem")
                    .on_hover_text(tooltip);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                ui.label(clock);
            });
        });

        if background.secondary_clicked() {
            self.show_menu(ui.ctx());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, self.config.appearance.opacity]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        appbar::remove();
    }
}
