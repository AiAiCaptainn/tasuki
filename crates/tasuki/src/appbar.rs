//! The Win32 AppBar: docks the bar to the top of the primary monitor, and the
//! task panel to its left edge below the bar, and reserves their space, so
//! maximised windows sit beside them (plan.md sections 5 and 6.8).
//!
//! Registration is process-wide state, kept in atomics so [`remove_all`] can
//! run from anywhere: normal exit, the panic hook, the console Ctrl+C handler
//! and `WM_ENDSESSION`. A bar that crashes must not leave reserved space
//! behind.

use crate::backdrop::CAPTION_STYLES;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    ABE_LEFT, ABE_TOP, ABM_ACTIVATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    ABM_WINDOWPOSCHANGED, ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE, APPBARDATA,
    DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, HWND_TOPMOST, IsIconic,
    IsWindowVisible, RegisterWindowMessageW, SC_MINIMIZE, SIZE_MINIMIZED, STYLESTRUCT,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WINDOWPOS, WM_ACTIVATE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_SIZE, WM_STYLECHANGING, WM_SYSCOMMAND, WM_WINDOWPOSCHANGED,
    WM_WINDOWPOSCHANGING, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, w};

/// Where a window docks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    /// The bar, across the top of the primary monitor.
    Top,
    /// The task panel, down the left edge below the bar.
    Left,
}

impl Dock {
    const ALL: [Self; 2] = [Self::Top, Self::Left];

    fn index(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Left => 1,
        }
    }

    fn from_index(index: usize) -> Self {
        if index == 1 { Self::Left } else { Self::Top }
    }

    fn edge(self) -> u32 {
        match self {
            Self::Top => ABE_TOP,
            Self::Left => ABE_LEFT,
        }
    }

    fn slot(self) -> &'static Slot {
        &SLOTS[self.index()]
    }

    fn name(self) -> &'static str {
        match self {
            Self::Top => "bar",
            Self::Left => "task panel",
        }
    }
}

/// One docked window's state.
struct Slot {
    /// The window handle, as an integer so it can live in a static.
    window: AtomicIsize,
    registered: AtomicBool,
    /// Height (top) or width (left) in logical pixels.
    thickness: AtomicU32,
    /// How much of the reserved space the window covers, in thousandths:
    /// the task panel slides open and shut within space reserved once.
    reveal: AtomicU32,
    /// The rectangle the shell last granted, as left, top, right, bottom.
    granted: Mutex<Option<[i32; 4]>>,
    /// A wrong position already re-docked once, so it is not retried forever.
    last_mismatch: Mutex<Option<[i32; 4]>>,
    /// The window was hidden and shown again, or the displays changed: its
    /// glass has to be applied again (see [`take_backdrop_refresh`]).
    refresh_backdrop: AtomicBool,
}

impl Slot {
    const fn new() -> Self {
        Self {
            window: AtomicIsize::new(0),
            registered: AtomicBool::new(false),
            thickness: AtomicU32::new(28),
            reveal: AtomicU32::new(FULL),
            granted: Mutex::new(None),
            last_mismatch: Mutex::new(None),
            refresh_backdrop: AtomicBool::new(false),
        }
    }

    fn window(&self) -> HWND {
        HWND(self.window.load(Ordering::SeqCst) as *mut c_void)
    }
}

static SLOTS: [Slot; 2] = [Slot::new(), Slot::new()];
/// The message the shell sends AppBar notifications with.
static CALLBACK_MESSAGE: AtomicU32 = AtomicU32::new(0);
/// `TaskbarCreated`, which Explorer broadcasts when it starts again.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Whether a full-screen app is open (the bars then stay behind it).
static FULLSCREEN_APP: AtomicBool = AtomicBool::new(false);

/// `reveal` for a fully shown window.
const FULL: u32 = 1000;
const SUBCLASS_ID: usize = 0x7A5C_0001;

fn appbar_data(hwnd: HWND, dock: Dock) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: CALLBACK_MESSAGE.load(Ordering::SeqCst),
        uEdge: dock.edge(),
        ..Default::default()
    }
}

/// Makes `hwnd` a docked window: a tool window with square corners,
/// registered as an AppBar on `dock`'s edge, `thickness` logical pixels
/// thick. The bar never takes focus; the task panel may (for Escape).
pub fn register(dock: Dock, hwnd: HWND, thickness: u32) -> Result<(), String> {
    let slot = dock.slot();
    if slot.registered.load(Ordering::SeqCst) {
        return Ok(());
    }
    slot.window.store(hwnd.0 as isize, Ordering::SeqCst);
    slot.thickness.store(thickness, Ordering::SeqCst);

    // SAFETY: `hwnd` is our live window, owned by this thread.
    unsafe {
        let mut add = WS_EX_TOOLWINDOW.0;
        if dock == Dock::Top {
            add |= WS_EX_NOACTIVATE.0;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let style = (style | add as isize) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);

        crate::backdrop::square_corners(hwnd);

        if !SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, dock.index()).as_bool() {
            return Err(format!("could not subclass the {} window", dock.name()));
        }

        let message = RegisterWindowMessageW(w!("Tasuki.AppBarNotify"));
        if message == 0 {
            return Err("could not register the AppBar notification message".into());
        }
        CALLBACK_MESSAGE.store(message, Ordering::SeqCst);
        // Zero (failure) leaves Explorer restarts unhandled; the bar works.
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::SeqCst,
        );

        let mut data = appbar_data(hwnd, dock);
        if SHAppBarMessage(ABM_NEW, &mut data) == 0 {
            return Err(format!(
                "the shell refused to register the {} as an AppBar",
                dock.name()
            ));
        }
    }
    slot.registered.store(true, Ordering::SeqCst);
    tracing::info!("AppBar registered for the {}", dock.name());
    reposition(dock);
    Ok(())
}

/// Changes the height (top) or width (left) in logical pixels and re-docks.
pub fn set_thickness(dock: Dock, thickness: u32) {
    dock.slot().thickness.store(thickness, Ordering::SeqCst);
    reposition(dock);
}

/// Shows `fraction` (0 to 1) of the reserved space: the task panel's slide.
/// The reservation itself does not change, so other windows move once.
pub fn set_reveal(dock: Dock, fraction: f32) {
    let reveal = (fraction.clamp(0.0, 1.0) * FULL as f32).round() as u32;
    let slot = dock.slot();
    if slot.reveal.swap(reveal, Ordering::SeqCst) != reveal {
        place(dock);
    }
}

/// Releases `dock`'s reserved space. Safe to call more than once, from any
/// thread.
pub fn remove(dock: Dock) {
    let slot = dock.slot();
    if slot.registered.swap(false, Ordering::SeqCst) {
        let mut data = appbar_data(slot.window(), dock);
        // SAFETY: plain message to the shell; a stale handle is harmless.
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) };
        if let Ok(mut granted) = slot.granted.lock() {
            *granted = None;
        }
        tracing::info!("AppBar removed for the {}", dock.name());
    }
}

/// Registers every docked window with the shell again, after Explorer
/// restarted: the new Explorer knows nothing of the old one's AppBars, so
/// without this the bars stay on screen but reserve no space, and maximised
/// windows cover them. The bar goes first so the panel docks below it.
fn register_again() {
    for dock in Dock::ALL {
        let slot = dock.slot();
        if !slot.registered.load(Ordering::SeqCst) {
            continue;
        }
        let mut data = appbar_data(slot.window(), dock);
        // SAFETY: plain message to the shell about our own window.
        let accepted = unsafe { SHAppBarMessage(ABM_NEW, &mut data) } != 0;
        // The second window to hear the broadcast finds both registered
        // already; the shell refuses a second ABM_NEW, which is fine.
        tracing::info!(
            accepted,
            "Explorer restarted; registering the {} again",
            dock.name()
        );
        if let Ok(mut last) = slot.last_mismatch.lock() {
            *last = None;
        }
        reposition(dock);
        slot.refresh_backdrop.store(true, Ordering::SeqCst);
    }
}

/// Releases every reserved space.
pub fn remove_all() {
    for dock in Dock::ALL {
        remove(dock);
    }
}

/// Asks the shell for the docked strip of the primary monitor and moves the
/// window into it.
///
/// Starts from the monitor's full rectangle, not its work area: the work area
/// already excludes this bar, so starting there would push it down each time
/// (a bug in the original). The shell moves the strip clear of other AppBars,
/// so the task panel ends up below the bar.
fn reposition(dock: Dock) {
    let slot = dock.slot();
    if !slot.registered.load(Ordering::SeqCst) {
        return;
    }
    let hwnd = slot.window();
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
        let logical = slot.thickness.load(Ordering::SeqCst);

        let mut data = appbar_data(hwnd, dock);
        data.rc = info.rcMonitor;
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        match dock {
            Dock::Top => {
                // Full width even while the task panel is docked: the shell
                // narrows the bar to make room for it otherwise.
                data.rc.left = info.rcMonitor.left;
                data.rc.right = info.rcMonitor.right;
                data.rc.bottom = data.rc.top + (logical * dpi_y).div_ceil(96) as i32;
            }
            Dock::Left => data.rc.right = data.rc.left + (logical * dpi_x).div_ceil(96) as i32,
        }
        SHAppBarMessage(ABM_SETPOS, &mut data);
        if dock == Dock::Top {
            // ABM_SETPOS trims the bar beside the task panel as well; keep
            // the window full width regardless, or it jumps sideways each
            // time the panel docks.
            data.rc.left = info.rcMonitor.left;
            data.rc.right = info.rcMonitor.right;
        }

        let RECT {
            left,
            top,
            right,
            bottom,
        } = data.rc;
        if let Ok(mut granted) = slot.granted.lock() {
            *granted = Some([left, top, right, bottom]);
        }
        tracing::debug!(left, top, right, bottom, dpi_y, "{} docked", dock.name());
    }
    place(dock);
}

/// Where the window should be: the granted strip, cut to the revealed part.
fn expected_rect(dock: Dock) -> Option<[i32; 4]> {
    let slot = dock.slot();
    let [left, top, right, bottom] = slot.granted.lock().ok().and_then(|granted| *granted)?;
    let reveal = slot.reveal.load(Ordering::SeqCst);
    if reveal >= FULL {
        return Some([left, top, right, bottom]);
    }
    // At least one pixel: a zero-sized window confuses the renderer.
    let width = ((right - left) as i64 * i64::from(reveal) / i64::from(FULL)).max(1) as i32;
    Some([left, top, left + width, bottom])
}

/// Moves the window to [`expected_rect`].
fn place(dock: Dock) {
    let slot = dock.slot();
    if !slot.registered.load(Ordering::SeqCst) {
        return;
    }
    let Some([left, top, right, bottom]) = expected_rect(dock) else {
        return;
    };
    let after = if FULLSCREEN_APP.load(Ordering::SeqCst) {
        HWND_BOTTOM
    } else {
        HWND_TOPMOST
    };
    // SAFETY: moves our own window.
    let moved = unsafe {
        SetWindowPos(
            slot.window(),
            Some(after),
            left,
            top,
            right - left,
            bottom - top,
            SWP_NOACTIVATE,
        )
    };
    if let Err(error) = moved {
        tracing::warn!("could not move the {}: {error}", dock.name());
    }
}

/// Whether the window's glass must be applied again, clearing the request.
/// Set after the window was hidden and shown again or the displays changed:
/// Windows 11 then draws the acrylic blur with rounded corners, as it does
/// for a blur applied before the window first shows (seen on the human's
/// desktop after monitors were switched off, 2026-12-13).
pub fn take_backdrop_refresh(dock: Dock) -> bool {
    dock.slot().refresh_backdrop.swap(false, Ordering::SeqCst)
}

/// Re-docks the window if something moved or hid it, for example Windows
/// rearranging windows after a monitor is switched off. Call it regularly.
pub fn check_position(dock: Dock) {
    let slot = dock.slot();
    if !slot.registered.load(Ordering::SeqCst) {
        return;
    }
    let hwnd = slot.window();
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
        tracing::warn!(
            visible,
            minimised,
            "the {} was hidden; showing it again",
            dock.name()
        );
        // SAFETY: restores and shows our own window without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        reposition(dock);
        slot.refresh_backdrop.store(true, Ordering::SeqCst);
        return;
    }
    if !found {
        return;
    }
    let actual = [rect.left, rect.top, rect.right, rect.bottom];
    let expected = expected_rect(dock);
    if expected.is_none_or(|expected| expected == actual) {
        if let Ok(mut last) = slot.last_mismatch.lock() {
            *last = None;
        }
        return;
    }
    let Ok(mut last) = slot.last_mismatch.lock() else {
        return;
    };
    if *last == Some(actual) {
        // Already tried once for this exact position; do not loop.
        return;
    }
    *last = Some(actual);
    drop(last);
    tracing::info!(
        ?actual,
        ?expected,
        "the {} was moved; docking it again",
        dock.name()
    );
    reposition(dock);
}

/// Handles AppBar notifications and display changes before eframe sees the
/// window's messages.
unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let dock = Dock::from_index(data);
    let taskbar_created = TASKBAR_CREATED.load(Ordering::SeqCst);
    if taskbar_created != 0 && message == taskbar_created {
        register_again();
    }
    let callback = CALLBACK_MESSAGE.load(Ordering::SeqCst);
    if callback != 0 && message == callback {
        // The notification code is in wParam. (The original read lParam.)
        match wparam.0 as u32 {
            ABN_POSCHANGED | ABN_STATECHANGE => reposition(dock),
            ABN_FULLSCREENAPP => {
                // lParam is non-zero while a full-screen app is open: step
                // behind it, then come back on top when it closes.
                let opening = lparam.0 != 0;
                FULLSCREEN_APP.store(opening, Ordering::SeqCst);
                let after = if opening { HWND_BOTTOM } else { HWND_TOPMOST };
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                // SAFETY: z-order change on our own window.
                if let Err(error) = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) } {
                    tracing::warn!("could not change the {}'s z-order: {error}", dock.name());
                }
            }
            _ => {}
        }
        return LRESULT(0);
    }

    // Docked windows stay where they were docked. Windows shifts them when
    // the free screen area changes (for example by the task panel's width
    // and the bar's height when the panel docks); correct the move before it
    // happens instead of putting the window back afterwards.
    if message == WM_WINDOWPOSCHANGING && dock.slot().registered.load(Ordering::SeqCst) {
        // SAFETY: for this message lParam points to a WINDOWPOS the caller
        // owns for the duration of the call; the window query is on our own
        // window.
        unsafe {
            let pos = &mut *(lparam.0 as *mut WINDOWPOS);
            let resizing_or_moving =
                !(pos.flags.contains(SWP_NOMOVE) && pos.flags.contains(SWP_NOSIZE));
            if resizing_or_moving
                && !IsIconic(hwnd).as_bool()
                && let Some([left, top, right, bottom]) = expected_rect(dock)
            {
                let wanted = (left, top, right - left, bottom - top);
                let asked = (pos.x, pos.y, pos.cx, pos.cy);
                let partial = pos.flags.contains(SWP_NOMOVE) || pos.flags.contains(SWP_NOSIZE);
                if asked != wanted || partial {
                    if !partial {
                        tracing::debug!(?asked, ?wanted, "kept the {} in place", dock.name());
                    }
                    (pos.x, pos.y, pos.cx, pos.cy) = wanted;
                    pos.flags &= !(SWP_NOMOVE | SWP_NOSIZE);
                }
            }
        }
    }

    // The whole window is ours to draw. winit gives borderless windows a
    // one-pixel strip along the top for its drop shadow, and Windows 11
    // draws its window border into that strip: a bright line along the top
    // of the bar and the panel.
    if message == WM_NCCALCSIZE && wparam.0 != 0 {
        return LRESULT(0);
    }

    // Docked windows never get caption buttons back. winit recomputes the
    // window's styles now and then (for example on some resizes), which
    // brought minimise, maximise and close back over the clock.
    if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_STYLE.0 {
        // SAFETY: for this message and wParam, lParam points to a
        // STYLESTRUCT the caller owns for the duration of the call.
        let styles = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
        if styles.styleNew & CAPTION_STYLES != 0 {
            tracing::debug!("kept the caption buttons off the {}", dock.name());
            styles.styleNew &= !CAPTION_STYLES;
        }
    }

    // Docked windows are never minimised: refuse, and log who tried.
    if message == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) as u32 == SC_MINIMIZE {
        tracing::info!("refused a request to minimise the {}", dock.name());
        return LRESULT(0);
    }

    // SAFETY: forwarding the message unchanged to the next handler.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_SIZE && wparam.0 as u32 == SIZE_MINIMIZED {
        tracing::info!("the {} was minimised; it will be restored", dock.name());
    }
    match message {
        WM_ACTIVATE | WM_WINDOWPOSCHANGED if dock.slot().registered.load(Ordering::SeqCst) => {
            // Required of every AppBar by the shell's AppBar contract.
            let kind = if message == WM_ACTIVATE {
                ABM_ACTIVATE
            } else {
                ABM_WINDOWPOSCHANGED
            };
            let mut data = appbar_data(hwnd, dock);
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
            reposition(dock);
            dock.slot().refresh_backdrop.store(true, Ordering::SeqCst);
        }
        WM_ENDSESSION if wparam.0 != 0 => remove_all(),
        WM_NCDESTROY => {
            remove(dock);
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
        remove_all();
        // Not handled: let Windows end the process as usual.
        BOOL(0)
    }
    // SAFETY: `handler` is a plain function that lives for the whole process.
    if let Err(error) = unsafe { SetConsoleCtrlHandler(Some(handler), true) } {
        tracing::debug!("no console Ctrl+C handler: {error}");
    }
}
