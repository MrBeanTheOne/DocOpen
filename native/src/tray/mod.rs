//! The icon next to the clock: a tiny process of its own, so screenshots and recent files
//! stay at hand without a window in memory. It also owns the screenshot hotkey.
//! All it does is pass requests to the window, or start one.
mod menu;

use crate::snip::MODES;
use crate::{APP, instance, state};
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Threading::DETACHED_PROCESS;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

/// What the icon sends us.
const ICON_EVENT: u32 = WM_APP;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

struct Tray {
    icon: HICON,
    /// False while another program has the key combination.
    hotkey: bool,
    /// Sent to every window when the taskbar starts over and has forgotten its icons.
    taskbar_created: u32,
}

/// What our window is known by; one per user, like the pipe of `instance`.
fn class() -> Vec<u16> {
    let name = format!("DocOpenTray-{}", std::env::var("USERNAME").unwrap_or_default());
    name.encode_utf16().chain([0]).collect()
}

fn window() -> HWND {
    unsafe { FindWindowW(class().as_ptr(), null()) }
}

/// Puts the icon there, unless it is already.
pub fn start() {
    if window().is_null() {
        launch(&["--tray"]);
    }
}

/// Takes the icon away, and the hotkey with it.
pub fn stop() {
    let hwnd = window();
    if !hwnd.is_null() {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    }
}

/// Starts another DocOpen, which may come to the front.
fn launch(args: &[&str]) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut command = std::process::Command::new(&exe);
    // Not the folder of whatever file was opened first: that one could no longer be deleted.
    command.current_dir(exe.parent().unwrap_or(&exe)).args(args).creation_flags(DETACHED_PROCESS);
    if let Ok(child) = command.spawn() {
        unsafe { AllowSetForegroundWindow(child.id()) };
    }
}

fn ask(args: &[&str]) {
    if !instance::send(APP, args) {
        launch(args);
    }
}

/// The tray process. Returns when it is told to stop.
pub fn run() {
    if !window().is_null() {
        return;
    }
    state::set_snip_delay(&state::data_dir(), 0); // a forgotten delay would look like a broken hotkey
    menu::allow_dark();
    unsafe {
        let class = class();
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Never shown, but a real window: message-only ones don't hear about a new taskbar.
        let hwnd = CreateWindowExW(0, class.as_ptr(), w!("DocOpen tray"), 0, 0, 0, 0, 0, null_mut(), null_mut(), wc.hInstance, null());
        if hwnd.is_null() {
            return;
        }
        let t = Tray { icon: load_icon(), hotkey: register(hwnd), taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")) };
        add_icon(hwnd, &t);
        // From here on it belongs to the window procedure, until the process ends.
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(Box::new(t)) as isize);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

unsafe fn register(hwnd: HWND) -> bool {
    unsafe { RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'S' as u32) != 0 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
        if p.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        match msg {
            ICON_EVENT => match lp as u32 & 0xffff {
                NIN_SELECT | NIN_KEYSELECT => ask(&[]),
                WM_CONTEXTMENU => {
                    // Whoever had the hotkey may be gone by now.
                    (*p).hotkey = (*p).hotkey || register(hwnd);
                    let at = POINT { x: (wp & 0xffff) as i16 as i32, y: ((wp >> 16) & 0xffff) as i16 as i32 };
                    menu::show(hwnd, at, (*p).hotkey);
                }
                _ => {}
            },
            WM_HOTKEY => ask(&["--snip", MODES[0].1]),
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                PostQuitMessage(0);
            }
            _ if msg == (*p).taskbar_created => add_icon(hwnd, &*p),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d
}

unsafe fn add_icon(hwnd: HWND, t: &Tray) {
    let mut d = icon_data(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = ICON_EVENT;
    d.hIcon = t.icon;
    for (to, from) in d.szTip.iter_mut().zip("DocOpen".encode_utf16()) {
        *to = from;
    }
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    unsafe {
        Shell_NotifyIconW(NIM_ADD, &d);
        Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

/// The picture in our .ico that fits the tray best.
fn load_icon() -> HICON {
    let file = include_bytes!("../../assets/icon.ico");
    let want = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let count = u16::from_le_bytes([file[4], file[5]]) as usize;
    let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    // Smallest first; a side of 0 means 256.
    let entry = (0..count).map(|i| 6 + 16 * i).find(|e| file[*e] == 0 || file[*e] as i32 >= want).unwrap_or(6);
    let image = &file[number(entry + 12)..][..number(entry + 8)];
    unsafe { CreateIconFromResourceEx(image.as_ptr(), image.len() as u32, 1, 0x0003_0000, want, want, LR_DEFAULTCOLOR) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_loads() {
        assert!(!super::load_icon().is_null());
    }
}
