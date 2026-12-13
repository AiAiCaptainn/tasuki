//! Checking for, downloading and switching to new releases (plan.md 6.14).
//!
//! A background thread keeps the schedule (once a day, at this
//! installation's own time), asks GitHub, downloads the setup program and
//! checks its signature. The UI thread switches over when Tasuki is idle,
//! or at once when the user asked for the update.

use crate::{http, install, signature};
use chrono::{Local, NaiveDateTime};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tasuki_core::updates::{self, Update, UpdateSettings, UpdateState};
use tasuki_core::version::Version;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

const STATE_FILE: &str = "updates.toml";
const DOWNLOADS: &str = "updates";
/// Larger answers or downloads than these are refused.
const LIST_LIMIT: usize = 4 << 20;
const SETUP_LIMIT: usize = 200 << 20;
const SIGNATURE_LIMIT: usize = 4 << 10;
/// After a failed automatic check, try again this much later.
const RETRY: chrono::Duration = chrono::Duration::hours(1);

/// What the updater is doing, for the settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Box<Update>),
    Downloading {
        version: Version,
        received: usize,
        total: u64,
    },
    /// Downloaded and checked, waiting to be switched to.
    Ready {
        version: Version,
        exe: PathBuf,
        /// The user asked for it: switch at once, not when idle.
        now: bool,
    },
    Failed(String),
}

/// Why this copy cannot update itself, if it cannot.
pub fn unsupported() -> Option<&'static str> {
    if cfg!(debug_assertions) {
        Some("Development builds do not update themselves.")
    } else if install::repository().is_none() {
        Some("This build was not made by Tasuki's release workflow, so it does not update itself.")
    } else if !signature::has_key() {
        Some("This build has no release key, so it cannot check updates.")
    } else if !install::running_installed() {
        Some(
            "This copy is not installed, so it cannot update itself. Install it with the \
             setup program from the releases page.",
        )
    } else {
        None
    }
}

/// The running version.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version {
        major: 0,
        minor: 0,
        patch: 0,
        pre: Vec::new(),
    })
}

#[derive(Debug)]
struct Shared {
    status: Status,
    last_check: Option<NaiveDateTime>,
}

enum Command {
    CheckNow,
    Install,
    Settings(UpdateSettings),
}

/// The handle the UI keeps. Dropping it stops the thread.
#[derive(Debug)]
pub struct Updater {
    shared: Arc<Mutex<Shared>>,
    sender: Sender<Command>,
}

impl Updater {
    pub fn start(ctx: egui::Context, data_dir: &Path, settings: UpdateSettings) -> Self {
        let state_path = data_dir.join(STATE_FILE);
        let state = load_state(&state_path);
        let shared = Arc::new(Mutex::new(Shared {
            status: Status::Idle,
            last_check: state.last_check,
        }));
        let (sender, receiver) = mpsc::channel();
        let worker = Worker {
            ctx,
            receiver,
            shared: Arc::clone(&shared),
            settings,
            state,
            state_path,
            downloads: data_dir.join(DOWNLOADS),
            started: Local::now().naive_local(),
            // Between 1 and 60 minutes after starting.
            catch_up: chrono::Duration::minutes(1 + i64::from(random_u32() % 60)),
            retry_at: None,
        };
        let spawned = std::thread::Builder::new()
            .name("updates".into())
            .spawn(move || worker.run());
        if let Err(error) = spawned {
            tracing::error!("could not start the updater: {error}");
        }
        Self { shared, sender }
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn last_check(&self) -> Option<NaiveDateTime> {
        self.lock().last_check
    }

    pub fn check_now(&self) {
        self.send(Command::CheckNow);
    }

    /// Downloads the update found by the last check and switches to it.
    pub fn install(&self) {
        self.send(Command::Install);
    }

    pub fn set_settings(&self, settings: UpdateSettings) {
        self.send(Command::Settings(settings));
    }

    /// The downloaded update, if one is waiting, and whether the user asked
    /// for it (switch at once).
    pub fn ready(&self) -> Option<(PathBuf, bool)> {
        match &self.lock().status {
            Status::Ready { exe, now, .. } => Some((exe.clone(), *now)),
            _ => None,
        }
    }

    /// Switching to the update failed: report it, and do not try again until
    /// the next check.
    pub fn switch_failed(&self, error: String) {
        tracing::error!("could not switch to the update: {error}");
        self.lock().status = Status::Failed(format!("Could not install the update: {error}"));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, command: Command) {
        if self.sender.send(command).is_err() {
            tracing::warn!("the updater has stopped");
        }
    }
}

/// Puts the downloaded program in place of the running one and starts it;
/// the caller then closes this one. The new process waits for this one to
/// exit before it docks (`--after`).
pub fn switch_to(downloaded: &Path) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("could not find this program file: {error}"))?;
    install::replace_exe(downloaded, &exe)?;
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    let mut old = std::env::args_os().skip(1);
    while let Some(arg) = old.next() {
        // A previous restart's `--after` is not passed on.
        if arg == "--after" {
            old.next();
            continue;
        }
        args.push(arg);
    }
    args.push("--after".into());
    args.push(std::process::id().to_string().into());
    match std::process::Command::new(&exe).args(&args).spawn() {
        Ok(_) => {
            tracing::info!("switched to the update; restarting");
            Ok(())
        }
        Err(error) => {
            // Put the running version back in place.
            let old = exe.with_file_name(install::OLD_EXE);
            let _ = std::fs::remove_file(&exe);
            let _ = std::fs::rename(&old, &exe);
            Err(format!("could not start the new version: {error}"))
        }
    }
}

struct Worker {
    ctx: egui::Context,
    receiver: Receiver<Command>,
    shared: Arc<Mutex<Shared>>,
    settings: UpdateSettings,
    state: UpdateState,
    state_path: PathBuf,
    downloads: PathBuf,
    started: NaiveDateTime,
    catch_up: chrono::Duration,
    retry_at: Option<NaiveDateTime>,
}

impl Worker {
    fn run(mut self) {
        // Downloads from an earlier run were either installed or are stale.
        let _ = std::fs::remove_dir_all(&self.downloads);
        loop {
            let due = self.due();
            let now = Local::now().naive_local();
            let wait = due
                .map(|due| (due - now).to_std().unwrap_or_default())
                .unwrap_or(Duration::MAX)
                .clamp(Duration::from_secs(1), Duration::from_secs(60));
            match self.receiver.recv_timeout(wait) {
                Ok(Command::CheckNow) => {
                    self.check();
                }
                Ok(Command::Install) => {
                    let available = match &self.lock().status {
                        Status::Available(update) => Some((**update).clone()),
                        _ => None,
                    };
                    if let Some(update) = available {
                        self.download(&update, true);
                    }
                }
                Ok(Command::Settings(settings)) => self.settings = settings,
                Err(RecvTimeoutError::Timeout) => {
                    if due.is_some_and(|due| Local::now().naive_local() >= due)
                        && let Some(update) = self.check()
                    {
                        self.download(&update, false);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// When the next automatic check is due, if checks are automatic and
    /// nothing is waiting to be installed.
    fn due(&self) -> Option<NaiveDateTime> {
        if !self.settings.automatic || unsupported().is_some() {
            return None;
        }
        if matches!(
            self.lock().status,
            Status::Ready { .. } | Status::Downloading { .. }
        ) {
            return None;
        }
        // After a failure, the schedule's time has passed: try again later.
        Some(self.retry_at.unwrap_or_else(|| {
            updates::next_check(
                self.state.last_check,
                self.state.check_time,
                self.started,
                self.catch_up,
                Local::now().naive_local(),
            )
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_status(&self, status: Status) {
        self.lock().status = status;
        self.ctx.request_repaint();
    }

    /// Asks GitHub for the releases. Returns the update to install, if any.
    fn check(&mut self) -> Option<Update> {
        let Some(repo) = install::repository() else {
            self.set_status(Status::Failed(
                "This build does not know where Tasuki's releases are.".into(),
            ));
            return None;
        };
        self.set_status(Status::Checking);
        let url = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
        let result = http::get(
            &url,
            &user_agent(),
            &[
                "Accept: application/vnd.github+json",
                "X-GitHub-Api-Version: 2022-11-28",
            ],
            LIST_LIMIT,
            |_| {},
        )
        .and_then(|body| {
            let text = String::from_utf8(body).map_err(|_| "GitHub's answer is not text")?;
            updates::parse_releases(&text)
        });
        let now = Local::now().naive_local();
        match result {
            Ok(releases) => {
                self.retry_at = None;
                self.state.last_check = Some(now);
                self.save_state();
                self.lock().last_check = Some(now);
                let update =
                    updates::choose_update(&releases, &current_version(), self.settings.channel);
                match &update {
                    Some(update) => {
                        tracing::info!("update available: {}", update.release.version);
                        self.set_status(Status::Available(Box::new(update.clone())));
                    }
                    None => {
                        tracing::info!("no update available");
                        self.set_status(Status::UpToDate);
                    }
                }
                update
            }
            Err(error) => {
                tracing::warn!("could not check for updates: {error}");
                self.retry_at = Some(now + RETRY);
                self.set_status(Status::Failed(format!(
                    "Could not check for updates: {error}"
                )));
                None
            }
        }
    }

    /// Downloads the update and checks its signature.
    fn download(&mut self, update: &Update, now: bool) {
        if let Some(reason) = unsupported() {
            self.set_status(Status::Failed(reason.into()));
            return;
        }
        let version = update.release.version.clone();
        tracing::info!("downloading Tasuki {version}");
        self.set_status(Status::Downloading {
            version: version.clone(),
            received: 0,
            total: update.setup.size,
        });
        let result = self.fetch(update);
        match result {
            Ok(exe) => {
                tracing::info!("Tasuki {version} downloaded and checked");
                self.set_status(Status::Ready { version, exe, now });
            }
            Err(error) => {
                tracing::warn!("could not download the update: {error}");
                self.retry_at = Some(Local::now().naive_local() + RETRY);
                self.set_status(Status::Failed(format!(
                    "Could not download the update: {error}"
                )));
            }
        }
    }

    fn fetch(&self, update: &Update) -> Result<PathBuf, String> {
        let agent = user_agent();
        let version = update.release.version.clone();
        let total = update.setup.size;
        let signature = http::get(&update.signature.url, &agent, &[], SIGNATURE_LIMIT, |_| {})?;
        let mut last_shown = 0;
        let setup = http::get(&update.setup.url, &agent, &[], SETUP_LIMIT, |received| {
            // A repaint per megabyte is plenty.
            if received - last_shown >= 1 << 20 {
                last_shown = received;
                self.set_status(Status::Downloading {
                    version: version.clone(),
                    received,
                    total,
                });
            }
        })?;
        signature::verify(&setup, &signature)?;
        std::fs::create_dir_all(&self.downloads)
            .map_err(|error| format!("could not create {}: {error}", self.downloads.display()))?;
        let path = self
            .downloads
            .join(updates::setup_name(&update.release.version));
        std::fs::write(&path, &setup)
            .map_err(|error| format!("could not save {}: {error}", path.display()))?;
        Ok(path)
    }

    fn save_state(&self) {
        let result = self
            .state
            .to_toml()
            .map_err(|error| error.to_string())
            .and_then(|text| {
                std::fs::write(&self.state_path, text).map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            tracing::warn!("could not save {}: {error}", self.state_path.display());
        }
    }
}

/// Reads `updates.toml`, or makes a new one with a random time of day.
fn load_state(path: &Path) -> UpdateState {
    if let Some(state) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| UpdateState::from_toml(&text))
    {
        return state;
    }
    let state = UpdateState::new(random_u32());
    match state.to_toml() {
        Ok(text) => {
            if let Err(error) = std::fs::write(path, text) {
                tracing::warn!("could not save {}: {error}", path.display());
            }
        }
        Err(error) => tracing::warn!("could not save the update state: {error}"),
    }
    state
}

/// A generic client name; nothing about the user (AGENTS.md section 3).
fn user_agent() -> String {
    format!("Tasuki/{}", env!("CARGO_PKG_VERSION"))
}

/// A random number from Windows' generator (no new dependency). Falls back
/// to the clock if that fails: it only spreads checks out.
fn random_u32() -> u32 {
    let mut bytes = [0u8; 4];
    // SAFETY: fills a buffer from the system's random number generator.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_ok() {
        u32::from_le_bytes(bytes)
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.subsec_nanos())
    }
}

/// The running version's section of `CHANGELOG.md`, built into the program.
pub fn release_notes() -> Option<&'static str> {
    const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
    updates::release_notes(CHANGELOG, &current_version())
}
