//! Reading and writing files without ever losing what was in them.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

/// Windows-1252, bytes 0x80 to 0x9F. The five unused codes map to themselves, so
/// every possible byte survives a round trip.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Never fails: bytes that are not clean Unicode are read as Windows-1252.
pub fn decode(bytes: Vec<u8>) -> (String, Encoding) {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units = bytes[2..].chunks_exact(2).map(|c| unit([c[0], c[1]]));
        char::decode_utf16(units).collect::<Result<String, _>>().ok().filter(|_| bytes.len().is_multiple_of(2))
    };
    if bytes.starts_with(&[0xff, 0xfe]) && let Some(s) = utf16(u16::from_le_bytes) {
        return (s, Encoding::Utf16Le);
    }
    if bytes.starts_with(&[0xfe, 0xff]) && let Some(s) = utf16(u16::from_be_bytes) {
        return (s, Encoding::Utf16Be);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xef\xbb\xbf") && let Ok(s) = std::str::from_utf8(rest) {
        return (s.to_owned(), Encoding::Utf8Bom);
    }
    match String::from_utf8(bytes) {
        Ok(s) => (s, Encoding::Utf8),
        Err(e) => {
            let c = |&b: &u8| if (0x80..0xa0).contains(&b) { CP1252[b as usize - 0x80] } else { b as char };
            (e.as_bytes().iter().map(c).collect(), Encoding::Windows1252)
        }
    }
}

/// None when the text has characters the encoding can't hold.
pub fn encode(text: &str, enc: Encoding) -> Option<Vec<u8>> {
    let utf16 = |bom: [u8; 2], bytes: fn(u16) -> [u8; 2]| {
        let mut out = bom.to_vec();
        out.extend(text.encode_utf16().flat_map(bytes));
        out
    };
    Some(match enc {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [b"\xef\xbb\xbf", text.as_bytes()].concat(),
        Encoding::Utf16Le => utf16([0xff, 0xfe], u16::to_le_bytes),
        Encoding::Utf16Be => utf16([0xfe, 0xff], u16::to_be_bytes),
        Encoding::Windows1252 => text
            .chars()
            .map(|c| match c as u32 {
                0..0x80 | 0xa0..0x100 => Some(c as u8),
                _ => CP1252.iter().position(|&k| k == c).map(|i| i as u8 + 0x80),
            })
            .collect::<Option<_>>()?,
    })
}

/// Replaces a file in one step: the new content goes to a temporary file next to it,
/// then takes its place. When anything fails the original is untouched.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Write through a link instead of replacing the link itself.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The file is read-only."));
    }
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?.to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn unedited_text_saves_back_byte_identical() {
        let text = "déjà vu €\r\nmixed\nendings\r\n\r\nno newline at end";
        for enc in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Windows1252] {
            let bytes = encode(text, enc).unwrap();
            assert_eq!(decode(bytes.clone()), (text.to_owned(), enc));
            assert_eq!(encode(&decode(bytes.clone()).0, enc).unwrap(), bytes);
        }
    }

    #[test]
    fn any_bytes_survive() {
        let all: Vec<u8> = (0..=255).collect();
        let odd_utf16 = [0xff, 0xfe, 0x41].to_vec();
        let lone_surrogate = [0xff, 0xfe, 0x00, 0xd8, 0x41, 0x00].to_vec();
        let bad_utf8_after_bom = b"\xef\xbb\xbfok\xff".to_vec();
        let double_bom = b"\xef\xbb\xbf\xef\xbb\xbfx".to_vec();
        for bytes in [all, odd_utf16, lone_surrogate, bad_utf8_after_bom, double_bom, vec![], vec![0xff, 0xfe]] {
            let (text, enc) = decode(bytes.clone());
            assert_eq!(encode(&text, enc).unwrap(), bytes, "{enc:?}");
        }
    }

    #[test]
    fn windows_1252_refuses_what_it_cannot_hold() {
        assert_eq!(encode("snow ☃", Encoding::Windows1252), None);
    }

    #[test]
    fn failed_save_leaves_the_original() {
        let dir = std::env::temp_dir().join(format!("docopen-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");

        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap(); // others may only read
        assert!(write(&path, b"three").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"two");
        drop(lock);

        let mut p = fs::metadata(&path).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&path, p.clone()).unwrap();
        assert!(write(&path, b"three").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"two");
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&path, p).unwrap();

        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "temporary file left behind");
        fs::remove_dir_all(&dir).unwrap();
    }
}
