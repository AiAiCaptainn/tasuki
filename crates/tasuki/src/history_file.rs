//! `chores-done.toml`: chores marked done by hand (plan.md 6.7 and 7).

use std::path::{Path, PathBuf};
use tasuki_core::chores::ChoreHistory;

#[derive(Debug)]
pub struct HistoryFile {
    path: PathBuf,
}

impl HistoryFile {
    /// Reads the file in `dir`; a missing file is an empty history. A broken
    /// one is kept aside (never overwritten) and the history starts empty.
    pub fn open(dir: &Path) -> (Self, ChoreHistory) {
        let path = dir.join("chores-done.toml");
        let history = match std::fs::read_to_string(&path) {
            Ok(text) => match ChoreHistory::from_toml(&text) {
                Ok(history) => history,
                Err(error) => {
                    let aside = path.with_extension("toml.broken");
                    tracing::error!(
                        "{} is not valid ({error}); moving it to {}",
                        path.display(),
                        aside.display()
                    );
                    if let Err(error) = std::fs::rename(&path, &aside) {
                        tracing::error!("could not move it: {error}");
                    }
                    ChoreHistory::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => ChoreHistory::default(),
            Err(error) => {
                tracing::error!("could not read {}: {error}", path.display());
                ChoreHistory::default()
            }
        };
        (Self { path }, history)
    }

    /// Writes the history, through a temporary file so a crash never leaves
    /// half a file.
    pub fn save(&self, history: &ChoreHistory) {
        let text = match history.to_toml() {
            Ok(text) => text,
            Err(error) => {
                tracing::error!("could not save chore marks: {error}");
                return;
            }
        };
        let temporary = self.path.with_extension("toml.new");
        let result =
            std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &self.path));
        if let Err(error) = result {
            tracing::error!("could not save {}: {error}", self.path.display());
        }
    }
}
