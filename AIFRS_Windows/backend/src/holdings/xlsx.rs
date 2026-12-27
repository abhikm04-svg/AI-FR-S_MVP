//! Reads the cells of an `.xlsx` workbook, and no more than it takes to read a
//! portfolio: every size is limited, so a damaged or hostile file is an error.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::io::{Cursor, Read};
use zip::ZipArchive;

/// One part of the file, unpacked, and all parts together.
const MAX_PART: u64 = 30_000_000;
const MAX_UNPACKED: u64 = 80_000_000;
const MAX_SHEETS: usize = 200;
const MAX_ROWS: usize = 20_000;
const MAX_COLUMNS: usize = 64;
/// Cells held, the empty ones before and between them included, and the text
/// in them: a small file can repeat or scatter into far more than it is.
const MAX_CELLS: usize = 1_000_000;
const MAX_TEXT: usize = 16_000_000;
const MAX_CELL_CHARS: usize = 300;

/// Rows by row number (from 0), each a list of cells by column.
pub type Rows = Vec<Vec<String>>;

const DAMAGED: &str = "The file is not a spreadsheet that can be read.";
const TOO_LARGE: &str = "The spreadsheet is larger than any portfolio file should be.";

struct Parts<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    unpacked: u64,
}

impl Parts<'_> {
    fn text(&mut self, name: &str) -> Result<String, String> {
        let mut part = self.zip.by_name(name).map_err(|_| DAMAGED.to_string())?;
        let mut text = String::new();
        // The size a file claims is not trusted; what comes out is counted.
        let read = (&mut part)
            .take(MAX_PART + 1)
            .read_to_string(&mut text)
            .map_err(|_| DAMAGED.to_string())? as u64;
        self.unpacked += read;
        if read > MAX_PART || self.unpacked > MAX_UNPACKED {
            return Err(TOO_LARGE.into());
        }
        Ok(text)
    }
}

/// `(sheet name, rows)` for every sheet of the workbook.
pub fn sheets(bytes: &[u8]) -> Result<Vec<(String, Rows)>, String> {
    let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| DAMAGED.to_string())?;
    let mut parts = Parts { zip, unpacked: 0 };
    let targets = relations(&parts.text("xl/_rels/workbook.xml.rels")?)?;
    let listed = listed_sheets(&parts.text("xl/workbook.xml")?)?;
    if listed.len() > MAX_SHEETS {
        return Err(TOO_LARGE.into());
    }
    // A workbook of numbers only has no shared text.
    let shared = match parts.zip.index_for_name("xl/sharedStrings.xml") {
        Some(_) => shared_strings(&parts.text("xl/sharedStrings.xml")?)?,
        None => Vec::new(),
    };
    let mut held = Held::default();
    let mut sheets = Vec::new();
    for (name, id) in listed {
        let target = targets
            .iter()
            .find(|t| t.0 == id)
            .map(|t| t.1.as_str())
            .ok_or(DAMAGED)?;
        let path = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_string(),
            None => format!("xl/{target}"),
        };
        let rows = rows(&parts.text(&path)?, &shared, &mut held)?;
        sheets.push((name, rows));
    }
    Ok(sheets)
}

fn attribute(element: &BytesStart, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|a| a.key.0 == name)
        .and_then(|a| Some(quick_xml::escape::unescape(&a.value).ok()?.into_owned()))
}

/// Calls `on` for each event until the end of the document.
fn each(xml: &str, mut on: impl FnMut(Event) -> Result<(), String>) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().map_err(|_| DAMAGED.to_string())? {
            Event::Eof => return Ok(()),
            event => on(event)?,
        }
    }
}

/// The text an event adds, entity references resolved.
fn text_of(event: &Event) -> Option<String> {
    match event {
        Event::Text(t) => Some(t.xml10_content().into_owned()),
        Event::CData(t) => Some(t.xml10_content().into_owned()),
        Event::GeneralRef(r) => match r.resolve_char_ref().ok()? {
            Some(c) => Some(c.to_string()),
            None => {
                quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).map(str::to_string)
            }
        },
        _ => None,
    }
}

fn keep(into: &mut String, more: &str) {
    let room = MAX_CELL_CHARS.saturating_sub(into.chars().count());
    into.extend(more.chars().take(room));
}

fn relations(xml: &str) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    each(xml, |event| {
        if let Event::Start(e) | Event::Empty(e) = event
            && e.local_name().as_ref() == "Relationship"
            && let Some(id) = attribute(&e, "Id")
            && let Some(target) = attribute(&e, "Target")
        {
            found.push((id, target));
        }
        Ok(())
    })?;
    Ok(found)
}

fn listed_sheets(xml: &str) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    each(xml, |event| {
        if let Event::Start(e) | Event::Empty(e) = event
            && e.local_name().as_ref() == "sheet"
            && let Some(name) = attribute(&e, "name")
            && let Some(id) = attribute(&e, "r:id")
        {
            found.push((name, id));
        }
        Ok(())
    })?;
    Ok(found)
}

fn shared_strings(xml: &str) -> Result<Vec<String>, String> {
    let mut all: Vec<String> = Vec::new();
    let (mut in_text, mut phonetic) = (false, false);
    each(xml, |event| {
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "si" => all.push(String::new()),
                "t" => in_text = true,
                "rPh" => phonetic = true,
                _ => {}
            },
            Event::Empty(e) if e.local_name().as_ref() == "si" => all.push(String::new()),
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "rPh" => phonetic = false,
                _ => {}
            },
            other => {
                if in_text
                    && !phonetic
                    && let Some(text) = text_of(other)
                    && let Some(last) = all.last_mut()
                {
                    keep(last, &text);
                }
            }
        }
        if all.len() > MAX_CELLS {
            return Err(TOO_LARGE.into());
        }
        Ok(())
    })?;
    Ok(all)
}

/// `"B12"` is column 1 of row 11.
fn place(reference: &str) -> Option<(usize, usize)> {
    let letters: String = reference
        .chars()
        .take_while(char::is_ascii_uppercase)
        .collect();
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column = letters
        .bytes()
        .fold(0, |n, b| n * 26 + usize::from(b - b'A' + 1));
    let row: usize = reference[letters.len()..].parse().ok()?;
    Some((row.checked_sub(1)?, column - 1))
}

/// What has been kept of a workbook so far.
#[derive(Default)]
struct Held {
    cells: usize,
    text: usize,
}

fn rows(xml: &str, shared: &[String], held: &mut Held) -> Result<Rows, String> {
    let mut rows: Rows = Vec::new();
    // The cell being read: where it is, its type, and its value so far.
    let mut cell: Option<((usize, usize), String, String)> = None;
    let mut in_value = false;
    each(xml, |event| {
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "c" => {
                    cell = attribute(e, "r")
                        .and_then(|r| place(&r))
                        .map(|at| (at, attribute(e, "t").unwrap_or_default(), String::new()));
                }
                "v" | "t" => in_value = true,
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "v" | "t" => in_value = false,
                "c" => {
                    let Some(((row, column), kind, value)) = cell.take() else {
                        return Ok(());
                    };
                    let value = if kind == "s" {
                        let at: usize = value.trim().parse().map_err(|_| DAMAGED.to_string())?;
                        shared.get(at).cloned().ok_or(DAMAGED)?
                    } else {
                        value
                    };
                    if value.is_empty() || column >= MAX_COLUMNS {
                        return Ok(());
                    }
                    if row >= MAX_ROWS {
                        return Err(TOO_LARGE.into());
                    }
                    if rows.len() <= row {
                        held.cells += row + 1 - rows.len();
                        rows.resize(row + 1, Vec::new());
                    }
                    if rows[row].len() <= column {
                        held.cells += column + 1 - rows[row].len();
                        rows[row].resize(column + 1, String::new());
                    }
                    held.text += value.len();
                    if held.cells > MAX_CELLS || held.text > MAX_TEXT {
                        return Err(TOO_LARGE.into());
                    }
                    rows[row][column] = value;
                }
                _ => {}
            },
            other => {
                if in_value
                    && let Some(text) = text_of(other)
                    && let Some((_, _, value)) = cell.as_mut()
                {
                    keep(value, &text);
                }
            }
        }
        Ok(())
    })?;
    Ok(rows)
}
