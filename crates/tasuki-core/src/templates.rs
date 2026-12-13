//! Filling in a period note template (plan.md 6.6), as the Periodic Notes
//! plugin does when it creates a note.
//!
//! Behaviour from: Periodic Notes 1.0.0-beta.3, `applyTemplateTransformations`
//! in `src/utils.ts` (read with the human's permission, 2026-12-13). Every
//! period gets `{{title}}`, `{{date}}` and `{{time}}`; then:
//!
//! - daily notes: `{{yesterday}}`, `{{tomorrow}}`;
//! - weekly notes: `{{sunday:FORMAT}}` to `{{saturday:FORMAT}}`, that day of
//!   the note's week;
//! - monthly, quarterly and yearly notes: `{{month}}`, `{{quarter}}` and
//!   `{{year}}`, the period's first day, with an optional offset and format
//!   as below.
//!
//! `{{date}}` and `{{time}}` also take an offset and a format, for example
//! `{{date+1d:dddd}}` or `{{time:HH:mm}}`. Periodic Notes reads those in
//! daily notes only; Tasuki reads them in every note, as Tasuki did before
//! and as Obsidian's core Templates plugin does for `{{date:FORMAT}}`.
//!
//! Anything else, including formats Tasuki cannot produce, is left as it is,
//! so nothing is lost (for example Templater's `<% %>`).

use crate::moment::{MomentFormat, WeekRule};
use crate::notes::Period;
use chrono::{Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Weekday};

/// The note being created.
#[derive(Debug, Clone, Copy)]
pub struct NewNote<'a> {
    /// The note's name.
    pub title: &'a str,
    pub period: Period,
    /// The first day of the note's period.
    pub date: NaiveDate,
    /// The period's note name format, used where a placeholder gives none.
    pub format: &'a str,
}

/// Replaces the placeholders in `template` for `note`, created at `now`.
pub fn fill_template(template: &str, note: &NewNote, now: NaiveTime, rule: WeekRule) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let placeholder = &after[..close];
        match expand(placeholder, note, now, rule) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&rest[open..open + 2 + close + 2]),
        }
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

fn expand(placeholder: &str, note: &NewNote, now: NaiveTime, rule: WeekRule) -> Option<String> {
    let trimmed = placeholder.trim().to_ascii_lowercase();
    // As Periodic Notes: `{{date}}` is the note's name, like `{{title}}`.
    match trimmed.as_str() {
        "title" | "date" => return Some(note.title.to_owned()),
        "time" => return Some(now.format("%H:%M").to_string()),
        _ => {}
    }
    let at = note.date.and_time(now);
    if note.period == Period::Day {
        let day = |days| at.checked_add_signed(TimeDelta::days(days));
        match trimmed.as_str() {
            "yesterday" => return in_note_format(day(-1)?, note, rule),
            "tomorrow" => return in_note_format(day(1)?, note, rule),
            _ => {}
        }
    }
    let parsed = Placeholder::parse(placeholder)?;
    let base = match parsed.name.as_str() {
        "date" | "time" => at,
        "month" if note.period == Period::Month => at,
        "quarter" if note.period == Period::Quarter => at,
        "year" if note.period == Period::Year => at,
        name if note.period == Period::Week => {
            // `{{monday:FORMAT}}`: that day of the note's week. A format is
            // required and an offset is not read, as in Periodic Notes.
            let day = weekday(name)?;
            let format = parsed.format.filter(|_| parsed.offset.is_none())?;
            let date = note.date + TimeDelta::days(days_from(rule.first_day, day));
            return in_format(date.and_time(now), format, rule);
        }
        _ => return None,
    };
    let at = match parsed.offset {
        Some((amount, unit)) => add(base, amount, unit)?,
        None => base,
    };
    match parsed.format {
        Some(format) => in_format(at, format, rule),
        None => in_note_format(at, note, rule),
    }
}

/// A placeholder like `name`, `name+1d`, `name:FORMAT` or `name-2w:FORMAT`,
/// as Periodic Notes' patterns read them: the name, spaces, an optional
/// offset (sign, digits and unit with nothing between), spaces, then an
/// optional `:` and format.
struct Placeholder<'a> {
    name: String,
    offset: Option<(i64, char)>,
    format: Option<&'a str>,
}

impl<'a> Placeholder<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let text = text.trim_start();
        let name_len = text
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(text.len());
        if name_len == 0 {
            return None;
        }
        let name = text[..name_len].to_ascii_lowercase();
        let mut rest = text[name_len..].trim_start();
        let mut offset = None;
        if let Some(sign) = rest.chars().next().filter(|c| matches!(c, '+' | '-')) {
            let digits = rest[1..]
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len() - 1);
            let unit = rest[1 + digits..].chars().next()?;
            if digits == 0 || !"yqmwdhs".contains(unit.to_ascii_lowercase()) {
                return None;
            }
            let amount: i64 = rest[1..1 + digits].parse().ok()?;
            offset = Some((if sign == '-' { -amount } else { amount }, unit));
            rest = rest[1 + digits + unit.len_utf8()..].trim_start();
        }
        let format = if rest.is_empty() {
            None
        } else {
            let format = rest.strip_prefix(':')?.trim();
            if format.is_empty() {
                return None;
            }
            Some(format)
        };
        Some(Self {
            name,
            offset,
            format,
        })
    }
}

/// Moves `at` by `amount` of Moment.js's `unit`, which is case-sensitive:
/// `M` is months and `m` minutes. Moment.js ignores units it does not know
/// (`q`, and `S`, milliseconds, which do not show here), and so does this.
fn add(at: NaiveDateTime, amount: i64, unit: char) -> Option<NaiveDateTime> {
    let months = |count: i64| {
        let delta = Months::new(u32::try_from(count.unsigned_abs()).ok()?);
        if count >= 0 {
            at.checked_add_months(delta)
        } else {
            at.checked_sub_months(delta)
        }
    };
    match unit {
        'y' | 'Y' => months(amount.checked_mul(12)?),
        'Q' => months(amount.checked_mul(3)?),
        'M' => months(amount),
        'w' | 'W' => at.checked_add_signed(TimeDelta::try_weeks(amount)?),
        'd' | 'D' => at.checked_add_signed(TimeDelta::try_days(amount)?),
        'h' | 'H' => at.checked_add_signed(TimeDelta::try_hours(amount)?),
        'm' => at.checked_add_signed(TimeDelta::try_minutes(amount)?),
        's' => at.checked_add_signed(TimeDelta::try_seconds(amount)?),
        _ => Some(at),
    }
}

fn in_format(at: NaiveDateTime, format: &str, rule: WeekRule) -> Option<String> {
    MomentFormat::parse_with_time(format)
        .ok()
        .map(|format| format.format_at(at, rule))
}

fn in_note_format(at: NaiveDateTime, note: &NewNote, rule: WeekRule) -> Option<String> {
    in_format(at, note.format, rule)
}

fn weekday(name: &str) -> Option<Weekday> {
    Some(match name {
        "sunday" => Weekday::Sun,
        "monday" => Weekday::Mon,
        "tuesday" => Weekday::Tue,
        "wednesday" => Weekday::Wed,
        "thursday" => Weekday::Thu,
        "friday" => Weekday::Fri,
        "saturday" => Weekday::Sat,
        _ => return None,
    })
}

/// Days from the week's first day to `day`, 0 to 6.
fn days_from(first: Weekday, day: Weekday) -> i64 {
    i64::from((day.num_days_from_monday() + 7 - first.num_days_from_monday()) % 7)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_of_day::hm;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    fn fill_for(period: Period, date: NaiveDate, title: &str, format: &str, text: &str) -> String {
        let note = NewNote {
            title,
            period,
            date,
            format,
        };
        fill_template(text, &note, hm(9, 5), WeekRule::MOMENT_ENGLISH)
    }

    /// A daily note for Monday 7 December 2026, created at 09:05.
    fn fill(text: &str) -> String {
        fill_for(Period::Day, date(12, 7), "2026-12-07", "YYYY-MM-DD", text)
    }

    #[test]
    fn core_placeholders() {
        assert_eq!(
            fill("# {{title}}\nCreated {{date}} at {{time}}\n"),
            "# 2026-12-07\nCreated 2026-12-07 at 09:05\n"
        );
        assert_eq!(
            fill("{{date:dddd, MMMM Do}} (week {{date:ww}})"),
            "Monday, December 7th (week 50)"
        );
        assert_eq!(fill("{{ title }}"), "2026-12-07");
        // Names are not case-sensitive, as in Periodic Notes.
        assert_eq!(fill("{{TITLE}} {{Date}}"), "2026-12-07 2026-12-07");
    }

    #[test]
    fn date_is_the_note_name() {
        // As Periodic Notes (and the Daily notes core plugin) do.
        let text = fill_for(Period::Day, date(12, 7), "7 Dec", "D MMM", "{{date}}");
        assert_eq!(text, "7 Dec");
    }

    #[test]
    fn times_and_offsets() {
        assert_eq!(fill("{{time:HH:mm}}"), "09:05");
        assert_eq!(fill("{{date:YYYY-MM-DD HH:mm}}"), "2026-12-07 09:05");
        assert_eq!(fill("{{date+1d}}"), "2026-12-08");
        assert_eq!(fill("{{date-1w:YYYY-MM-DD}}"), "2026-11-30");
        assert_eq!(fill("{{date+1M:MMMM}}"), "January");
        assert_eq!(fill("{{date+1y:YYYY}}"), "2027");
        assert_eq!(fill("{{date+1Q:Q}}"), "1");
        // Moment.js: lower-case `m` is minutes, not months.
        assert_eq!(fill("{{time+30m:HH:mm}}"), "09:35");
        assert_eq!(fill("{{time-2h:HH:mm}}"), "07:05");
        // Spaces around the parts, as Periodic Notes allows.
        assert_eq!(fill("{{ date +1d : dddd }}"), "Tuesday");
    }

    #[test]
    fn yesterday_and_tomorrow_in_daily_notes() {
        assert_eq!(
            fill("{{yesterday}} < {{tomorrow}}"),
            "2026-12-06 < 2026-12-08"
        );
        // Not in other notes.
        let week = fill_for(
            Period::Week,
            date(12, 6),
            "2026-W50",
            "gggg-[W]ww",
            "{{tomorrow}}",
        );
        assert_eq!(week, "{{tomorrow}}");
    }

    #[test]
    fn days_of_the_week_in_weekly_notes() {
        // Week 50 of 2026 runs Sunday 6 to Saturday 12 December.
        let text = "{{sunday:D}} {{monday:ddd D}} {{saturday:YYYY-MM-DD}}";
        let week = fill_for(Period::Week, date(12, 6), "2026-W50", "gggg-[W]ww", text);
        assert_eq!(week, "6 Mon 7 2026-12-12");
        // With Monday-first weeks, Sunday is the week's last day.
        let note = NewNote {
            title: "2026-W50",
            period: Period::Week,
            date: date(12, 7),
            format: "GGGG-[W]WW",
        };
        assert_eq!(
            fill_template("{{sunday:D}}", &note, hm(9, 5), WeekRule::ISO),
            "13"
        );
        // A format is required; daily notes do not read them.
        assert_eq!(
            fill_for(Period::Week, date(12, 6), "w", "gggg-[W]ww", "{{monday}}"),
            "{{monday}}"
        );
        assert_eq!(fill("{{monday:D}}"), "{{monday:D}}");
    }

    #[test]
    fn period_placeholders() {
        let month = fill_for(
            Period::Month,
            date(12, 1),
            "2026-12",
            "YYYY-MM",
            "{{month}} {{month:MMMM}} {{month+1M:MMMM YYYY}} {{month-1M}}",
        );
        assert_eq!(month, "2026-12 December January 2027 2026-11");
        let quarter = fill_for(
            Period::Quarter,
            date(10, 1),
            "2026-Q4",
            "YYYY-[Q]Q",
            "{{quarter}} starts {{quarter:MMMM D}}; next {{quarter+1Q}}",
        );
        assert_eq!(quarter, "2026-Q4 starts October 1; next 2027-Q1");
        let year = fill_for(Period::Year, date(1, 1), "2026", "YYYY", "{{year-1y}}");
        assert_eq!(year, "2025");
        // Only in their own notes.
        assert_eq!(fill("{{month}} {{year}}"), "{{month}} {{year}}");
    }

    #[test]
    fn unknown_or_unsupported_placeholders_are_kept() {
        assert_eq!(fill("{{author}}"), "{{author}}");
        assert_eq!(fill("{{date:x}}"), "{{date:x}}");
        assert_eq!(fill("{{date+d}}"), "{{date+d}}");
        assert_eq!(fill("{{date+1x}}"), "{{date+1x}}");
        assert_eq!(fill("{{date:}}"), "{{date:}}");
        assert_eq!(fill("{{date junk}}"), "{{date junk}}");
        assert_eq!(fill("<% tp.date.now() %>"), "<% tp.date.now() %>");
        assert_eq!(fill("open {{ but never closed"), "open {{ but never closed");
        assert_eq!(fill("{{title}} and {{"), "2026-12-07 and {{");
        assert_eq!(fill("café {{title}} ☕"), "café 2026-12-07 ☕");
        // Moment.js has no `q` unit: the offset does nothing.
        assert_eq!(fill("{{date+1q}}"), "2026-12-07");
    }
}
