//! Starting with Windows, as just the icon next to the clock. It is a line in the user's own part
//! of the registry, the one Task Manager and Windows Settings show; they switch it off with a mark
//! of their own beside it. Not one of our settings, so what we show is always what will happen.
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

/// The installer takes it away under the same name.
const NAME: &str = "DocOpen";
const PLACE: &str = r"Software\Microsoft\Windows\CurrentVersion";

pub fn on() -> bool {
    is_on(PLACE)
}

pub fn set(on: bool) {
    switch(PLACE, on);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The keys with the line itself, and with the mark of Windows.
fn keys(place: &str) -> (Vec<u16>, Vec<u16>) {
    (wide(&format!(r"{place}\Run")), wide(&format!(r"{place}\Explorer\StartupApproved\Run")))
}

fn is_on(place: &str) -> bool {
    let ((run, approved), name) = (keys(place), wide(NAME));
    let (mut mark, mut size) = ([0u8; 12], 12);
    unsafe {
        let marked = RegGetValueW(HKEY_CURRENT_USER, approved.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, null_mut(), mark.as_mut_ptr().cast(), &mut size) == 0;
        let off = marked && mark[0] % 2 == 1; // even is on, odd is off
        !off && RegGetValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0
    }
}

fn switch(place: &str, on: bool) {
    let ((run, approved), name) = (keys(place), wide(NAME));
    let Ok(exe) = std::env::current_exe() else { return };
    let line = wide(&format!("\"{}\" --tray", exe.display()));
    unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, approved.as_ptr(), name.as_ptr());
        if on {
            RegSetKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr(), REG_SZ, line.as_ptr().cast(), size_of_val(&line[..]) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_on_and_off_also_when_windows_did() {
        // Somewhere else in the registry: this must never start anything.
        let place = format!(r"Software\DocOpenTest-{}", std::process::id());
        let ((run, approved), name) = (keys(&place), wide(NAME));
        let mark = |first: u8| unsafe {
            let bytes = [first, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
            assert_eq!(RegSetKeyValueW(HKEY_CURRENT_USER, approved.as_ptr(), name.as_ptr(), REG_BINARY, bytes.as_ptr().cast(), 12), 0);
        };
        assert!(!is_on(&place));
        switch(&place, true);
        assert!(is_on(&place));
        let (mut line, mut size) = ([0u16; 600], 1200);
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), line.as_mut_ptr().cast(), &mut size) };
        let line = String::from_utf16_lossy(&line[..size as usize / 2 - 1]);
        assert_eq!((r, line), (0, format!("\"{}\" --tray", std::env::current_exe().unwrap().display())));

        mark(3);
        assert!(!is_on(&place), "switched off in Task Manager");
        switch(&place, true);
        assert!(is_on(&place), "and on again here");
        mark(2);
        assert!(is_on(&place));
        switch(&place, false);
        assert!(!is_on(&place));
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&place).as_ptr()) };
    }
}
