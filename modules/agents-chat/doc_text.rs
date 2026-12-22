//! Text of the documents a user attaches to a chat: PDF, Word (.docx), PowerPoint (.pptx), Excel (.xlsx) and OpenDocument
//! (.odt, .ods, .odp). The agents' file tools read plain text only, so these binary files would reach them as a bare path;
//! the app reads them locally instead and gives the agent the text (see `references::attach`). The original is never
//! changed. Nothing is sent anywhere: the files are read with pure-Rust code (the `pdf-extract` crate for PDFs and the
//! `zip` crate plus a small tag scanner for the Office and OpenDocument formats).
//!
//! Documents come from anywhere (the internet, a friend), so they are read with care:
//! - **In a child process.** The app starts itself again with `--extract-document <kind> <path>` (see `child_main`, called
//!   first thing in both `main` functions) and reads the child's output. A parser that overflows its stack, runs away or
//!   allocates too much only takes the child down: it is killed after `READ_TIMEOUT`, and the app goes on. One document is
//!   read at a time.
//! - **With budgets.** A file over `MAX_DOC_BYTES` is not read; a zip document gets `MAX_ZIP_PARTS` XML parts and
//!   `MAX_ZIP_BYTES` uncompressed bytes in total (each part is also capped), and the text stops at `MAX_TEXT_BYTES`.
use std::{fs, io::{Read, Write}, path::Path};
#[cfg(not(test))]
use std::time::Duration;
#[cfg(not(test))]
use std::time::Instant;

/// Documents bigger than this are not read.
pub(super) const MAX_DOC_BYTES: u64 = 200 * 1024 * 1024;
/// The longest a document may take to read; the child process is killed after it.
#[cfg(not(test))]
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// The most bytes read from one XML part of a zip document.
const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
/// The most uncompressed bytes read from all the XML parts of one zip document, and the most parts.
const MAX_ZIP_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ZIP_PARTS: u32 = 2_000;
/// The text of a document stops growing here (about 5 million characters).
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// The most text the app takes from the child process.
#[cfg(not(test))]
const MAX_CHILD_OUTPUT: usize = 24 * 1024 * 1024;
/// First argument of the app when it is started only to read one document.
pub(crate) const CHILD_FLAG: &str = "--extract-document";
/// The stack of the thread that parses (a deeply nested PDF needs far more than the default 2 MB).
const PARSER_STACK: usize = 256 * 1024 * 1024;
/// A PDF with fewer characters than this has no usable text layer (a scan).
const MIN_PDF_CHARS: usize = 20;

/// What kind of document a file is, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind { Pdf, Word, Slides, Sheet, OpenDocument }
impl Kind {
    pub(super) fn of(path: &str) -> Option<Kind> {
        match Path::new(path).extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "pdf" => Some(Kind::Pdf), "docx" => Some(Kind::Word), "pptx" => Some(Kind::Slides), "xlsx" => Some(Kind::Sheet),
            "odt" | "ods" | "odp" => Some(Kind::OpenDocument), _ => None,
        }
    }
    /// The name the notes give the format.
    pub(super) fn label(self) -> &'static str { match self { Kind::Pdf => "PDF", Kind::Word => "Word", Kind::Slides => "PowerPoint", Kind::Sheet => "Excel", Kind::OpenDocument => "OpenDocument" } }
}

/// Why a document gave no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    /// Read fine, but there is no text in it (a scanned PDF, an empty document).
    NoText,
    /// Damaged, encrypted, not really that format, or too slow to read.
    Unreadable,
    /// Over `MAX_DOC_BYTES`.
    TooBig,
}

/// Budgets of one zip document.
struct Budget { bytes: u64, parts: u32 }

impl Kind {
    fn name(self) -> &'static str { match self { Kind::Pdf => "pdf", Kind::Word => "word", Kind::Slides => "slides", Kind::Sheet => "sheet", Kind::OpenDocument => "odf" } }
    fn from_name(name: &str) -> Option<Kind> { [Kind::Pdf, Kind::Word, Kind::Slides, Kind::Sheet, Kind::OpenDocument].into_iter().find(|k| k.name() == name) }
}

/// Reads one document in a child process (the app started again) and returns its text. Production code goes through here;
/// tests read in the process itself (`extract_inline`), since the test program cannot play the child.
#[cfg(not(test))]
pub(super) fn extract(path: &Path, kind: Kind) -> Result<String, Failure> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let size = fs::metadata(path).map_err(|_| Failure::Unreadable)?.len();
    if size > MAX_DOC_BYTES { return Err(Failure::TooBig); }
    let exe = std::env::current_exe().map_err(|_| Failure::Unreadable)?;
    let mut command = std::process::Command::new(exe);
    command.arg(CHILD_FLAG).arg(kind.name()).arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
    let mut child = command.spawn().map_err(|_| Failure::Unreadable)?;
    let mut stdout = child.stdout.take().ok_or(Failure::Unreadable)?;
    let reader = std::thread::spawn(move || { let mut out = Vec::new(); let _ = (&mut stdout).take(MAX_CHILD_OUTPUT as u64 + 16).read_to_end(&mut out); out });
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => { let _ = child.kill(); let _ = child.wait(); break; }
        }
    }
    let out = reader.join().unwrap_or_default();
    parse_child_output(&out)
}
#[cfg(test)]
pub(super) fn extract(path: &Path, kind: Kind) -> Result<String, Failure> { extract_inline(path, kind) }

/// What the child printed: "OK\n" and the text, "NOTEXT", "TOOBIG" or anything else (a crash, a kill) for unreadable.
fn parse_child_output(out: &[u8]) -> Result<String, Failure> {
    if let Some(text) = out.strip_prefix(b"OK\n") { return Ok(String::from_utf8_lossy(text).into_owned()); }
    match out { b"NOTEXT" => Err(Failure::NoText), b"TOOBIG" => Err(Failure::TooBig), _ => Err(Failure::Unreadable) }
}

/// Run first thing in `main`: when the app was started as a document reader (`--extract-document <kind> <path>`), reads the
/// document, prints the answer for `parse_child_output` and returns true: the caller must then exit without starting
/// anything else.
pub(crate) fn child_main() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(CHILD_FLAG) { return false; }
    let answer = match (args.get(2).and_then(|k| Kind::from_name(k)), args.get(3)) {
        (Some(kind), Some(path)) => {
            // The parser runs on a thread with a big stack; a crash of it ends this child, and the parent reports it.
            let path = path.clone();
            match std::thread::Builder::new().stack_size(PARSER_STACK).spawn(move || extract_inline(Path::new(&path), kind)).map(|h| h.join()) {
                Ok(Ok(Ok(text))) => { let mut bytes = b"OK\n".to_vec(); bytes.extend(text.as_bytes()); bytes }
                Ok(Ok(Err(Failure::NoText))) => b"NOTEXT".to_vec(),
                Ok(Ok(Err(Failure::TooBig))) => b"TOOBIG".to_vec(),
                _ => b"FAIL".to_vec(),
            }
        }
        _ => b"FAIL".to_vec(),
    };
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&answer).and_then(|_| out.flush());
    true
}

/// The text of the document at `path` read here, in this process, with its line breaks, tabs between spreadsheet cells and
/// blank lines between slides.
pub(super) fn extract_inline(path: &Path, kind: Kind) -> Result<String, Failure> {
    let size = fs::metadata(path).map_err(|_| Failure::Unreadable)?.len();
    if size > MAX_DOC_BYTES { return Err(Failure::TooBig); }
    let text = match kind {
        Kind::Pdf => pdf_text(path)?,
        Kind::Word => zip_text(path, |zip, budget| xml_part(zip, budget, "word/document.xml").map(|xml| scan(&xml, &["w:t"], &["w:p", "w:tr"], &["w:tab"], &["w:br", "w:cr"])))?,
        Kind::Slides => zip_text(path, slides_text)?,
        Kind::Sheet => zip_text(path, sheet_text)?,
        Kind::OpenDocument => zip_text(path, |zip, budget| xml_part(zip, budget, "content.xml").map(|xml| odf_text(&xml)))?,
    };
    let text = tidy(&text);
    let min = if kind == Kind::Pdf { MIN_PDF_CHARS } else { 1 };
    if text.chars().filter(|c| !c.is_whitespace()).count() < min { Err(Failure::NoText) } else { Ok(text) }
}

/// A PDF's text, parsed on a thread with a big stack; a panic of the parser is only a failed read.
fn pdf_text(path: &Path) -> Result<String, Failure> {
    let path = path.to_path_buf();
    let handle = std::thread::Builder::new().stack_size(PARSER_STACK).spawn(move || std::panic::catch_unwind(|| pdf_extract::extract_text(&path))).map_err(|_| Failure::Unreadable)?;
    match handle.join() {
        Ok(Ok(Ok(text))) => Ok(text),
        _ => Err(Failure::Unreadable),
    }
}

fn zip_text(path: &Path, read: impl FnOnce(&mut zip::ZipArchive<fs::File>, &mut Budget) -> Result<String, Failure>) -> Result<String, Failure> {
    let file = fs::File::open(path).map_err(|_| Failure::Unreadable)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| Failure::Unreadable)?;
    read(&mut zip, &mut Budget { bytes: MAX_ZIP_BYTES, parts: MAX_ZIP_PARTS })
}

/// One XML part of a zip, as text, paid from the document's budget: too many parts, or more bytes than are left, is `TooBig`.
fn xml_part(zip: &mut zip::ZipArchive<fs::File>, budget: &mut Budget, name: &str) -> Result<String, Failure> {
    if budget.parts == 0 { return Err(Failure::TooBig); }
    budget.parts -= 1;
    let entry = zip.by_name(name).map_err(|_| Failure::Unreadable)?;
    let allowed = MAX_PART_BYTES.min(budget.bytes);
    if entry.size() > allowed { return Err(Failure::TooBig); }
    let mut bytes = Vec::new();
    entry.take(allowed + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unreadable)?;
    if bytes.len() as u64 > allowed { return Err(Failure::TooBig); }
    budget.bytes -= bytes.len() as u64;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Slides in order, each under a "Slide N" line.
fn slides_text(zip: &mut zip::ZipArchive<fs::File>, budget: &mut Budget) -> Result<String, Failure> {
    let mut slides: Vec<(u32, String)> = zip.file_names().flatten().filter_map(|n| Some((n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse::<u32>().ok()?, n.to_string()))).collect();
    slides.sort();
    if slides.is_empty() { return Err(Failure::Unreadable); }
    let mut out = String::new();
    for (number, name) in slides {
        if out.len() > MAX_TEXT_BYTES { break; }
        let xml = xml_part(zip, budget, &name)?;
        out.push_str(&format!("--- Slide {number} ---\n{}\n\n", scan(&xml, &["a:t"], &["a:p"], &[], &["a:br"])));
    }
    Ok(out)
}

/// Sheets in order: one line per row, cells separated by tabs.
fn sheet_text(zip: &mut zip::ZipArchive<fs::File>, budget: &mut Budget) -> Result<String, Failure> {
    let shared: Vec<String> = match xml_part(zip, budget, "xl/sharedStrings.xml") {
        Ok(xml) => blocks(&xml, "si").iter().map(|si| scan(si, &["t"], &[], &[], &[])).collect(),
        Err(_) => Vec::new(),
    };
    let mut sheets: Vec<(u32, String)> = zip.file_names().flatten().filter_map(|n| Some((n.strip_prefix("xl/worksheets/sheet")?.strip_suffix(".xml")?.parse::<u32>().ok()?, n.to_string()))).collect();
    sheets.sort();
    if sheets.is_empty() { return Err(Failure::Unreadable); }
    let mut out = String::new();
    for (number, name) in sheets {
        if out.len() > MAX_TEXT_BYTES { break; }
        let xml = xml_part(zip, budget, &name)?;
        out.push_str(&format!("--- Sheet {number} ---{}", "\n"));
        for row in blocks(&xml, "row") {
            let cells: Vec<String> = blocks_with_attrs(&row, "c").iter().map(|(attrs, body)| {
                let kind = attr(attrs, "t");
                match kind.as_deref() {
                    Some("s") => tag_text(body, "v").and_then(|v| v.trim().parse::<usize>().ok()).and_then(|i| shared.get(i).cloned()).unwrap_or_default(),
                    Some("inlineStr") => scan(body, &["t"], &[], &[], &[]),
                    _ => tag_text(body, "v").unwrap_or_default(),
                }
            }).collect();
            if cells.iter().any(|c| !c.is_empty()) { out.push_str(&cells.join("\t")); out.push('\n'); }
            if out.len() > MAX_TEXT_BYTES { break; }
        }
        out.push('\n');
    }
    Ok(out)
}

/// The text of an OpenDocument `content.xml`: paragraphs and headings are lines, table cells are tab separated.
fn odf_text(xml: &str) -> String {
    scan(xml, &[], &["text:p", "text:h", "table:table-row"], &["text:tab", "table:table-cell"], &["text:line-break"])
}

/// Walks the tags of an XML text. Text inside `text_tags` (or, when that list is empty, any text outside the tags) is kept;
/// the end of a `break_tags` element is a new line; `tab_tags` (self-closing or closing) add a tab, `line_tags` a new line.
fn scan(xml: &str, text_tags: &[&str], break_tags: &[&str], tab_tags: &[&str], line_tags: &[&str]) -> String {
    let mut out = String::new();
    let mut depth_in_text = 0usize;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        let (before, tail) = rest.split_at(open);
        if text_tags.is_empty() || depth_in_text > 0 { out.push_str(&unescape(before)); }
        let Some(close) = tail.find('>') else { break };
        let tag = &tail[1..close];
        rest = &tail[close + 1..];
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag.trim_start_matches('/').trim_end_matches('/').split(|c: char| c.is_whitespace()).next().unwrap_or_default();
        if text_tags.contains(&name) && !self_closing { if closing { depth_in_text = depth_in_text.saturating_sub(1); } else { depth_in_text += 1; } }
        if closing || self_closing {
            if break_tags.contains(&name) { out.push('\n'); }
            if tab_tags.contains(&name) { out.push('\t'); }
        }
        if !closing && line_tags.contains(&name) { out.push('\n'); }
    }
    out
}

/// The inner text of each `<name …>…</name>` of the XML (not nested).
fn blocks(xml: &str, name: &str) -> Vec<String> { blocks_with_attrs(xml, name).into_iter().map(|(_, body)| body).collect() }
fn blocks_with_attrs(xml: &str, name: &str) -> Vec<(String, String)> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        // `<c` must not match `<col` or `<cols`: the name ends at a space, `>` or `/`.
        if !after.starts_with(|c: char| c == ' ' || c == '>' || c == '/') { rest = after; continue; }
        let Some(end) = after.find('>') else { break };
        let attrs = after[..end].trim_end_matches('/').to_owned();
        if after[..end].ends_with('/') { found.push((attrs, String::new())); rest = &after[end + 1..]; continue; }
        let body_start = &after[end + 1..];
        let Some(stop) = body_start.find(&close) else { break };
        found.push((attrs, body_start[..stop].to_owned()));
        rest = &body_start[stop + close.len()..];
    }
    found
}
/// The value of an attribute in a tag's attribute text.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let at = attrs.find(&key).filter(|&i| i == 0 || attrs.as_bytes()[i - 1] == b' ')?;
    let rest = &attrs[at + key.len()..];
    Some(rest[..rest.find('"')?].to_owned())
}
/// The text of the first `<name>…</name>`.
fn tag_text(xml: &str, name: &str) -> Option<String> { blocks(xml, name).into_iter().next().map(|t| unescape(&t)) }

fn unescape(text: &str) -> String {
    if !text.contains('&') { return text.to_owned(); }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match tail.find(';').filter(|&end| end <= 10) {
            Some(end) => {
                let entity = &tail[1..end];
                match entity {
                    "amp" => out.push('&'), "lt" => out.push('<'), "gt" => out.push('>'), "quot" => out.push('"'), "apos" => out.push('\''),
                    _ => match entity.strip_prefix('#').and_then(|n| if let Some(hex) = n.strip_prefix(['x', 'X']) { u32::from_str_radix(hex, 16).ok() } else { n.parse().ok() }).and_then(char::from_u32) {
                        Some(c) => out.push(c),
                        None => out.push_str(&tail[..=end]),
                    },
                }
                rest = &tail[end + 1..];
            }
            None => { out.push('&'); rest = &tail[1..]; }
        }
    }
    out.push_str(rest);
    out
}

/// Trailing spaces off each line, no more than one blank line in a row, no blank lines at the ends.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.replace('\r', "").lines() {
        let line = line.trim_end();
        if line.trim().is_empty() { blank += 1; if blank > 1 { continue; } } else { blank = 0; }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(dir: &Path, name: &str, parts: &[(&str, &str)]) -> std::path::PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (part, body) in parts {
            writer.start_file(*part, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(body.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        path
    }
    fn temp() -> std::path::PathBuf { std::env::temp_dir().join(format!("doc-text-{}", uuid::Uuid::new_v4())) }

    #[test]
    fn word_paragraphs_tabs_and_entities_become_text() {
        let dir = temp();
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Hola &amp; adiós</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Col A</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>Col B</w:t></w:r></w:p></w:body></w:document>"#;
        let path = zip_with(&dir, "a.docx", &[("word/document.xml", xml)]);
        assert_eq!(extract(&path, Kind::Word), Ok("Hola & adiós\nCol A\tCol B".to_owned()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slides_come_in_order_with_their_number() {
        let dir = temp();
        let slide = |text: &str| format!(r#"<p:sld><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>"#);
        let (two, ten, one) = (slide("Dos"), slide("Diez"), slide("Uno"));
        let path = zip_with(&dir, "a.pptx", &[("ppt/slides/slide10.xml", ten.as_str()), ("ppt/slides/slide2.xml", two.as_str()), ("ppt/slides/slide1.xml", one.as_str())]);
        let text = extract(&path, Kind::Slides).unwrap();
        assert_eq!(text, "--- Slide 1 ---\nUno\n\n--- Slide 2 ---\nDos\n\n--- Slide 10 ---\nDiez");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn spreadsheet_rows_use_shared_strings_numbers_and_inline_text() {
        let dir = temp();
        let shared = r#"<sst><si><t>Nombre</t></si><si><t>Edad</t></si><si><r><t>Ana</t></r></si></sst>"#;
        let sheet = r#"<worksheet><cols><col min="1"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>31</v></c><c r="C2" t="inlineStr"><is><t>ok</t></is></c></row></sheetData></worksheet>"#;
        let path = zip_with(&dir, "a.xlsx", &[("xl/sharedStrings.xml", shared), ("xl/worksheets/sheet1.xml", sheet)]);
        assert_eq!(extract(&path, Kind::Sheet), Ok("--- Sheet 1 ---\nNombre\tEdad\nAna\t31\tok".to_owned()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_document_paragraphs_headings_and_cells() {
        let dir = temp();
        let xml = r#"<office:document-content><office:body><office:text><text:h>Título</text:h><text:p>Uno<text:line-break/>dos</text:p><table:table><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell><text:p>b</text:p></table:table-cell></table:table-row></table:table></office:text></office:body></office:document-content>"#;
        let path = zip_with(&dir, "a.odt", &[("content.xml", xml)]);
        let text = extract(&path, Kind::OpenDocument).unwrap();
        assert!(text.starts_with("Título\nUno\ndos"), "{text:?}");
        assert!(text.contains('a') && text.contains('b'));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_broken_and_missing_documents_fail_in_a_way_the_caller_can_name() {
        let dir = temp();
        let empty = zip_with(&dir, "e.docx", &[("word/document.xml", "<w:document><w:body><w:p/></w:body></w:document>")]);
        assert_eq!(extract(&empty, Kind::Word), Err(Failure::NoText));
        let broken = dir.join("b.docx");
        fs::write(&broken, b"not a zip").unwrap();
        assert_eq!(extract(&broken, Kind::Word), Err(Failure::Unreadable));
        let fake_pdf = dir.join("f.pdf");
        fs::write(&fake_pdf, b"%PDF-1.4 garbage").unwrap();
        assert_eq!(extract(&fake_pdf, Kind::Pdf), Err(Failure::Unreadable));
        assert_eq!(extract(&dir.join("nope.pdf"), Kind::Pdf), Err(Failure::Unreadable));
        let _ = fs::remove_dir_all(&dir);
    }

    /// A one-page PDF built by hand (the offsets of its cross-reference table are computed), with `content` as the page stream.
    fn pdf_with(content: &str) -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() { offsets.push(out.len()); out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes()); }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for offset in offsets { out.extend(format!("{offset:010} 00000 n \n").as_bytes()); }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        out
    }

    #[test]
    fn a_pdf_with_a_text_layer_gives_its_text_and_one_without_says_so() {
        let dir = temp();
        fs::create_dir_all(&dir).unwrap();
        let with_text = dir.join("t.pdf");
        fs::write(&with_text, pdf_with("BT /F1 18 Tf 20 100 Td (Hello PDF world from Sheansuke) Tj ET")).unwrap();
        let text = extract(&with_text, Kind::Pdf).unwrap();
        assert!(text.contains("Hello PDF world"), "{text:?}");
        let scanned = dir.join("s.pdf");
        fs::write(&scanned, pdf_with("0.5 g 10 10 100 100 re f")).unwrap();
        assert_eq!(extract(&scanned, Kind::Pdf), Err(Failure::NoText), "a page of only drawings has no text layer");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Reads a real document of this machine: `DOC_TEST_FILE=<path> cargo test real_document -- --ignored --nocapture` (only sizes are printed).
    #[test]
    #[ignore = "Needs DOC_TEST_FILE"]
    fn real_document_is_read() {
        let Ok(path) = std::env::var("DOC_TEST_FILE") else { return };
        let kind = Kind::of(&path).expect("a supported extension");
        let started = std::time::Instant::now();
        let result = extract(Path::new(&path), kind);
        println!("{:?}: {} in {:?}", kind, match &result { Ok(text) => format!("{} chars, {} lines", text.chars().count(), text.lines().count()), Err(e) => format!("{e:?}") }, started.elapsed());
        assert!(result.is_ok());
    }

    #[test]
    fn the_childs_answers_are_told_apart_and_a_crash_is_just_unreadable() {
        assert_eq!(parse_child_output(b"OK
hola
mundo"), Ok("hola
mundo".to_owned()));
        assert_eq!(parse_child_output(b"NOTEXT"), Err(Failure::NoText));
        assert_eq!(parse_child_output(b"TOOBIG"), Err(Failure::TooBig));
        assert_eq!(parse_child_output(b"FAIL"), Err(Failure::Unreadable));
        assert_eq!(parse_child_output(b""), Err(Failure::Unreadable), "a child that died before answering");
        assert_eq!((Kind::from_name("pdf"), Kind::from_name("odf"), Kind::from_name("x")), (Some(Kind::Pdf), Some(Kind::OpenDocument), None));
    }

    #[test]
    fn a_zip_document_runs_out_of_budget_instead_of_reading_for_ever() {
        let dir = temp();
        let slide = r#"<p:sld><a:p><a:r><a:t>x</a:t></a:r></a:p></p:sld>"#;
        let path = zip_with(&dir, "many.pptx", &[("ppt/slides/slide1.xml", slide), ("ppt/slides/slide2.xml", slide), ("ppt/slides/slide3.xml", slide)]);
        let file = fs::File::open(&path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        assert!(xml_part(&mut zip, &mut Budget { bytes: MAX_ZIP_BYTES, parts: 2 }, "ppt/slides/slide1.xml").is_ok());
        assert_eq!(slides_text(&mut zip, &mut Budget { bytes: MAX_ZIP_BYTES, parts: 2 }), Err(Failure::TooBig), "a third part is over the parts budget");
        assert_eq!(xml_part(&mut zip, &mut Budget { bytes: 10, parts: 5 }, "ppt/slides/slide1.xml"), Err(Failure::TooBig), "a part bigger than the bytes left");
        let mut budget = Budget { bytes: MAX_ZIP_BYTES, parts: 5 };
        xml_part(&mut zip, &mut budget, "ppt/slides/slide1.xml").unwrap();
        assert!(budget.bytes < MAX_ZIP_BYTES && budget.parts == 4, "reading pays from the budget");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn kinds_come_from_the_extension_and_text_is_tidied() {
        assert_eq!((Kind::of("a/B.PDF"), Kind::of("x.docx"), Kind::of("x.md"), Kind::of("noext")), (Some(Kind::Pdf), Some(Kind::Word), None, None));
        assert_eq!(tidy("  \n\nuno  \n\n\n\ndos\t\n\n"), "uno\n\ndos");
        assert_eq!(unescape("a &lt;b&gt; &#65;&#x42; &unknown; &"), "a <b> AB &unknown; &");
    }
}
