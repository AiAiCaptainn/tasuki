//! `config.toml` on disk: loading, first-run creation, and noticing edits
//! (plan.md section 7).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use tasuki_core::config::{Config, ConfigIssue};

const HEADER: &str = "\
# Tasuki settings. Edit here or in Tasuki's settings window; changes are
# picked up automatically. Times are HH:MM (24-hour).
";

/// How often the file's modification time is checked.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// The settings file and the last version of it that was read.
#[derive(Debug)]
pub struct SettingsFile {
    path: PathBuf,
    modified: Option<SystemTime>,
    last_check: Instant,
}

impl SettingsFile {
    /// Reads the file, creating it with defaults if it does not exist.
    pub fn open(dir: &Path) -> (Self, Config, Vec<ConfigIssue>) {
        let path = dir.join("config.toml");
        if !path.exists() {
            match Config::default().to_toml() {
                Ok(text) => {
                    if let Err(error) = std::fs::write(&path, format!("{HEADER}\n{text}")) {
                        tracing::warn!("could not create {}: {error}", path.display());
                    } else {
                        tracing::info!("created {}", path.display());
                    }
                }
                Err(error) => tracing::error!("could not write default settings: {error}"),
            }
        }
        let mut file = Self {
            path,
            modified: None,
            last_check: Instant::now(),
        };
        let (config, issues) = file.read();
        (file, config, issues)
    }

    /// If the file changed since it was last read, reads it again.
    pub fn reload_if_changed(&mut self) -> Option<(Config, Vec<ConfigIssue>)> {
        if self.last_check.elapsed() < CHECK_EVERY {
            return None;
        }
        self.last_check = Instant::now();
        let modified = modified(&self.path);
        if modified == self.modified {
            return None;
        }
        tracing::info!("settings changed; reloading");
        Some(self.read())
    }

    /// Reads the file again now (the menu's "Reload settings").
    pub fn reload_now(&mut self) -> (Config, Vec<ConfigIssue>) {
        tracing::info!("reloading settings");
        self.last_check = Instant::now();
        self.read()
    }

    /// Writes `config` (from the settings window), through a temporary file
    /// so a crash never leaves half a file. Comments in a hand-edited file
    /// are not kept.
    pub fn save(&mut self, config: &Config) -> Result<(), String> {
        let text = config
            .to_toml()
            .map_err(|error| format!("could not write the settings: {error}"))?;
        let temporary = self.path.with_extension("toml.new");
        std::fs::write(&temporary, format!("{HEADER}\n{text}"))
            .and_then(|()| std::fs::rename(&temporary, &self.path))
            .map_err(|error| format!("could not save {}: {error}", self.path.display()))?;
        // Our own change: no need to read it back.
        self.modified = modified(&self.path);
        tracing::info!("settings saved");
        Ok(())
    }

    fn read(&mut self) -> (Config, Vec<ConfigIssue>) {
        self.modified = modified(&self.path);
        let (config, issues) = match std::fs::read_to_string(&self.path) {
            Ok(text) => Config::load(&text),
            Err(error) => (
                Config::default(),
                vec![ConfigIssue {
                    section: "file".into(),
                    message: format!("could not be read, so defaults are used: {error}"),
                }],
            ),
        };
        for issue in &issues {
            tracing::warn!("settings: {issue}");
        }
        (config, issues)
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}
