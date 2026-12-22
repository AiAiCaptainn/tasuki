//! Opening period notes from the bar (plan.md 6.5 and 6.6).

use crate::menu;
use chrono::{Local, NaiveDate};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use tasuki_core::notes::{NotesSettings, OpenWith, Period};
use tasuki_core::obsidian;
use tasuki_core::templates::{NewNote, fill_template};

/// Opens the period note `offset` periods from the one containing `today`.
pub fn open(settings: &NotesSettings, period: Period, offset: i32, today: NaiveDate) {
    let Some(date) = period.shift(today, offset, settings.week_rule) else {
        tracing::warn!("no {period} note {offset} periods from {today}");
        return;
    };
    let path = match settings.note_path(period, date) {
        Ok(Some(path)) => path,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!("cannot work out the {period} note: {error}");
            return;
        }
    };
    match settings.open_with {
        OpenWith::Obsidian => {
            let todays_daily = period == Period::Day && offset == 0;
            let root = settings.root.as_deref();
            let uri = match root.and_then(Path::file_name) {
                // Obsidian's `daily` action creates today's note with the
                // user's own template and plugins, if the Daily notes core
                // plugin is on (it is not with Periodic Notes, for one).
                Some(vault)
                    if todays_daily && !path.exists() && root.is_some_and(daily_notes_on) =>
                {
                    obsidian::daily_uri(&vault.to_string_lossy())
                }
                _ => {
                    // Obsidian's `open` reports "file not found" for a
                    // missing note, so Tasuki creates it from the period's
                    // template first (human, 2026-12-09).
                    // Behaviour from: original ObsidianLauncher (creates the
                    // note from its template, then opens it).
                    if let Err(error) = create_note(settings, period, date, &path) {
                        tracing::warn!("could not create {}: {error}", path.display());
                        return;
                    }
                    obsidian::open_uri(&path)
                }
            };
            tracing::info!("opening {uri}");
            menu::shell_open(uri.as_ref());
        }
        OpenWith::DefaultApp => {
            if let Err(error) = create_note(settings, period, date, &path) {
                tracing::warn!("could not create {}: {error}", path.display());
                return;
            }
            menu::shell_open(path.as_os_str());
        }
    }
}

/// Whether the vault at `root` has Obsidian's Daily notes core plugin on.
/// Off if its settings cannot be read: Tasuki then creates the note itself.
fn daily_notes_on(root: &Path) -> bool {
    let file = root.join(obsidian::CORE_PLUGINS_FILE);
    match std::fs::read_to_string(&file) {
        Ok(text) => obsidian::daily_notes_enabled(&text),
        Err(error) => {
            tracing::info!("could not read {}: {error}", file.display());
            false
        }
    }
}

/// Creates a missing note from the period's template (or empty), for the
/// period containing `date`. An existing note is never touched. Also used
/// before adding tasks to a note that does not exist yet.
pub fn create_note(
    settings: &NotesSettings,
    period: Period,
    date: NaiveDate,
    path: &Path,
) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let text = match settings.template_path(period) {
        Ok(Some(template)) => match std::fs::read_to_string(&template) {
            Ok(template) => {
                let title = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let note = NewNote {
                    title: &title,
                    period,
                    date,
                    format: &settings.period(period).format,
                };
                fill_template(&template, &note, Local::now().time(), settings.week_rule)
            }
            Err(error) => {
                tracing::warn!(
                    "could not read the template {}: {error}; creating an empty note",
                    template.display()
                );
                String::new()
            }
        },
        Ok(None) => String::new(),
        Err(error) => {
            tracing::warn!("{period} template: {error}; creating an empty note");
            String::new()
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // `create_new` fails rather than overwrite a note made meanwhile.
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            file.write_all(text.as_bytes())?;
            tracing::info!("created {}", path.display());
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}
