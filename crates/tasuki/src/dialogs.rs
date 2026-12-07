//! Windows' own folder and file pickers (the common item dialog), for the
//! settings window.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};
use windows::core::{BOOL, HSTRING, w};

/// What to pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Folder,
    /// A Markdown note.
    Note,
    /// A sound file.
    Sound,
    /// A program (an extension).
    Program,
}

/// Shows the picker over `owner`, starting in `start` if it exists.
/// Returns `None` when cancelled. Blocks until the dialog closes.
pub fn pick(owner: Option<HWND>, what: Pick, start: Option<&Path>) -> Option<PathBuf> {
    match show(owner, what, start) {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!("could not show the {what:?} picker: {error}");
            None
        }
    }
}

fn show(
    owner: Option<HWND>,
    what: Pick,
    start: Option<&Path>,
) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: COM calls on the UI thread with live interfaces; the returned
    // path string is freed with CoTaskMemFree as documented.
    unsafe {
        // The UI thread is already single-threaded COM (winit sets it up for
        // drag and drop); this only matters if it is not.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        match what {
            Pick::Folder => options |= FOS_PICKFOLDERS,
            Pick::Note | Pick::Sound | Pick::Program => {
                options |= FOS_FILEMUSTEXIST;
                let wanted = match what {
                    Pick::Note => COMDLG_FILTERSPEC {
                        pszName: w!("Markdown notes"),
                        pszSpec: w!("*.md"),
                    },
                    Pick::Sound => COMDLG_FILTERSPEC {
                        pszName: w!("Sounds"),
                        pszSpec: w!("*.mp3;*.wav;*.m4a;*.wma;*.flac"),
                    },
                    _ => COMDLG_FILTERSPEC {
                        pszName: w!("Programs"),
                        pszSpec: w!("*.exe;*.cmd;*.bat"),
                    },
                };
                let filters = [
                    wanted,
                    COMDLG_FILTERSPEC {
                        pszName: w!("All files"),
                        pszSpec: w!("*.*"),
                    },
                ];
                dialog.SetFileTypes(&filters)?;
            }
        }
        dialog.SetOptions(options)?;
        if let Some(start) = start.filter(|start| start.is_dir()) {
            let folder: windows::core::Result<IShellItem> =
                SHCreateItemFromParsingName(&HSTRING::from(start.as_os_str()), None);
            if let Ok(folder) = folder {
                dialog.SetFolder(&folder)?;
            }
        }
        if dialog.Show(owner).is_err() {
            // Cancelled (or closed): not an error worth reporting.
            return Ok(None);
        }
        let item = dialog.GetResult()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string().map(PathBuf::from).ok();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(path)
    }
}

/// `path` relative to `root`, with `/` separators, if it is inside it.
pub fn relative_to(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    Some(
        relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// Finds this thread's window with `title`: egui does not hand out the
/// native handles of extra viewports (the task panel, the settings window).
pub fn find_window(title: &str) -> Option<HWND> {
    struct Search {
        title: Vec<u16>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `Search` below, alive for the whole
        // enumeration, which runs on this thread.
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut buffer = [0u16; 64];
        // SAFETY: reads a window title into a buffer of the given size.
        let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        let length = usize::try_from(length).unwrap_or(0);
        if buffer[..length] == search.title[..] {
            search.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        title: title.encode_utf16().collect(),
        found: None,
    };
    // SAFETY: enumerates this thread's windows; `search` outlives the call.
    let _ = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visit),
            LPARAM((&raw mut search) as isize),
        )
    };
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_use_slashes() {
        let root = Path::new(r"D:\Vault");
        assert_eq!(
            relative_to(root, Path::new(r"D:\Vault\Templates\Daily.md")).as_deref(),
            Some("Templates/Daily.md")
        );
        assert_eq!(relative_to(root, root).as_deref(), Some(""));
        assert_eq!(relative_to(root, Path::new(r"E:\Other")), None);
    }
}
