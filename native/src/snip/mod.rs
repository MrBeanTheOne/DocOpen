//! Screenshots: what to capture, and reading it from the screen.
//!
//! Everything here is in physical pixels: the process is per-monitor DPI aware, so
//! Windows never scales our coordinates or our windows.
mod overlay;

pub use overlay::{Overlay, dim};

use crate::gdi::Dib;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Region,
    /// The monitor the mouse is on.
    Screen,
    All,
}

/// Every mode, with its name on the command line and in menus.
pub const MODES: [(Mode, &str, &str); 3] =
    [(Mode::Region, "region", "Region"), (Mode::Screen, "screen", "Full screen"), (Mode::All, "all", "All screens")];
/// Seconds to wait first: time to open the menu that should be in the picture.
pub const DELAYS: [u64; 4] = [0, 3, 5, 10];
pub const HOTKEY: &str = "Ctrl+Alt+S";

/// The window that stays out of the picture: our own. 0 when there is none.
pub static OWN_WINDOW: AtomicIsize = AtomicIsize::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Takes a screenshot on a thread of its own, so an open file dialog can't hold it up.
/// `done` gets None when the user cancels. While one is being taken, asking again does nothing.
pub fn start(mode: Mode, delay: Duration, done: impl FnOnce(Option<Shot>) + Send + 'static) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let shot = take(mode);
        BUSY.store(false, SeqCst);
        done(shot);
    });
}

fn take(mode: Mode) -> Option<Shot> {
    let before = unsafe { GetForegroundWindow() };
    let area = if mode == Mode::Screen { cursor_monitor() } else { virtual_screen() };
    let mut screen = without_own_window(|| grab(area))?;
    if mode != Mode::Region {
        return Some(Shot { w: screen.w, h: screen.h, bgra: screen.bytes().to_vec() });
    }
    let picked = Overlay::show(screen, true)?.pick();
    if picked.is_none() {
        unsafe { SetForegroundWindow(before) };
    }
    picked
}

/// Windows leaves our window out of captures meanwhile, so it never has to be hidden,
/// and can't get lost if something goes wrong. Needs Windows 10 2004.
fn without_own_window<T>(f: impl FnOnce() -> T) -> T {
    let own = OWN_WINDOW.load(SeqCst) as HWND;
    unsafe {
        SetWindowDisplayAffinity(own, WDA_EXCLUDEFROMCAPTURE);
        // Our window and the tray's menu are gone from the next picture Windows puts together.
        DwmFlush();
        DwmFlush();
        let out = f();
        SetWindowDisplayAffinity(own, WDA_NONE);
        out
    }
}

/// Pixels as Windows hands them over: BGRA, top row first, alpha meaningless.
pub struct Shot {
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

impl Shot {
    /// Rectangle in this shot's own pixels; the part outside the shot is dropped.
    pub fn crop(&self, r: RECT) -> Option<Shot> {
        cut(&self.bgra, self.w, self.h, r)
    }

    pub fn to_rgba(&self) -> Vec<[u8; 4]> {
        self.bgra.chunks_exact(4).map(|p| [p[2], p[1], p[0], 255]).collect()
    }
}

fn cut(bgra: &[u8], from_w: i32, from_h: i32, r: RECT) -> Option<Shot> {
    let (l, t) = (r.left.max(0), r.top.max(0));
    let (w, h) = (r.right.min(from_w) - l, r.bottom.min(from_h) - t);
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in t..t + h {
        let i = ((y * from_w + l) * 4) as usize;
        out.extend_from_slice(&bgra[i..i + (w * 4) as usize]);
    }
    Some(Shot { w, h, bgra: out })
}

/// Must run before the first window or capture call of the process.
pub fn init_dpi() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Bounds of the whole desktop. The origin can be negative.
pub fn virtual_screen() -> RECT {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

/// Bounds of the monitor the mouse is on.
pub fn cursor_monitor() -> RECT {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
        mi.rcMonitor
    }
}

/// Captures a rectangle of the desktop (virtual-screen coordinates).
pub fn capture(r: RECT) -> Option<Shot> {
    let mut dib = grab(r)?;
    Some(Shot { w: dib.w, h: dib.h, bgra: dib.bytes().to_vec() })
}

/// The same, as a bitmap Windows can draw with. About 40 ms for two monitors, nearly all of
/// it Windows fetching the picture; copies on top of that are what one can save.
pub fn grab(r: RECT) -> Option<Dib> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let dib = Dib::new(w, h)?;
    unsafe {
        let screen = GetDC(null_mut());
        let ok = BitBlt(dib.dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return None;
        }
    }
    Some(dib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::w;

    unsafe extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// Shows a small window for a moment.
    #[test]
    fn our_own_window_stays_out_of_the_picture() {
        const PINK: u32 = 0x00c8_32fa;
        init_dpi();
        unsafe {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(plain);
            wc.lpszClassName = w!("DocOpenTestPink");
            wc.hbrBackground = CreateSolidBrush(PINK);
            RegisterClassW(&wc);
            let at = cursor_monitor();
            let r = RECT { left: at.left + 40, top: at.top + 40, right: at.left + 140, bottom: at.top + 100 };
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(ex, wc.lpszClassName, w!(""), WS_POPUP, r.left, r.top, 100, 60, null_mut(), null_mut(), null_mut(), std::ptr::null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
            DwmFlush();
            DwmFlush();
            let pink = |s: Option<Shot>| s.unwrap().bgra.chunks_exact(4).filter(|p| p[..3] == [0xc8, 0x32, 0xfa]).count();
            let plain = pink(capture(r));
            OWN_WINDOW.store(hwnd as isize, SeqCst);
            let without = pink(without_own_window(|| capture(r)));
            OWN_WINDOW.store(0, SeqCst);
            let mut affinity = 1;
            GetWindowDisplayAffinity(hwnd, &mut affinity);
            DestroyWindow(hwnd);
            assert_eq!((plain, without, affinity), (6000, 0, WDA_NONE));
        }
    }
}
