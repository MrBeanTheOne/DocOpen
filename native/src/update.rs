//! Updates. Next to each release lies a note, `update.json`, with its version and the
//! checksum of its installer, signed with a key that only the maker has. What fails the
//! signature or the checksum is never run, whoever put it there.
use serde::Deserialize;
use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PAGE: &str = "https://github.com/MrBeanTheOne/DocOpen/releases/latest/download";
/// The public key: an RSA modulus, for exponent 65537. While it is empty DocOpen can't
/// update itself and doesn't offer to.
static KEY: &[u8] = include_bytes!("../assets/update-key.bin");

const NOTE: &str = "update.json";
const SIGNATURE: &str = "update.json.sig";
const SETUP: &str = "DocOpen-Setup.exe";
/// Its time stamp says when we last looked.
const LOOKED: &str = "looked";
const EVERY: Duration = Duration::from_secs(20 * 3600);

#[derive(Deserialize)]
struct Note {
    version: String,
    sha256: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    /// Nothing newer.
    Current,
    /// Downloaded and checked; the new version.
    Ready(String),
    Failed(String),
}

pub fn possible() -> bool {
    !KEY.is_empty()
}

fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("DocOpen").join("update")
}

/// Looks for a newer version and downloads it, on a thread of its own. At most once a day,
/// unless the user `asked`.
pub fn check(asked: bool, tell: impl Fn(State) + Send + 'static) {
    if !possible() {
        return;
    }
    std::thread::spawn(move || {
        let dir = folder();
        if let Some(version) = ready(&dir, KEY) {
            return tell(State::Ready(version)); // an earlier window got it
        }
        let looked = fs::metadata(dir.join(LOOKED)).and_then(|m| m.modified()).ok();
        if !asked && looked.and_then(|t| t.elapsed().ok()).is_some_and(|t| t < EVERY) {
            return;
        }
        tell(State::Checking);
        tell(match refresh(&dir, KEY, download) {
            Ok(()) => ready(&dir, KEY).map_or(State::Current, State::Ready),
            Err(why) => State::Failed(why),
        });
    });
}

/// Starts the downloaded installer. It waits until we are gone, and then opens the new version.
pub fn install() {
    let dir = folder();
    if ready(&dir, KEY).is_some() {
        let _ = Command::new(dir.join(SETUP)).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]).spawn();
    }
}

/// Version of a complete, genuine and newer installer in the folder.
fn ready(dir: &Path, key: &[u8]) -> Option<String> {
    let note = note(dir, key).ok().filter(|n| newer(&n.version, VERSION));
    let fine = note.filter(|n| fs::read(dir.join(SETUP)).is_ok_and(|setup| sha256(&setup).eq_ignore_ascii_case(&n.sha256)));
    if fine.is_none() {
        let _ = fs::remove_file(dir.join(SETUP)); // installed by now, or no good
    }
    fine.map(|n| n.version)
}

/// Brings the folder up to date with the release page.
fn refresh(dir: &Path, key: &[u8], fetch: impl Fn(&str, &Path) -> Result<(), String>) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fetch(NOTE, &dir.join(NOTE))?;
    fetch(SIGNATURE, &dir.join(SIGNATURE))?;
    if newer(&note(dir, key)?.version, VERSION) {
        fetch(SETUP, &dir.join(SETUP))?;
        ready(dir, key).ok_or("The download is damaged.")?;
    }
    let _ = fs::write(dir.join(LOOKED), "");
    Ok(())
}

fn note(dir: &Path, key: &[u8]) -> Result<Note, String> {
    let read = |name| fs::read(dir.join(name)).map_err(|e| e.to_string());
    let (bytes, signature) = (read(NOTE)?, read(SIGNATURE)?);
    if !genuine(&bytes, &signature, key) {
        return Err("The update isn't signed by the maker of DocOpen.".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// With the curl that comes with Windows; a web client of our own would double our size.
fn download(name: &str, to: &Path) -> Result<(), String> {
    let windows = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into()));
    let out = Command::new(windows.join("System32\\curl.exe"))
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--max-time", "300", "--max-filesize", "100000000", "--output"])
        .arg(to)
        .arg(format!("{PAGE}/{name}"))
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// Compares versions like 0.18.0. Anything else is never newer.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>().filter(|v| v.len() == 3);
    parts(a).is_some_and(|a| parts(b).is_some_and(|b| a > b))
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    // Files are far below 4 GB; if this failed, nothing would match the zeros.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, bytes.as_ptr(), bytes.len() as u32, out.as_mut_ptr(), 32) };
    out
}

fn sha256(bytes: &[u8]) -> String {
    hash(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks an RSA signature (PKCS #1 v1.5 over SHA-256, what `openssl dgst -sha256 -sign` makes).
fn genuine(bytes: &[u8], signature: &[u8], modulus: &[u8]) -> bool {
    let size = modulus.len() as u32;
    let mut blob: Vec<u8> = [BCRYPT_RSAPUBLIC_MAGIC, size * 8, 3, size, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    blob.extend([1, 0, 1]);
    blob.extend(modulus);
    let digest = hash(bytes);
    unsafe {
        let mut key = null_mut();
        if BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, null_mut(), BCRYPT_RSAPUBLIC_BLOB, &mut key, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false;
        }
        let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let ok = BCryptVerifySignature(key, &padding as *const _ as *const c_void, digest.as_ptr(), 32, signature.as_ptr(), signature.len() as u32, BCRYPT_PAD_PKCS1);
        BCryptDestroyKey(key);
        ok == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key that exists only while the test runs: the public half, and a way to sign.
    struct Maker(BCRYPT_KEY_HANDLE, Vec<u8>);

    impl Maker {
        fn new() -> Self {
            unsafe {
                let mut key = null_mut();
                assert_eq!(BCryptGenerateKeyPair(BCRYPT_RSA_ALG_HANDLE, &mut key, 2048, 0), 0);
                assert_eq!(BCryptFinalizeKeyPair(key, 0), 0);
                let (mut blob, mut n) = (vec![0; 1024], 0);
                assert_eq!(BCryptExportKey(key, null_mut(), BCRYPT_RSAPUBLIC_BLOB, blob.as_mut_ptr(), 1024, &mut n, 0), 0);
                Maker(key, blob[n as usize - 256..n as usize].to_vec())
            }
        }

        fn sign(&self, bytes: &[u8]) -> Vec<u8> {
            let (digest, mut out, mut n) = (hash(bytes), vec![0; 256], 0);
            let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
            let r = unsafe { BCryptSignHash(self.0, &padding as *const _ as *const c_void, digest.as_ptr(), 32, out.as_mut_ptr(), 256, &mut n, BCRYPT_PAD_PKCS1) };
            assert_eq!((r, n), (0, 256));
            out
        }
    }

    #[test]
    fn only_genuine_newer_versions_are_ready() {
        let dir = std::env::temp_dir().join(format!("docopen-update-{}", std::process::id()));
        let (maker, stranger) = (Maker::new(), Maker::new());
        let setup = b"the new installer".to_vec();
        let page = |version: &str, by: &Maker, setup: &[u8], sent: &[u8]| {
            let note = format!(r#"{{"version":"{version}","sha256":"{}"}}"#, sha256(setup)).into_bytes();
            let (signature, sent) = (by.sign(&note), sent.to_vec());
            move |name: &str, to: &Path| {
                let bytes = match name {
                    NOTE => &note,
                    SIGNATURE => &signature,
                    _ => &sent,
                };
                fs::write(to, bytes).map_err(|e| e.to_string())
            }
        };
        let key = &maker.1;
        assert_eq!(refresh(&dir, key, page("99.0.0", &maker, &setup, &setup)), Ok(()));
        assert_eq!(ready(&dir, key), Some("99.0.0".into()));
        fs::write(dir.join(SETUP), "changed afterwards").unwrap();
        assert_eq!(ready(&dir, key), None);
        assert!(!dir.join(SETUP).exists(), "and it is gone");

        assert!(refresh(&dir, key, page("99.0.0", &maker, &setup, b"something else")).is_err());
        assert!(refresh(&dir, key, page("99.0.0", &stranger, &setup, &setup)).is_err());
        assert_eq!(ready(&dir, key), None);
        assert_eq!(refresh(&dir, key, page(VERSION, &maker, &setup, &setup)), Ok(()));
        assert_eq!(ready(&dir, key), None, "the version we are");
        assert!(refresh(&dir, &[], page("99.0.0", &maker, &setup, &setup)).is_err(), "no key, no updates");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn versions() {
        assert!(newer("0.18.1", "0.18.0") && newer("0.20.0", "0.18.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("0.18.0", "0.18.0") && !newer("0.9.0", "0.18.0") && !newer("1.0", "0.18.0") && !newer("x.1.2", "0.0.1"));
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
