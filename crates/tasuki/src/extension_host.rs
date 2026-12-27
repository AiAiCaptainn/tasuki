//! Runs extension programs and keeps their bar items (plan.md 6.10; the
//! protocol is in `crates/tasuki-extension-api/PROTOCOL.md`).
//!
//! Each running extension has a thread reading its standard output and one
//! logging its standard error. All extensions are in a Windows job object
//! that ends them when Tasuki's process ends, even if Tasuki crashes. An
//! extension can start a program outside that job when it should live on.

use eframe::egui;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tasuki_core::appearance::Colour;
use tasuki_core::extensions::ExtensionConfig;
use tasuki_extension_api::{
    Button, FromExtension, PROTOCOL_VERSION, Received, Role, ToExtension, decode, encode,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// `CREATE_NO_WINDOW`: console extensions get no console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Pauses before restarting an extension that stopped, by failure count.
const BACKOFF: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// A run at least this long resets the pause.
const HEALTHY_RUN: Duration = Duration::from_secs(300);
/// Limits that keep a misbehaving extension from swamping the bar.
const MAX_ITEMS: usize = 20;
const MAX_TEXT: usize = 200;
const MAX_LINE: u64 = 64 * 1024;

/// An item an extension shows on the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub tooltip: String,
    pub role: Role,
    /// The colour of the line around it, if it has one.
    pub outline: Option<Colour>,
}

/// What the reader thread shares with the host.
#[derive(Debug, Default)]
struct Shared {
    items: Vec<Item>,
    name: Option<String>,
    exited: bool,
}

#[derive(Debug)]
struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
    shared: Arc<Mutex<Shared>>,
    started: Instant,
}

#[derive(Debug)]
enum State {
    Off,
    Running(Running),
    /// Stopped or failed to start; starts again at `until`.
    Waiting {
        until: Instant,
        reason: String,
    },
}

#[derive(Debug)]
struct Slot {
    config: ExtensionConfig,
    state: State,
    failures: u32,
}

#[derive(Debug)]
pub struct ExtensionHost {
    ctx: egui::Context,
    job: Option<HANDLE>,
    slots: Vec<Slot>,
}

impl ExtensionHost {
    pub fn new(ctx: egui::Context, configs: &[ExtensionConfig]) -> Self {
        let mut host = Self {
            ctx,
            job: create_job(),
            slots: Vec::new(),
        };
        host.set_config(configs);
        host
    }

    /// Starts, stops and restarts extensions to match the settings.
    pub fn set_config(&mut self, configs: &[ExtensionConfig]) {
        for index in 0..self.slots.len().max(configs.len()) {
            let same = match (self.slots.get(index), configs.get(index)) {
                (Some(slot), Some(config)) => slot.config == *config,
                _ => false,
            };
            if same {
                continue;
            }
            if let Some(slot) = self.slots.get_mut(index) {
                stop(&mut slot.state);
            }
            if let Some(config) = configs.get(index) {
                let mut slot = Slot {
                    config: config.clone(),
                    state: State::Off,
                    failures: 0,
                };
                if config.enabled {
                    self.start(&mut slot);
                }
                if index < self.slots.len() {
                    self.slots[index] = slot;
                } else {
                    self.slots.push(slot);
                }
            }
        }
        self.slots.truncate(configs.len());
    }

    /// Notices stopped extensions and restarts them when their pause is
    /// over. Call it regularly.
    pub fn update(&mut self) {
        let now = Instant::now();
        for index in 0..self.slots.len() {
            let mut slot = std::mem::replace(
                &mut self.slots[index],
                Slot {
                    config: ExtensionConfig::default(),
                    state: State::Off,
                    failures: 0,
                },
            );
            match &mut slot.state {
                State::Running(running) => {
                    let exited = running
                        .shared
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .exited;
                    let status = running.child.try_wait().ok().flatten();
                    if exited || status.is_some() {
                        // Collect the exit status if the pipe closed first.
                        let status = status.or_else(|| {
                            std::thread::sleep(Duration::from_millis(20));
                            running.child.try_wait().ok().flatten()
                        });
                        let how = status.map_or_else(
                            || "its output closed".to_owned(),
                            |status| format!("it exited ({status})"),
                        );
                        if running.started.elapsed() >= HEALTHY_RUN {
                            slot.failures = 0;
                        }
                        slot.failures += 1;
                        let pause = backoff(slot.failures);
                        tracing::warn!(
                            "extension {} stopped: {how}; starting it again in {} s",
                            slot.config.program,
                            pause.as_secs()
                        );
                        stop(&mut slot.state);
                        slot.state = State::Waiting {
                            until: now + pause,
                            reason: format!("Stopped: {how}."),
                        };
                        self.ctx.request_repaint_after(pause);
                    }
                }
                State::Waiting { until, .. } if now >= *until && slot.config.enabled => {
                    self.start(&mut slot);
                }
                _ => {}
            }
            self.slots[index] = slot;
        }
    }

    fn start(&self, slot: &mut Slot) {
        match spawn(&self.ctx, &slot.config, self.job) {
            Ok(running) => {
                tracing::info!("started extension {}", slot.config.program);
                slot.state = State::Running(running);
            }
            Err(error) => {
                slot.failures += 1;
                let pause = backoff(slot.failures);
                tracing::warn!(
                    "could not start extension {}: {error}; trying again in {} s",
                    slot.config.program,
                    pause.as_secs()
                );
                slot.state = State::Waiting {
                    until: Instant::now() + pause,
                    reason: format!("Could not start: {error}."),
                };
                self.ctx.request_repaint_after(pause);
            }
        }
    }

    /// Every running extension's items, in settings order, with the
    /// extension's position.
    pub fn items(&self) -> Vec<(usize, Item)> {
        let mut all = Vec::new();
        for (index, slot) in self.slots.iter().enumerate() {
            if let State::Running(running) = &slot.state {
                let shared = running
                    .shared
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                all.extend(shared.items.iter().cloned().map(|item| (index, item)));
            }
        }
        all
    }

    /// Tells an extension one of its items was clicked.
    pub fn click(&mut self, index: usize, item: &str, button: Button) {
        if let Some(Slot {
            state: State::Running(running),
            ..
        }) = self.slots.get_mut(index)
        {
            // The click gave Tasuki the right to bring a window forward;
            // pass it on, as the extension may open something. "Any"
            // process, because the window often belongs to a program the
            // extension asks, not to the extension. It ends with the user's
            // next input.
            // SAFETY: a plain call without pointers.
            if let Err(error) = unsafe { AllowSetForegroundWindow(ASFW_ANY) } {
                tracing::debug!("could not let the extension bring a window forward: {error}");
            }
            send(
                running,
                &ToExtension::Click {
                    item: item.to_owned(),
                    button,
                },
            );
        }
    }

    /// How each extension is doing, in settings order, for the settings
    /// window.
    pub fn statuses(&self) -> Vec<String> {
        self.slots
            .iter()
            .map(|slot| match &slot.state {
                State::Off => "Off.".to_owned(),
                State::Running(running) => {
                    let shared = running
                        .shared
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    match &shared.name {
                        Some(name) => format!("Running: {name}."),
                        None => "Running.".to_owned(),
                    }
                }
                State::Waiting { until, reason } => {
                    let left = until.saturating_duration_since(Instant::now()).as_secs();
                    format!("{reason} Trying again in {left} s.")
                }
            })
            .collect()
    }

    /// Stops every extension (Tasuki is closing).
    pub fn stop_all(&mut self) {
        for slot in &mut self.slots {
            stop(&mut slot.state);
        }
    }
}

fn backoff(failures: u32) -> Duration {
    let index = (failures.max(1) - 1) as usize;
    BACKOFF[index.min(BACKOFF.len() - 1)]
}

/// Asks an extension to stop; a background thread ends it if it has not
/// stopped within a second.
fn stop(state: &mut State) {
    let State::Running(mut running) = std::mem::replace(state, State::Off) else {
        return;
    };
    send(&mut running, &ToExtension::Shutdown);
    drop(running.stdin.take());
    let spawned = std::thread::Builder::new()
        .name("extension-stop".into())
        .spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = running.child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = running.child.kill();
            let _ = running.child.wait();
        });
    if let Err(error) = spawned {
        tracing::warn!("could not stop an extension cleanly: {error}");
    }
}

fn send(running: &mut Running, message: &ToExtension) {
    if let Some(stdin) = &mut running.stdin {
        let line = format!("{}\n", encode(message));
        // A failed write means the extension is gone; that is noticed by
        // the reader.
        if stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .is_err()
        {
            running.stdin = None;
        }
    }
}

fn spawn(
    ctx: &egui::Context,
    config: &ExtensionConfig,
    job: Option<HANDLE>,
) -> std::io::Result<Running> {
    let program = Path::new(config.program.trim());
    let mut command = Command::new(program);
    command
        .args(&config.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(folder) = program.parent().filter(|folder| folder.is_dir()) {
        command.current_dir(folder);
    }
    let mut child = command.spawn()?;
    if let Some(job) = job {
        // SAFETY: both handles are live: our job and the child we just
        // started (owned by `child`).
        let assigned = unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) };
        if let Err(error) = assigned {
            tracing::debug!("could not tie the extension to Tasuki's lifetime: {error}");
        }
    }

    let label = program
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| config.program.clone());
    let shared = Arc::new(Mutex::new(Shared::default()));
    if let Some(stdout) = child.stdout.take() {
        let shared = Arc::clone(&shared);
        let ctx = ctx.clone();
        let label = label.clone();
        std::thread::Builder::new()
            .name(format!("extension-{label}"))
            .spawn(move || read_messages(stdout, &shared, &ctx, &label))?;
    }
    if let Some(stderr) = child.stderr.take() {
        let label = label.clone();
        std::thread::Builder::new()
            .name(format!("extension-{label}-log"))
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    tracing::info!("[{label}] {line}");
                }
            })?;
    }
    let mut running = Running {
        stdin: child.stdin.take(),
        child,
        shared,
        started: Instant::now(),
    };
    send(
        &mut running,
        &ToExtension::Hello {
            protocol: PROTOCOL_VERSION,
            tasuki: env!("CARGO_PKG_VERSION").to_owned(),
        },
    );
    Ok(running)
}

/// The reader thread: applies messages until the extension's output closes.
fn read_messages(stdout: impl Read, shared: &Mutex<Shared>, ctx: &egui::Context, label: &str) {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.by_ref().take(MAX_LINE).read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                tracing::warn!("[{label}] could not read its output: {error}");
                break;
            }
        }
        if !line.ends_with('\n') && line.len() as u64 >= MAX_LINE {
            tracing::warn!("[{label}] a message longer than 64 KiB was skipped");
            // Skip the rest of the line.
            let mut rest = Vec::new();
            let _ = reader.read_until(b'\n', &mut rest);
            continue;
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
        if apply(&mut shared, decode(text), label) {
            ctx.request_repaint();
        }
    }
    shared.lock().unwrap_or_else(PoisonError::into_inner).exited = true;
    ctx.request_repaint();
}

/// Applies one message. Returns whether the bar needs redrawing.
fn apply(shared: &mut Shared, received: Received<FromExtension>, label: &str) -> bool {
    match received {
        Received::Message(FromExtension::Hello { protocol, name }) => {
            tracing::info!("[{label}] says hello: \"{name}\", protocol {protocol}");
            if protocol > PROTOCOL_VERSION {
                tracing::info!(
                    "[{label}] was written for a newer protocol ({protocol}); some of it may be ignored"
                );
            }
            shared.name = (!name.trim().is_empty()).then(|| name.trim().to_owned());
            false
        }
        Received::Message(FromExtension::SetItem {
            id,
            text,
            tooltip,
            role,
            outline,
        }) => {
            // A bad colour costs the outline, not the item.
            let outline = outline.and_then(|text| {
                text.parse()
                    .inspect_err(|error| tracing::warn!("[{label}] outline: {error}"))
                    .ok()
            });
            let item = Item {
                text: shorten(&text, MAX_TEXT),
                tooltip: shorten(&tooltip, MAX_TEXT * 10),
                role,
                outline,
                id,
            };
            if let Some(old) = shared.items.iter_mut().find(|old| old.id == item.id) {
                *old = item;
            } else if shared.items.len() < MAX_ITEMS {
                shared.items.push(item);
            } else {
                tracing::warn!("[{label}] has more than {MAX_ITEMS} items; ignoring more");
                return false;
            }
            true
        }
        Received::Message(FromExtension::RemoveItem { id }) => {
            let before = shared.items.len();
            shared.items.retain(|item| item.id != id);
            shared.items.len() != before
        }
        Received::Unknown { kind } => {
            tracing::debug!("[{label}] sent a message Tasuki does not know: {kind}");
            false
        }
        Received::Invalid(reason) => {
            tracing::warn!("[{label}] sent something that is not a message: {reason}");
            false
        }
    }
}

fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// A job object that ends its processes when Tasuki's process ends. Its
/// handle is never closed: the system closes it when Tasuki exits.
fn create_job() -> Option<HANDLE> {
    // SAFETY: creates an unnamed job and sets a limit on it from a live,
    // correctly sized structure.
    unsafe {
        let job = match CreateJobObjectW(None, None) {
            Ok(job) => job,
            Err(error) => {
                tracing::warn!("could not create a job object for extensions: {error}");
                return None;
            }
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // Breaking away is opt-in (CREATE_BREAKAWAY_FROM_JOB): without it, an
        // editor or browser started by a click would be killed with Tasuki.
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        if let Err(error) = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ) {
            tracing::warn!("could not set up the extensions' job object: {error}");
            return None;
        }
        Some(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows::Win32::System::JobObjects::QueryInformationJobObject;

    fn set(id: &str, text: &str) -> Received<FromExtension> {
        Received::Message(FromExtension::SetItem {
            id: id.into(),
            text: text.into(),
            tooltip: String::new(),
            role: Role::Normal,
            outline: None,
        })
    }

    #[test]
    fn items_are_set_replaced_and_removed_in_order() {
        let mut shared = Shared::default();
        assert!(apply(&mut shared, set("a", "one"), "t"));
        assert!(apply(&mut shared, set("b", "two"), "t"));
        assert!(apply(&mut shared, set("a", "uno"), "t"));
        let texts: Vec<&str> = shared.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["uno", "two"]);
        assert!(apply(
            &mut shared,
            Received::Message(FromExtension::RemoveItem { id: "a".into() }),
            "t"
        ));
        assert!(!apply(
            &mut shared,
            Received::Message(FromExtension::RemoveItem { id: "a".into() }),
            "t"
        ));
        assert_eq!(shared.items.len(), 1);
    }

    #[test]
    fn a_bad_outline_does_not_lose_the_item() {
        let mut shared = Shared::default();
        for (id, outline) in [("good", "#4A90D9"), ("bad", "blue")] {
            let line =
                format!(r#"{{"type":"set_item","id":"{id}","text":"x","outline":"{outline}"}}"#);
            assert!(apply(&mut shared, decode(&line), "t"));
        }
        assert_eq!(shared.items[0].outline, Some(Colour::rgb(0x4A, 0x90, 0xD9)));
        assert_eq!(shared.items[1].outline, None);
    }

    #[test]
    fn limits_items_and_text() {
        let mut shared = Shared::default();
        for i in 0..MAX_ITEMS + 5 {
            apply(&mut shared, set(&i.to_string(), &"x".repeat(500)), "t");
        }
        assert_eq!(shared.items.len(), MAX_ITEMS);
        assert_eq!(shared.items[0].text.chars().count(), MAX_TEXT + 1);
    }

    #[test]
    fn backoff_grows_and_stops_growing() {
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(3), Duration::from_secs(60));
        assert_eq!(backoff(99), Duration::from_secs(300));
    }

    /// A real process: `cmd` prints messages from a file and exits.
    #[test]
    fn reads_messages_from_a_real_process() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/test-extension-host");
        std::fs::create_dir_all(&dir).unwrap();
        // `cmd`'s `type` needs a clean Windows path (no `..` or `/`).
        let messages = dir.canonicalize().unwrap().join("messages.jsonl");
        let messages = PathBuf::from(
            messages
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_owned(),
        );
        let lines = [
            r#"{"type":"hello","protocol":1,"name":"Test"}"#,
            "not json",
            r#"{"type":"set_item","id":"x","text":"From cmd","role":"attention"}"#,
        ];
        std::fs::write(&messages, lines.join("\r\n") + "\r\n").unwrap();
        let ctx = egui::Context::default();
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let config = ExtensionConfig {
            enabled: true,
            program: format!(r"{system}\System32\cmd.exe"),
            args: vec!["/c".into(), "type".into(), messages.display().to_string()],
        };
        let mut running = spawn(&ctx, &config, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let shared = running.shared.lock().unwrap();
            if shared.exited {
                assert_eq!(shared.items.len(), 1, "{shared:?}");
                assert_eq!(shared.items[0].text, "From cmd");
                assert_eq!(shared.items[0].role, Role::Attention);
                assert_eq!(shared.name.as_deref(), Some("Test"));
                break;
            }
            drop(shared);
            assert!(Instant::now() < deadline, "cmd did not finish");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = running.child.wait();
    }

    /// The job lets a program an extension starts for the user live on.
    #[test]
    fn the_job_allows_breaking_away() {
        let job = create_job().unwrap();
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: reads the limits of a live job into a structure of the
        // size given.
        unsafe {
            QueryInformationJobObject(
                Some(job),
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                None,
            )
        }
        .unwrap();
        let flags = limits.BasicLimitInformation.LimitFlags;
        assert!(flags.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK));
        assert!(flags.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE));
    }

    #[test]
    fn hello_sets_the_name() {
        let mut shared = Shared::default();
        apply(
            &mut shared,
            Received::Message(FromExtension::Hello {
                protocol: 1,
                name: " Monitor ".into(),
            }),
            "t",
        );
        assert_eq!(shared.name.as_deref(), Some("Monitor"));
    }
}
