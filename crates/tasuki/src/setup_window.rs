//! The install window (plan.md 6.14): what `tasuki-<version>-setup.exe`
//! shows instead of the bar. A plain window in the settings theme with the
//! install folder, two options and an Install button.

use crate::install::{self, Options};
use crate::theme::{self, ATTENTION, DIM, TEXT, hint, strong, toggle};
use eframe::egui::{self, Margin, RichText, ScrollArea};
use std::process::ExitCode;
use tasuki_core::version::Version;

/// Shows the window; returns when it closes.
pub fn run(fonts: egui::FontDefinitions) -> ExitCode {
    let mut builder = egui::ViewportBuilder::default()
        .with_title("Install Tasuki")
        .with_inner_size([560.0, 480.0])
        .with_resizable(false)
        .with_minimize_button(false)
        .with_maximize_button(false);
    if let Some(icon) = theme::app_icon() {
        builder = builder.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport: builder,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Tasuki setup",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx.set_visuals(theme::visuals());
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(Setup::new()))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("the install window failed: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Setup {
    options: Options,
    dir: Result<std::path::PathBuf, String>,
    /// What is installed now, if anything.
    installed: Option<String>,
    /// Tasuki bars running now, closed when installing.
    running: Vec<std::path::PathBuf>,
    error: Option<String>,
}

impl Setup {
    fn new() -> Self {
        Self {
            options: Options {
                start_with_windows: true,
                launch: true,
                close_other_copies: true,
            },
            dir: install::install_dir(),
            installed: install::installed_version(),
            running: install::running_copies(),
            error: None,
        }
    }

    fn action(&self) -> &'static str {
        let ours = Version::parse(env!("CARGO_PKG_VERSION"));
        match self.installed.as_deref().and_then(Version::parse) {
            None => "Install",
            Some(installed) if Some(&installed) < ours.as_ref() => "Update",
            Some(installed) if Some(&installed) == ours.as_ref() => "Reinstall",
            Some(_) => "Install this older version",
        }
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::settings_style(ui.style_mut());
        // The buttons sit in their own strip at the bottom, so a long list of
        // running copies or an error can never push them out of the window;
        // the text above scrolls instead.
        egui::Panel::bottom("setup-actions")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BACKGROUND)
                    .inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: 10,
                        bottom: 22,
                    }),
            )
            .show(ui, |ui| self.actions(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 28,
                            right: 28,
                            top: 28,
                            bottom: 8,
                        })
                        .show(ui, |ui| self.details(ui));
                });
            });
    }
}

impl Setup {
    fn details(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(format!("Tasuki {}", env!("CARGO_PKG_VERSION")))
                .heading()
                .color(TEXT),
        );
        ui.label(hint("A desktop bar that keeps your day in view."));
        ui.add_space(16.0);
        match &self.dir {
            Ok(dir) => {
                ui.label(RichText::new("Installs for your account only, in").color(TEXT));
                ui.label(hint(dir.display().to_string()));
            }
            Err(error) => {
                ui.label(RichText::new(error).color(ATTENTION));
            }
        }
        if let Some(installed) = &self.installed {
            ui.label(hint(format!("Tasuki {installed} is installed now.")));
        }
        ui.label(hint(
            "No administrator rights are needed. Your settings are kept.",
        ));
        for copy in &self.running {
            ui.label(
                RichText::new(format!(
                    "Tasuki is running from {}. It will be closed.",
                    copy.display()
                ))
                .color(ATTENTION),
            );
        }
        ui.add_space(14.0);
        toggle(
            ui,
            &mut self.options.start_with_windows,
            "Start Tasuki when I sign in",
        );
        toggle(ui, &mut self.options.launch, "Start Tasuki now");
    }

    fn actions(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(ATTENTION));
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            let install =
                ui.add_enabled(self.dir.is_ok(), egui::Button::new(strong(self.action())));
            if install.clicked() {
                match install::install(self.options) {
                    Ok(_) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(error) => {
                        tracing::error!("install failed: {error}");
                        self.error = Some(error);
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("Uninstall it any time from Settings > Apps.")
                .color(DIM)
                .small(),
        );
    }
}
