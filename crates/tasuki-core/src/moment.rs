//! Moment.js-style date formats, as Obsidian uses for note names
//! (plan.md 6.4), and the week numbering they need.

use crate::english::{
    MONTHS_LONG, MONTHS_SHORT, WEEKDAYS_LONG, WEEKDAYS_MIN, WEEKDAYS_SHORT, ordinal,
};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use std::fmt;

/// How locale weeks are numbered (Moment.js `w`, `ww`, `gggg`).
///
/// Week 1 is the first week, starting on `first_day`, that has at least
/// `min_days_in_first_week` days in the new year. ISO weeks are Monday and 4;
/// Moment.js's English locale (Obsidian's default) is Sunday and 1, meaning
/// week 1 is the week containing 1 January.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeekRule {
    pub first_day: Weekday,
    pub min_days_in_first_week: u8,
}

impl WeekRule {
    pub const ISO: Self = Self {
        first_day: Weekday::Mon,
        min_days_in_first_week: 4,
    };
    pub const MOMENT_ENGLISH: Self = Self {
        first_day: Weekday::Sun,
        min_days_in_first_week: 1,
    };

    /// `min_days_in_first_week` must be 1 to 7.
    pub fn is_valid(&self) -> bool {
        (1..=7).contains(&self.min_days_in_first_week)
    }

    /// The first day of the week containing `date`.
    pub fn start_of_week(&self, date: NaiveDate) -> NaiveDate {
        date - TimeDelta::days(days_after(date.weekday(), self.first_day))
    }

    /// The week-numbering year and week number of `date`.
    pub fn week_of(&self, date: NaiveDate) -> (i32, u32) {
        let year = date.year();
        let next = self.first_week_start(year + 1);
        if date >= next {
            return (year + 1, 1);
        }
        let this = self.first_week_start(year);
        let (week_year, start) = if date < this {
            (year - 1, self.first_week_start(year - 1))
        } else {
            (year, this)
        };
        let week = (date - start).num_days() / 7 + 1;
        (week_year, u32::try_from(week).unwrap_or(1))
    }

    fn first_week_start(&self, year: i32) -> NaiveDate {
        // Only out of range for years beyond chrono's ±262,000.
        let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(NaiveDate::MIN);
        let back = days_after(jan1.weekday(), self.first_day);
        let start = jan1 - TimeDelta::days(back);
        let min_days = i64::from(self.min_days_in_first_week.clamp(1, 7));
        if 7 - back >= min_days {
            start
        } else {
            start + TimeDelta::days(7)
        }
    }
}

impl Default for WeekRule {
    fn default() -> Self {
        Self::MOMENT_ENGLISH
    }
}

/// Days from `first` forward to `day` (0 to 6).
fn days_after(day: Weekday, first: Weekday) -> i64 {
    i64::from((7 + day.num_days_from_monday() - first.num_days_from_monday()) % 7)
}

/// A date format that could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// A Moment.js token Tasuki does not support (time tokens, for example).
    Unsupported { token: String, position: usize },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { token, position } => write!(
                f,
                "\"{token}\" (at character {}) is not a supported date token; \
                 put literal text in [brackets]",
                position + 1
            ),
        }
    }
}

impl std::error::Error for FormatError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Year4,
    Year2,
    Year,
    Quarter,
    QuarterOrdinal,
    Month,
    MonthOrdinal,
    Month2,
    MonthShort,
    MonthLong,
    Day,
    DayOrdinal,
    Day2,
    DayOfYear,
    DayOfYearOrdinal,
    DayOfYear3,
    Weekday,
    WeekdayOrdinal,
    WeekdayMin,
    WeekdayShort,
    WeekdayLong,
    LocaleWeekday,
    IsoWeekday,
    Week,
    WeekOrdinal,
    Week2,
    IsoWeek,
    IsoWeekOrdinal,
    IsoWeek2,
    WeekYear4,
    WeekYear2,
    IsoWeekYear4,
    IsoWeekYear2,
    // Times: only in templates (see `MomentFormat::parse_with_time`).
    Hour,
    Hour2,
    Hour12,
    Hour12Two,
    HourFromOne,
    HourFromOne2,
    Minute,
    Minute2,
    Second,
    Second2,
    MeridiemUpper,
    MeridiemLower,
}

impl Token {
    fn is_time(self) -> bool {
        matches!(
            self,
            Self::Hour
                | Self::Hour2
                | Self::Hour12
                | Self::Hour12Two
                | Self::HourFromOne
                | Self::HourFromOne2
                | Self::Minute
                | Self::Minute2
                | Self::Second
                | Self::Second2
                | Self::MeridiemUpper
                | Self::MeridiemLower
        )
    }
}

/// Known tokens, longest first where they share a prefix, so the first match
/// is the one Moment.js would pick. `None` marks tokens that are not
/// supported.
const TOKENS: &[(&str, Option<Token>)] = &[
    ("YYYYYY", None),
    ("YYYYY", None),
    ("YYYY", Some(Token::Year4)),
    ("YY", Some(Token::Year2)),
    ("Y", Some(Token::Year)),
    ("Qo", Some(Token::QuarterOrdinal)),
    ("Q", Some(Token::Quarter)),
    ("MMMM", Some(Token::MonthLong)),
    ("MMM", Some(Token::MonthShort)),
    ("MM", Some(Token::Month2)),
    ("Mo", Some(Token::MonthOrdinal)),
    ("M", Some(Token::Month)),
    ("DDDD", Some(Token::DayOfYear3)),
    ("DDDo", Some(Token::DayOfYearOrdinal)),
    ("DDD", Some(Token::DayOfYear)),
    ("DD", Some(Token::Day2)),
    ("Do", Some(Token::DayOrdinal)),
    ("D", Some(Token::Day)),
    ("dddd", Some(Token::WeekdayLong)),
    ("ddd", Some(Token::WeekdayShort)),
    ("dd", Some(Token::WeekdayMin)),
    ("do", Some(Token::WeekdayOrdinal)),
    ("d", Some(Token::Weekday)),
    ("e", Some(Token::LocaleWeekday)),
    ("E", Some(Token::IsoWeekday)),
    ("wo", Some(Token::WeekOrdinal)),
    ("ww", Some(Token::Week2)),
    ("w", Some(Token::Week)),
    ("Wo", Some(Token::IsoWeekOrdinal)),
    ("WW", Some(Token::IsoWeek2)),
    ("W", Some(Token::IsoWeek)),
    ("ggggg", None),
    ("gggg", Some(Token::WeekYear4)),
    ("gg", Some(Token::WeekYear2)),
    ("GGGGG", None),
    ("GGGG", Some(Token::IsoWeekYear4)),
    ("GG", Some(Token::IsoWeekYear2)),
    ("HH", Some(Token::Hour2)),
    ("H", Some(Token::Hour)),
    ("hh", Some(Token::Hour12Two)),
    ("h", Some(Token::Hour12)),
    ("kk", Some(Token::HourFromOne2)),
    ("k", Some(Token::HourFromOne)),
    ("mm", Some(Token::Minute2)),
    ("m", Some(Token::Minute)),
    ("ss", Some(Token::Second2)),
    ("s", Some(Token::Second)),
    ("A", Some(Token::MeridiemUpper)),
    ("a", Some(Token::MeridiemLower)),
];

/// Letters that start Moment.js tokens Tasuki does not support at all:
/// fractions of seconds, timestamps, time zones and eras. (Times are
/// supported in templates only: note names are per day at most.)
const UNSUPPORTED_LETTERS: &str = "SXxZzNy";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Literal(String),
    Token(Token),
}

/// A parsed Moment.js date format, for example `gggg-[W]ww`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MomentFormat {
    items: Vec<Item>,
}

impl MomentFormat {
    /// Parses a date format, as for note names. Text in `[brackets]` and
    /// characters after `\` are literal; characters that are not tokens are
    /// copied as they are. Time tokens are refused.
    pub fn parse(format: &str) -> Result<Self, FormatError> {
        Self::parse_inner(format, false)
    }

    /// Parses a format that may also show the time (`HH:mm`, `h:mm A`), as
    /// templates' `{{time:FORMAT}}` do. Format it with [`Self::format_at`].
    pub fn parse_with_time(format: &str) -> Result<Self, FormatError> {
        Self::parse_inner(format, true)
    }

    fn parse_inner(format: &str, allow_time: bool) -> Result<Self, FormatError> {
        let chars: Vec<char> = format.chars().collect();
        let mut items = Vec::new();
        let mut literal = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '['
                && let Some(len) = bracket_len(&chars[i + 1..])
            {
                literal.extend(&chars[i + 1..i + 1 + len]);
                i += len + 2;
                continue;
            }
            if c == '\\' && i + 1 < chars.len() {
                let len = match_token(&chars[i + 1..]).map_or(1, |(len, _)| len);
                literal.extend(&chars[i + 1..i + 1 + len]);
                i += 1 + len;
                continue;
            }
            if let Some((len, token)) = match_token(&chars[i..]) {
                let Some(token) = token.filter(|token| allow_time || !token.is_time()) else {
                    return Err(FormatError::Unsupported {
                        token: chars[i..i + len].iter().collect(),
                        position: i,
                    });
                };
                if !literal.is_empty() {
                    items.push(Item::Literal(std::mem::take(&mut literal)));
                }
                items.push(Item::Token(token));
                i += len;
                continue;
            }
            if UNSUPPORTED_LETTERS.contains(c) {
                let run = chars[i..].iter().take_while(|&&next| next == c).count();
                return Err(FormatError::Unsupported {
                    token: chars[i..i + run].iter().collect(),
                    position: i,
                });
            }
            literal.push(c);
            i += 1;
        }
        if !literal.is_empty() {
            items.push(Item::Literal(literal));
        }
        Ok(Self { items })
    }

    /// Formats `date`, numbering locale weeks with `rule`.
    pub fn format(&self, date: NaiveDate, rule: WeekRule) -> String {
        self.format_at(date.and_time(NaiveTime::MIN), rule)
    }

    /// Formats a date and time, numbering locale weeks with `rule`.
    pub fn format_at(&self, at: NaiveDateTime, rule: WeekRule) -> String {
        let mut out = String::new();
        for item in &self.items {
            match item {
                Item::Literal(text) => out.push_str(text),
                Item::Token(token) => out.push_str(&format_token(*token, at, rule)),
            }
        }
        out
    }
}

/// Length of a `[literal]`'s content if `rest` (after the `[`) closes it
/// before any other `[`, as Moment.js requires.
fn bracket_len(rest: &[char]) -> Option<usize> {
    rest.iter()
        .take_while(|&&c| c != '[')
        .position(|&c| c == ']')
}

fn match_token(rest: &[char]) -> Option<(usize, Option<Token>)> {
    TOKENS.iter().find_map(|(text, token)| {
        let len = text.chars().count();
        (rest.len() >= len && rest.iter().take(len).copied().eq(text.chars()))
            .then_some((len, *token))
    })
}

fn format_token(token: Token, at: NaiveDateTime, rule: WeekRule) -> String {
    let date = at.date();
    let year = date.year();
    let hour12 = match at.hour() % 12 {
        0 => 12,
        hour => hour,
    };
    let sunday_based = date.weekday().num_days_from_sunday();
    let iso = date.iso_week();
    match token {
        Token::Year4 => year4(year),
        Token::Year2 => format!("{:02}", year.rem_euclid(100)),
        Token::Year => year.to_string(),
        Token::Quarter => (date.month0() / 3 + 1).to_string(),
        Token::QuarterOrdinal => ordinal(date.month0() / 3 + 1),
        Token::Month => date.month().to_string(),
        Token::MonthOrdinal => ordinal(date.month()),
        Token::Month2 => format!("{:02}", date.month()),
        Token::MonthShort => MONTHS_SHORT[date.month0() as usize].to_owned(),
        Token::MonthLong => MONTHS_LONG[date.month0() as usize].to_owned(),
        Token::Day => date.day().to_string(),
        Token::DayOrdinal => ordinal(date.day()),
        Token::Day2 => format!("{:02}", date.day()),
        Token::DayOfYear => date.ordinal().to_string(),
        Token::DayOfYearOrdinal => ordinal(date.ordinal()),
        Token::DayOfYear3 => format!("{:03}", date.ordinal()),
        Token::Weekday => sunday_based.to_string(),
        Token::WeekdayOrdinal => ordinal(sunday_based),
        Token::WeekdayMin => WEEKDAYS_MIN[sunday_based as usize].to_owned(),
        Token::WeekdayShort => WEEKDAYS_SHORT[sunday_based as usize].to_owned(),
        Token::WeekdayLong => WEEKDAYS_LONG[sunday_based as usize].to_owned(),
        Token::LocaleWeekday => days_after(date.weekday(), rule.first_day).to_string(),
        Token::IsoWeekday => date.weekday().number_from_monday().to_string(),
        Token::Week => rule.week_of(date).1.to_string(),
        Token::WeekOrdinal => ordinal(rule.week_of(date).1),
        Token::Week2 => format!("{:02}", rule.week_of(date).1),
        Token::IsoWeek => iso.week().to_string(),
        Token::IsoWeekOrdinal => ordinal(iso.week()),
        Token::IsoWeek2 => format!("{:02}", iso.week()),
        Token::WeekYear4 => year4(rule.week_of(date).0),
        Token::WeekYear2 => format!("{:02}", rule.week_of(date).0.rem_euclid(100)),
        Token::IsoWeekYear4 => year4(iso.year()),
        Token::IsoWeekYear2 => format!("{:02}", iso.year().rem_euclid(100)),
        Token::Hour => at.hour().to_string(),
        Token::Hour2 => format!("{:02}", at.hour()),
        Token::Hour12 => hour12.to_string(),
        Token::Hour12Two => format!("{hour12:02}"),
        Token::HourFromOne => (at.hour() + 1).to_string(),
        Token::HourFromOne2 => format!("{:02}", at.hour() + 1),
        Token::Minute => at.minute().to_string(),
        Token::Minute2 => format!("{:02}", at.minute()),
        Token::Second => at.second().to_string(),
        Token::Second2 => format!("{:02}", at.second()),
        Token::MeridiemUpper => if at.hour() < 12 { "AM" } else { "PM" }.to_owned(),
        Token::MeridiemLower => if at.hour() < 12 { "am" } else { "pm" }.to_owned(),
    }
}

/// Moment.js `YYYY`: four digits, zero-padded; longer years as they are.
fn year4(year: i32) -> String {
    if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        year.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn fmt(format: &str, d: NaiveDate) -> String {
        MomentFormat::parse(format)
            .unwrap()
            .format(d, WeekRule::MOMENT_ENGLISH)
    }

    #[test]
    fn obsidian_default_formats() {
        let d = date(2026, 12, 7);
        assert_eq!(fmt("YYYY-MM-DD", d), "2026-12-07");
        assert_eq!(fmt("gggg-[W]ww", d), "2026-W50");
        assert_eq!(fmt("YYYY-MM", d), "2026-12");
        assert_eq!(fmt("YYYY", d), "2026");
        assert_eq!(fmt("YYYY-[Q]Q", d), "2026-Q4");
    }

    #[test]
    fn every_supported_token() {
        // Monday 7 December 2026, day 341 of the year.
        let d = date(2026, 12, 7);
        let cases = [
            ("YYYY", "2026"),
            ("YY", "26"),
            ("Y", "2026"),
            ("Q", "4"),
            ("Qo", "4th"),
            ("M", "12"),
            ("Mo", "12th"),
            ("MM", "12"),
            ("MMM", "Dec"),
            ("MMMM", "December"),
            ("D", "7"),
            ("Do", "7th"),
            ("DD", "07"),
            ("DDD", "341"),
            ("DDDo", "341st"),
            ("DDDD", "341"),
            ("d", "1"),
            ("do", "1st"),
            ("dd", "Mo"),
            ("ddd", "Mon"),
            ("dddd", "Monday"),
            ("e", "1"),
            ("E", "1"),
            ("w", "50"),
            ("wo", "50th"),
            ("ww", "50"),
            ("W", "50"),
            ("Wo", "50th"),
            ("WW", "50"),
            ("gggg", "2026"),
            ("gg", "26"),
            ("GGGG", "2026"),
            ("GG", "26"),
        ];
        for (format, expected) in cases {
            assert_eq!(fmt(format, d), expected, "format {format:?}");
        }
        let early = date(2026, 2, 3);
        assert_eq!(fmt("M MM D DD DDDD", early), "2 02 3 03 034");
    }

    #[test]
    fn literals_brackets_and_escapes() {
        let d = date(2026, 12, 7);
        assert_eq!(fmt("[Week] ww [of] gggg", d), "Week 50 of 2026");
        assert_eq!(fmt("YYYY/MM/YYYY-MM-DD", d), "2026/12/2026-12-07");
        assert_eq!(fmt("dddd, MMMM Do YYYY", d), "Monday, December 7th 2026");
        assert_eq!(fmt("\\YYYY YYYY", d), "YYYY 2026");
        // An unclosed bracket, or one with another `[` inside, is literal.
        assert_eq!(fmt("[1-2", d), "[1-2");
        assert_eq!(fmt("[1[2]", d), "[12");
        assert_eq!(fmt("[]YYYY", d), "2026");
        assert_eq!(fmt("[Journal] - DD.MM.YY", d), "Journal - 07.12.26");
        assert_eq!(fmt("ggg", d), "26g");
    }

    #[test]
    fn unsupported_tokens_are_reported() {
        for (format, token) in [
            ("YYYY-MM-DD HH:mm", "HH"),
            ("hh", "hh"),
            ("YYYYY", "YYYYY"),
            ("X", "X"),
            ("gggggg", "ggggg"),
            ("A", "A"),
            // Unbracketed words hit tokens, as in Moment.js ("a" is am/pm).
            ("Journal YYYY", "a"),
        ] {
            match MomentFormat::parse(format) {
                Err(FormatError::Unsupported { token: found, .. }) => {
                    assert_eq!(found, token, "format {format:?}")
                }
                other => panic!("format {format:?} gave {other:?}"),
            }
        }
        assert!(MomentFormat::parse("[HH:mm]").is_ok());
    }

    #[test]
    fn times_only_in_templates() {
        let at = date(2026, 12, 7).and_hms_opt(0, 5, 9).unwrap();
        let fmt = |format: &str, at: NaiveDateTime| {
            MomentFormat::parse_with_time(format)
                .unwrap()
                .format_at(at, WeekRule::MOMENT_ENGLISH)
        };
        assert_eq!(fmt("YYYY-MM-DD HH:mm:ss", at), "2026-12-07 00:05:09");
        assert_eq!(fmt("H h hh k kk m s A a", at), "0 12 12 1 01 5 9 AM am");
        let afternoon = date(2026, 12, 7).and_hms_opt(13, 30, 0).unwrap();
        assert_eq!(fmt("h:mm A", afternoon), "1:30 PM");
        assert_eq!(fmt("HH kk", afternoon), "13 14");
        // Fractions of seconds and time zones are still refused.
        assert!(MomentFormat::parse_with_time("HH:mm:ss.SSS").is_err());
        assert!(MomentFormat::parse_with_time("HH:mm Z").is_err());
    }

    #[test]
    fn iso_weeks_match_chrono_for_decades() {
        let mut d = date(1990, 1, 1);
        while d < date(2061, 1, 1) {
            let iso = d.iso_week();
            assert_eq!(WeekRule::ISO.week_of(d), (iso.year(), iso.week()), "{d}");
            d = d.succ_opt().unwrap();
        }
    }

    #[test]
    fn english_locale_weeks_around_new_year() {
        let rule = WeekRule::MOMENT_ENGLISH;
        // 1 January 2026 is a Thursday: week 1 starts Sunday 28 December 2025.
        assert_eq!(rule.week_of(date(2025, 12, 27)), (2025, 52));
        assert_eq!(rule.week_of(date(2025, 12, 28)), (2026, 1));
        assert_eq!(rule.week_of(date(2026, 1, 3)), (2026, 1));
        assert_eq!(rule.week_of(date(2026, 1, 4)), (2026, 2));
        // 1 January 2027 is a Friday: week 1 starts Sunday 27 December 2026.
        assert_eq!(rule.week_of(date(2026, 12, 26)), (2026, 52));
        assert_eq!(rule.week_of(date(2026, 12, 27)), (2027, 1));
        // 1 January 2023 is a Sunday: week 1 starts that day.
        assert_eq!(rule.week_of(date(2022, 12, 31)), (2022, 53));
        assert_eq!(rule.week_of(date(2023, 1, 1)), (2023, 1));
    }

    #[test]
    fn start_of_week() {
        let monday = date(2026, 12, 7);
        assert_eq!(
            WeekRule::MOMENT_ENGLISH.start_of_week(monday),
            date(2026, 12, 6)
        );
        assert_eq!(WeekRule::ISO.start_of_week(monday), monday);
        assert_eq!(WeekRule::ISO.start_of_week(date(2026, 12, 13)), monday);
    }

    #[test]
    fn locale_weekday_counts_from_the_first_day() {
        let sunday = date(2026, 12, 6);
        let f = MomentFormat::parse("e").unwrap();
        assert_eq!(f.format(sunday, WeekRule::MOMENT_ENGLISH), "0");
        assert_eq!(f.format(sunday, WeekRule::ISO), "6");
    }
}
