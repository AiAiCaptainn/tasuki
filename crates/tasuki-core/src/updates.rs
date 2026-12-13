//! Updates (plan.md 6.14): settings, which GitHub release to update to, when
//! to check, and the release notes of a version from `CHANGELOG.md`.

use crate::version::Version;
use chrono::{Duration, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

/// `[updates]` in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Check once a day and install updates without asking.
    pub automatic: bool,
    pub channel: Channel,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            automatic: true,
            channel: Channel::Stable,
        }
    }
}

/// Which releases to update to. Only stable ones for now; a `Beta` that also
/// takes pre-releases can be added here later.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
}

impl Channel {
    pub const ALL: [Self; 1] = [Self::Stable];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
        }
    }

    /// Whether a release belongs to this channel.
    fn accepts(self, release: &Release) -> bool {
        match self {
            Self::Stable => !release.prerelease && !release.version.is_prerelease(),
        }
    }
}

/// A published release, from the GitHub releases API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    pub prerelease: bool,
    /// Its page on GitHub.
    pub page: String,
    pub assets: Vec<Asset>,
}

/// A file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// The fields of GitHub's release objects that Tasuki uses. Anything else
/// in the response is ignored.
#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Reads the response of `GET /repos/{owner}/{repo}/releases`. Drafts and
/// releases whose tag is not a version are left out.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let releases: Vec<ApiRelease> = serde_json::from_str(json)
        .map_err(|error| format!("GitHub's answer could not be read: {error}"))?;
    Ok(releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            Some(Release {
                version: Version::parse(&release.tag_name)?,
                tag: release.tag_name,
                prerelease: release.prerelease,
                page: release.html_url,
                assets: release
                    .assets
                    .into_iter()
                    .map(|asset| Asset {
                        name: asset.name,
                        url: asset.browser_download_url,
                        size: asset.size,
                    })
                    .collect(),
            })
        })
        .collect())
}

/// The setup program attached to a release.
pub fn setup_name(version: &Version) -> String {
    format!("tasuki-{version}-setup.exe")
}

/// The setup program's signature (Ed25519, as hex).
pub fn signature_name(version: &Version) -> String {
    format!("{}.sig", setup_name(version))
}

/// A release to update to, with the files to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub release: Release,
    pub setup: Asset,
    pub signature: Asset,
}

/// The newest release on `channel` that is newer than `current` and has a
/// setup program and its signature. Releases without them (for example
/// 0.1.0, which shipped only a zip) are passed over.
pub fn choose_update(releases: &[Release], current: &Version, channel: Channel) -> Option<Update> {
    releases
        .iter()
        .filter(|release| channel.accepts(release) && release.version > *current)
        .filter_map(|release| {
            let find = |name: String| release.assets.iter().find(|a| a.name == name).cloned();
            Some(Update {
                setup: find(setup_name(&release.version))?,
                signature: find(signature_name(&release.version))?,
                release: release.clone(),
            })
        })
        .max_by(|a, b| a.release.version.cmp(&b.release.version))
}

/// What the updater remembers, in `updates.toml` in the data folder (not a
/// setting: nothing in it is the user's to edit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateState {
    /// This installation's time of day for checking, picked at random once.
    pub check_time: NaiveTime,
    pub last_check: Option<NaiveDateTime>,
}

impl UpdateState {
    /// A new state checking at `minute_of_day` (taken modulo a day).
    pub fn new(minute_of_day: u32) -> Self {
        let minute = minute_of_day % (24 * 60);
        Self {
            check_time: NaiveTime::from_hms_opt(minute / 60, minute % 60, 0)
                .unwrap_or(NaiveTime::MIN),
            last_check: None,
        }
    }

    /// Reads `updates.toml`; `None` if it is unreadable (then a new one is
    /// made).
    pub fn from_toml(text: &str) -> Option<Self> {
        toml::from_str(text).ok()
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
}

/// When the next automatic check is due: the installation's time of day
/// after the last check. If that time passed while Tasuki was not running
/// (or there was no check yet), `catch_up` after Tasuki `started`: a random
/// delay, so computers switched on together do not all ask at once.
///
/// Never sooner than [`MIN_CHECK_INTERVAL`] after the last check, whatever
/// the clock does: GitHub refuses clients that ask too often.
pub fn next_check(
    last: Option<NaiveDateTime>,
    time_of_day: NaiveTime,
    started: NaiveDateTime,
    catch_up: Duration,
    now: NaiveDateTime,
) -> NaiveDateTime {
    // A last check in the future means the clock was put back: forget it.
    // (Comparing with the start instead made every check after Tasuki's
    // first day look like that, and it checked again every second.)
    let last = last.filter(|last| *last <= now);
    let Some(last) = last else {
        return started + catch_up;
    };
    let mut next = last.date().and_time(time_of_day);
    if next <= last {
        next += Duration::days(1);
    }
    let next = if next < started {
        started + catch_up
    } else {
        next
    };
    next.max(last + MIN_CHECK_INTERVAL)
}

/// The shortest time between two automatic checks.
pub const MIN_CHECK_INTERVAL: Duration = Duration::hours(1);

/// The notes for `version` in a Keep a Changelog file: the text under its
/// `## <version> (...)` heading, or under `## Unreleased (<version>)` for a
/// build made before the release. `None` if there is no such section.
pub fn release_notes<'a>(changelog: &'a str, version: &Version) -> Option<&'a str> {
    let mut start = None;
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("## ");
        if let Some(heading) = heading {
            if let Some(start) = start {
                return Some(changelog[start..offset].trim());
            }
            if heading_is(heading, version) {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    start.map(|start| changelog[start..].trim())
}

fn heading_is(heading: &str, version: &Version) -> bool {
    let first = heading.split_whitespace().next().unwrap_or("");
    if first.eq_ignore_ascii_case("unreleased") {
        // `Unreleased (0.2.0)`
        return heading
            .split_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .and_then(|(inside, _)| Version::parse(inside))
            .is_some_and(|named| named == *version);
    }
    Version::parse(first).is_some_and(|named| named == *version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    const RELEASES: &str = r#"[
      {"tag_name": "v0.4.0-beta.1", "prerelease": true, "draft": false,
       "html_url": "https://example.invalid/r/4b", "assets": [
         {"name": "tasuki-0.4.0-beta.1-setup.exe", "browser_download_url": "https://example.invalid/4b.exe", "size": 9},
         {"name": "tasuki-0.4.0-beta.1-setup.exe.sig", "browser_download_url": "https://example.invalid/4b.sig", "size": 128}]},
      {"tag_name": "v0.3.1", "draft": true, "assets": []},
      {"tag_name": "v0.3.0", "prerelease": false, "html_url": "https://example.invalid/r/3",
       "body": "ignored", "author": {"login": "ignored"}, "assets": [
         {"name": "tasuki-0.3.0-setup.exe", "browser_download_url": "https://example.invalid/3.exe", "size": 9000000},
         {"name": "tasuki-0.3.0-setup.exe.sig", "browser_download_url": "https://example.invalid/3.sig", "size": 128},
         {"name": "tasuki-0.3.0-windows-x64.zip", "browser_download_url": "https://example.invalid/3.zip", "size": 1}]},
      {"tag_name": "v0.2.1", "assets": [
         {"name": "tasuki-0.2.1-setup.exe", "browser_download_url": "https://example.invalid/21.exe"}]},
      {"tag_name": "nightly", "assets": []},
      {"tag_name": "v0.1.0", "assets": [
         {"name": "tasuki-0.1.0-windows-x64.zip", "browser_download_url": "https://example.invalid/1.zip"}]}
    ]"#;

    #[test]
    fn reads_github_releases() {
        let releases = parse_releases(RELEASES).unwrap();
        let tags: Vec<_> = releases.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(tags, vec!["v0.4.0-beta.1", "v0.3.0", "v0.2.1", "v0.1.0"]);
        assert_eq!(releases[1].assets[0].size, 9_000_000);
        assert!(parse_releases("{\"message\": \"rate limited\"}").is_err());
    }

    #[test]
    fn stable_takes_the_newest_complete_release() {
        let releases = parse_releases(RELEASES).unwrap();
        let update = choose_update(&releases, &v("0.2.0"), Channel::Stable).unwrap();
        assert_eq!(update.release.version, v("0.3.0"));
        assert_eq!(update.setup.url, "https://example.invalid/3.exe");
        assert_eq!(update.signature.name, "tasuki-0.3.0-setup.exe.sig");
        // Nothing newer on the channel.
        assert_eq!(choose_update(&releases, &v("0.3.0"), Channel::Stable), None);
        // 0.2.1 has no signature, so it is not offered.
        let only_unsigned = vec![releases[2].clone()];
        assert_eq!(
            choose_update(&only_unsigned, &v("0.2.0"), Channel::Stable),
            None
        );
    }

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn checks_once_a_day_at_the_installations_time() {
        let time = NaiveTime::from_hms_opt(14, 37, 0).unwrap();
        let catch_up = Duration::minutes(23);
        // Running all along: the next day's time.
        assert_eq!(
            next_check(
                Some(at(8, 14, 37)),
                time,
                at(8, 9, 0),
                catch_up,
                at(8, 14, 37)
            ),
            at(9, 14, 37)
        );
        // Started in the morning after yesterday's check: this afternoon.
        assert_eq!(
            next_check(
                Some(at(7, 14, 37)),
                time,
                at(8, 9, 0),
                catch_up,
                at(8, 9, 0)
            ),
            at(8, 14, 37)
        );
        // A late check (after catching up) still moves to the set time.
        assert_eq!(
            next_check(
                Some(at(8, 18, 0)),
                time,
                at(8, 18, 0),
                catch_up,
                at(8, 18, 0)
            ),
            at(9, 14, 37)
        );
        // Off at that time: catch up a while after starting.
        assert_eq!(
            next_check(
                Some(at(6, 14, 37)),
                time,
                at(8, 9, 0),
                catch_up,
                at(8, 9, 0)
            ),
            at(8, 9, 23)
        );
        assert_eq!(
            next_check(None, time, at(8, 9, 0), catch_up, at(8, 9, 0)),
            at(8, 9, 23)
        );
        // A last check in the future (clock put back) is ignored.
        assert_eq!(
            next_check(Some(at(20, 0, 0)), time, at(8, 9, 0), catch_up, at(8, 9, 5)),
            at(8, 9, 23)
        );
    }

    #[test]
    fn keeps_the_schedule_after_days_of_running() {
        // Regression: running since the 1st, a check on the 4th was taken
        // for a clock change, so the next check was always the long-past
        // catch-up time, and Tasuki checked every second until GitHub
        // refused it.
        let time = NaiveTime::from_hms_opt(14, 37, 0).unwrap();
        let catch_up = Duration::minutes(23);
        let started = at(1, 9, 0);
        assert_eq!(
            next_check(Some(at(4, 16, 0)), time, started, catch_up, at(4, 16, 0)),
            at(5, 14, 37)
        );
    }

    #[test]
    fn never_checks_twice_within_an_hour() {
        // A catch-up check just before the set time does not check again
        // at the set time.
        let time = NaiveTime::from_hms_opt(9, 30, 0).unwrap();
        let catch_up = Duration::minutes(5);
        assert_eq!(
            next_check(Some(at(8, 9, 5)), time, at(8, 9, 0), catch_up, at(8, 9, 5)),
            at(8, 10, 5)
        );
    }

    const CHANGELOG: &str = "\
# Changelog

Intro.

## Unreleased (0.3.0)

### Added

- Something new.

## 0.2.0 (2026-12-20)

### Added

- Task panel editing.
  - Nested item.

## 0.1.0 (2026-12-07)

First release.
";

    #[test]
    fn finds_a_versions_release_notes() {
        assert_eq!(
            release_notes(CHANGELOG, &v("0.2.0")),
            Some("### Added\n\n- Task panel editing.\n  - Nested item.")
        );
        assert_eq!(
            release_notes(CHANGELOG, &v("0.3.0")),
            Some("### Added\n\n- Something new.")
        );
        assert_eq!(
            release_notes(CHANGELOG, &v("0.1.0")),
            Some("First release.")
        );
        assert_eq!(release_notes(CHANGELOG, &v("0.1.1")), None);
        assert_eq!(
            release_notes("## 1.0.0\r\nCRLF\r\n", &v("1.0.0")),
            Some("CRLF")
        );
    }

    #[test]
    fn state_round_trips() {
        let mut state = UpdateState::new(14 * 60 + 37 + 24 * 60);
        assert_eq!(
            state.check_time,
            NaiveTime::from_hms_opt(14, 37, 0).unwrap()
        );
        state.last_check = Some(at(8, 14, 37));
        let text = state.to_toml().unwrap();
        assert_eq!(UpdateState::from_toml(&text), Some(state));
        assert_eq!(UpdateState::from_toml("check_time = 5"), None);
    }

    #[test]
    fn settings_default_to_automatic_stable() {
        let settings: UpdateSettings = toml::from_str("").unwrap();
        assert_eq!(settings, UpdateSettings::default());
        assert!(settings.automatic);
        let off: UpdateSettings =
            toml::from_str("automatic = false\nchannel = \"stable\"").unwrap();
        assert!(!off.automatic);
        assert!(toml::from_str::<UpdateSettings>("channel = \"nightly\"").is_err());
    }
}
