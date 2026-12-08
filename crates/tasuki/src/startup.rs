//! Process start-up: command line, data folder, logging, single instance.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

pub const USAGE: &str = "\
Usage: tasuki [--data-dir <folder>]

  --data-dir <folder>  Keep settings and logs in <folder> instead of
                       %APPDATA%\\Tasuki. Developers use a git-ignored
                       folder in the repository (AGENTS.md section 2).
  --install            Show the install window (also when the program's
                       name ends in \"setup\"); with --quiet, install
                       without asking.
  --uninstall          Uninstall Tasuki (settings are kept); with --quiet,
                       without asking.
  --version            Print the version and exit.
  --help               Print this help and exit.";

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub data_dir: Option<PathBuf>,
    pub version: bool,
    pub help: bool,
    pub install: bool,
    pub uninstall: bool,
    pub quiet: bool,
    /// Wait for this process to exit first: the Tasuki an update replaces.
    pub after: Option<u32>,
}

/// Whether this program file is a setup program (`tasuki-0.2.0-setup.exe`).
pub fn named_setup(exe: &Path) -> bool {
    exe.file_stem()
        .is_some_and(|stem| stem.to_string_lossy().to_lowercase().ends_with("setup"))
}

/// Parses the command line (without the program name).
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if let Some(value) = text.strip_prefix("--data-dir=") {
            parsed.data_dir = Some(PathBuf::from(value));
        } else {
            match text.as_ref() {
                "--data-dir" => {
                    let value = args.next().ok_or("--data-dir needs a folder")?;
                    parsed.data_dir = Some(PathBuf::from(value));
                }
                "--after" => {
                    let value = args.next().ok_or("--after needs a process id")?;
                    let pid = value
                        .to_str()
                        .and_then(|text| text.parse().ok())
                        .ok_or("--after needs a process id")?;
                    parsed.after = Some(pid);
                }
                "--install" => parsed.install = true,
                "--uninstall" => parsed.uninstall = true,
                "--quiet" => parsed.quiet = true,
                "--version" | "-V" => parsed.version = true,
                "--help" | "-h" => parsed.help = true,
                other => return Err(format!("unknown argument \"{other}\"")),
            }
        }
    }
    Ok(parsed)
}

/// The folder for settings and logs: `--data-dir`, else `%APPDATA%\Tasuki`.
/// Created if missing.
pub fn data_dir(requested: Option<PathBuf>) -> Result<PathBuf, String> {
    let dir = match requested {
        Some(dir) => dir,
        None => std::env::var_os("APPDATA")
            .map(|appdata| PathBuf::from(appdata).join("Tasuki"))
            .ok_or("APPDATA is not set; pass --data-dir")?,
    };
    fs::create_dir_all(&dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    Ok(dir)
}

/// Logs to `tasuki.log` in the data folder (and to the console in debug
/// builds). A log over 1 MB is moved to `tasuki.old.log` first.
pub fn init_logging(dir: &Path) -> Result<(), String> {
    let path = dir.join("tasuki.log");
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > 1_000_000) {
        let _ = fs::rename(&path, dir.join("tasuki.old.log"));
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("could not open {}: {error}", path.display()))?;

    let builder =
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(if cfg!(debug_assertions) {
                tracing::Level::DEBUG
            } else {
                tracing::Level::INFO
            });
    let result = if cfg!(debug_assertions) {
        builder.with_writer(Tee(Mutex::new(file))).try_init()
    } else {
        builder.with_writer(Mutex::new(file)).try_init()
    };
    result.map_err(|error| format!("could not start logging: {error}"))
}

/// Writes log lines to the file and to standard error.
struct Tee(Mutex<fs::File>);

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Tee {
    type Writer = TeeWriter<'a>;
    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter(&self.0)
    }
}

struct TeeWriter<'a>(&'a Mutex<fs::File>);

impl std::io::Write for TeeWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        match self.0.lock() {
            Ok(mut file) => file.write_all(buf).map(|()| buf.len()),
            Err(_) => Ok(buf.len()),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self.0.lock() {
            Ok(mut file) => file.flush(),
            Err(_) => Ok(()),
        }
    }
}

/// Held while this is the only Tasuki using its data folder.
#[derive(Debug)]
pub struct SingleInstance(HANDLE);

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Claims the data folder for this process. `Ok(None)` means another Tasuki
/// already uses it. Different data folders (for example a development copy)
/// may run side by side.
pub fn single_instance(dir: &Path) -> Result<Option<SingleInstance>, String> {
    let key = dir
        .canonicalize()
        .unwrap_or_else(|_| dir.to_path_buf())
        .to_string_lossy()
        .to_lowercase();
    let name = HSTRING::from(format!("Local\\Tasuki-{:016x}", fnv1a(key.as_bytes())));
    // SAFETY: creates (or opens) a named mutex; the handle is owned by the
    // returned guard.
    unsafe {
        let handle = CreateMutexW(None, true, &name)
            .map_err(|error| format!("could not check for another Tasuki: {error}"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(SingleInstance(handle)))
    }
}

/// A small stable hash, so the mutex name is the same for every build.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(OsString::from))
    }

    #[test]
    fn parses_arguments() {
        assert_eq!(args(&[]), Ok(Args::default()));
        assert_eq!(
            args(&["--data-dir", "dev-data"]).unwrap().data_dir,
            Some(PathBuf::from("dev-data"))
        );
        assert_eq!(
            args(&["--data-dir=C:\\x y"]).unwrap().data_dir,
            Some(PathBuf::from("C:\\x y"))
        );
        assert!(args(&["--version"]).unwrap().version);
        assert!(args(&["-h"]).unwrap().help);
        assert!(args(&["--data-dir"]).is_err());
        let update = args(&["--data-dir", "d", "--after", "42"]).unwrap();
        assert_eq!(update.after, Some(42));
        assert!(args(&["--after", "me"]).is_err());
        let quiet = args(&["--uninstall", "--quiet"]).unwrap();
        assert!(quiet.uninstall && quiet.quiet && !quiet.install);
        assert!(args(&["--colour"]).is_err());
    }

    #[test]
    fn setup_programs_are_known_by_name() {
        assert!(named_setup(Path::new(r"C:\D\tasuki-0.2.0-setup.exe")));
        assert!(named_setup(Path::new("TASUKI-SETUP.EXE")));
        assert!(!named_setup(Path::new(r"C:\P\Tasuki\tasuki.exe")));
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
