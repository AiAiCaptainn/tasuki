//! Filling in a period note template (plan.md 6.6).
//!
//! Only used when notes are opened with the default `.md` app. With the
//! Obsidian opening method, Obsidian creates missing notes itself so its own
//! template plugins run.

use crate::moment::{MomentFormat, WeekRule};
use chrono::{NaiveDate, NaiveTime};

/// Replaces Obsidian's core template placeholders:
///
/// - `{{title}}`: the note's name;
/// - `{{date}}`: the date as `YYYY-MM-DD`;
/// - `{{time}}`: the time as `HH:mm`;
/// - `{{date:FORMAT}}`: the date in a Moment.js format.
///
/// Anything else, including formats Tasuki cannot produce, is left as it is,
/// so nothing is lost (for example Templater's `<% %>` and `{{time:FORMAT}}`).
pub fn fill_template(
    template: &str,
    title: &str,
    date: NaiveDate,
    time: NaiveTime,
    rule: WeekRule,
) -> String {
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
        match expand(placeholder, title, date, time, rule) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&rest[open..open + 2 + close + 2]),
        }
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

fn expand(
    placeholder: &str,
    title: &str,
    date: NaiveDate,
    time: NaiveTime,
    rule: WeekRule,
) -> Option<String> {
    match placeholder.trim() {
        "title" => Some(title.to_owned()),
        "date" => Some(date.format("%Y-%m-%d").to_string()),
        "time" => Some(time.format("%H:%M").to_string()),
        other => {
            let format = other.strip_prefix("date:")?;
            MomentFormat::parse(format)
                .ok()
                .map(|f| f.format(date, rule))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_of_day::hm;

    fn fill(template: &str) -> String {
        let date = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        fill_template(
            template,
            "2026-12-07",
            date,
            hm(9, 5),
            WeekRule::MOMENT_ENGLISH,
        )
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
    }

    #[test]
    fn unknown_or_unsupported_placeholders_are_kept() {
        assert_eq!(fill("{{author}}"), "{{author}}");
        assert_eq!(fill("{{date:HH:mm}}"), "{{date:HH:mm}}");
        assert_eq!(fill("{{time:HH}}"), "{{time:HH}}");
        assert_eq!(fill("<% tp.date.now() %>"), "<% tp.date.now() %>");
        assert_eq!(fill("open {{ but never closed"), "open {{ but never closed");
        assert_eq!(fill("{{title}} and {{"), "2026-12-07 and {{");
        assert_eq!(fill("café {{title}} ☕"), "café 2026-12-07 ☕");
    }
}
