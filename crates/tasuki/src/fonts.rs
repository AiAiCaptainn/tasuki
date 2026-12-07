//! Fonts: Windows' own UI fonts, loaded at run time, so no font files (or
//! font licences) ship with Tasuki.

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;
use std::sync::Arc;

/// Candidate fonts in `%WINDIR%\Fonts`, in order of preference.
const PROPORTIONAL: [(&str, &str); 3] = [
    ("Segoe UI", "segoeui.ttf"),
    ("Segoe UI Symbol", "seguisym.ttf"),
    ("Arial", "arial.ttf"),
];
const MONOSPACE: [(&str, &str); 1] = [("Consolas", "consola.ttf")];

/// Loads the system fonts. Fails only if none of them can be read.
pub fn system_fonts() -> Result<FontDefinitions, String> {
    let fonts_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let mut definitions = FontDefinitions::default();
    let mut load = |family: FontFamily, candidates: &[(&str, &str)]| {
        for (name, file) in candidates {
            match std::fs::read(fonts_dir.join(file)) {
                Ok(bytes) => {
                    definitions
                        .font_data
                        .insert((*name).to_owned(), Arc::new(FontData::from_owned(bytes)));
                    definitions
                        .families
                        .entry(family.clone())
                        .or_default()
                        .push((*name).to_owned());
                }
                Err(error) => tracing::warn!("font {file} not loaded: {error}"),
            }
        }
    };
    load(FontFamily::Proportional, &PROPORTIONAL);
    load(FontFamily::Monospace, &MONOSPACE);

    // Fall back to the proportional fonts for anything monospace lacks, and
    // the other way round.
    let proportional = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace = definitions
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    if proportional.is_empty() && monospace.is_empty() {
        return Err(format!(
            "no fonts could be read from {}",
            fonts_dir.display()
        ));
    }
    definitions
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .extend(proportional.iter().cloned());
    definitions
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .extend(monospace);
    Ok(definitions)
}
