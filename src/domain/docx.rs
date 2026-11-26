//! Word (DOCX) post-processing: keep Office Math (OMML) editable, apply the chosen
//! decimal separator inside formula runs and colour unit runs green.

use regex::bytes::Regex;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<m:r(?:\s[^>]*)?>.*?</m:r>").unwrap());
static TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<m:t(?:\s[^>]*)?>(.*?)</m:t>").unwrap());
static RPR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<w:rPr>(.*?)</w:rPr>").unwrap());
static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<w:color\s+[^>]*/>").unwrap());
static UNIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "^(?:mm|cm|km|m|ms|s|min|h|mV|kV|V|uV|µV|μV|mA|A|uA|µA|μA|mW|kW|W|\
         mF|nF|pF|F|uF|µF|μF|mH|nH|H|uH|µH|μH|Hz|kHz|MHz|Pa|kPa|MPa|Ω|kΩ|MΩ|%|°C|K)$",
    )
    .unwrap()
});

const GREEN: &[u8] = b"<w:color w:val=\"119911\" />";

fn strip_ascii_ws(b: &[u8]) -> &[u8] {
    let is_ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let start = b.iter().position(|c| !is_ws(c)).unwrap_or(b.len());
    let end = b.iter().rposition(|c| !is_ws(c)).map_or(start, |e| e + 1);
    &b[start..end.max(start)]
}

/// Replace `.`/`,` between two ASCII digits with the chosen separator.
fn set_decimal_separator(text: &[u8], decimal: u8) -> Vec<u8> {
    let mut out = text.to_vec();
    for i in 1..text.len().saturating_sub(1) {
        if (text[i] == b'.' || text[i] == b',') && text[i - 1].is_ascii_digit() && text[i + 1].is_ascii_digit() {
            out[i] = decimal;
        }
    }
    out
}

fn process_run(run: &[u8], decimal: u8) -> Vec<u8> {
    let Some(caps) = TEXT.captures(run) else {
        return run.to_vec();
    };
    let m = caps.get(1).unwrap();
    let old_text = m.as_bytes();
    let new_text = set_decimal_separator(old_text, decimal);
    let mut run: Vec<u8> = if new_text != old_text {
        [&run[..m.start()], &new_text[..], &run[m.end()..]].concat()
    } else {
        run.to_vec()
    };
    if !UNIT.is_match(strip_ascii_ws(&new_text)) {
        return run;
    }
    if let Some(caps) = RPR.captures(&run) {
        let c = caps.get(1).unwrap();
        let content = c.as_bytes();
        let new_content: Vec<u8> = if contains(content, b"<w:color ") {
            COLOR.replacen(content, 1, GREEN).into_owned()
        } else {
            [GREEN, content].concat()
        };
        let (s, e) = (c.start(), c.end());
        return [&run[..s], &new_content[..], &run[e..]].concat();
    }
    if let Some(pos) = find(&run, b"<m:t") {
        let mut out = Vec::with_capacity(run.len() + 40);
        out.extend_from_slice(&run[..pos]);
        out.extend_from_slice(b"<w:rPr>");
        out.extend_from_slice(GREEN);
        out.extend_from_slice(b"</w:rPr>");
        out.extend_from_slice(&run[pos..]);
        run = out;
    }
    run
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle).is_some()
}

/// Process every `<m:r>` formula run in a WordprocessingML part.
pub fn process_ooxml_formula_runs(data: &[u8], use_comma: bool) -> Vec<u8> {
    let decimal = if use_comma { b',' } else { b'.' };
    RUN.replace_all(data, |c: &regex::bytes::Captures| process_run(&c[0], decimal)).into_owned()
}

/// Rewrite a DOCX archive in place. All parts outside `word/*.xml` are copied
/// byte-for-byte; on failure the original file is left untouched.
pub fn postprocess_docx(path: &Path, use_comma: bool) -> io::Result<()> {
    postprocess_docx_with(path, |data| Ok(process_ooxml_formula_runs(data, use_comma)))
}

/// Same as [`postprocess_docx`] with an injectable part processor (used by tests).
pub fn postprocess_docx_with(
    path: &Path,
    mut process: impl FnMut(&[u8]) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    let result = (|| -> io::Result<()> {
        let mut archive = zip::ZipArchive::new(File::open(path)?).map_err(io::Error::other)?;
        let mut writer = zip::ZipWriter::new(File::create(&tmp)?);
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(io::Error::other)?;
            let name = entry.name().to_string();
            if name.starts_with("word/") && name.ends_with(".xml") {
                let mut data = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut data)?;
                let processed = process(&data)?;
                let mut options = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                if let Some(t) = entry.last_modified() {
                    options = options.last_modified_time(t);
                }
                if let Some(mode) = entry.unix_mode() {
                    options = options.unix_permissions(mode);
                }
                writer.start_file(name, options).map_err(io::Error::other)?;
                io::Write::write_all(&mut writer, &processed)?;
            } else {
                writer.raw_copy_file(entry).map_err(io::Error::other)?;
            }
        }
        writer.finish().map_err(io::Error::other)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
