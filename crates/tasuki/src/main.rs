//! Tasuki: a Windows AppBar that keeps the day in view (plan.md).

// Release builds have no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod appbar;
mod autostart;
mod backdrop;
mod bar;
mod dialogs;
mod extension_host;
mod fonts;
mod history_file;
mod menu;
mod note_open;
mod notes_watch;
mod panel;
mod settings_file;
mod settings_window;
mod sound;
mod startup;
mod task_write;
mod theme;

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

    // Whatever happens, give the reserved screen space back.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        appbar::remove_all();
        tracing::error!("panic: {info}");
        default_hook(info);
    }));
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
