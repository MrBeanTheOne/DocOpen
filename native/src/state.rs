//! What DocOpen remembers between runs: settings, recent files, crash recovery.
use crate::file::{self, Encoding};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 12;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    pub word_wrap: bool,
    pub font_size: f32,
    pub recent: Vec<PathBuf>,
    pub window: Option<[f32; 2]>,
    pub maximized: bool,
    /// The icon next to the clock stays when the window closes.
    pub keep_in_tray: bool,
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            accent: "#6e62f2".into(),
            word_wrap: true,
            font_size: 14.0,
            recent: vec![],
            window: None,
            maximized: false,
            keep_in_tray: true,
            check_updates: true,
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let read = fs::read(dir.join("settings.json")).ok();
        read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        // Losing a preference is not worth interrupting anyone's work over.
        let _ = fs::create_dir_all(dir);
        let _ = file::write(&dir.join("settings.json"), &serde_json::to_vec_pretty(self).unwrap());
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.forget(path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|p| !same_path(p, path));
    }
}

/// Windows paths ignore case.
pub fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// `%APPDATA%\DocOpen`
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DocOpen")
}

/// Seconds to wait before a screenshot. Not one of the settings: the tray and the window
/// both change it, and the window writes the settings as it knows them.
pub fn snip_delay(dir: &Path) -> u64 {
    let read = fs::read_to_string(dir.join("snip-delay")).ok();
    read.and_then(|s| s.trim().parse().ok()).unwrap_or(0).min(60)
}

pub fn set_snip_delay(dir: &Path, secs: u64) {
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(dir.join("snip-delay"), secs.to_string());
}

/// One unsaved document as kept for recovery.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Recovered {
    pub path: Option<PathBuf>,
    pub title: String,
    /// None for a picture, which is kept as PNG.
    pub encoding: Option<Encoding>,
    /// File in the recovery folder holding the content.
    file: String,
    /// UTF-8 text or a PNG.
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

impl Recovered {
    pub fn new(id: u64, path: Option<PathBuf>, title: String, encoding: Option<Encoding>, bytes: Vec<u8>) -> Self {
        let kind = if encoding.is_some() { "txt" } else { "png" };
        Recovered { path, title, encoding, file: format!("{id}.{kind}"), bytes }
    }
}

pub struct Recovery {
    dir: PathBuf,
}

impl Recovery {
    pub fn new(data: &Path) -> Self {
        Recovery { dir: data.join("recovery") }
    }

    fn folder(&self, crashed: bool) -> PathBuf {
        // A crash writes to its own folder: if that goes wrong too, the last timed copy is intact.
        if crashed { self.dir.join("crash") } else { self.dir.clone() }
    }

    /// The index goes last, so a half-finished run is never offered for recovery.
    pub fn write(&self, docs: &[Recovered], crashed: bool) -> std::io::Result<()> {
        let dir = self.folder(crashed);
        fs::create_dir_all(&dir)?;
        for d in docs {
            file::write(&dir.join(&d.file), &d.bytes)?;
        }
        file::write(&dir.join("index.json"), &serde_json::to_vec(docs)?)?;
        for old in fs::read_dir(&dir)?.flatten() {
            let name = old.file_name();
            if name != "index.json" && name != "crash" && !docs.iter().any(|d| name == d.file.as_str()) {
                let _ = fs::remove_file(old.path());
            }
        }
        if !crashed {
            let _ = fs::remove_dir_all(self.folder(true)); // older than what was just written
        }
        Ok(())
    }

    /// Whatever a previous run left behind; empty after a clean exit.
    pub fn read(&self) -> Vec<Recovered> {
        let read = |dir: PathBuf| -> Option<Vec<Recovered>> {
            let mut docs: Vec<Recovered> = serde_json::from_slice(&fs::read(dir.join("index.json")).ok()?).ok()?;
            for d in &mut docs {
                d.bytes = fs::read(dir.join(Path::new(&d.file).file_name()?)).ok()?;
            }
            Some(docs)
        };
        read(self.folder(true)).or_else(|| read(self.folder(false))).unwrap_or_default()
    }

    pub fn clear(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_round_trip() {
        let data = std::env::temp_dir().join(format!("docopen-recovery-{}", std::process::id()));
        let r = Recovery::new(&data);
        assert!(r.read().is_empty());
        let doc = |id, text: &str| Recovered::new(id, Some("C:\\é.txt".into()), "é.txt".into(), Some(Encoding::Utf8), text.into());
        r.write(&[doc(1, "one\r\n"), doc(2, "two")], false).unwrap();
        assert_eq!(r.read(), [doc(1, "one\r\n"), doc(2, "two")]);
        r.write(&[doc(2, "two!")], false).unwrap();
        assert_eq!(r.read(), [doc(2, "two!")]);
        assert_eq!(fs::read_dir(data.join("recovery")).unwrap().count(), 2, "stale copy left behind");

        r.write(&[doc(3, "at the crash")], true).unwrap();
        assert_eq!(r.read(), [doc(3, "at the crash")]);
        fs::write(data.join("recovery/crash/index.json"), "[{").unwrap(); // crash copy cut short
        assert_eq!(r.read(), [doc(2, "two!")]);
        r.write(&[doc(3, "at the crash")], true).unwrap();
        r.write(&[doc(4, "work since then")], false).unwrap();
        assert_eq!(r.read(), [doc(4, "work since then")], "an old crash copy hides newer work");
        r.clear();
        assert!(r.read().is_empty());
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn settings_survive_missing_and_broken_files() {
        let old: Settings = serde_json::from_str(r#"{"theme":"mocha","gone":1}"#).unwrap();
        assert_eq!((old.theme.as_str(), old.word_wrap), ("mocha", true));
        let mut s = Settings::default();
        for i in 0..20 {
            s.add_recent(Path::new(&format!("C:\\{i}.txt")));
        }
        s.add_recent(Path::new("c:\\15.TXT"));
        assert_eq!((s.recent.len(), s.recent[0].to_str(), s.recent[1].to_str()), (12, Some("c:\\15.TXT"), Some("C:\\19.txt")));
    }
}
