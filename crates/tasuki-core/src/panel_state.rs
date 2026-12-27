//! How the task panel was left, kept between runs in `task-panel.toml`
//! (plan.md 6.8): whether it is open, and which tasks are folded.

use crate::notes::Period;
use serde::{Deserialize, Serialize};

/// Folds kept. Tasks come and go with their notes, so the oldest folds are
/// dropped rather than piling up for ever. They are not dropped as soon as
/// their task is gone: a task that is back in tomorrow's note stays folded.
const MAX_FOLDS: usize = 200;

/// A row whose subtasks are hidden, by its note's period and the texts of
/// its ancestors and itself. Line numbers change as the note is edited; this
/// mostly does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fold {
    pub period: Period,
    pub task: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelState {
    pub open: bool,
    /// Oldest first.
    folded: Vec<Fold>,
}

impl PanelState {
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }

    pub fn is_folded(&self, period: Period, task: &[String]) -> bool {
        self.position(period, task).is_some()
    }

    pub fn fold(&mut self, period: Period, task: Vec<String>) {
        if self.is_folded(period, &task) {
            return;
        }
        self.folded.push(Fold { period, task });
        let excess = self.folded.len().saturating_sub(MAX_FOLDS);
        self.folded.drain(..excess);
    }

    /// Returns whether it was folded.
    pub fn unfold(&mut self, period: Period, task: &[String]) -> bool {
        let position = self.position(period, task);
        if let Some(index) = position {
            self.folded.remove(index);
        }
        position.is_some()
    }

    fn position(&self, period: Period, task: &[String]) -> Option<usize> {
        self.folded
            .iter()
            .position(|fold| fold.period == period && fold.task == task)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(steps: &[&str]) -> Vec<String> {
        steps.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn folds_and_unfolds_per_period() {
        let mut state = PanelState::default();
        state.fold(Period::Day, task(&["A", "B"]));
        state.fold(Period::Day, task(&["A", "B"]));
        assert!(state.is_folded(Period::Day, &task(&["A", "B"])));
        assert!(!state.is_folded(Period::Week, &task(&["A", "B"])));
        assert!(!state.is_folded(Period::Day, &task(&["A"])));
        assert!(state.unfold(Period::Day, &task(&["A", "B"])));
        assert!(!state.unfold(Period::Day, &task(&["A", "B"])));
    }

    #[test]
    fn survives_the_file() {
        let mut state = PanelState {
            open: true,
            ..PanelState::default()
        };
        state.fold(Period::Day, task(&["Say \"hi\" = [x]", "é漢字 \\ #"]));
        state.fold(Period::Year, task(&["B"]));
        let text = state.to_toml().unwrap();
        assert_eq!(PanelState::from_toml(&text).unwrap(), state);
    }

    #[test]
    fn missing_values_have_defaults_and_nonsense_is_an_error() {
        assert_eq!(PanelState::from_toml("").unwrap(), PanelState::default());
        assert!(PanelState::from_toml("open = true").unwrap().open);
        assert!(PanelState::from_toml("open = \"maybe\"").is_err());
    }

    #[test]
    fn the_oldest_folds_are_dropped() {
        let mut state = PanelState::default();
        for i in 0..=MAX_FOLDS {
            state.fold(Period::Day, vec![i.to_string()]);
        }
        assert_eq!(state.folded.len(), MAX_FOLDS);
        assert!(!state.is_folded(Period::Day, &task(&["0"])));
        assert!(state.is_folded(Period::Day, &[MAX_FOLDS.to_string()]));
    }
}
