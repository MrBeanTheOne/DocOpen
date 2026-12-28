//! The region picker: the desktop frozen and dimmed, with a rectangle to drag.
//!
//! One popup covers the whole virtual desktop, so monitors with different scaling need no
//! special handling and a selection may cross from one to another.
use super::{Shot, cursor_monitor, cut, virtual_screen};
use crate::gdi::Dib;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

/// Anything smaller is a click, not a region.
const MIN_SIDE: i32 = 3;

pub fn dim(bgra: &[u8], out: &mut [u8]) {
    out.iter_mut().zip(bgra).for_each(|(to, &b)| *to = (b as u16 * 9 / 16) as u8);
}

struct Picker {
    bright: Dib,
    dim: Dib,
    back: Dib,
    font: HFONT,
    /// Text height; everything around text is measured in it.
    em: i32,
    /// Top centre of the monitor in use, where the instructions go.
    top: POINT,
    start: Option<POINT>,
    sel: RECT,
    done: Option<bool>, // Some(true) = picked, Some(false) = cancelled
}

pub struct Overlay {
    pub hwnd: HWND,
    /// Ours to free. Not a Box: the compiler takes for granted that nobody else changes what
    /// a Box holds, and the window procedure does. Release builds then never saw the drag end.
    state: *mut Picker,
}

impl Overlay {
    /// Shows the frozen desktop, `bright`: a picture of the whole `virtual_screen()`.
    pub fn show(bright: Dib, activate: bool) -> Option<Overlay> {
        let vs = virtual_screen();
        let (w, h) = (bright.w, bright.h);
        let here = cursor_monitor();
        let mut state = Box::new(Picker {
            bright,
            dim: Dib::new(w, h)?,
            back: Dib::new(w, h)?,
            font: null_mut(),
            em: unsafe { GetDpiForSystem() as i32 * 14 / 96 },
            top: POINT { x: (here.left + here.right) / 2 - vs.left, y: here.top - vs.top },
            start: None,
            sel: unsafe { std::mem::zeroed() },
            done: None,
        });
        let s = &mut *state;
        dim(s.bright.bytes(), s.dim.bytes());
        unsafe {
            state.font = CreateFontW(-state.em, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0,
                CLEARTYPE_QUALITY as u32, 0, w!("Segoe UI"));
            let class = w!("DocOpenSnip");
            let inst = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = inst;
            wc.lpszClassName = class;
            wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
            RegisterClassW(&wc); // fails harmlessly when already registered
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if activate { 0 } else { WS_EX_NOACTIVATE };
            let hwnd = CreateWindowExW(ex, class, w!("DocOpen snip"), WS_POPUP, vs.left, vs.top, w, h,
                null_mut(), null_mut(), inst, null());
            if hwnd.is_null() {
                return None;
            }
            let state = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            // Creation may have adjusted the size for a monitor's DPI; put it back.
            SetWindowPos(hwnd, HWND_TOPMOST, vs.left, vs.top, w, h, SWP_NOACTIVATE);
            ShowWindow(hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if activate {
                SetForegroundWindow(hwnd);
                // After a delay Windows may not let us have the keyboard; Escape has to work regardless.
                RegisterHotKey(hwnd, 1, 0, VK_ESCAPE as u32);
            }
            UpdateWindow(hwnd);
            Some(Overlay { hwnd, state })
        }
    }

    /// Runs until the user picks a region or cancels.
    pub fn pick(self) -> Option<Shot> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while (*self.state).done.is_none() && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let s = &mut *self.state;
            if s.done != Some(true) {
                return None;
            }
            let (w, h) = (s.bright.w, s.bright.h);
            cut(s.bright.bytes(), w, h, s.sel)
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            UnregisterHotKey(self.hwnd, 1);
            DestroyWindow(self.hwnd);
            drop(Box::from_raw(self.state));
        }
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.font as _) };
    }
}

/// Selection plus its border and size label: the area to repaint when it changes.
fn painted_area(s: &Picker) -> RECT {
    let (r, m) = (s.sel, s.em * 3);
    RECT { left: r.left - 3, top: r.top - m, right: r.right.max(r.left + s.em * 12) + 3, bottom: r.bottom + m }
}

fn instructions_area(s: &Picker) -> RECT {
    RECT { left: 0, top: s.top.y, right: s.bright.w, bottom: s.top.y + s.em * 5 }
}

fn mouse(l: LPARAM) -> POINT {
    POINT { x: (l & 0xffff) as i16 as i32, y: ((l >> 16) & 0xffff) as i16 as i32 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Picker;
        if p.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let s = &mut *p;
        match msg {
            WM_LBUTTONDOWN => {
                s.start = Some(mouse(lp));
                SetCapture(hwnd);
                InvalidateRect(hwnd, &instructions_area(s), 0);
            }
            WM_MOUSEMOVE => {
                if let Some(a) = s.start {
                    let b = mouse(lp);
                    InvalidateRect(hwnd, &painted_area(s), 0);
                    s.sel = RECT {
                        left: a.x.min(b.x).max(0),
                        top: a.y.min(b.y).max(0),
                        right: a.x.max(b.x).min(s.bright.w),
                        bottom: a.y.max(b.y).min(s.bright.h),
                    };
                    InvalidateRect(hwnd, &painted_area(s), 0);
                }
            }
            WM_LBUTTONUP if s.start.is_some() => {
                ReleaseCapture();
                if s.sel.right - s.sel.left >= MIN_SIDE && s.sel.bottom - s.sel.top >= MIN_SIDE {
                    s.done = Some(true);
                } else {
                    InvalidateRect(hwnd, &painted_area(s), 0);
                    (s.start, s.sel) = (None, std::mem::zeroed());
                    InvalidateRect(hwnd, &instructions_area(s), 0);
                }
            }
            WM_RBUTTONDOWN | WM_CLOSE | WM_HOTKEY => s.done = Some(false),
            WM_SYSKEYUP => {} // Alt of the hotkey coming up; it would look for a menu
            WM_KEYDOWN if wp == VK_ESCAPE as usize => s.done = Some(false),
            WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => s.done = s.done.or(Some(false)),
            WM_DPICHANGED | WM_ERASEBKGND => return 1, // never rescale, never flash
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let c = ps.rcPaint;
                if s.start.is_none() {
                    paint(s, dc, c); // nothing moves yet, so nothing can flicker
                } else {
                    paint(s, s.back.dc, c);
                    BitBlt(dc, c.left, c.top, c.right - c.left, c.bottom - c.top, s.back.dc, c.left, c.top, SRCCOPY);
                }
                EndPaint(hwnd, &ps);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

unsafe fn paint(s: &Picker, dc: HDC, c: RECT) {
    unsafe {
        BitBlt(dc, c.left, c.top, c.right - c.left, c.bottom - c.top, s.dim.dc, c.left, c.top, SRCCOPY);
        if s.start.is_none() {
            caption(s, dc, "Drag to capture a region  ·  Esc to cancel", |w, _| POINT { x: s.top.x - w / 2, y: s.top.y + s.em * 2 });
        }
        let r = s.sel;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let white = GetStockObject(WHITE_BRUSH) as HBRUSH;
        FrameRect(dc, &RECT { left: r.left - 1, top: r.top - 1, right: r.right + 1, bottom: r.bottom + 1 }, white);
        BitBlt(dc, r.left, r.top, w, h, s.bright.dc, r.left, r.top, SRCCOPY);
        let gap = s.em / 2;
        caption(s, dc, &format!("{w} × {h}"), |_, tall| {
            // Above the selection, below it, or inside when it reaches from edge to edge.
            let y = [r.top - tall - gap, r.bottom + gap].into_iter().find(|y| *y >= 0 && y + tall <= s.bright.h);
            POINT { x: r.left, y: y.unwrap_or(r.top + gap) }
        });
    }
}

/// White text on a dark plate. `place` gets the plate's size and says where it goes.
unsafe fn caption(s: &Picker, dc: HDC, text: &str, place: impl Fn(i32, i32) -> POINT) {
    unsafe {
        let text: Vec<u16> = text.encode_utf16().collect();
        let old = SelectObject(dc, s.font as _);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, 0x00ff_ffff);
        let mut r: RECT = std::mem::zeroed();
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let (w, h) = (r.right + s.em, r.bottom + s.em / 2);
        let at = place(w, h);
        let mut plate = RECT { left: at.x, top: at.y, right: at.x + w, bottom: at.y + h };
        SetDCBrushColor(dc, 0x0014_1110);
        FillRect(dc, &plate, GetStockObject(DC_BRUSH) as HBRUSH);
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut plate, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_stay_on_the_picture() {
        let (w, h) = (900, 500);
        let dib = |v: u8| {
            let mut d = Dib::new(w, h).unwrap();
            d.bytes().fill(v);
            d
        };
        let (font, em) = unsafe { (CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI")), 14) };
        let mut s = Picker { bright: dib(200), dim: dib(112), back: dib(0), font, em, top: POINT { x: 450, y: 0 }, start: None, sel: unsafe { std::mem::zeroed() }, done: None };
        let all = RECT { left: 0, top: 0, right: w, bottom: h };
        // The plate's colour as BGR; how many pixels of it are in a band of rows.
        let plate = |s: &mut Picker, rows: std::ops::Range<i32>| {
            s.back.bytes().chunks_exact(4).enumerate().filter(|(i, p)| rows.contains(&(*i as i32 / w)) && p[..3] == [0x14, 0x11, 0x10]).count()
        };
        unsafe { paint(&s, s.back.dc, all) };
        assert!(plate(&mut s, 20..70) > 2000 && plate(&mut s, 70..h) == 0, "instructions at the top");
        s.start = Some(POINT { x: 0, y: 0 });
        // Room above, no room above, no room at all.
        for (sel, rows) in [((100, 200, 500, 400), 160..200), ((100, 5, 500, 400), 400..440), ((0, 0, w, h), 0..40)] {
            s.sel = RECT { left: sel.0, top: sel.1, right: sel.2, bottom: sel.3 };
            unsafe { paint(&s, s.back.dc, all) };
            assert!(plate(&mut s, rows) > 500, "{sel:?}");
            if let Some(dir) = std::env::var_os("DOCOPEN_LOOK") {
                let shot = Shot { w, h, bgra: s.back.bytes().to_vec() };
                let path = std::path::Path::new(&dir).join(format!("label-{}.png", sel.1));
                image::save_buffer(path, shot.to_rgba().as_flattened(), w as u32, h as u32, image::ColorType::Rgba8).unwrap();
            }
        }
    }
}
