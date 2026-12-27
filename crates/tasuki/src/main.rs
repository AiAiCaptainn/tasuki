//! Tasuki: a Windows AppBar that keeps the day in view (plan.md).

// Release builds have no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod appbar;
mod autostart;
mod backdrop;
mod bar;
mod carry_forward;
mod dialogs;
mod extension_host;
mod fonts;
mod history_file;
mod http;
mod install;
mod markdown;
mod menu;
mod note_open;
mod notes_watch;
mod panel;
mod panel_file;
mod settings_file;
mod settings_window;
mod setup_window;
mod signature;
mod sound;
mod startup;
mod task_write;
mod theme;
mod tooltip;
mod updater;

use eframe::egui;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match startup::parse_args(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n\n{}", startup::USAGE);
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{}", startup::USAGE);
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("Tasuki {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let setup = args.install || std::env::current_exe().is_ok_and(|exe| startup::named_setup(&exe));
    let custom_data_dir = args.data_dir.is_some();
    let data_dir = match startup::data_dir(args.data_dir) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = startup::init_logging(&data_dir) {
        eprintln!("{error}");
    }
    tracing::info!(
        "Tasuki {} starting with data folder {}",
        env!("CARGO_PKG_VERSION"),
        data_dir.display()
    );

    // Whatever happens, give the reserved screen space back, and log the
    // panic: release builds have no console, so it would otherwise vanish.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        appbar::remove_all();
        tracing::error!("panic: {info}");
        default_hook(info);
    }));

    // Installing and uninstalling (plan.md 6.14) show no bar.
    if args.uninstall {
        return match install::uninstall(args.quiet) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!("uninstall failed: {error}");
                if !args.quiet {
                    install::tell(&format!("Tasuki could not be uninstalled: {error}"));
                }
                ExitCode::FAILURE
            }
        };
    }
    if setup && args.quiet {
        let options = install::Options {
            start_with_windows: autostart::Autostart::registered().is_ok_and(|e| e.is_some()),
            launch: false,
            close_other_copies: false,
        };
        return match install::install(options) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!("install failed: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if setup {
        return match fonts::system_fonts() {
            Ok(fonts) => setup_window::run(fonts),
            Err(error) => {
                tracing::error!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    // After an update, the old version is still closing.
    if let Some(pid) = args.after {
        install::wait_for_process(pid);
    }
    install::after_start();

    appbar::install_console_handler();
    menu::use_dark_menus();

    let _instance = match startup::single_instance(&data_dir) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            tracing::info!("Tasuki is already running for this data folder; exiting");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            tracing::error!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let fonts = match fonts::system_fonts() {
        Ok(fonts) => fonts,
        Err(error) => {
            tracing::error!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let (settings, config, issues) = settings_file::SettingsFile::open(&data_dir);
    let height = config.appearance.height as f32;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tasuki")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_position([0.0, 0.0])
            .with_inner_size([1024.0, height]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    let result = eframe::run_native(
        "Tasuki",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx.set_visuals(theme::visuals());
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(app::TasukiApp::new(
                &cc.egui_ctx,
                &data_dir,
                custom_data_dir,
                settings,
                config,
                issues,
            )))
        }),
    );
    appbar::remove_all();
    match result {
        Ok(()) => {
            tracing::info!("Tasuki stopped");
            ExitCode::SUCCESS
        }
        Err(error) => {
            tracing::error!("Tasuki stopped with an error: {error}");
            ExitCode::FAILURE
        }
    }
}
