//! Fonts: Windows' own UI fonts, loaded at run time, so no font files (or
//! font licences) ship with Tasuki.
//!
//! Windows 11's UI font is Segoe UI Variable, one file with a weight axis and
//! an optical-size axis. Tasuki uses it for body text, a semibold for
//! labels that need weight, and its large "display" cut for headings. On
//! Windows 10, which does not have it, Segoe UI and Segoe UI Semibold stand
//! in.

use eframe::egui::{FontData, FontDefinitions, FontFamily, FontTweak};
use eframe::epaint::text::VariationCoords;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The semibold family, for emphasis and small headings.
pub const SEMIBOLD: &str = "semibold";
/// The heading family: semibold, drawn for large sizes.
pub const DISPLAY: &str = "display";

const VARIABLE: &str = "SegUIVar.ttf";

/// Loads the system fonts. Fails only if none of them can be read.
pub fn system_fonts() -> Result<FontDefinitions, String> {
    let fonts_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let mut definitions = FontDefinitions::default();
    let mut add = |name: &str, bytes: &Arc<Vec<u8>>, tweak: FontTweak| {
        definitions.font_data.insert(
            name.to_owned(),
            Arc::new(FontData::from_owned(bytes.to_vec()).tweak(tweak)),
        );
        name.to_owned()
    };
    let mut body = Vec::new();
    let mut semibold = Vec::new();
    let mut display = Vec::new();

    match read(&fonts_dir, VARIABLE) {
        Some(bytes) => {
            let cut = |weight: f32, size: f32| FontTweak {
                coords: VariationCoords::new([("wght", weight), ("opsz", size)]),
                ..FontTweak::default()
            };
            body.push(add("Segoe UI Variable", &bytes, cut(400.0, 10.5)));
            semibold.push(add("Segoe UI Variable Semibold", &bytes, cut(600.0, 10.5)));
            display.push(add("Segoe UI Variable Display", &bytes, cut(600.0, 28.0)));
        }
        None => {
            if let Some(bytes) = read(&fonts_dir, "segoeui.ttf") {
                body.push(add("Segoe UI", &bytes, FontTweak::default()));
            }
            if let Some(bytes) = read(&fonts_dir, "seguisb.ttf") {
                let name = add("Segoe UI Semibold", &bytes, FontTweak::default());
                semibold.push(name.clone());
                display.push(name);
            }
        }
    }
    // Fallbacks for symbols the UI font lacks, then anything at all.
    for (name, file) in [("Segoe UI Symbol", "seguisym.ttf"), ("Arial", "arial.ttf")] {
        if let Some(bytes) = read(&fonts_dir, file) {
            body.push(add(name, &bytes, FontTweak::default()));
        }
    }
    let mut monospace = Vec::new();
    if let Some(bytes) = read(&fonts_dir, "consola.ttf") {
        monospace.push(add("Consolas", &bytes, FontTweak::default()));
    }
    if body.is_empty() && monospace.is_empty() {
        return Err(format!(
            "no fonts could be read from {}",
            fonts_dir.display()
        ));
    }

    // Every family falls back to the body fonts, so each can draw anything.
    semibold.extend(body.iter().cloned());
    display.extend(body.iter().cloned());
    monospace.extend(body.iter().cloned());
    let families = &mut definitions.families;
    families.insert(FontFamily::Proportional, body);
    families.insert(FontFamily::Monospace, monospace);
    families.insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    families.insert(FontFamily::Name(DISPLAY.into()), display);
    Ok(definitions)
}

fn read(dir: &Path, file: &str) -> Option<Arc<Vec<u8>>> {
    match std::fs::read(dir.join(file)) {
        Ok(bytes) => Some(Arc::new(bytes)),
        Err(error) => {
            tracing::info!("font {file} not loaded: {error}");
            None
        }
    }
}
