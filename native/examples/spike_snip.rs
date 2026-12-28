//! Spike (b): region overlay across mixed-DPI monitors.
//!   spike_snip          list monitors only (shows nothing)
//!   spike_snip check    flash the overlay, re-capture, compare per monitor
//!   spike_snip look    the picker over a made-up picture, with a made-up drag; PNGs in %TEMP%
//!   spike_snip pick     drag a region; the crop is saved as a PNG in %TEMP%
use docopen::snip;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::{EnumDisplayMonitors, HDC, HMONITOR}};
use windows_sys::Win32::UI::HiDpi::GetDpiForMonitor;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn each(m: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> i32 {
    unsafe {
        let (mut x, mut y) = (0, 0);
        GetDpiForMonitor(m, 0, &mut x, &mut y);
        (*(out as *mut Vec<(RECT, u32)>)).push((*r, x));
    }
    1
}

fn look(vs: RECT) {
    let (w, h) = (vs.right - vs.left, vs.bottom - vs.top);
    let bgra = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, if (x / 40 + y / 40) % 2 == 0 { 230 } else { 160 }, 0])).collect();
    let bgra: Vec<u8> = bgra;
    let mut dib = docopen::gdi::Dib::new(w, h).unwrap();
    dib.bytes().copy_from_slice(&bgra);
    let overlay = snip::Overlay::show(dib, false).expect("overlay");
    let save = |name: &str| {
        unsafe { for _ in 0..4 { DwmFlush(); } }
        let s = snip::capture(vs).expect("capture");
        image::save_buffer(std::env::temp_dir().join(name), s.to_rgba().as_flattened(), w as u32, h as u32, image::ColorType::Rgba8).unwrap();
    };
    let post = |msg, x: i32, y: i32| unsafe { PostMessageW(overlay.hwnd, msg, 0, ((y << 16) | (x & 0xffff)) as LPARAM); };
    let pump = || unsafe {
        let mut m: MSG = std::mem::zeroed();
        while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
    };
    save("docopen-snip-hint.png");
    post(WM_LBUTTONDOWN, 300, 300);
    post(WM_MOUSEMOVE, 900, 700);
    pump();
    save("docopen-snip-drag.png");
    post(WM_LBUTTONUP, 900, 700);
    let r = overlay.pick().expect("picked");
    println!("picked {} x {}", r.w, r.h);
}

fn main() {
    snip::init_dpi();
    let vs = snip::virtual_screen();
    let mut mons: Vec<(RECT, u32)> = vec![];
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut mons as *mut _ as LPARAM) };
    println!("virtual screen {},{} {}x{}", vs.left, vs.top, vs.right - vs.left, vs.bottom - vs.top);
    for (r, dpi) in &mons {
        println!("monitor {},{} {}x{} at {}%", r.left, r.top, r.right - r.left, r.bottom - r.top, dpi * 100 / 96);
    }
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode.is_empty() { return; }
    if mode == "look" { return look(vs); }
    let t = Instant::now();
    let mut dib = snip::grab(vs).expect("capture");
    println!("capture {:?}", t.elapsed());
    let shot = snip::Shot { w: dib.w, h: dib.h, bgra: dib.bytes().to_vec() };
    let t = Instant::now();
    let overlay = snip::Overlay::show(dib, mode == "pick").expect("overlay");
    println!("overlay up {:?}", t.elapsed());
    if mode == "pick" {
        match overlay.pick() {
            Some(c) => {
                let path = std::env::temp_dir().join("docopen-snip-spike.png");
                image::save_buffer(&path, c.to_rgba().as_flattened(), c.w as u32, c.h as u32, image::ColorType::Rgba8).unwrap();
                println!("picked {}x{} -> {}", c.w, c.h, path.display());
            }
            None => println!("cancelled"),
        }
        return;
    }
    let mut wr: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(overlay.hwnd, &mut wr); for _ in 0..4 { DwmFlush(); } }
    std::thread::sleep(Duration::from_millis(100));
    let seen = snip::capture(vs).expect("recapture");
    drop(overlay);
    println!("window rect matches: {}", (wr.left, wr.top, wr.right, wr.bottom) == (vs.left, vs.top, vs.right, vs.bottom));
    let mut dimmed = vec![0; shot.bgra.len()];
    snip::dim(&shot.bgra, &mut dimmed);
    let want = snip::Shot { w: shot.w, h: shot.h, bgra: dimmed };
    for (r, dpi) in &mons {
        let local = RECT { left: r.left - vs.left, top: r.top - vs.top, right: r.right - vs.left, bottom: r.bottom - vs.top };
        let (a, b) = (want.crop(local).unwrap(), seen.crop(local).unwrap());
        let off = a.bgra.chunks_exact(4).zip(b.bgra.chunks_exact(4))
            .filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 2)).count();
        println!("monitor at {}%: {} of {} pixels differ", dpi * 100 / 96, off, a.bgra.len() / 4);
    }
}
