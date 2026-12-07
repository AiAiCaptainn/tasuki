//! The bar's glass look: acrylic blur behind a dark tint, and no window
//! border (plan.md 6.11, Appearance).
//!
//! Windows 11's documented system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`)
//! turns flat grey while a window is inactive, and the bar is never active.
//! So this uses `SetWindowCompositionAttribute`, which is undocumented but
//! long-standing (taskbar tools and UI frameworks use it, and the original
//! bar's Avalonia did). It is looked up at run time: if Windows ever removes
//! it, the bar keeps its plain tinted background.

use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{BOOL, s, w};

/// `DWMWA_COLOR_NONE`: draw no border (Windows 11).
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
/// `WCA_ACCENT_POLICY`.
const ACCENT_POLICY_ATTRIBUTE: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    /// Tint as 0xAABBGGRR.
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

/// Removes the accent-coloured border Windows 11 draws around windows.
pub fn hide_border(hwnd: HWND) {
    let colour = DWMWA_COLOR_NONE;
    // SAFETY: sets a DWM attribute on our own window from a live value.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const colour).cast(),
            size_of_val(&colour) as u32,
        )
    };
    if let Err(error) = result {
        // Windows 10 draws no such border.
        tracing::debug!("could not hide the window border: {error}");
    }
}

/// Turns the acrylic blur on (with a black tint of `opacity`) or off.
/// Returns whether the blur is now on, so the caller paints its own
/// background when it is not.
pub fn set_blur(hwnd: HWND, enabled: bool, opacity: f32) -> bool {
    // SAFETY: looks up an export of user32, which every GUI process loads.
    let function = unsafe {
        GetModuleHandleW(w!("user32.dll"))
            .ok()
            .and_then(|user32| GetProcAddress(user32, s!("SetWindowCompositionAttribute")))
    };
    let Some(function) = function else {
        tracing::info!("acrylic blur is not available on this Windows");
        return false;
    };
    // SAFETY: the export has this signature on every Windows version that
    // provides it.
    let function: SetWindowCompositionAttribute = unsafe { std::mem::transmute(function) };

    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let mut policy = AccentPolicy {
        state: if enabled {
            ACCENT_ENABLE_ACRYLICBLURBEHIND
        } else {
            ACCENT_DISABLED
        },
        flags: 0,
        gradient_color: alpha << 24,
        animation_id: 0,
    };
    let mut data = CompositionData {
        attribute: ACCENT_POLICY_ATTRIBUTE,
        data: (&raw mut policy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    // SAFETY: both structures outlive the call; `hwnd` is our own window.
    let applied = unsafe { function(hwnd, &mut data) }.as_bool();
    if !applied {
        tracing::info!("Windows refused the acrylic blur; using a plain background");
    }
    enabled && applied
}
