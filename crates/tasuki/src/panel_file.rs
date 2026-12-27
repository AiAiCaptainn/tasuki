//! `task-panel.toml`: how the task panel was left (plan.md 6.8 and 7).

use std::path::{Path, PathBuf};
use tasuki_core::panel_state::PanelState;

#[derive(Debug)]
pub struct PanelFile {
    path: PathBuf,
}

impl PanelFile {
    /// Reads the file in `dir`. A missing or broken one gives a closed panel
    /// with nothing folded; there is nothing in it worth keeping aside.
    pub fn open(dir: &Path) -> (Self, PanelState) {
        let path = dir.join("task-panel.toml");
        let state = match std::fs::read_to_string(&path) {
            Ok(text) => PanelState::from_toml(&text).unwrap_or_else(|error| {
                tracing::warn!("{} is not valid, ignoring it: {error}", path.display());
                PanelState::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => PanelState::default(),
            Err(error) => {
                tracing::error!("could not read {}: {error}", path.display());
                PanelState::default()
            }
        };
        (Self { path }, state)
    }

    /// Writes the state, through a temporary file so a crash never leaves
    /// half a file.
    pub fn save(&self, state: &PanelState) {
        let text = match state.to_toml() {
            Ok(text) => text,
            Err(error) => {
                tracing::error!("could not save the task panel's state: {error}");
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

#[cfg(test)]
mod tests {
    use super::*;
    use tasuki_core::notes::Period;

    #[test]
    fn remembers_between_runs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/test-panel-file");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, mut state) = PanelFile::open(&dir);
        assert_eq!(state, PanelState::default());
        state.open = true;
        state.fold(Period::Day, vec!["A".into()]);
        file.save(&state);
        file.save(&state);
        assert_eq!(PanelFile::open(&dir).1, state);
        std::fs::write(dir.join("task-panel.toml"), "open = [").unwrap();
        assert_eq!(PanelFile::open(&dir).1, PanelState::default());
    }
}
