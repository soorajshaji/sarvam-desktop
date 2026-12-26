//! Turn dropped files into text for the model, locally.
//!
//! - Plain text and code: any file that decodes as UTF-8 (or UTF-16 with a BOM).
//! - PDF: `pdf-extract`.
//! - Word (`.docx`), PowerPoint (`.pptx`), OpenDocument (`.odt`, `.odp`): the
//!   XML inside the zip.
//! - Spreadsheets (`.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`): `calamine`,
//!   one tab-separated block per sheet.
//!
//! Images and other binary files are rejected with a clear message.

use std::io::{Cursor, Read};
use std::path::Path;

use crate::storage::repo::Attachment;

/// Largest file read from disk.
pub const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
/// Text kept per file; the rest is cut and the attachment marked truncated.
pub const MAX_CHARS_PER_FILE: usize = 150_000;
/// Files per message.
pub const MAX_FILES: usize = 10;
/// Rows read per spreadsheet sheet.
const MAX_SHEET_ROWS: usize = 5_000;

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "heic", "avif"];
const BINARY_EXTS: &[&str] = &[
    "exe", "dll", "so", "dylib", "bin", "zip", "7z", "rar", "gz", "tar", "iso", "dmg", "msi", "mp3", "mp4", "mov", "wav",
    "avi", "mkv", "flac", "ogg", "woff", "woff2", "ttf", "otf", "class", "jar", "pyc", "o", "a", "lib", "pdb", "sqlite", "db",
];

/// Parse one file. Errors are short, user-facing sentences.
pub fn parse_file(path: &Path) -> Result<Attachment, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let meta = std::fs::metadata(path).map_err(|e| format!("{name}: can't open the file ({e})."))?;
    if meta.is_dir() {
        return Err(format!("{name}: folders can't be attached. Drop the files inside it instead."));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("{name}: the file is larger than {} MB.", MAX_FILE_BYTES / (1024 * 1024)));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{name}: can't read the file ({e})."))?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (kind, text) = extract(&name, &ext, &bytes)?;
    let text = tidy(&text);
    if text.trim().is_empty() {
        return Err(format!("{name}: no text found in this file."));
    }
    let total = text.chars().count();
    let (text, truncated) = if total > MAX_CHARS_PER_FILE {
        (text.chars().take(MAX_CHARS_PER_FILE).collect::<String>(), true)
    } else {
        (text, false)
    };
    Ok(Attachment {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        kind: kind.into(),
        size: meta.len(),
        chars: text.chars().count(),
        truncated,
        path: Some(path.display().to_string()),
        text,
    })
}

fn extract(name: &str, ext: &str, bytes: &[u8]) -> Result<(&'static str, String), String> {
    match ext {
        "pdf" => pdf(bytes).map(|t| ("pdf", t)).map_err(|e| format!("{name}: {e}")),
        "docx" | "docm" | "dotx" => office_xml(bytes, &["word/document.xml"], WORD)
            .map(|t| ("document", t))
            .map_err(|e| format!("{name}: {e}")),
        "pptx" | "pptm" | "ppsx" => pptx(bytes).map(|t| ("presentation", t)).map_err(|e| format!("{name}: {e}")),
        "odt" | "ott" => office_xml(bytes, &["content.xml"], ODF).map(|t| ("document", t)).map_err(|e| format!("{name}: {e}")),
        "odp" => office_xml(bytes, &["content.xml"], ODF).map(|t| ("presentation", t)).map_err(|e| format!("{name}: {e}")),
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => {
            spreadsheet(bytes).map(|t| ("spreadsheet", t)).map_err(|e| format!("{name}: {e}"))
        }
        e if IMAGE_EXTS.contains(&e) => Err(format!("{name}: images can't be read as text.")),
        e if BINARY_EXTS.contains(&e) => Err(format!("{name}: this file type isn't supported.")),
        _ => decode_text(bytes).map(|t| ("text", t)).ok_or_else(|| format!("{name}: this file type isn't supported.")),
    }
}

/// UTF-8 or BOM-marked UTF-16 text; `None` for binary data.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(rest.to_vec()).ok();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> =
            rest.as_chunks::<2>().0.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) }).collect();
        String::from_utf16(&units).ok()
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    let head = &bytes[..bytes.len().min(8192)];
    if head.contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_string()),
        // Mostly valid text with a few bad bytes (e.g. a Latin-1 character): keep it.
        Err(_) => {
            let lossy = String::from_utf8_lossy(bytes);
            let bad = lossy.chars().filter(|&c| c == char::REPLACEMENT_CHARACTER).count();
            (bad * 100 <= lossy.chars().count().max(1)).then(|| lossy.into_owned())
        }
    }
}

/// Normalise line endings, trim trailing spaces and collapse long blank runs.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_matches('\n').to_string()
}

fn pdf(bytes: &[u8]) -> Result<String, String> {
    // pdf-extract can panic on malformed files; treat that as unreadable.
    let owned = bytes.to_vec();
    let result = std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem(&owned));
    match result {
        Ok(Ok(t)) => Ok(t),
        Ok(Err(e)) => {
            let msg = e.to_string();
            if msg.to_lowercase().contains("encrypt") {
                Err("this PDF is password protected.".into())
            } else {
                Err(format!("can't read this PDF ({msg})."))
            }
        }
        Err(_) => Err("can't read this PDF.".into()),
    }
}

/// Which XML elements matter when pulling text out of an office file.
struct XmlRules {
    /// Text is taken only inside these elements; empty means any text.
    text: &'static [&'static str],
    /// A line break after these elements close.
    paragraph: &'static [&'static str],
    tab: &'static [&'static str],
    line_break: &'static [&'static str],
    /// ODF `text:s` (one or more spaces).
    space: &'static [&'static str],
}

const WORD: &XmlRules = &XmlRules {
    text: &["w:t"],
    paragraph: &["w:p", "w:tr"],
    tab: &["w:tab", "w:tc"],
    line_break: &["w:br", "w:cr"],
    space: &[],
};

const SLIDE: &XmlRules = &XmlRules { text: &["a:t"], paragraph: &["a:p"], tab: &[], line_break: &["a:br"], space: &[] };

const ODF: &XmlRules = &XmlRules {
    text: &["text:p", "text:h"],
    paragraph: &["text:p", "text:h", "table:table-row"],
    tab: &["text:tab", "table:table-cell"],
    line_break: &["text:line-break"],
    space: &["text:s"],
};

fn open_zip(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>, String> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "the file is damaged or not in the expected format.".to_string())
}

fn zip_entry(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut f = z.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn office_xml(bytes: &[u8], parts: &[&str], rules: &XmlRules) -> Result<String, String> {
    let mut z = open_zip(bytes)?;
    let mut out = String::new();
    for p in parts {
        if let Some(xml) = zip_entry(&mut z, p) {
            out.push_str(&xml_text(&xml, rules));
        }
    }
    Ok(out)
}

fn pptx(bytes: &[u8]) -> Result<String, String> {
    let mut z = open_zip(bytes)?;
    let mut slides: Vec<(u32, String)> = z
        .file_names()
        .filter_map(|n| {
            let n = n.ok()?.to_string();
            let num = n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?;
            Some((num, n))
        })
        .collect();
    slides.sort();
    let mut out = String::new();
    for (num, name) in slides {
        if let Some(xml) = zip_entry(&mut z, &name) {
            out.push_str(&format!("Slide {num}\n{}\n\n", xml_text(&xml, SLIDE).trim()));
        }
    }
    Ok(out)
}

fn spreadsheet(bytes: &[u8]) -> Result<String, String> {
    use calamine::{open_workbook_auto_from_rs, Data, Reader};
    let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|_| "the file is damaged or not in the expected format.".to_string())?;
    let mut out = String::new();
    for name in wb.sheet_names().to_vec() {
        let Ok(range) = wb.worksheet_range(&name) else { continue };
        out.push_str(&format!("Sheet: {name}\n"));
        let mut rows = 0;
        for row in range.rows() {
            if rows >= MAX_SHEET_ROWS {
                out.push_str(&format!("[Only the first {MAX_SHEET_ROWS} rows are included.]\n"));
                break;
            }
            let cells: Vec<String> = row
                .iter()
                .map(|c| match c {
                    Data::Empty => String::new(),
                    other => other.to_string().replace(['\t', '\n', '\r'], " "),
                })
                .collect();
            if cells.iter().all(String::is_empty) {
                continue;
            }
            out.push_str(cells.join("\t").trim_end());
            out.push('\n');
            rows += 1;
        }
        out.push('\n');
    }
    Ok(out)
}

/// Decode the five XML entities and numeric character references.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Text content of an office XML part, following `rules`.
fn xml_text(xml: &str, rules: &XmlRules) -> String {
    let mut out = String::new();
    let mut depth_in_text = 0usize;
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            if rules.text.is_empty() || depth_in_text > 0 {
                out.push_str(&unescape(rest));
            }
            break;
        };
        if lt > 0 && (rules.text.is_empty() || depth_in_text > 0) {
            out.push_str(&unescape(&rest[..lt]));
        }
        rest = &rest[lt..];
        // Comments, CDATA, processing instructions, doctype.
        if let Some(body) = rest.strip_prefix("<![CDATA[") {
            let end = body.find("]]>").unwrap_or(body.len());
            if rules.text.is_empty() || depth_in_text > 0 {
                out.push_str(&body[..end]);
            }
            rest = body.get(end + 3..).unwrap_or("");
            continue;
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map(|i| &rest[i + 3..]).unwrap_or("");
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag.trim_start_matches('/').trim_end_matches('/').split_whitespace().next().unwrap_or("");
        if rules.text.contains(&name) {
            if closing {
                depth_in_text = depth_in_text.saturating_sub(1);
            } else if !self_closing {
                depth_in_text += 1;
            }
        }
        if !closing {
            if rules.tab.contains(&name) && !rules.paragraph.contains(&name) {
                // Cells: separate with a tab, but not before the first one.
                if !out.is_empty() && !out.ends_with('\n') && !out.ends_with('\t') {
                    out.push('\t');
                }
            }
            if rules.line_break.contains(&name) {
                out.push('\n');
            }
            if rules.space.contains(&name) {
                let n = tag
                    .split("text:c=\"")
                    .nth(1)
                    .and_then(|v| v.split('"').next())
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1);
                out.push_str(&" ".repeat(n.min(100)));
            }
        }
        if (closing || self_closing) && rules.paragraph.contains(&name) {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            for (name, body) in files {
                z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn text_and_code_files() {
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "main.rs", b"fn main() {}\r\n\r\n\r\n\r\nprintln!();  \n")).unwrap();
        assert_eq!(a.kind, "text");
        assert_eq!(a.text, "fn main() {}\n\nprintln!();");
        assert!(!a.truncated);
        // No extension, Hindi, UTF-8 BOM.
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("नमस्ते".as_bytes());
        assert_eq!(parse_file(&write(d.path(), "README", &bom)).unwrap().text, "नमस्ते");
        // UTF-16 LE with BOM (Windows Notepad "Unicode").
        let mut u16 = vec![0xFF, 0xFE];
        for u in "hi".encode_utf16() {
            u16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(parse_file(&write(d.path(), "w.txt", &u16)).unwrap().text, "hi");
    }

    #[test]
    fn rejects_binary_images_folders_and_empty_files() {
        let d = tempfile::tempdir().unwrap();
        let err = parse_file(&write(d.path(), "photo.png", &[0x89, b'P', b'N', b'G'])).unwrap_err();
        assert!(err.contains("images"), "{err}");
        assert!(parse_file(&write(d.path(), "blob.dat", &[1, 0, 2, 0, 3])).unwrap_err().contains("isn't supported"));
        assert!(parse_file(d.path()).unwrap_err().contains("folders"));
        assert!(parse_file(&write(d.path(), "empty.txt", b"  \n ")).unwrap_err().contains("no text"));
    }

    #[test]
    fn long_files_are_truncated() {
        let d = tempfile::tempdir().unwrap();
        let big = "a".repeat(MAX_CHARS_PER_FILE + 10);
        let a = parse_file(&write(d.path(), "big.txt", big.as_bytes())).unwrap();
        assert!(a.truncated);
        assert_eq!(a.chars, MAX_CHARS_PER_FILE);
    }

    #[test]
    fn docx_text_with_paragraphs_tabs_and_entities() {
        let xml = r#"<?xml version="1.0"?><w:document><w:body>
            <w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t xml:space="preserve"> world &amp; co</w:t></w:r></w:p>
            <w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t><w:br/><w:t>C &#2344;</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>y</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#;
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "r.docx", &zip_of(&[("word/document.xml", xml)]))).unwrap();
        assert_eq!(a.kind, "document");
        assert!(a.text.starts_with("Hello world & co\nA\tB\nC न"), "{:?}", a.text);
        assert!(a.text.contains('x') && a.text.contains('y'));
        assert!(!a.text.contains("w:t"));
    }

    #[test]
    fn pptx_slides_in_order() {
        let slide = |t: &str| format!("<p:sld><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>");
        let (s1, s2, s10) = (slide("First"), slide("Second"), slide("Tenth"));
        let bytes = zip_of(&[("ppt/slides/slide10.xml", &s10), ("ppt/slides/slide2.xml", &s2), ("ppt/slides/slide1.xml", &s1)]);
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "deck.pptx", &bytes)).unwrap();
        assert_eq!(a.kind, "presentation");
        assert_eq!(a.text, "Slide 1\nFirst\n\nSlide 2\nSecond\n\nSlide 10\nTenth");
    }

    #[test]
    fn odt_text_with_spaces() {
        let xml = r#"<office:document-content><office:body><office:text>
            <text:h>Title</text:h><text:p>a<text:s text:c="3"/>b<text:line-break/>c</text:p>
            </office:text></office:body></office:document-content>"#;
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "n.odt", &zip_of(&[("content.xml", xml)]))).unwrap();
        assert!(a.text.contains("Title\na   b\nc"), "{:?}", a.text);
    }

    #[test]
    fn damaged_office_file_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let err = parse_file(&write(d.path(), "bad.docx", b"not a zip")).unwrap_err();
        assert!(err.starts_with("bad.docx:") && err.contains("damaged"), "{err}");
        assert!(parse_file(&write(d.path(), "bad.pdf", b"%PDF-1.4 nonsense")).unwrap_err().contains("PDF"));
    }

    /// A minimal one-page PDF with correct xref offsets.
    fn tiny_pdf(text: &str) -> Vec<u8> {
        let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
            format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        out
    }

    #[test]
    fn xlsx_sheets_become_tab_separated_rows() {
        let ct = r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
        let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
        let wb = r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Rain" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let wb_rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
        let sheet = r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>City</t></is></c><c r="B1" t="inlineStr"><is><t>mm</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Kochi</t></is></c><c r="B2"><v>3005</v></c></row></sheetData></worksheet>"#;
        let bytes = zip_of(&[
            ("[Content_Types].xml", ct),
            ("_rels/.rels", rels),
            ("xl/workbook.xml", wb),
            ("xl/_rels/workbook.xml.rels", wb_rels),
            ("xl/worksheets/sheet1.xml", sheet),
        ]);
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "rain.xlsx", &bytes)).unwrap();
        assert_eq!(a.kind, "spreadsheet");
        assert_eq!(a.text, "Sheet: Rain\nCity\tmm\nKochi\t3005");
    }

    #[test]
    fn pdf_text_is_extracted() {
        let d = tempfile::tempdir().unwrap();
        let a = parse_file(&write(d.path(), "Report.PDF", &tiny_pdf("Quarterly rainfall report"))).unwrap();
        assert_eq!(a.kind, "pdf");
        assert!(a.text.contains("Quarterly rainfall report"), "{:?}", a.text);
    }

    #[test]
    fn unescape_handles_unknown_and_bare_ampersands() {
        assert_eq!(unescape("a &amp; b &lt;c&gt; &#x41;&#66; &nbsp; & x"), "a & b <c> AB &nbsp; & x");
    }
}
