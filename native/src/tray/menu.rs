//! The menu of the tray icon.
use super::ask;
use crate::snip::{DELAYS, HOTKEY, MODES};
use crate::state::{self, Settings};
use crate::{APP, instance};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

// Commands. The last three count up from here.
const OPEN: usize = 1;
const NEW: usize = 2;
const NEW_PICTURE: usize = 3;
const QUIT: usize = 4;
const SNIP: usize = 10;
const DELAY: usize = 20;
const RECENT: usize = 100;

/// The screenshot part of the open menu, and what was picked there.
static SHOTS: AtomicIsize = AtomicIsize::new(0);
static PICKED: AtomicUsize = AtomicUsize::new(0);
static SECONDS: AtomicU64 = AtomicU64::new(0);

pub unsafe fn show(hwnd: HWND, at: POINT, hotkey: bool) {
    let data = state::data_dir();
    let recent = Settings::load(&data).recent;
    unsafe {
        let delay = state::snip_delay(&data);
        SECONDS.store(delay, SeqCst);
        let (menu, shots) = build(&recent, delay, hotkey);
        SetForegroundWindow(hwnd); // or the menu would stay open when the user clicks elsewhere
        let picked = track(hwnd, at, menu, shots);
        PostMessageW(hwnd, WM_NULL, 0, 0); // or the next menu could close at once
        DestroyMenu(menu);
        if SECONDS.load(SeqCst) != delay {
            state::set_snip_delay(&data, SECONDS.load(SeqCst)); // before the screenshot reads it
        }
        match picked {
            OPEN => ask(&[]),
            NEW => ask(&["--new"]),
            NEW_PICTURE => ask(&["--new-picture"]),
            // The window may have unsaved work. It ends us once it has closed.
            QUIT if instance::send(APP, &["--quit"]) => {}
            QUIT => _ = DestroyWindow(hwnd),
            SNIP..DELAY => ask(&["--snip", MODES[picked - SNIP].1]),
            DELAY..RECENT => state::set_snip_delay(&data, DELAYS[picked - DELAY]),
            RECENT.. => ask(&[&recent[picked - RECENT].to_string_lossy()]),
            _ => {}
        }
    }
}

/// Shows the menu and returns the command picked, or 0.
///
/// Windows fades the picked item out for 0.3 seconds, and that would be in the picture.
/// Closed without a pick a menu is gone at once, so screenshots are picked by the hook.
/// The hook also takes the delays, so that choosing one leaves the menu open for the rest.
unsafe fn track(hwnd: HWND, at: POINT, menu: HMENU, shots: HMENU) -> usize {
    unsafe {
        SHOTS.store(shots as isize, SeqCst);
        PICKED.store(0, SeqCst);
        let hook = SetWindowsHookExW(WH_MSGFILTER, Some(pick_early), null_mut(), GetCurrentThreadId());
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null()) as usize;
        UnhookWindowsHookEx(hook);
        if (SNIP..DELAY).contains(&id) {
            std::thread::sleep(Duration::from_millis(300)); // picked some other way, by its first letter perhaps
        }
        id.max(PICKED.load(SeqCst))
    }
}

/// Sees what goes to the open menu before the menu does.
unsafe extern "system" fn pick_early(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == MSGF_MENU as i32 && take(&*(lp as *const MSG)) {
            return 1;
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

/// True when the menu shouldn't get to see it.
unsafe fn take(msg: &MSG) -> bool {
    unsafe {
        let shots = SHOTS.load(SeqCst) as HMENU;
        let (at, done) = match msg.message {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => (MenuItemFromPoint(null_mut(), shots, msg.pt), false),
            WM_LBUTTONUP | WM_RBUTTONUP => (MenuItemFromPoint(null_mut(), shots, msg.pt), true),
            WM_KEYDOWN if msg.wParam == VK_RETURN as usize => {
                let lit = |i: &i32| GetMenuState(shots, *i as u32, MF_BYPOSITION) & MF_HILITE != 0;
                ((0..GetMenuItemCount(shots)).find(lit).unwrap_or(-1), true)
            }
            _ => return false,
        };
        if at < 0 {
            return false;
        }
        match GetMenuItemID(shots, at) as usize {
            id @ SNIP..DELAY if done => {
                PICKED.store(id, SeqCst);
                EndMenu();
                true
            }
            // Pressing is ours too, or the menu would wait for a release that never comes.
            id @ DELAY..RECENT => {
                if done {
                    SECONDS.store(DELAYS[id - DELAY], SeqCst);
                    mark_delay(shots, id - DELAY);
                    repaint();
                }
                true
            }
            _ => false,
        }
    }
}

unsafe fn mark_delay(shots: HMENU, i: usize) {
    unsafe { CheckMenuRadioItem(shots, DELAY as u32, (DELAY + DELAYS.len() - 1) as u32, (DELAY + i) as u32, MF_BYCOMMAND) };
}

/// An open menu doesn't show changes by itself.
unsafe fn repaint() {
    unsafe {
        let mut menu = null_mut();
        loop {
            menu = FindWindowExW(null_mut(), menu, w!("#32768"), null());
            if menu.is_null() {
                return;
            }
            InvalidateRect(menu, null(), 1);
        }
    }
}

/// The menu, and the screenshot part of it.
unsafe fn build(recent: &[PathBuf], delay: u64, hotkey: bool) -> (HMENU, HMENU) {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    unsafe {
        let item = |menu, on: MENU_ITEM_FLAGS, id: usize, text: &str| AppendMenuW(menu, MF_STRING | on, id, wide(text).as_ptr());
        let line = |menu| AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let shots = CreatePopupMenu();
        for (i, (_, _, label)) in MODES.iter().enumerate() {
            let keys = if i == 0 && hotkey { format!("\t{HOTKEY}") } else { String::new() };
            item(shots, 0, SNIP + i, &format!("{label}{keys}"));
        }
        line(shots);
        for (i, secs) in DELAYS.iter().enumerate() {
            let label = if *secs == 0 { "No delay".into() } else { format!("{secs} second delay") };
            item(shots, 0, DELAY + i, &label);
        }
        if let Some(i) = DELAYS.iter().position(|d| *d == delay) {
            mark_delay(shots, i);
        }

        let new = CreatePopupMenu();
        item(new, 0, NEW, "Text");
        item(new, 0, NEW_PICTURE, "Picture…");

        let files = CreatePopupMenu();
        for (i, path) in recent.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            item(files, 0, RECENT + i, &name.replace('&', "&&"));
        }

        let menu = CreatePopupMenu();
        item(menu, MF_POPUP, shots as usize, "Screenshot");
        item(menu, MF_POPUP, new as usize, "New");
        item(menu, MF_POPUP | if recent.is_empty() { MF_GRAYED } else { 0 }, files as usize, "Recent files");
        line(menu);
        item(menu, 0, OPEN, "Open DocOpen");
        item(menu, 0, QUIT, "Quit");
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        (menu, shots)
    }
}

/// Lets our menu be dark when Windows is. An unnamed function in Windows, but what every
/// program with dark menus uses; without it the menu is simply light.
pub fn allow_dark() {
    unsafe {
        let lib = LoadLibraryExW(w!("uxtheme.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if let Some(f) = GetProcAddress(lib, 135 as *const u8) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(1); // allow dark
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_it_should() {
        let recent: Vec<PathBuf> = ["C:\\a.txt", "C:\\this & that.png"].map(Into::into).to_vec();
        unsafe {
            let (menu, _) = build(&recent, 5, true);
            assert_eq!(GetMenuItemCount(menu), 6);
            let text = |id: usize| {
                let mut buf = [0u16; 64];
                let n = GetMenuStringW(menu, id as u32, buf.as_mut_ptr(), 64, MF_BYCOMMAND);
                String::from_utf16_lossy(&buf[..n as usize])
            };
            assert_eq!(text(SNIP), "Region\tCtrl+Alt+S");
            assert_eq!(text(RECENT + 1), "this && that.png");
            let checked = |id: usize| GetMenuState(menu, id as u32, MF_BYCOMMAND) & MF_CHECKED != 0;
            assert_eq!([0, 1, 2, 3].map(|i| checked(DELAY + i)), [false, false, true, false]);
            DestroyMenu(menu);
        }
    }

    /// Once the menu is up: clicks "5 second delay", looks, then clicks "Full screen".
    unsafe extern "system" fn clicker(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_ENTERIDLE && PICKED.load(SeqCst) == 0 {
                let shots = SHOTS.load(SeqCst) as HMENU;
                let click = |item: u32| {
                    let mut r: RECT = std::mem::zeroed();
                    GetMenuItemRect(null_mut(), shots, item, &mut r);
                    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        let mut m: MSG = std::mem::zeroed();
                        (m.message, m.pt) = (message, POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
                        pick_early(MSGF_MENU as i32, 0, &m as *const MSG as LPARAM);
                    }
                    r
                };
                // Which rows have a mark in front of them on the screen.
                let marks = || {
                    windows_sys::Win32::Graphics::Gdi::UpdateWindow(lp as HWND);
                    std::thread::sleep(Duration::from_millis(60));
                    [4, 5, 6, 7].map(|i| {
                        let mut r: RECT = std::mem::zeroed();
                        GetMenuItemRect(null_mut(), shots, i, &mut r);
                        let front = RECT { left: r.left + 4, top: r.top + 4, right: r.left + (r.bottom - r.top), bottom: r.bottom - 4 };
                        let s = crate::snip::capture(front).unwrap();
                        s.bgra.chunks_exact(4).filter(|p| p[..3] != s.bgra[..3]).count() > 4
                    })
                };
                assert_eq!(marks(), [true, false, false, false]);
                click(6);
                assert!(IsWindow(lp as HWND) != 0 && PICKED.load(SeqCst) == 0, "still open");
                assert_eq!(marks(), [false, false, true, false]);
                click(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    #[test]
    #[ignore = "shows a menu for a moment"]
    fn a_delay_leaves_the_menu_open_and_a_screenshot_closes_it() {
        unsafe {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(clicker);
            wc.lpszClassName = w!("DocOpenTestMenu");
            RegisterClassW(&wc);
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            let hwnd = CreateWindowExW(ex, wc.lpszClassName, w!(""), WS_POPUP, 60, 60, 20, 20, null_mut(), null_mut(), null_mut(), null());
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            let (menu, shots) = build(&[], 0, true);
            SECONDS.store(0, SeqCst);
            // The submenu on its own: opening it takes a real mouse.
            let picked = track(hwnd, POINT { x: 60, y: 60 }, shots, shots);
            DestroyMenu(menu);
            DestroyWindow(hwnd);
            assert_eq!((picked, SECONDS.load(SeqCst)), (SNIP + 1, 5));
        }
    }
}
