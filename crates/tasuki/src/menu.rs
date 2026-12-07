//! Native pop-up menus. egui pop-ups cannot leave the bar's window, which is
//! only a few pixels tall, so menus use Windows' own.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_SEPARATOR, MF_STRING, PostMessageW,
    SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

/// Draws Windows' own menus dark, to match the rest of Tasuki.
///
/// Windows has no documented switch for this. Its dark menus (as in File
/// Explorer) are turned on per app by `SetPreferredAppMode`, exported from
/// uxtheme.dll by ordinal 135 only, as many apps use. It is looked up at run
/// time: if a Windows version lacks it, menus simply stay light.
pub fn use_dark_menus() {
    /// `PreferredAppMode::ForceDark`.
    const FORCE_DARK: i32 = 2;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    // SAFETY: loads a system library and looks up two exports by ordinal;
    // the library stays loaded for the life of the process.
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else {
            tracing::info!("dark menus are not available: no uxtheme.dll");
            return;
        };
        let by_ordinal = |ordinal: usize| GetProcAddress(uxtheme, PCSTR(ordinal as *const u8));
        let (Some(set_mode), Some(flush)) = (by_ordinal(135), by_ordinal(136)) else {
            tracing::info!("dark menus are not available on this Windows");
            return;
        };
        // SAFETY: on every Windows version that exports them, these
        // ordinals have these signatures.
        let set_mode: SetPreferredAppMode = std::mem::transmute(set_mode);
        let flush: FlushMenuThemes = std::mem::transmute(flush);
        set_mode(FORCE_DARK);
        flush();
    }
}

/// One menu entry.
#[derive(Debug, Clone, Copy)]
pub enum Item<'a> {
    Command { id: u32, label: &'a str },
    Separator,
}

/// Shows a menu at the mouse pointer and returns the chosen command, if any.
/// Blocks until the menu closes.
pub fn show(owner: HWND, items: &[Item<'_>]) -> Option<u32> {
    // SAFETY: the menu is created, shown and destroyed here; `owner` is the
    // bar's live window on this thread.
    unsafe {
        let menu = match CreatePopupMenu() {
            Ok(menu) => menu,
            Err(error) => {
                tracing::warn!("could not create a menu: {error}");
                return None;
            }
        };
        for item in items {
            let added = match item {
                Item::Command { id, label } => {
                    let text = HSTRING::from(*label);
                    AppendMenuW(menu, MF_STRING, *id as usize, PCWSTR(text.as_ptr()))
                }
                Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
            if let Err(error) = added {
                tracing::warn!("could not add a menu item: {error}");
            }
        }

        let mut point = POINT::default();
        if let Err(error) = GetCursorPos(&mut point) {
            tracing::warn!("could not read the mouse position: {error}");
        }
        // Without this the menu does not close when clicking elsewhere
        // (documented TrackPopupMenu behaviour).
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        if let Err(error) = DestroyMenu(menu) {
            tracing::debug!("could not destroy a menu: {error}");
        }
        u32::try_from(chosen.0).ok().filter(|&id| id != 0)
    }
}

/// Opens a file with its default app (for example `config.toml` in the
/// user's text editor), or a link such as `obsidian://...`.
pub fn shell_open(target: &std::ffi::OsStr) {
    let file = HSTRING::from(target);
    // SAFETY: asks the shell to open a file or link; no handles are kept.
    let result = unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            windows::core::w!("open"),
            &file,
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW reports success with a value above 32.
    if result.0 as isize <= 32 {
        tracing::warn!(
            "could not open {} (code {})",
            target.to_string_lossy(),
            result.0 as isize
        );
    }
}
