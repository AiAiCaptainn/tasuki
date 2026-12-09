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
use tasuki_core::appearance::Appearance;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR,
    DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmEnableBlurBehindWindow,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, IsWindowVisible, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_SYSMENU,
};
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

/// The window styles that make Windows draw a caption with minimise,
/// maximise and close buttons. The docked windows never have them; the
/// AppBar layer also refuses them if anything adds them back later.
pub const CAPTION_STYLES: u32 = WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;

/// Removes the accent-coloured border Windows 11 draws around windows, and
/// the caption-button styles: with the frame extended over the whole bar
/// (see [`set_blur`]), Windows would otherwise draw minimise, maximise and
/// close buttons on it.
pub fn hide_frame(hwnd: HWND) {
    let unwanted = CAPTION_STYLES as isize;
    // SAFETY: changes the styles of our own window, then tells Windows to
    // redraw its frame; size, position and z-order are left alone.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !unwanted);
        if let Err(error) = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) {
            tracing::warn!("could not refresh the window frame: {error}");
        }
    }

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

/// Colours an ordinary window's title bar and border to match the app
/// (Windows 11; Windows 10 keeps its own).
pub fn title_bar_colours(hwnd: HWND, caption: [u8; 3], text: [u8; 3], border: [u8; 3]) {
    let colour_ref = |[r, g, b]: [u8; 3]| u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r);
    for (attribute, colour) in [
        (DWMWA_CAPTION_COLOR, caption),
        (DWMWA_TEXT_COLOR, text),
        (DWMWA_BORDER_COLOR, border),
    ] {
        let value = colour_ref(colour);
        // SAFETY: sets a DWM attribute on our own window from a live value.
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const value).cast(),
                size_of_val(&value) as u32,
            )
        };
        if let Err(error) = result {
            tracing::debug!("could not colour the title bar: {error}");
            return;
        }
    }
}

/// Turns the acrylic blur on (under the appearance's tint) or off.
/// Returns whether the blur is now on, so the caller paints its own
/// background when it is not.
pub fn set_blur(hwnd: HWND, appearance: &Appearance) -> bool {
    let enabled = appearance.blur;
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

    let alpha = (appearance.opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let tint = appearance.tint;
    let mut policy = AccentPolicy {
        state: if enabled {
            ACCENT_ENABLE_ACRYLICBLURBEHIND
        } else {
            ACCENT_DISABLED
        },
        flags: 0,
        gradient_color: alpha << 24
            | u32::from(tint.b) << 16
            | u32::from(tint.g) << 8
            | u32::from(tint.r),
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
    let blurred = enabled && applied;
    // The accent replaces the blur-behind setting winit uses to let our
    // OpenGL drawing be see-through, which left the bar opaque black with
    // glass only along its one-pixel frame. Extending the frame over the
    // whole window makes Windows draw the glass everywhere and honour the
    // drawing's transparency again. Without the blur, restore winit's
    // setting instead.
    if blurred {
        extend_frame(hwnd, -1);
    } else {
        extend_frame(hwnd, 0);
        restore_transparency(hwnd);
    }
    // The accent brings back Windows 11's rounded corners, which a docked
    // bar should not have; ask for square ones again after it.
    square_corners(hwnd);
    blurred
}

/// Whether the window is shown yet. eframe keeps a new window hidden until
/// its first frame is drawn, and an acrylic blur applied before then keeps
/// Windows 11's rounded corners whatever the corner preference says (seen
/// on the human's desktop, 2026-12-09); applied again once the window is
/// visible, the corners are square. So callers apply the blur again then.
pub fn is_visible(hwnd: HWND) -> bool {
    // SAFETY: only reads the visibility of a window handle.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

/// Asks Windows 11 for square corners: the docked windows sit against the
/// screen edges like the taskbar. Windows 10 has no rounded corners and
/// refuses the attribute, which is fine.
pub fn square_corners(hwnd: HWND) {
    let corners = DWMWCP_DONOTROUND;
    // SAFETY: sets a DWM attribute on our own window from a live value.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        )
    };
    match result {
        Ok(()) => tracing::debug!("asked for square corners"),
        Err(error) => tracing::info!("could not set square corners: {error}"),
    }
}

/// Extends the window frame into the client area by `margin` pixels on
/// every side; -1 means the whole window.
fn extend_frame(hwnd: HWND, margin: i32) {
    let margins = MARGINS {
        cxLeftWidth: margin,
        cxRightWidth: margin,
        cyTopHeight: margin,
        cyBottomHeight: margin,
    };
    // SAFETY: `margins` outlives the call; `hwnd` is our own window.
    if let Err(error) = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } {
        tracing::warn!("could not extend the window frame: {error}");
    }
}

/// Makes the window see-through where we draw nothing, as winit sets up
/// transparent windows: blur behind an empty region.
fn restore_transparency(hwnd: HWND) {
    // SAFETY: creates a region we own and delete below.
    let region = unsafe { CreateRectRgn(0, 0, -1, -1) };
    let blur_behind = DWM_BLURBEHIND {
        dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
        fEnable: true.into(),
        hRgnBlur: region,
        fTransitionOnMaximized: false.into(),
    };
    // SAFETY: `blur_behind` and its region are live for the call; `hwnd` is
    // our own window.
    if let Err(error) = unsafe { DwmEnableBlurBehindWindow(hwnd, &blur_behind) } {
        tracing::warn!("could not make the window see-through: {error}");
    }
    // SAFETY: DWM copies the region, so we still own it and free it once.
    let _ = unsafe { DeleteObject(region.into()) };
}
