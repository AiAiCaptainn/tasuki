//! The Win32 AppBar: docks the bar to the top of the primary monitor and
//! reserves its space, so maximised windows sit below it (plan.md section 5).
//!
//! Registration is process-wide state, kept in atomics so [`remove`] can run
//! from anywhere: normal exit, the panic hook, the console Ctrl+C handler and
//! `WM_ENDSESSION`. A bar that crashes must not leave reserved space behind.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    ABE_TOP, ABM_ACTIVATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_WINDOWPOSCHANGED,
    ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE, APPBARDATA, DefSubclassProc,
    RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, HWND_TOPMOST, IsIconic,
    IsWindowVisible, RegisterWindowMessageW, SC_MINIMIZE, SIZE_MINIMIZED, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WM_ACTIVATE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_NCDESTROY, WM_SIZE,
    WM_SYSCOMMAND, WM_WINDOWPOSCHANGED, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, w};

/// The bar's window handle, as an integer so it can live in a static.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static REGISTERED: AtomicBool = AtomicBool::new(false);
/// The message the shell sends AppBar notifications with.
static CALLBACK_MESSAGE: AtomicU32 = AtomicU32::new(0);
/// Bar height in logical pixels.
static HEIGHT: AtomicU32 = AtomicU32::new(28);
/// Whether a full-screen app is open (the bar then stays behind it).
static FULLSCREEN_APP: AtomicBool = AtomicBool::new(false);
/// The rectangle the shell last granted, as left, top, right, bottom.
static GRANTED: Mutex<Option<[i32; 4]>> = Mutex::new(None);
/// A wrong position already re-docked once, so it is not retried forever.
static LAST_MISMATCH: Mutex<Option<[i32; 4]>> = Mutex::new(None);

const SUBCLASS_ID: usize = 0x7A5C_0001;

fn window() -> HWND {
    HWND(WINDOW.load(Ordering::SeqCst) as *mut c_void)
}

fn appbar_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: CALLBACK_MESSAGE.load(Ordering::SeqCst),
        uEdge: ABE_TOP,
        ..Default::default()
    }
}

/// Makes `hwnd` the bar: a tool window that never takes focus, with square
/// corners, registered as an AppBar at the top of the primary monitor.
pub fn register(hwnd: HWND, height: u32) -> Result<(), String> {
    if REGISTERED.load(Ordering::SeqCst) {
        return Ok(());
    }
    WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
    HEIGHT.store(height, Ordering::SeqCst);

    // SAFETY: `hwnd` is the bar's live window, owned by this thread.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let style = (style | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize)
            & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);

        let corners = DWMWCP_DONOTROUND;
        if let Err(error) = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        ) {
            // Windows 10 has no corner preference; the bar still works.
            tracing::debug!("could not set square corners: {error}");
        }

        if !SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0).as_bool() {
            return Err("could not subclass the bar window".into());
        }

        let message = RegisterWindowMessageW(w!("Tasuki.AppBarNotify"));
        if message == 0 {
            return Err("could not register the AppBar notification message".into());
        }
        CALLBACK_MESSAGE.store(message, Ordering::SeqCst);

        let mut data = appbar_data(hwnd);
        if SHAppBarMessage(ABM_NEW, &mut data) == 0 {
            return Err("the shell refused to register the AppBar".into());
        }
    }
    REGISTERED.store(true, Ordering::SeqCst);
    tracing::info!("AppBar registered");
    reposition();
    Ok(())
}

/// Changes the bar height (logical pixels) and re-docks it.
pub fn set_height(height: u32) {
    HEIGHT.store(height, Ordering::SeqCst);
    reposition();
}

/// Releases the reserved space. Safe to call more than once, from any thread.
pub fn remove() {
    if REGISTERED.swap(false, Ordering::SeqCst) {
        let mut data = appbar_data(window());
        // SAFETY: plain message to the shell; a stale handle is harmless.
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) };
        tracing::info!("AppBar removed");
    }
}

/// Asks the shell for the top strip of the primary monitor and moves the
/// window into it.
///
/// Starts from the monitor's full rectangle, not its work area: the work area
/// already excludes this bar, so starting there would push it down each time
/// (a bug in the original).
fn reposition() {
    if !REGISTERED.load(Ordering::SeqCst) {
        return;
    }
    let hwnd = window();
    // SAFETY: monitor queries and shell messages with valid out-pointers.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            tracing::warn!("could not read the primary monitor's size");
            return;
        }
        let (mut dpi_x, mut dpi_y) = (96, 96);
        if let Err(error) = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) {
            tracing::warn!("could not read the monitor DPI, assuming 100%: {error}");
        }
        let thickness = (HEIGHT.load(Ordering::SeqCst) * dpi_y).div_ceil(96) as i32;

        let mut data = appbar_data(hwnd);
        data.rc = info.rcMonitor;
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.bottom = data.rc.top + thickness;
        SHAppBarMessage(ABM_SETPOS, &mut data);

        let RECT {
            left,
            top,
            right,
            bottom,
        } = data.rc;
        let after = if FULLSCREEN_APP.load(Ordering::SeqCst) {
            HWND_BOTTOM
        } else {
            HWND_TOPMOST
        };
        if let Ok(mut granted) = GRANTED.lock() {
            *granted = Some([left, top, right, bottom]);
        }
        if let Err(error) = SetWindowPos(
            hwnd,
            Some(after),
            left,
            top,
            right - left,
            bottom - top,
            SWP_NOACTIVATE,
        ) {
            tracing::warn!("could not move the bar: {error}");
        }
        tracing::debug!(left, top, right, bottom, dpi_y, "bar positioned");
    }
}

/// Re-docks the bar if something moved or hid it, for example Windows
/// rearranging windows after a monitor is switched off. Call it regularly.
pub fn check_position() {
    if !REGISTERED.load(Ordering::SeqCst) {
        return;
    }
    let hwnd = window();
    let mut rect = RECT::default();
    // SAFETY: queries on our own window with a valid out-pointer.
    let (visible, found) = unsafe {
        let visible = IsWindowVisible(hwnd).as_bool();
        let found = GetWindowRect(hwnd, &mut rect).is_ok();
        (visible, found)
    };
    // SAFETY: query on our own window.
    let minimised = unsafe { IsIconic(hwnd).as_bool() };
    if !visible || minimised {
        // Windows minimises the bar when its monitor is switched off; a
        // minimised window sits at -32000 and moving it does not restore it.
        tracing::warn!(visible, minimised, "the bar was hidden; showing it again");
        // SAFETY: restores and shows our own window without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        reposition();
        return;
    }
    if !found {
        return;
    }
    let actual = [rect.left, rect.top, rect.right, rect.bottom];
    let granted = GRANTED.lock().ok().and_then(|granted| *granted);
    if granted.is_none_or(|granted| granted == actual) {
        if let Ok(mut last) = LAST_MISMATCH.lock() {
            *last = None;
        }
        return;
    }
    let Ok(mut last) = LAST_MISMATCH.lock() else {
        return;
    };
    if *last == Some(actual) {
        // Already tried once for this exact position; do not loop.
        return;
    }
    *last = Some(actual);
    drop(last);
    tracing::info!(?actual, ?granted, "the bar was moved; docking it again");
    reposition();
}

/// Handles AppBar notifications and display changes before eframe sees the
/// window's messages.
unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let callback = CALLBACK_MESSAGE.load(Ordering::SeqCst);
    if callback != 0 && message == callback {
        // The notification code is in wParam. (The original read lParam.)
        match wparam.0 as u32 {
            ABN_POSCHANGED | ABN_STATECHANGE => reposition(),
            ABN_FULLSCREENAPP => {
                // lParam is non-zero while a full-screen app is open: step
                // behind it, then come back on top when it closes.
                let opening = lparam.0 != 0;
                FULLSCREEN_APP.store(opening, Ordering::SeqCst);
                let after = if opening { HWND_BOTTOM } else { HWND_TOPMOST };
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                // SAFETY: z-order change on our own window.
                if let Err(error) = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) } {
                    tracing::warn!("could not change the bar's z-order: {error}");
                }
            }
            _ => {}
        }
        return LRESULT(0);
    }

    // The bar is never minimised: refuse, and log who tried.
    if message == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) as u32 == SC_MINIMIZE {
        tracing::info!("refused a request to minimise the bar");
        return LRESULT(0);
    }

    // SAFETY: forwarding the message unchanged to the next handler.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_SIZE && wparam.0 as u32 == SIZE_MINIMIZED {
        tracing::info!("the bar was minimised; it will be restored");
    }
    match message {
        WM_ACTIVATE | WM_WINDOWPOSCHANGED if REGISTERED.load(Ordering::SeqCst) => {
            // Required of every AppBar by the shell's AppBar contract.
            let kind = if message == WM_ACTIVATE {
                ABM_ACTIVATE
            } else {
                ABM_WINDOWPOSCHANGED
            };
            let mut data = appbar_data(hwnd);
            // SAFETY: plain message to the shell.
            unsafe { SHAppBarMessage(kind, &mut data) };
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            tracing::info!(
                message = if message == WM_DISPLAYCHANGE {
                    "display change"
                } else {
                    "DPI change"
                },
                "re-docking"
            );
            reposition();
        }
        WM_ENDSESSION if wparam.0 != 0 => remove(),
        WM_NCDESTROY => {
            remove();
            // SAFETY: removing our own subclass from our own window.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
            }
        }
        _ => {}
    }
    result
}

/// Releases the AppBar space when a console run is stopped with Ctrl+C or
/// its console is closed. Release builds have no console; then this does
/// nothing.
pub fn install_console_handler() {
    unsafe extern "system" fn handler(_event: u32) -> BOOL {
        remove();
        // Not handled: let Windows end the process as usual.
        BOOL(0)
    }
    // SAFETY: `handler` is a plain function that lives for the whole process.
    if let Err(error) = unsafe { SetConsoleCtrlHandler(Some(handler), true) } {
        tracing::debug!("no console Ctrl+C handler: {error}");
    }
}
