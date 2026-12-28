//! One window per user: a second launch hands its arguments to the first and exits.
//! A named pipe is both the lock and the channel.
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// Proof of being the first instance; also the end that receives messages.
pub struct Server(OwnedHandle);

pub enum Claim {
    First(Server),
    /// The first instance has our arguments; nothing left to do.
    Delivered,
    /// It exists but doesn't answer. Better a second window than none.
    Stuck,
}

fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}-{}", std::env::var("USERNAME").unwrap_or_default())
}

/// Hands `args` to the first instance. False when there is none, or when it is busy with
/// another launch or going away.
pub fn send(name: &str, args: &[impl AsRef<str>]) -> bool {
    let Ok(mut pipe) = OpenOptions::new().write(true).open(pipe_path(name)) else { return false };
    unsafe {
        let mut pid = 0;
        GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid);
        AllowSetForegroundWindow(pid); // so its window may come to the front
    }
    let lines: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    pipe.write_all(lines.join("\n").as_bytes()).is_ok()
}

/// Becomes the first instance, or delivers `args` to it.
pub fn claim(name: &str, args: &[String]) -> Claim {
    let wide: Vec<u16> = pipe_path(name).encode_utf16().chain([0]).collect();
    // A first instance that is just closing may refuse us; then we take its place.
    for _ in 0..100 {
        let h = unsafe {
            CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 65536, 0, std::ptr::null())
        };
        if h != INVALID_HANDLE_VALUE {
            return Claim::First(Server(unsafe { OwnedHandle::from_raw_handle(h) }));
        }
        if send(name, args) {
            return Claim::Delivered;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Claim::Stuck
}

impl Server {
    /// Calls `on_message` for every later launch, from a background thread.
    pub fn listen(self, on_message: impl Fn(Vec<String>) + Send + 'static) {
        std::thread::spawn(move || {
            let h = self.0.as_raw_handle();
            let mut pipe = std::fs::File::from(self.0);
            loop {
                // Also returns when a client connected before we got here.
                unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) };
                let mut text = String::new();
                let ok = pipe.read_to_string(&mut text);
                unsafe { DisconnectNamedPipe(h) };
                if ok.is_ok() {
                    on_message(text.lines().map(str::to_owned).collect());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_launches_reach_the_first() {
        let name = format!("docopen-test-{}", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        let Claim::First(server) = claim(&name, &[]) else { panic!("not first") };
        server.listen(move |m| tx.send(m).unwrap());
        let clients: Vec<_> = (0..12)
            .map(|i| {
                let name = name.clone();
                std::thread::spawn(move || claim(&name, &[format!("C:\\é {i}.txt"), "--x".into()]))
            })
            .collect();
        assert!(clients.into_iter().all(|c| matches!(c.join().unwrap(), Claim::Delivered)));
        let mut got: Vec<_> = (0..12).map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        got.sort();
        assert_eq!(got.len(), 12);
        assert_eq!(got[0], ["C:\\é 0.txt", "--x"]);
    }
}
