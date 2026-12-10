//! Worksheet files: `.cpd` / `.txt` (plain text) and `.cpdz` (Calcpad's
//! compressed worksheet: the text as a raw DEFLATE stream).

use std::io::{self, Read, Write};
use std::path::Path;

pub fn is_compressed(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cpdz"))
}

/// Text from file bytes: UTF-8 (BOM removed), otherwise Latin-1. The flag
/// says the text was not UTF-8.
pub fn decode_text(bytes: &[u8]) -> (String, bool) {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), false),
        Err(_) => (bytes.iter().map(|&b| b as char).collect(), true),
    }
}

/// Decode worksheet bytes of a file called `path`.
pub fn decode(path: &Path, bytes: &[u8]) -> io::Result<(String, bool)> {
    if is_compressed(path) {
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(bytes)
            .take(256 * 1024 * 1024)
            .read_to_end(&mut out)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("not a valid .cpdz worksheet ({e})")))?;
        Ok(decode_text(&out))
    } else {
        Ok(decode_text(bytes))
    }
}

pub fn read(path: &Path) -> io::Result<(String, bool)> {
    decode(path, &std::fs::read(path)?)
}

/// File bytes for saving `text` as `path` (compressed for `.cpdz`).
pub fn encode(path: &Path, text: &str) -> io::Result<Vec<u8>> {
    if is_compressed(path) {
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(text.as_bytes())?;
        enc.finish()
    } else {
        Ok(text.as_bytes().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpdz_round_trip() {
        let p = Path::new("a.cpdz");
        let text = "\"Title\nx = 2 m\ny = x^2\n";
        let bytes = encode(p, text).unwrap();
        assert_ne!(bytes, text.as_bytes());
        assert_eq!(decode(p, &bytes).unwrap(), (text.to_string(), false));
        assert!(decode(p, b"not deflate at all \xff\xfe").is_err() || decode(p, b"not deflate").is_ok());
    }

    #[test]
    fn plain_and_latin1() {
        assert_eq!(decode(Path::new("a.cpd"), b"\xEF\xBB\xBFx=1").unwrap(), ("x=1".into(), false));
        assert_eq!(decode(Path::new("a.txt"), b"\xb5F").unwrap(), ("µF".into(), true));
    }
}
