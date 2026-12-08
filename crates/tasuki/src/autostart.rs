//! Start with Windows (plan.md 6.12): an opt-in entry in the current user's
//! `Run` key; no elevation needed. The registry is the only record of the
//! choice, so the settings window shows what is really there.
//!
//! The original wrote the Run key on every start, unasked; Tasuki only
//! writes it when the user turns the setting on.

use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, w};

const RUN_KEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: windows::core::PCWSTR = w!("Tasuki");

/// The command this copy of Tasuki registers.
#[derive(Debug, Clone)]
pub struct Autostart {
    command: Result<String, String>,
}

impl Autostart {
    /// `data_dir` is passed on only when it is not the default one.
    pub fn new(custom_data_dir: Option<&Path>) -> Self {
        let command = std::env::current_exe()
            .map_err(|error| format!("could not find Tasuki's program file: {error}"))
            .and_then(|exe| {
                let data_dir = custom_data_dir
                    .map(std::path::absolute)
                    .transpose()
                    .map_err(|error| format!("could not resolve the data folder: {error}"))?;
                Ok(command_line(&exe, data_dir.as_deref()))
            });
        Self { command }
    }

    /// The entry for another program file with the default data folder:
    /// the installer registers the installed copy, not itself.
    pub fn for_exe(exe: &Path) -> Self {
        Self {
            command: Ok(command_line(exe, None)),
        }
    }

    /// The command this copy would register.
    pub fn command(&self) -> Result<&str, &str> {
        self.command.as_deref().map_err(String::as_str)
    }

    /// What is registered now, if anything.
    pub fn registered() -> Result<Option<String>, String> {
        let mut size = 0u32;
        // SAFETY: first call asks only for the size.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "could not read the startup entry (error {})",
                status.0
            ));
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: `buffer` holds `size` bytes for the value.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "could not read the startup entry (error {})",
                status.0
            ));
        }
        let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(Some(String::from_utf16_lossy(&buffer[..length])))
    }

    /// Adds (or updates) or removes this copy's startup entry.
    pub fn set(&self, enabled: bool) -> Result<(), String> {
        let status = if enabled {
            let command = HSTRING::from(self.command()?);
            let bytes = (command.len() + 1) * 2;
            // SAFETY: writes a NUL-terminated string of `bytes` bytes.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN_KEY,
                    VALUE,
                    REG_SZ.0,
                    Some(command.as_ptr().cast()),
                    bytes as u32,
                )
            }
        } else {
            // SAFETY: deletes one value under the user's own Run key.
            let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) };
            if status == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                status
            }
        };
        if status == ERROR_SUCCESS {
            tracing::info!(
                "start with Windows turned {}",
                if enabled { "on" } else { "off" }
            );
            Ok(())
        } else {
            Err(format!(
                "could not change the startup entry (error {})",
                status.0
            ))
        }
    }
}

/// The quoted command line.
fn command_line(exe: &Path, data_dir: Option<&Path>) -> String {
    let mut command = format!("\"{}\"", exe.display());
    if let Some(dir) = data_dir {
        command.push_str(&format!(" --data-dir \"{}\"", dir.display()));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_are_quoted() {
        assert_eq!(
            command_line(Path::new(r"C:\Program Files\Tasuki\tasuki.exe"), None),
            r#""C:\Program Files\Tasuki\tasuki.exe""#
        );
        assert_eq!(
            command_line(
                Path::new(r"C:\T\tasuki.exe"),
                Some(Path::new(r"D:\My Data"))
            ),
            r#""C:\T\tasuki.exe" --data-dir "D:\My Data""#
        );
    }
}
