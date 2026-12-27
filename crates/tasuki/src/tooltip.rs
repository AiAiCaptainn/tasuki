//! The bar's tooltips. egui draws tooltips inside the window they belong to,
//! and the bar's is only a line or two tall, so longer ones were cut off.
//! These are small windows of their own, shown below the bar.
//!
//! Windows' ready-made tooltip control was tried first: it crashed when
//! asked for its size and left out the last line of longer texts.

use crate::theme::{CARD, CHECK_BORDER, TEXT};
use eframe::egui::{self, Color32};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DRAW_TEXT_FORMAT, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint,
    FW_NORMAL, FillRect, FrameRect, GetDC, HDC, HFONT, InvalidateRect, PAINTSTRUCT, ReleaseDC,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowRect, HTTRANSPARENT,
    HWND_TOPMOST, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
    ShowWindow, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// How long the pointer rests on something before its tooltip shows.
const DELAY: Duration = Duration::from_millis(400);
/// In logical pixels; longer lines wrap.
const MAX_WIDTH: f32 = 420.0;
const TEXT_SIZE: f32 = 13.0;
const PADDING: f32 = 6.0;
/// Space between the bar and the tooltip.
const GAP: f32 = 4.0;

/// A tooltip the bar wants shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tip {
    /// The left edge of what it describes, in physical pixels from the
    /// bar's left edge.
    pub x: i32,
    pub text: String,
}

impl Tip {
    /// The tip for `response`, if the pointer is on it.
    pub fn on_hover(response: &egui::Response, text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        (response.hovered() && !text.is_empty()).then(|| Self {
            x: (response.rect.left() * response.ctx.pixels_per_point()).round() as i32,
            text,
        })
    }
}

/// Decides when a tooltip shows: after a short rest, at once when moving on
/// from one already shown, and not again after a click until the pointer has
/// moved to something else.
#[derive(Debug, Default)]
struct Timing {
    /// What the pointer is on, by position (its text may change), and since
    /// when.
    on: Option<(i32, Instant)>,
    showing: bool,
    clicked: bool,
}

impl Timing {
    fn show(&mut self, x: Option<i32>, pressed: bool, now: Instant) -> bool {
        let Some(x) = x else {
            *self = Self::default();
            return false;
        };
        let since = match self.on {
            Some((on, since)) if on == x => since,
            _ => {
                self.on = Some((x, now));
                self.clicked = false;
                now
            }
        };
        self.clicked |= pressed;
        self.showing =
            !self.clicked && (self.showing || now.saturating_duration_since(since) >= DELAY);
        self.showing
    }
}

#[derive(Debug, Default)]
pub struct Tooltip {
    window: Option<Window>,
    timing: Timing,
    shown: Option<Tip>,
}

impl Tooltip {
    /// Shows, moves or hides the tooltip. Call it every frame with what the
    /// pointer is on; `bar` is the bar's window.
    pub fn update(&mut self, ctx: &egui::Context, bar: HWND, tip: Option<Tip>) {
        let pressed = ctx.input(|input| input.pointer.any_down());
        let show = self
            .timing
            .show(tip.as_ref().map(|tip| tip.x), pressed, Instant::now());
        if tip.is_some() && !show && !self.timing.clicked {
            ctx.request_repaint_after(DELAY);
        }
        let wanted = tip.filter(|_| show);
        if wanted == self.shown {
            return;
        }
        match &wanted {
            Some(tip) => {
                let scale = ctx.pixels_per_point();
                if self.window.as_ref().is_none_or(|w| w.scale != scale) {
                    self.window = Window::new(bar, scale);
                }
                if let Some(window) = &self.window {
                    window.show(tip);
                }
            }
            None => {
                if let Some(window) = &self.window {
                    window.hide();
                }
            }
        }
        self.shown = wanted;
    }
}

/// What the tooltip window paints. There is one tooltip, on the UI thread,
/// so its window procedure finds it here.
#[derive(Debug, Default)]
struct Content {
    text: Vec<u16>,
    font: HFONT,
    padding: i32,
}

thread_local! {
    static CONTENT: RefCell<Content> = RefCell::new(Content::default());
}

const TEXT_FORMAT: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_NOPREFIX.0 | DT_WORDBREAK.0);

/// The tooltip window, made for one display scale.
#[derive(Debug)]
struct Window {
    hwnd: HWND,
    bar: HWND,
    font: HFONT,
    scale: f32,
}

impl Window {
    fn new(bar: HWND, scale: f32) -> Option<Self> {
        let class = w!("TasukiTooltip");
        let description = WNDCLASSW {
            lpfnWndProc: Some(window_procedure),
            lpszClassName: class,
            ..WNDCLASSW::default()
        };
        // SAFETY: `description` is live and its procedure is ours. The
        // window is owned by the bar's live window on this thread, and the
        // font lives as long as this value.
        unsafe {
            // Fails harmlessly when registered before (another scale).
            RegisterClassW(&description);
            let hwnd = CreateWindowExW(
                // Transparent to the mouse, so it never takes the hover away.
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
                class,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(bar),
                None,
                None,
                None,
            );
            let hwnd = match hwnd {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    tracing::warn!("could not create a tooltip: {error}");
                    return None;
                }
            };
            let font = CreateFontW(
                -((TEXT_SIZE * scale).round() as i32),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                Default::default(),
                Default::default(),
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            Some(Self {
                hwnd,
                bar,
                font,
                scale,
            })
        }
    }

    fn show(&self, tip: &Tip) {
        let px = |logical: f32| (logical * self.scale).round() as i32;
        let mut bar = RECT::default();
        // SAFETY: reads the bar's live window into a live structure.
        if let Err(error) = unsafe { GetWindowRect(self.bar, &mut bar) } {
            tracing::debug!("could not find the bar for a tooltip: {error}");
            return;
        }
        let padding = px(PADDING);
        let text: Vec<u16> = tip.text.encode_utf16().collect();
        let (width, height) = self.measure(&text, px(MAX_WIDTH));
        let (width, height) = (width + 2 * padding, height + 2 * padding);
        CONTENT.set(Content {
            text,
            font: self.font,
            padding,
        });
        let x = place(bar.left + tip.x, width, bar.left, bar.right);
        // SAFETY: moves, shows and repaints our live window.
        unsafe {
            if let Err(error) = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                bar.bottom + px(GAP),
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) {
                tracing::debug!("could not show a tooltip: {error}");
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// The size of `text` in physical pixels, wrapped at `max_width`.
    fn measure(&self, text: &[u16], max_width: i32) -> (i32, i32) {
        let mut rect = RECT {
            right: max_width,
            ..RECT::default()
        };
        // SAFETY: the device context is released again, with the font it
        // had; DT_CALCRECT only writes to `rect`.
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            draw_text(dc, self.font, text, &mut rect, DT_CALCRECT);
            ReleaseDC(Some(self.hwnd), dc);
        }
        (rect.right, rect.bottom)
    }

    fn hide(&self) {
        // SAFETY: hides our live window.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: both are ours, and nothing paints with the font once the
        // window is gone. The window may already be gone with the bar that
        // owns it; then destroying it fails harmlessly.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.font.into());
        }
    }
}

/// Draws (or, with `DT_CALCRECT`, measures) wrapped text.
///
/// # Safety
///
/// `dc` must be a live device context and `font` a live font.
unsafe fn draw_text(dc: HDC, font: HFONT, text: &[u16], rect: &mut RECT, extra: DRAW_TEXT_FORMAT) {
    // DrawText takes the text as writable, though it only writes to it with
    // flags not used here.
    let mut text = text.to_vec();
    // SAFETY: as the caller promises; the previous font is put back.
    unsafe {
        let before = SelectObject(dc, font.into());
        DrawTextW(dc, &mut text, rect, TEXT_FORMAT | extra);
        SelectObject(dc, before);
    }
}

extern "system" fn window_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        // SAFETY: passes on the message as it came.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn paint(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let mut rect = RECT::default();
    // SAFETY: Windows asked this live window to paint. The brushes are
    // deleted after use, and the content's font outlives the window.
    unsafe {
        let dc = BeginPaint(hwnd, &mut paint);
        if GetClientRect(hwnd, &mut rect).is_ok() {
            let fill = CreateSolidBrush(colour(CARD));
            let border = CreateSolidBrush(colour(CHECK_BORDER));
            FillRect(dc, &rect, fill);
            FrameRect(dc, &rect, border);
            let _ = DeleteObject(fill.into());
            let _ = DeleteObject(border.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, colour(TEXT));
            CONTENT.with_borrow(|content| {
                let mut inside = RECT {
                    left: rect.left + content.padding,
                    top: rect.top + content.padding,
                    right: rect.right - content.padding,
                    bottom: rect.bottom - content.padding,
                };
                draw_text(
                    dc,
                    content.font,
                    &content.text,
                    &mut inside,
                    DRAW_TEXT_FORMAT(0),
                );
            });
        }
        let _ = EndPaint(hwnd, &paint);
    }
}

/// Where the tooltip starts: at `x`, or further left to end on the screen.
fn place(x: i32, width: i32, left: i32, right: i32) -> i32 {
    x.min(right - width).max(left)
}

fn colour(colour: Color32) -> COLORREF {
    let [r, g, b, _] = colour.to_array();
    COLORREF(u32::from_le_bytes([r, g, b, 0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_the_screen() {
        assert_eq!(place(100, 300, 0, 1920), 100);
        assert_eq!(place(1800, 300, 0, 1920), 1620);
        // Wider than the screen: start at its left edge.
        assert_eq!(place(-50, 3000, -1920, 0), -1920);
    }

    /// The bug this replaced: only about two lines were visible.
    #[test]
    fn makes_room_for_every_line() {
        // SAFETY: a hidden stand-in for the bar, destroyed below.
        let bar = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                WS_POPUP,
                // Off the screen, so nothing flashes up during the tests.
                -20_000,
                -20_000,
                800,
                50,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let window = Window::new(bar, 1.25).unwrap();
        let height = |text: &str| {
            window.show(&Tip {
                x: 0,
                text: text.into(),
            });
            let mut rect = RECT::default();
            // SAFETY: reads our live window into a live structure.
            unsafe { GetWindowRect(window.hwnd, &mut rect) }.unwrap();
            rect.bottom - rect.top
        };
        let one = height("One");
        let five = height("One\nTwo\nThree\nFour\nFive");
        assert!(one > 16, "{one}");
        assert!(five > one + 4 * 13, "{one} {five}");
        window.hide();
        drop(window);
        // SAFETY: our own window, no longer used.
        unsafe { DestroyWindow(bar) }.unwrap();
    }

    #[test]
    fn shows_after_a_rest_and_not_after_a_click() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut timing = Timing::default();
        assert!(!timing.show(Some(10), false, at(0)));
        assert!(!timing.show(Some(10), false, at(300)));
        assert!(timing.show(Some(10), false, at(400)));
        // Straight on to the next one.
        assert!(timing.show(Some(80), false, at(410)));
        // A click hides it, for as long as the pointer stays.
        assert!(!timing.show(Some(80), true, at(500)));
        assert!(!timing.show(Some(80), false, at(5000)));
        assert!(!timing.show(None, false, at(5100)));
        assert!(!timing.show(Some(80), false, at(5200)));
        assert!(timing.show(Some(80), false, at(5600)));
    }
}
