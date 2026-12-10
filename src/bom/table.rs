//! Reading BOM files into plain tables of text cells: CSV (UTF-8, UTF-16,
//! Windows-1252; comma, semicolon or tab separated; quoted fields) and XLSX
//! (every worksheet, shared and inline strings, numbers, percent formats).

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    /// What was detected ("CSV, UTF-8, separated by ;").
    pub format: String,
    pub sheets: Vec<Sheet>,
}

/// Read a BOM file by its extension (.csv/.txt/.tsv or .xlsx).
pub fn read_file(path: &Path) -> Result<Table, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xlsm" => read_xlsx(&bytes),
        "xls" => Err("Old Excel files (.xls) are not supported. Save the BOM as .xlsx or .csv.".into()),
        _ => {
            if bytes.starts_with(b"PK\x03\x04") {
                return read_xlsx(&bytes);
            }
            read_csv(&bytes)
        }
    }
}

// ------------------------------------------------------------------ CSV

/// Decode text: UTF-8 (with or without BOM), UTF-16 with BOM, else Windows-1252.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    if let Some(b) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return (String::from_utf8_lossy(b).into_owned(), "UTF-8");
    }
    if bytes.starts_with(b"\xFF\xFE") || bytes.starts_with(b"\xFE\xFF") {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return (String::from_utf16_lossy(&units), if le { "UTF-16 LE" } else { "UTF-16 BE" });
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), "UTF-8");
    }
    const CP1252: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š',
        '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    let s = bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { CP1252[(b - 0x80) as usize] } else { b as char }).collect();
    (s, "Windows-1252")
}

/// Split CSV text with `delim`, honouring double-quoted fields.
pub fn split_csv(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.trim().is_empty() {
            field.clear();
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field).trim().to_string());
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field).trim().to_string());
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field.trim().to_string());
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|f| !f.is_empty()));
    rows
}

/// Pick the delimiter that splits the lines into the most consistent number
/// of columns (quotes respected, so `"4,7k"` stays one field).
pub fn detect_delimiter(text: &str) -> char {
    let sample: String = text.lines().take(50).collect::<Vec<_>>().join("\n");
    let mut best = (',', 0usize, f64::MAX);
    for d in [';', '\t', ',', '|'] {
        let rows = split_csv(&sample, d);
        if rows.is_empty() {
            continue;
        }
        let counts: Vec<usize> = rows.iter().map(Vec::len).collect();
        let max = *counts.iter().max().unwrap_or(&1);
        if max < 2 {
            continue;
        }
        let mean = counts.iter().sum::<usize>() as f64 / counts.len() as f64;
        let var = counts.iter().map(|&c| (c as f64 - mean).powi(2)).sum::<f64>() / counts.len() as f64;
        // More columns is better, unless the counts vary a lot.
        let better = max > best.1 && var <= best.2 + 0.5 || (max == best.1 && var < best.2);
        if better {
            best = (d, max, var);
        }
    }
    best.0
}

pub fn read_csv(bytes: &[u8]) -> Result<Table, String> {
    if bytes.is_empty() {
        return Err("The file is empty.".into());
    }
    if bytes.iter().take(4096).filter(|&&b| b == 0).count() > 8 && !bytes.starts_with(b"\xFF\xFE") && !bytes.starts_with(b"\xFE\xFF") {
        return Err("This is not a text (CSV) file.".into());
    }
    let (text, enc) = decode(bytes);
    let d = detect_delimiter(&text);
    let rows = split_csv(&text, d);
    if rows.is_empty() {
        return Err("The file has no rows.".into());
    }
    let dname = match d {
        ';' => "semicolons",
        '\t' => "tabs",
        '|' => "vertical bars",
        _ => "commas",
    };
    Ok(Table { format: format!("CSV, {enc}, separated by {dname}"), sheets: vec![Sheet { name: "CSV".into(), rows }] })
}

// ------------------------------------------------------------------ XLSX

fn zip_text(zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

/// Column index of a cell reference ("C12" → 2).
fn col_index(r: &str) -> Option<usize> {
    let letters: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    Some(letters.chars().fold(0usize, |a, c| a * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1)) - 1)
}

fn row_index(r: &str) -> Option<usize> {
    r.chars().skip_while(|c| c.is_ascii_alphabetic()).collect::<String>().parse::<usize>().ok().map(|n| n.saturating_sub(1))
}

/// Text of an `<si>`/`<is>` element (plain or rich text runs).
fn string_item(node: roxmltree::Node) -> String {
    node.descendants().filter(|n| n.has_tag_name("t") && !n.ancestors().any(|a| a.has_tag_name("rPh"))).filter_map(|n| n.text()).collect()
}

fn excel_number(v: &str, percent: bool) -> String {
    match v.parse::<f64>() {
        Ok(f) if percent => format!("{}%", crate::globals::fmt_num(f * 100.0)),
        Ok(f) => crate::globals::fmt_num(f),
        Err(_) => v.to_string(),
    }
}

pub fn read_xlsx(bytes: &[u8]) -> Result<Table, String> {
    let bad = |what: &str| format!("This Excel file is damaged or not an .xlsx workbook ({what}).");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| bad(&e.to_string()))?;
    let workbook = zip_text(&mut zip, "xl/workbook.xml").ok_or_else(|| bad("no workbook"))?;
    let rels = zip_text(&mut zip, "xl/_rels/workbook.xml.rels").unwrap_or_default();
    let shared = zip_text(&mut zip, "xl/sharedStrings.xml");
    let styles = zip_text(&mut zip, "xl/styles.xml");

    let wb = roxmltree::Document::parse(&workbook).map_err(|e| bad(&e.to_string()))?;
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Ok(r) = roxmltree::Document::parse(&rels) {
        for n in r.descendants().filter(|n| n.has_tag_name("Relationship")) {
            if let (Some(id), Some(t)) = (n.attribute("Id"), n.attribute("Target")) {
                let t = t.trim_start_matches('/');
                let path = if t.starts_with("xl/") { t.to_string() } else { format!("xl/{t}") };
                targets.insert(id.to_string(), path);
            }
        }
    }
    let strings: Vec<String> = match &shared {
        Some(s) => roxmltree::Document::parse(s)
            .map_err(|e| bad(&e.to_string()))?
            .root_element()
            .children()
            .filter(|n| n.has_tag_name("si"))
            .map(string_item)
            .collect(),
        None => Vec::new(),
    };
    // Cell formats that show percentages.
    let mut percent_xf: Vec<bool> = Vec::new();
    if let Some(st) = &styles {
        if let Ok(doc) = roxmltree::Document::parse(st) {
            let mut custom: HashMap<String, bool> = HashMap::new();
            for n in doc.descendants().filter(|n| n.has_tag_name("numFmt")) {
                if let (Some(id), Some(code)) = (n.attribute("numFmtId"), n.attribute("formatCode")) {
                    custom.insert(id.to_string(), code.contains('%'));
                }
            }
            if let Some(xfs) = doc.descendants().find(|n| n.has_tag_name("cellXfs")) {
                for xf in xfs.children().filter(|n| n.has_tag_name("xf")) {
                    let id = xf.attribute("numFmtId").unwrap_or("0");
                    percent_xf.push(id == "9" || id == "10" || custom.get(id).copied().unwrap_or(false));
                }
            }
        }
    }

    let mut sheets = Vec::new();
    for s in wb.descendants().filter(|n| n.has_tag_name("sheet")) {
        let name = s.attribute("name").unwrap_or("Sheet").to_string();
        let rid = s.attributes().find(|a| a.name() == "id").map(|a| a.value().to_string()).unwrap_or_default();
        let path = targets.get(&rid).cloned().unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", sheets.len() + 1));
        let Some(xml) = zip_text(&mut zip, &path) else { continue };
        let doc = roxmltree::Document::parse(&xml).map_err(|e| bad(&format!("sheet {name}: {e}")))?;
        let mut rows: Vec<Vec<String>> = Vec::new();
        for (ri, row) in doc.descendants().filter(|n| n.has_tag_name("row")).enumerate() {
            let r = row.attribute("r").and_then(|r| r.parse::<usize>().ok()).map(|n| n - 1).unwrap_or(ri);
            let mut cells: Vec<String> = Vec::new();
            for (ci, c) in row.children().filter(|n| n.has_tag_name("c")).enumerate() {
                let col = c.attribute("r").and_then(col_index).unwrap_or(ci);
                let t = c.attribute("t").unwrap_or("n");
                let v = c.children().find(|n| n.has_tag_name("v")).and_then(|n| n.text()).unwrap_or("");
                let percent = c.attribute("s").and_then(|s| s.parse::<usize>().ok()).and_then(|i| percent_xf.get(i).copied()).unwrap_or(false);
                let text = match t {
                    "s" => v.parse::<usize>().ok().and_then(|i| strings.get(i).cloned()).unwrap_or_default(),
                    "inlineStr" => c.children().find(|n| n.has_tag_name("is")).map(string_item).unwrap_or_default(),
                    "str" | "e" => v.to_string(),
                    "b" => if v == "1" { "TRUE".into() } else { "FALSE".into() },
                    _ => excel_number(v, percent),
                };
                if cells.len() <= col {
                    cells.resize(col + 1, String::new());
                }
                cells[col] = text.trim().to_string();
            }
            let _ = row_index;
            if rows.len() <= r {
                rows.resize(r + 1, Vec::new());
            }
            rows[r] = cells;
        }
        rows.retain(|r| r.iter().any(|f| !f.is_empty()));
        sheets.push(Sheet { name, rows });
    }
    if sheets.is_empty() {
        return Err(bad("no worksheets"));
    }
    Ok(Table { format: format!("Excel workbook, {} worksheet(s)", sheets.len()), sheets })
}

/// Write a minimal XLSX workbook (for tests and examples).
pub fn write_xlsx(sheets: &[(&str, Vec<Vec<String>>)]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        z.start_file("[Content_Types].xml", o).unwrap();
        let mut ct = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#);
        for i in 1..=sheets.len() {
            ct.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        }
        ct.push_str("</Types>");
        z.write_all(ct.as_bytes()).unwrap();
        z.start_file("_rels/.rels", o).unwrap();
        z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#).unwrap();
        let mut wb = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#);
        let mut rels = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
        for (i, (name, _)) in sheets.iter().enumerate() {
            wb.push_str(&format!(r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#, esc(name), i + 1, i + 1));
            rels.push_str(&format!(r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#, i + 1, i + 1));
        }
        wb.push_str("</sheets></workbook>");
        rels.push_str("</Relationships>");
        z.start_file("xl/workbook.xml", o).unwrap();
        z.write_all(wb.as_bytes()).unwrap();
        z.start_file("xl/_rels/workbook.xml.rels", o).unwrap();
        z.write_all(rels.as_bytes()).unwrap();
        for (i, (_, rows)) in sheets.iter().enumerate() {
            let mut x = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
            for (r, row) in rows.iter().enumerate() {
                x.push_str(&format!(r#"<row r="{}">"#, r + 1));
                for (c, v) in row.iter().enumerate() {
                    let col = (b'A' + c as u8) as char;
                    if v.parse::<f64>().is_ok() {
                        x.push_str(&format!(r#"<c r="{col}{}"><v>{v}</v></c>"#, r + 1));
                    } else {
                        x.push_str(&format!(r#"<c r="{col}{}" t="inlineStr"><is><t>{}</t></is></c>"#, r + 1, esc(v)));
                    }
                }
                x.push_str("</row>");
            }
            x.push_str("</sheetData></worksheet>");
            z.start_file(format!("xl/worksheets/sheet{}.xml", i + 1), o).unwrap();
            z.write_all(x.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiters_and_decimal_commas() {
        let semi = "Designator;Value;Tolerance\nR1;4,7k;1%\nC1;100n;10%\n";
        assert_eq!(detect_delimiter(semi), ';');
        let rows = split_csv(semi, ';');
        assert_eq!(rows[1], vec!["R1", "4,7k", "1%"]);
        let comma = "Designator,Value,Tolerance\n\"R1,R2\",\"4,7k\",1%\nC1,100n,10%\n";
        assert_eq!(detect_delimiter(comma), ',');
        let rows = split_csv(comma, ',');
        assert_eq!(rows[1], vec!["R1,R2", "4,7k", "1%"]);
        let tab = "Ref\tValue\nR1\t10k\n";
        assert_eq!(detect_delimiter(tab), '\t');
        assert_eq!(split_csv("a,\"b \"\"q\"\" c\"\r\n", ','), vec![vec!["a", "b \"q\" c"]]);
    }

    #[test]
    fn encodings() {
        assert_eq!(decode(b"\xEF\xBB\xBFR1;10k").0, "R1;10k");
        assert_eq!(decode(b"R1;10 k\xD5").0, "R1;10 kÕ");
        assert_eq!(decode(b"R1;\xB5F").1, "Windows-1252");
        let mut u16 = vec![0xFF, 0xFE];
        for c in "R1;4µ7".encode_utf16() {
            u16.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(decode(&u16).0, "R1;4µ7");
        assert!(read_csv(b"").is_err());
        assert!(read_csv(&[0u8; 100]).is_err());
    }

    #[test]
    fn xlsx_with_several_sheets() {
        let bytes = write_xlsx(&[
            ("Info", vec![vec!["Project".into(), "X".into()]]),
            ("BOM", vec![vec!["Designator".into(), "Value".into(), "Tolerance".into()], vec!["R1".into(), "10k".into(), "1%".into()], vec!["C1".into(), "0.0000001".into()]]),
        ]);
        let t = read_xlsx(&bytes).unwrap();
        assert_eq!(t.sheets.len(), 2);
        assert_eq!(t.sheets[1].name, "BOM");
        assert_eq!(t.sheets[1].rows[1], vec!["R1", "10k", "1%"]);
        assert_eq!(t.sheets[1].rows[2][1], "0.0000001");
        assert!(read_xlsx(b"PK\x03\x04garbage").is_err());
        assert!(read_xlsx(b"not a zip").unwrap_err().contains("damaged"));
    }
}
