//! The text of a statement PDF, line by line, with where each piece stands.
//! The file and its password stay in memory and are never written or logged.

mod glyphs;

use lopdf::{Document, LoadOptions};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A year-long statement is well under this.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
const MAX_PAGES: usize = 500;
const MAX_CHARS: usize = 3_000_000;

/// Text standing together on a line: a table cell, or a phrase.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub x: f64,
    pub end: f64,
    pub text: String,
}

/// One printed line, cells left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub page: u32,
    pub cells: Vec<Cell>,
}

impl Line {
    /// The whole line, cells separated by a space.
    pub fn text(&self) -> String {
        let cells: Vec<&str> = self.cells.iter().map(|c| c.text.as_str()).collect();
        cells.join(" ")
    }
}

/// Why a file could not be read. The messages never quote the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    WrongPassword,
    Scanned,
    Damaged,
    TooBig,
}

impl ReadError {
    pub fn message(self) -> &'static str {
        match self {
            Self::WrongPassword => {
                "That password does not open the file. Statements usually use the password you chose when \
                 you asked for them, or your PAN in capitals."
            }
            Self::Scanned => {
                "This PDF holds only pictures of pages, so there is no text to read. Download the \
                 statement again from CAMS, KFintech, NSDL or CDSL."
            }
            Self::Damaged => "This file could not be read. It may be damaged or not a PDF.",
            Self::TooBig => "This file is too large to be an account statement.",
        }
    }
}

struct Char {
    page: u32,
    x: f64,
    /// Height above the foot of the page.
    y: f64,
    end: f64,
    size: f64,
    text: String,
}

/// Characters whose baselines differ by less than this are one line.
const SAME_LINE: f64 = 2.0;
/// Gaps, as shares of the font size, that mean a space and a new cell.
const SPACE_GAP: f64 = 0.15;
const CELL_GAP: f64 = 1.2;

fn lines_of(mut chars: Vec<Char>) -> Vec<Line> {
    chars.sort_by(|a, b| a.page.cmp(&b.page).then(b.y.total_cmp(&a.y)));
    let mut lines = Vec::new();
    let mut rest = chars.as_mut_slice();
    while let Some(first) = rest.first() {
        let (page, y) = (first.page, first.y);
        let count = rest
            .iter()
            .take_while(|c| c.page == page && y - c.y < SAME_LINE)
            .count();
        let (line, after) = rest.split_at_mut(count);
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut cells: Vec<Cell> = Vec::new();
        for c in line.iter() {
            match cells.last_mut() {
                // Some statements print a text twice to make it look bold.
                Some(last) if c.x < last.end - c.size * 0.3 && last.text.ends_with(&c.text) => {}
                Some(last) if c.x - last.end <= c.size * CELL_GAP => {
                    if c.x - last.end > c.size * SPACE_GAP {
                        last.text.push(' ');
                    }
                    last.text.push_str(&c.text);
                    last.end = c.end;
                }
                _ => cells.push(Cell {
                    x: c.x,
                    end: c.end,
                    text: c.text.clone(),
                }),
            }
        }
        lines.push(Line { page, cells });
        rest = after;
    }
    lines
}

/// The most any one compressed part of the file may unpack to.
const MAX_STREAM: usize = 20 * 1024 * 1024;

fn read_text(bytes: &[u8], password: &str) -> Result<Vec<Line>, ReadError> {
    // The user password is tried first; a file without one opens with any.
    let mut options = LoadOptions::with_password(password);
    options.max_decompressed_size = Some(MAX_STREAM);
    let document = Document::load_mem_with_options(bytes, options).map_err(|e| match e {
        lopdf::Error::InvalidPassword => ReadError::WrongPassword,
        _ => ReadError::Damaged,
    })?;
    let pages = document.get_pages();
    if pages.is_empty() {
        return Err(ReadError::Damaged);
    }
    if pages.len() > MAX_PAGES {
        return Err(ReadError::TooBig);
    }
    let chars = glyphs::read(&document, &pages)?;
    if chars.is_empty() {
        return Err(ReadError::Scanned);
    }
    Ok(lines_of(chars))
}

/// The lines of a PDF. The PDF library panics on some damaged files.
pub fn lines(bytes: &[u8], password: &str) -> Result<Vec<Line>, ReadError> {
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::TooBig);
    }
    catch_unwind(AssertUnwindSafe(|| read_text(bytes, password))).unwrap_or(Err(ReadError::Damaged))
}
