//! Keeps the current period notes and recent daily notes read, on a
//! background thread, and works out the current task and chore lamps from
//! them (plan.md 6.4, 6.5 and 6.7).
//!
//! The thread polls modification times instead of using a file-system
//! watcher: the current notes every couple of seconds, the older daily
//! notes (for chores) once a minute. That needs no extra dependency, copes
//! with synced folders, and picks up midnight at the same time.

use chrono::{Local, NaiveDate};
use eframe::egui;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tasuki_core::chores::{ChoreHistory, ChoreSettings, ChoreStatus, last_done};
use tasuki_core::notes::{NotesSettings, Period};
use tasuki_core::tasks::current_task_chain;

/// How often the current period notes are checked.
const TICK: Duration = Duration::from_secs(2);
/// How often the older daily notes (searched for chores) are checked.
const FULL_CHECK_EVERY: Duration = Duration::from_secs(60);

/// What the bar shows from the notes.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// Whether a notes root is set (otherwise note features are off).
    pub has_root: bool,
    /// The current period notes: path and text (`None`: not created yet).
    pub notes: BTreeMap<Period, (PathBuf, Option<String>)>,
    /// Today's current task, outermost first.
    pub current_task: Option<Vec<String>>,
    /// Every chore with its state, in settings order.
    pub chores: Vec<(String, ChoreStatus)>,
}

enum Message {
    Settings(Box<(NotesSettings, ChoreSettings)>),
    History(ChoreHistory),
    /// Check the files now (after Tasuki itself wrote one).
    Refresh,
}

/// The handle the UI keeps. Dropping it stops the thread.
#[derive(Debug)]
pub struct NotesWatch {
    snapshot: Arc<Mutex<Snapshot>>,
    sender: Sender<Message>,
}

impl NotesWatch {
    pub fn start(
        ctx: egui::Context,
        notes: NotesSettings,
        chores: ChoreSettings,
        history: ChoreHistory,
    ) -> Self {
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let (sender, receiver) = mpsc::channel();
        let worker = Worker {
            ctx,
            receiver,
            snapshot: Arc::clone(&snapshot),
            notes,
            chores,
            history,
            files: HashMap::new(),
            failed: HashSet::new(),
            today: None,
            last_full_check: None,
        };
        let spawned = thread::Builder::new()
            .name("notes".into())
            .spawn(move || worker.run());
        if let Err(error) = spawned {
            tracing::error!("could not start reading notes: {error}");
        }
        Self { snapshot, sender }
    }

    /// The latest snapshot.
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_settings(&self, notes: NotesSettings, chores: ChoreSettings) {
        self.send(Message::Settings(Box::new((notes, chores))));
    }

    pub fn set_history(&self, history: ChoreHistory) {
        self.send(Message::History(history));
    }

    /// Shows a note's new text at once after Tasuki wrote it, so the panel
    /// does not flick back to the old text until the thread has read it
    /// again. Call [`Self::refresh_now`] too, for everything worked out
    /// from it.
    pub fn note_written(&self, path: &Path, text: String) {
        let mut snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, content)) = snapshot
            .notes
            .values_mut()
            .find(|(note, _)| note.as_path() == path)
        {
            *content = Some(text);
        }
    }

    /// Checks the notes straight away instead of at the next tick.
    pub fn refresh_now(&self) {
        self.send(Message::Refresh);
    }

    fn send(&self, message: Message) {
        if self.sender.send(message).is_err() {
            tracing::warn!("the notes thread has stopped");
        }
    }
}

/// A file as last read.
struct File {
    modified: Option<SystemTime>,
    content: Option<String>,
}

struct Worker {
    ctx: egui::Context,
    receiver: Receiver<Message>,
    snapshot: Arc<Mutex<Snapshot>>,
    notes: NotesSettings,
    chores: ChoreSettings,
    history: ChoreHistory,
    files: HashMap<PathBuf, File>,
    /// Files whose last read failed, so the warning is logged once.
    failed: HashSet<PathBuf>,
    today: Option<NaiveDate>,
    last_full_check: Option<Instant>,
}

impl Worker {
    fn run(mut self) {
        let mut changed = true;
        loop {
            if self.update() || changed {
                self.publish();
            }
            changed = false;
            match self.receiver.recv_timeout(TICK) {
                Ok(message) => {
                    self.apply(message);
                    changed = true;
                    while let Ok(message) = self.receiver.try_recv() {
                        self.apply(message);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn apply(&mut self, message: Message) {
        match message {
            Message::Settings(settings) => {
                let (notes, chores) = *settings;
                self.notes = notes;
                self.chores = chores;
                // Different folders or formats: check everything again.
                self.last_full_check = None;
            }
            Message::History(history) => self.history = history,
            Message::Refresh => {}
        }
    }

    /// Re-reads changed files. Returns whether anything changed.
    fn update(&mut self) -> bool {
        let today = Local::now().date_naive();
        let mut changed = self.today != Some(today);
        if changed {
            self.today = Some(today);
            self.last_full_check = None;
        }
        for period in Period::ALL {
            if let Some(path) = self.path(period, today) {
                changed |= self.refresh(&path);
            }
        }
        let full = self
            .last_full_check
            .is_none_or(|at| at.elapsed() >= FULL_CHECK_EVERY);
        if full {
            self.last_full_check = Some(Instant::now());
            let wanted = self.wanted_paths(today);
            for path in &wanted {
                changed |= self.refresh(path);
            }
            // Forget files no longer needed (yesterday's window, old
            // settings).
            self.files.retain(|path, _| wanted.contains(path));
            self.failed.retain(|path| wanted.contains(path));
        }
        changed
    }

    fn path(&self, period: Period, date: NaiveDate) -> Option<PathBuf> {
        // Broken settings were turned off when loaded (NotesSettings::sanitize).
        self.notes.note_path(period, date).ok().flatten()
    }

    /// The current period notes plus the daily notes searched for chores.
    fn wanted_paths(&self, today: NaiveDate) -> HashSet<PathBuf> {
        let mut wanted: HashSet<PathBuf> = Period::ALL
            .into_iter()
            .filter_map(|period| self.path(period, today))
            .collect();
        if !self.chores.list.is_empty() {
            wanted.extend(
                self.daily_dates(today)
                    .filter_map(|date| self.path(Period::Day, date)),
            );
        }
        wanted
    }

    /// Today and the look-back days before it.
    fn daily_dates(&self, today: NaiveDate) -> impl Iterator<Item = NaiveDate> + use<> {
        let days = self.chores.lookback_days;
        (0..=days).filter_map(move |back| today.checked_sub_days(chrono::Days::new(back.into())))
    }

    /// Reads `path` again if its modification time changed. Returns whether
    /// what we hold for it changed.
    fn refresh(&mut self, path: &Path) -> bool {
        let modified = match std::fs::metadata(path) {
            Ok(metadata) => metadata.modified().ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.warn_once(path, &error);
                return false;
            }
        };
        if let Some(file) = self.files.get(path)
            && file.modified == modified
            && (modified.is_some() || file.content.is_none())
        {
            return false;
        }
        let content = if modified.is_some() {
            match read_note(path) {
                Ok(content) => content,
                Err(error) => {
                    self.warn_once(path, &error);
                    return false;
                }
            }
        } else {
            None
        };
        self.failed.remove(path);
        let old = self.files.insert(
            path.to_owned(),
            File {
                modified,
                content: content.clone(),
            },
        );
        old.is_none_or(|old| old.content != content)
    }

    fn warn_once(&mut self, path: &Path, error: &io::Error) {
        if self.failed.insert(path.to_owned()) {
            tracing::warn!("could not read {}: {error}", path.display());
        }
    }

    fn content(&self, path: &Path) -> Option<&String> {
        self.files.get(path).and_then(|file| file.content.as_ref())
    }

    fn publish(&self) {
        let today = self.today.unwrap_or_else(|| Local::now().date_naive());
        let notes: BTreeMap<Period, (PathBuf, Option<String>)> = Period::ALL
            .into_iter()
            .filter_map(|period| {
                let path = self.path(period, today)?;
                let content = self.content(&path).cloned();
                Some((period, (path, content)))
            })
            .collect();
        let current_task = notes
            .get(&Period::Day)
            .and_then(|(_, content)| content.as_deref())
            .and_then(current_task_chain);

        let daily: BTreeMap<NaiveDate, String> = self
            .daily_dates(today)
            .filter_map(|date| {
                let path = self.path(Period::Day, date)?;
                Some((date, self.content(&path)?.clone()))
            })
            .collect();
        let chores = self
            .chores
            .list
            .iter()
            .map(|chore| {
                let marked = self.history.dates(&chore.name);
                let done = last_done(chore, today, self.chores.lookback_days, &daily, &marked);
                (chore.name.clone(), ChoreStatus::new(chore, done, today))
            })
            .collect();

        let snapshot = Snapshot {
            has_root: self.notes.root.is_some(),
            notes,
            current_task,
            chores,
        };
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = snapshot;
        self.ctx.request_repaint();
    }
}

/// Reads a note as text, `None` if it does not exist. Windows' default
/// sharing lets the editor keep writing meanwhile; a file locked outright
/// (for example by a sync tool) is retried a few times.
fn read_note(path: &Path) -> io::Result<Option<String>> {
    /// ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    const LOCKED: [i32; 2] = [32, 33];
    let mut delay = Duration::from_millis(50);
    let mut attempt = 0;
    loop {
        match std::fs::read(path) {
            Ok(bytes) => return Ok(Some(decode(bytes))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error)
                if attempt < 3 && error.raw_os_error().is_some_and(|c| LOCKED.contains(&c)) =>
            {
                thread::sleep(delay);
                delay *= 3;
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// UTF-8, without a byte-order mark; invalid bytes become `�` rather than
/// hiding the whole note.
fn decode(bytes: Vec<u8>) -> String {
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    };
    match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bom_and_bad_bytes() {
        assert_eq!(decode(b"\xEF\xBB\xBF- [ ] a".to_vec()), "- [ ] a");
        assert_eq!(decode(b"a\xFFb".to_vec()), "a\u{FFFD}b");
    }

    #[test]
    fn missing_note_is_none() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-note.md");
        assert!(matches!(read_note(&path), Ok(None)));
    }
}
