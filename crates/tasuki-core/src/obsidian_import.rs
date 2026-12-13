//! "Import from Obsidian": period note settings from a vault's `.obsidian`
//! folder (plan.md 6.4).
//!
//! Neither file is documented, so both are read defensively, field by field,
//! and anything missing or of the wrong type is skipped:
//!
//! - `.obsidian/daily-notes.json` (Daily notes core plugin): `folder`,
//!   `format`, `template`. Empty values mean Obsidian's defaults.
//! - `.obsidian/plugins/periodic-notes/data.json` (Periodic Notes community
//!   plugin). Versions up to 0.x keep `daily`, `weekly`, `monthly`,
//!   `quarterly` and `yearly` objects with `enabled`, `folder`, `format`,
//!   `template`. Version 1 keeps `calendarSets` (the one named by
//!   `activeCalendarSet`, else the first) with `day`, `week`, `month`,
//!   `quarter` and `year` objects using `templatePath` instead of
//!   `template`. (Checked against the plugin's source, 1.0.0-beta.3, whose
//!   `migrateLegacySettingsToCalendarSet` maps the one onto the other.)
//!
//! For the daily note, Periodic Notes wins over Daily notes when it has
//! daily notes turned on; when it has them off, the Daily notes plugin's
//! settings are the ones in use.

use crate::notes::{NotesSettings, Period, PeriodNote};
use serde_json::{Map, Value};

/// Paths of the settings files, relative to the vault.
pub const DAILY_NOTES_FILE: &str = ".obsidian/daily-notes.json";
pub const PERIODIC_NOTES_FILE: &str = ".obsidian/plugins/periodic-notes/data.json";

/// What an import changed, for the settings window to report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// One line per period or problem, in a readable order.
    pub messages: Vec<String>,
    /// Whether anything was found at all.
    pub found_anything: bool,
}

/// Applies Obsidian's settings (the files' text, if they exist) to
/// `settings`. Periods Obsidian has no settings for are left as they were.
pub fn import(
    settings: &mut NotesSettings,
    daily_notes: Option<&str>,
    periodic_notes: Option<&str>,
) -> ImportReport {
    let mut report = ImportReport::default();
    let mut found: [Option<(PeriodNote, &'static str)>; Period::ALL.len()] = Default::default();

    if let Some(text) = daily_notes {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(object)) => {
                found[0] = Some((period_note(&object, Period::Day, true), "Daily notes"));
            }
            Ok(_) => report
                .messages
                .push("Daily notes settings are not in the expected form; skipped.".into()),
            Err(error) => report.messages.push(format!(
                "Daily notes settings could not be read ({error}); skipped."
            )),
        }
    }

    if let Some(text) = periodic_notes {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(object)) => {
                for (index, period) in Period::ALL.into_iter().enumerate() {
                    if let Some(note) = periodic_section(&object, period) {
                        let core_daily = period == Period::Day && found[index].is_some();
                        if note.enabled || !core_daily {
                            found[index] = Some((note, "Periodic Notes"));
                        }
                    }
                }
            }
            Ok(_) => report
                .messages
                .push("Periodic Notes settings are not in the expected form; skipped.".into()),
            Err(error) => report.messages.push(format!(
                "Periodic Notes settings could not be read ({error}); skipped."
            )),
        }
    }

    for (period, entry) in Period::ALL.into_iter().zip(found) {
        let Some((note, source)) = entry else {
            report.messages.push(format!(
                "{}: no settings in Obsidian; left as it was.",
                capitalised(period)
            ));
            continue;
        };
        report.found_anything = true;
        let summary = if note.enabled {
            let folder = if note.folder.is_empty() {
                "the vault's top folder".to_owned()
            } else {
                format!("folder \"{}\"", note.folder)
            };
            format!(
                "{}: from {source}, {folder}, format \"{}\"{}.",
                capitalised(period),
                note.format,
                if note.template.is_empty() {
                    String::new()
                } else {
                    format!(", template \"{}\"", note.template)
                }
            )
        } else {
            format!("{}: turned off in {source}.", capitalised(period))
        };
        report.messages.push(summary);
        *settings.period_mut(period) = note;
    }
    report
}

fn capitalised(period: Period) -> &'static str {
    match period {
        Period::Day => "Daily notes",
        Period::Week => "Weekly notes",
        Period::Month => "Monthly notes",
        Period::Quarter => "Quarterly notes",
        Period::Year => "Yearly notes",
    }
}

/// The period's object in Periodic Notes' settings, either version.
fn periodic_section(object: &Map<String, Value>, period: Period) -> Option<PeriodNote> {
    let (old_key, new_key) = match period {
        Period::Day => ("daily", "day"),
        Period::Week => ("weekly", "week"),
        Period::Month => ("monthly", "month"),
        Period::Quarter => ("quarterly", "quarter"),
        Period::Year => ("yearly", "year"),
    };
    if let Some(Value::Object(section)) = object.get(old_key) {
        return Some(period_note(section, period, false));
    }
    let Some(Value::Array(sets)) = object.get("calendarSets") else {
        return None;
    };
    let active = object.get("activeCalendarSet").and_then(Value::as_str);
    let set = sets
        .iter()
        .find(|set| active.is_some() && set.get("id").and_then(Value::as_str) == active)
        .or_else(|| sets.first())?;
    match set.get(new_key) {
        Some(Value::Object(section)) => Some(period_note(section, period, false)),
        _ => None,
    }
}

/// Reads one period's fields. `enabled` defaults to `default_enabled` when
/// absent (the Daily notes plugin has no such field: if its file exists, it
/// is in use).
fn period_note(section: &Map<String, Value>, period: Period, default_enabled: bool) -> PeriodNote {
    let text = |key: &str| {
        section
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let default = PeriodNote::default_for(period);
    let format = text("format");
    let template = {
        let template = text("template");
        if template.is_empty() {
            text("templatePath")
        } else {
            template
        }
    };
    PeriodNote {
        enabled: section
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(default_enabled),
        folder: text("folder").trim_matches(['/', '\\']).to_owned(),
        format: if format.is_empty() {
            default.format
        } else {
            format
        },
        template: template.trim_start_matches(['/', '\\']).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_notes_core_plugin() {
        let mut settings = NotesSettings::default();
        let report = import(
            &mut settings,
            Some(r#"{"folder": "/Journal/", "format": "", "template": "Templates/Day"}"#),
            None,
        );
        assert!(report.found_anything);
        assert_eq!(
            settings.day,
            PeriodNote {
                enabled: true,
                folder: "Journal".into(),
                format: "YYYY-MM-DD".into(),
                template: "Templates/Day".into(),
            }
        );
        assert_eq!(settings.week, PeriodNote::default_for(Period::Week));
        assert_eq!(report.messages.len(), 5);
        assert!(report.messages[1].contains("left as it was"));
    }

    #[test]
    fn periodic_notes_old_shape_wins_for_days() {
        let mut settings = NotesSettings::default();
        let periodic = r#"{
            "daily": {"enabled": true, "folder": "Days", "format": "DD-MM-YYYY", "template": ""},
            "weekly": {"enabled": true, "folder": "Weeks", "format": "GGGG-[W]WW"},
            "monthly": {"enabled": false, "folder": "", "format": ""},
            "quarterly": {"enabled": true}
        }"#;
        import(
            &mut settings,
            Some(r#"{"folder": "Other"}"#),
            Some(periodic),
        );
        assert_eq!(settings.day.folder, "Days");
        assert_eq!(settings.day.format, "DD-MM-YYYY");
        assert_eq!(settings.week.format, "GGGG-[W]WW");
        assert!(!settings.month.enabled);
        // Turned on, with Periodic Notes' default format.
        assert!(settings.quarter.enabled);
        assert_eq!(settings.quarter.format, "YYYY-[Q]Q");
        assert_eq!(settings.year, PeriodNote::default_for(Period::Year));
    }

    #[test]
    fn core_daily_notes_win_when_periodic_daily_is_off() {
        let mut settings = NotesSettings::default();
        let periodic = r#"{"daily": {"enabled": false, "folder": "Unused"}}"#;
        import(&mut settings, Some(r#"{"folder": "Days"}"#), Some(periodic));
        assert!(settings.day.enabled);
        assert_eq!(settings.day.folder, "Days");

        import(&mut settings, None, Some(periodic));
        assert!(!settings.day.enabled);
    }

    #[test]
    fn periodic_notes_calendar_sets() {
        let mut settings = NotesSettings::default();
        let periodic = r#"{
            "activeCalendarSet": "b",
            "calendarSets": [
                {"id": "a", "day": {"enabled": true, "folder": "Wrong"}},
                {"id": "b",
                 "day": {"enabled": true, "folder": "Right", "format": "YYYY/MM/DD", "templatePath": "T/day.md"},
                 "year": {"enabled": true, "folder": "Years", "format": "YYYY"}}
            ]
        }"#;
        let report = import(&mut settings, None, Some(periodic));
        assert!(report.found_anything);
        assert_eq!(settings.day.folder, "Right");
        assert_eq!(settings.day.template, "T/day.md");
        assert_eq!(settings.year.folder, "Years");
        assert_eq!(settings.week, PeriodNote::default_for(Period::Week));
    }

    #[test]
    fn broken_or_missing_files_change_nothing() {
        let mut settings = NotesSettings::default();
        let report = import(&mut settings, Some("{not json"), Some("[1, 2]"));
        assert!(!report.found_anything);
        assert_eq!(settings, NotesSettings::default());
        assert!(report.messages[0].contains("could not be read"));
        assert!(report.messages[1].contains("expected form"));

        let report = import(&mut settings, None, None);
        assert!(!report.found_anything);
        assert_eq!(settings, NotesSettings::default());
    }

    #[test]
    fn wrong_types_are_skipped_field_by_field() {
        let mut settings = NotesSettings::default();
        import(
            &mut settings,
            Some(r#"{"folder": 5, "format": ["x"], "template": null}"#),
            None,
        );
        assert_eq!(settings.day, PeriodNote::default_for(Period::Day));
    }
}
