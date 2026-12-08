//! Installing and uninstalling Tasuki for the current user (plan.md 6.14).
//!
//! No installer toolkit: `tasuki.exe` copies itself to
//! `%LOCALAPPDATA%\Programs\Tasuki`, adds a Start menu shortcut and an entry
//! in Add/Remove Programs, all under the user's own account, so no
//! administrator rights are needed. Settings in `%APPDATA%\Tasuki` are never
//! touched.

use crate::autostart::Autostart;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, FOLDERID_UserProgramFiles, IShellLinkW, KF_FLAG_CREATE,
    SHGetKnownFolderPath, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IDYES, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

/// The bar's window title (main.rs), used to find a running copy.
const BAR_TITLE: &str = "Tasuki";
const EXE: &str = "tasuki.exe";
/// The previous program file, kept while an update switches over.
pub const OLD_EXE: &str = "tasuki.old.exe";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tasuki";
const SHORTCUT: &str = "Tasuki.lnk";

/// Installed next to the program, as the licences ask.
const LICENSE: &str = include_str!("../../../LICENSE");
const NOTICES: &str = include_str!(concat!(env!("OUT_DIR"), "/THIRD-PARTY-LICENSES.txt"));

/// The GitHub repository releases come from (`owner/name`), if this build
/// has one (plan.md 6.14).
pub fn repository() -> Option<&'static str> {
    option_env!("TASUKI_REPOSITORY").filter(|repo| !repo.is_empty())
}

/// What the installer should do besides copying the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub start_with_windows: bool,
    pub launch: bool,
    /// Also close copies running from elsewhere (a zip copy using the same
    /// settings folder would keep the installed one from starting).
    pub close_other_copies: bool,
}

/// `%LOCALAPPDATA%\Programs\Tasuki`.
pub fn install_dir() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_UserProgramFiles).map(|programs| programs.join("Tasuki"))
}

/// The installed program file.
pub fn installed_exe() -> Result<PathBuf, String> {
    install_dir().map(|dir| dir.join(EXE))
}

/// Whether this process runs from the install folder.
pub fn running_installed() -> bool {
    match (std::env::current_exe(), installed_exe()) {
        (Ok(current), Ok(installed)) => same_file(&current, &installed),
        _ => false,
    }
}

/// The version Add/Remove Programs lists, if Tasuki is installed.
pub fn installed_version() -> Option<String> {
    read_string(UNINSTALL_KEY, "DisplayVersion")
}

fn same_file(a: &Path, b: &Path) -> bool {
    let normal = |path: &Path| {
        path.canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_lowercase()
    };
    normal(a) == normal(b)
}

/// Installs (or reinstalls, or updates) this program for the current user.
/// Returns the installed program file.
pub fn install(options: Options) -> Result<PathBuf, String> {
    let dir = install_dir()?;
    let exe = dir.join(EXE);
    let current = std::env::current_exe()
        .map_err(|error| format!("could not find this program file: {error}"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    if options.close_other_copies {
        close_where(|_| true)?;
    } else {
        close_running(&exe)?;
    }
    if !same_file(&current, &exe) {
        replace_exe(&current, &exe)?;
    }
    for (name, text) in [("LICENSE", LICENSE), ("THIRD-PARTY-LICENSES.txt", NOTICES)] {
        std::fs::write(dir.join(name), text)
            .map_err(|error| format!("could not write {name}: {error}"))?;
    }
    if let Err(error) = create_shortcut(&exe) {
        // Tasuki still works without it: start it from the folder.
        tracing::warn!("could not create the Start menu shortcut: {error}");
    }
    write_uninstall_entry(&exe)?;
    let autostart = Autostart::for_exe(&exe);
    if options.start_with_windows {
        autostart.set(true)?;
    } else if registered_inside(&dir) {
        autostart.set(false)?;
    }
    tracing::info!(
        "installed Tasuki {} in {}",
        env!("CARGO_PKG_VERSION"),
        dir.display()
    );
    if options.launch {
        std::process::Command::new(&exe)
            .spawn()
            .map_err(|error| format!("installed, but could not start it: {error}"))?;
    }
    Ok(exe)
}

/// Puts `new` in place of `exe`, keeping the old one as `tasuki.old.exe`
/// until it is no longer running (a running program can be renamed but not
/// overwritten). The old one is put back if that fails.
pub fn replace_exe(new: &Path, exe: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("the program file has no folder")?;
    let old = dir.join(OLD_EXE);
    remove_old_exe(dir);
    let had_old = exe.exists();
    if had_old {
        std::fs::rename(exe, &old)
            .map_err(|error| format!("could not move the old program aside: {error}"))?;
    }
    if let Err(error) = std::fs::copy(new, exe) {
        if had_old {
            let _ = std::fs::rename(&old, exe);
        }
        return Err(format!("could not copy the new program: {error}"));
    }
    Ok(())
}

/// Deletes the program file an update left behind, once it has stopped.
pub fn remove_old_exe(dir: &Path) {
    let old = dir.join(OLD_EXE);
    if old.exists()
        && let Err(error) = std::fs::remove_file(&old)
    {
        tracing::debug!("{} is still in use: {error}", old.display());
    }
}

/// Keeps the Add/Remove Programs entry in step with the running installed
/// copy (after an update), and clears up after the update.
pub fn after_start() {
    if !running_installed() {
        return;
    }
    let Ok(exe) = installed_exe() else { return };
    if installed_version().as_deref() != Some(env!("CARGO_PKG_VERSION"))
        && let Err(error) = write_uninstall_entry(&exe)
    {
        tracing::warn!("could not update the Add/Remove Programs entry: {error}");
    }
    if let Some(dir) = exe.parent() {
        remove_old_exe(dir);
    }
}

/// The program files of the Tasuki bars running now.
pub fn running_copies() -> Vec<PathBuf> {
    bar_windows()
        .into_iter()
        .filter_map(|(_, process)| process_image(process))
        .collect()
}

/// Asks a Tasuki running from `exe` to close (its bar gets WM_CLOSE, so it
/// releases its screen space) and waits for it.
pub fn close_running(exe: &Path) -> Result<(), String> {
    close_where(|image| same_file(image, exe))
}

/// Closes the running bars whose program file passes `chosen`.
fn close_where(chosen: impl Fn(&Path) -> bool) -> Result<(), String> {
    for (hwnd, process) in bar_windows() {
        if process == std::process::id()
            || !process_image(process).is_some_and(|image| chosen(&image))
        {
            continue;
        }
        tracing::info!("asking the running Tasuki to close");
        // SAFETY: posts a message to another process's window and waits on
        // its process handle, which is closed here.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, false, process)
                .map_err(|error| format!("could not watch the running Tasuki: {error}"))?;
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            let waited = WaitForSingleObject(handle, 15_000);
            let _ = CloseHandle(handle);
            if waited != WAIT_OBJECT_0 {
                return Err("Tasuki is still running. Quit it from its menu and try again.".into());
            }
        }
    }
    Ok(())
}

/// Top-level windows titled like the bar, with their process ids.
fn bar_windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the vector below, alive for the enumeration.
        let found = unsafe { &mut *(lparam.0 as *mut Vec<(HWND, u32)>) };
        let mut buffer = [0u16; 16];
        // SAFETY: reads a window title into a buffer of the given size.
        let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        if is_bar_title(&buffer, length) {
            let mut process = 0;
            // SAFETY: reads the window's process id.
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
            found.push((hwnd, process));
        }
        BOOL(1)
    }
    let mut found: Vec<(HWND, u32)> = Vec::new();
    // SAFETY: `found` outlives the enumeration.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut found) as isize)) };
    found
}

/// Whether a window title read into `buffer` is the bar's. `length` is what
/// `GetWindowTextW` returned: other programs' windows answer the title
/// request themselves and can report more than fits in the buffer, so it is
/// never trusted to index with. (A panic here would abort the process: it
/// runs inside a Windows callback.)
fn is_bar_title(buffer: &[u16], length: i32) -> bool {
    let length = usize::try_from(length).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(&buffer[..length]) == BAR_TITLE
}

/// The program file a process runs.
fn process_image(process: u32) -> Option<PathBuf> {
    // SAFETY: opens the process for querying only, reads its image path
    // into a buffer of the given size, and closes the handle.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut buffer = vec![0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buffer[..(size as usize).min(buffer.len())],
        )))
    }
}

/// Uninstalls, after asking unless `quiet`. Settings are kept.
pub fn uninstall(quiet: bool) -> Result<(), String> {
    let dir = install_dir()?;
    let data = std::env::var_os("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join("Tasuki"))
        .map_or_else(
            || "your settings folder".to_owned(),
            |p| p.display().to_string(),
        );
    if !quiet
        && !ask(&format!(
            "Uninstall Tasuki?\n\nYour settings in {data} are kept."
        ))
    {
        return Ok(());
    }
    close_running(&dir.join(EXE))?;
    if registered_inside(&dir) {
        Autostart::for_exe(&dir.join(EXE)).set(false)?;
    }
    if let Ok(programs) = known_folder(&FOLDERID_Programs) {
        let _ = std::fs::remove_file(programs.join(SHORTCUT));
    }
    delete_tree(UNINSTALL_KEY)?;
    remove_folder_later(&dir)?;
    tracing::info!("uninstalled Tasuki from {}", dir.display());
    if !quiet {
        tell("Tasuki was uninstalled.");
    }
    Ok(())
}

/// Whether the startup entry starts a program in `dir`.
fn registered_inside(dir: &Path) -> bool {
    let dir = dir.to_string_lossy().to_lowercase();
    Autostart::registered()
        .ok()
        .flatten()
        .is_some_and(|entry| entry.to_lowercase().contains(&dir))
}

/// Deletes `dir` a moment after this process exits: a running program
/// cannot delete its own file, so a hidden `cmd` waits and then does it.
fn remove_folder_later(dir: &Path) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dir = dir.to_string_lossy();
    if dir.contains('"') || !dir.to_lowercase().ends_with("tasuki") {
        return Err(format!("refusing to delete the folder {dir}"));
    }
    std::process::Command::new("cmd.exe")
        .raw_arg(format!(
            "/d /c ping -n 4 127.0.0.1 >nul & rmdir /s /q \"{dir}\""
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
        .map_err(|error| format!("could not remove {dir}: {error}"))
}

fn write_uninstall_entry(exe: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("the program file has no folder")?;
    let quoted = format!("\"{}\"", exe.display());
    let size_kb = std::fs::metadata(exe).map_or(0, |meta| meta.len() / 1024) as u32;
    let mut strings = vec![
        ("DisplayName", "Tasuki".to_owned()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_owned()),
        ("DisplayIcon", format!("{quoted},0")),
        ("InstallLocation", dir.display().to_string()),
        ("UninstallString", format!("{quoted} --uninstall")),
        (
            "QuietUninstallString",
            format!("{quoted} --uninstall --quiet"),
        ),
    ];
    if let Some(repo) = repository() {
        strings.push(("URLInfoAbout", format!("https://github.com/{repo}")));
    }
    let numbers = [("EstimatedSize", size_kb), ("NoModify", 1), ("NoRepair", 1)];
    let key = create_key(UNINSTALL_KEY)?;
    let mut result = Ok(());
    for (name, value) in &strings {
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes: Vec<u8> = value.iter().flat_map(|c| c.to_le_bytes()).collect();
        result = result.and(set_value(key, name, REG_SZ.0, &bytes));
    }
    for (name, value) in numbers {
        result = result.and(set_value(key, name, REG_DWORD.0, &value.to_le_bytes()));
    }
    // SAFETY: closes the key opened above.
    let _ = unsafe { RegCloseKey(key) };
    result
}

fn create_key(path: &str) -> Result<HKEY, String> {
    let mut key = HKEY::default();
    // SAFETY: creates or opens a key under the user's own hive; the handle
    // is closed by the caller.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    status
        .ok()
        .map(|()| key)
        .map_err(|error| format!("could not create the registry key: {error}"))
}

fn set_value(key: HKEY, name: &str, kind: u32, data: &[u8]) -> Result<(), String> {
    // SAFETY: writes `data` to a value of an open key.
    let status = unsafe {
        RegSetValueExW(
            key,
            &HSTRING::from(name),
            None,
            windows::Win32::System::Registry::REG_VALUE_TYPE(kind),
            Some(data),
        )
    };
    status
        .ok()
        .map_err(|error| format!("could not write the registry value {name}: {error}"))
}

fn delete_tree(path: &str) -> Result<(), String> {
    // SAFETY: deletes a key (and its values) under the user's own hive.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status
        .ok()
        .map_err(|error| format!("could not remove the registry key: {error}"))
}

fn read_string(path: &str, name: &str) -> Option<String> {
    let mut buffer = vec![0u16; 256];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: reads a string value into a buffer of `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    status.ok().ok()?;
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// A Start menu shortcut to `exe`.
fn create_shortcut(exe: &Path) -> Result<(), String> {
    let link_path = known_folder(&FOLDERID_Programs)?.join(SHORTCUT);
    // SAFETY: COM is set up for this thread (a second call is harmless),
    // then a shell link object is made, filled in and saved.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| error.to_string())?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))
            .map_err(|error| error.to_string())?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
                .map_err(|error| error.to_string())?;
        }
        link.SetDescription(w!("Tasuki: keeps your day in view"))
            .map_err(|error| error.to_string())?;
        let file: IPersistFile = link.cast().map_err(|error| error.to_string())?;
        file.Save(&HSTRING::from(link_path.as_os_str()), true)
            .map_err(|error| error.to_string())
    }
}

fn known_folder(id: &GUID) -> Result<PathBuf, String> {
    // SAFETY: the returned string is copied, then freed with CoTaskMemFree
    // as the API requires.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None)
            .map_err(|error| format!("could not find a system folder: {error}"))?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as *const c_void));
        text.map(PathBuf::from)
            .map_err(|error| format!("could not read a system folder's name: {error}"))
    }
}

/// A yes/no question in a standard Windows message box.
fn ask(question: &str) -> bool {
    // SAFETY: shows a modal message box with no owner.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(question),
            w!("Tasuki"),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

/// A message in a standard Windows message box.
pub fn tell(message: &str) {
    // SAFETY: shows a modal message box with no owner.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("Tasuki"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// Waits (up to 30 seconds) for the process `pid` to exit: a restarted
/// Tasuki waits for the one it replaces.
pub fn wait_for_process(pid: u32) {
    // SAFETY: opens the process only to wait on it, then closes the handle.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return; // Already gone.
        };
        let _ = WaitForSingleObject(handle, Duration::from_secs(30).as_millis() as u32);
        let _ = CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(text: &str) -> [u16; 16] {
        let mut buffer = [0u16; 16];
        for (slot, unit) in buffer.iter_mut().zip(text.encode_utf16()) {
            *slot = unit;
        }
        buffer
    }

    #[test]
    fn bar_title_matches() {
        assert!(is_bar_title(&title(BAR_TITLE), BAR_TITLE.len() as i32));
        assert!(!is_bar_title(&title("Tasuki settings"), 15));
        assert!(!is_bar_title(&title(""), 0));
    }

    #[test]
    fn bad_title_lengths_do_not_panic() {
        // Regression: a window reported 22 characters into a 16-unit buffer,
        // and the setup program aborted before showing its window.
        assert!(!is_bar_title(&title("Some other window"), 22));
        assert!(!is_bar_title(&title(BAR_TITLE), -1));
    }
}
