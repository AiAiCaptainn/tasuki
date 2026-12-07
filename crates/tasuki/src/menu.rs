//! Native pop-up menus. egui pop-ups cannot leave the bar's window, which is
//! only a few pixels tall, so menus use Windows' own.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_SEPARATOR, MF_STRING, PostMessageW,
    SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::{HSTRING, PCWSTR};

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
