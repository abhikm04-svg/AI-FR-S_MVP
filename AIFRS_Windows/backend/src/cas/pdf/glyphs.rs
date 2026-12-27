//! Where each character of a page stands, worked out from the page's drawing
//! instructions (ISO 32000-1, chapter 9). Only what text needs is followed.

use super::{Char, MAX_CHARS, MAX_STREAM, ReadError};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Encoding, Object, ObjectId};
use std::collections::{BTreeMap, HashMap};

/// Instructions followed in one file. Stops a file whose drawings repeat each
/// other without end.
const MAX_OPERATIONS: usize = 3_000_000;
/// Opening a drawing costs far more than one instruction, and counts as this many.
const DRAWING: usize = 1_000;
/// Drawings inside drawings.
const MAX_DEPTH: usize = 8;

/// `[a b c d e f]`, as PDF writes a transformation.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn moved(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// This transformation, then `next`.
    fn then(self, next: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, next.0);
        Self([
            a * g + b * i,
            a * h + b * j,
            c * g + d * i,
            c * h + d * j,
            e * g + f * i + k,
            e * h + f * j + l,
        ])
    }

    /// How much it enlarges a length, ignoring direction.
    fn scale(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a.hypot(b) * c.hypot(d)).sqrt()
    }
}

/// How a font's codes become text, and how wide each is (thousandths of the size).
struct Font<'a> {
    encoding: Option<Encoding<'a>>,
    two_bytes: bool,
    widths: HashMap<u32, f64>,
    other_width: f64,
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    font: Vec<u8>,
    size: f64,
    char_space: f64,
    word_space: f64,
    stretch: f64,
    leading: f64,
    rise: f64,
}

struct Reader<'a> {
    document: &'a Document,
    page: u32,
    chars: Vec<Char>,
    length: usize,
    operations: usize,
}

fn number(object: &Object) -> f64 {
    object.as_float().map_or(0.0, f64::from)
}

fn matrix(operands: &[Object]) -> Option<Matrix> {
    let values: Vec<f64> = operands.iter().map(number).collect();
    values.try_into().ok().map(Matrix)
}

impl<'a> Reader<'a> {
    fn get(&self, dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
        let object = dictionary.get(key).ok()?;
        self.document.dereference(object).ok().map(|(_, o)| o)
    }

    fn dictionary(&self, object: &'a Object) -> Option<&'a Dictionary> {
        self.document.dereference(object).ok()?.1.as_dict().ok()
    }

    fn font(&self, dictionary: &'a Dictionary) -> Font<'a> {
        let two_bytes = self
            .get(dictionary, b"Subtype")
            .and_then(|o| o.as_name().ok())
            == Some(b"Type0");
        let mut widths = HashMap::new();
        let mut other_width = if two_bytes { 1000.0 } else { 600.0 };
        if two_bytes {
            let descendant = self
                .get(dictionary, b"DescendantFonts")
                .and_then(|o| o.as_array().ok())
                .and_then(|a| a.first())
                .and_then(|o| self.dictionary(o));
            if let Some(descendant) = descendant {
                other_width = self.get(descendant, b"DW").map_or(1000.0, number);
                self.composite_widths(descendant, &mut widths);
            }
        } else if let Some(list) = self
            .get(dictionary, b"Widths")
            .and_then(|o| o.as_array().ok())
        {
            let first = self.get(dictionary, b"FirstChar").map_or(0.0, number) as u32;
            for (code, width) in (first..).zip(list.iter().take(256)) {
                widths.insert(code, number(width));
            }
        }
        Font {
            encoding: dictionary
                .get_font_encoding_with_limit(self.document, MAX_STREAM)
                .ok(),
            two_bytes,
            widths,
            other_width,
        }
    }

    /// `/W`: either `first [w w …]` or `first last w`.
    fn composite_widths(&self, font: &'a Dictionary, widths: &mut HashMap<u32, f64>) {
        let Some(list) = self.get(font, b"W").and_then(|o| o.as_array().ok()) else {
            return;
        };
        let mut rest = list.as_slice();
        while let [first, second, tail @ ..] = rest {
            let first = number(first) as u32;
            if let Ok(each) = second.as_array() {
                for (code, width) in (first..).zip(each.iter().take(65_536)) {
                    widths.insert(code, number(width));
                }
                rest = tail;
            } else if let [width, tail @ ..] = tail {
                let last = (number(second) as u32).min(first.saturating_add(65_535));
                for code in first..=last {
                    widths.insert(code, number(width));
                }
                rest = tail;
            } else {
                break;
            }
        }
    }

    /// The entry `name` of the kind `kind` in the nearest resources that have it.
    fn resource(
        &self,
        resources: &[&'a Dictionary],
        kind: &[u8],
        name: &[u8],
    ) -> Option<&'a Object> {
        resources.iter().find_map(|r| {
            let of_kind = self.dictionary(r.get(kind).ok()?)?;
            self.get(of_kind, name)
        })
    }

    /// Shows one string, moving the text matrix past it.
    fn show(
        &mut self,
        font: &Font,
        state: &State,
        text: &mut Matrix,
        bytes: &[u8],
    ) -> Result<(), ReadError> {
        let step = if font.two_bytes { 2 } else { 1 };
        for code_bytes in bytes.chunks(step) {
            let code = code_bytes.iter().fold(0, |c, b| (c << 8) | u32::from(*b));
            let width = font.widths.get(&code).copied().unwrap_or(font.other_width) / 1000.0;
            let letters = font
                .encoding
                .as_ref()
                .and_then(|e| e.bytes_to_string(code_bytes).ok())
                .unwrap_or_default();
            self.length += letters.len();
            if self.length > MAX_CHARS {
                return Err(ReadError::TooBig);
            }
            let placed = Matrix::moved(0.0, state.rise).then(*text).then(state.ctm);
            let size = state.size * placed.scale();
            let [.., x, y] = placed.0;
            let end = x + width * state.stretch * size;
            if !letters.trim().is_empty()
                && size.is_finite()
                && x.is_finite()
                && y.is_finite()
                && end.is_finite()
            {
                self.chars.push(Char {
                    page: self.page,
                    x,
                    y,
                    end,
                    size: size.abs(),
                    text: letters,
                });
            }
            // Word spacing applies to the single-byte space only.
            let space = if step == 1 && code == 32 {
                state.word_space
            } else {
                0.0
            };
            let advance = (width * state.size + state.char_space + space) * state.stretch;
            *text = Matrix::moved(advance, 0.0).then(*text);
        }
        Ok(())
    }

    fn follow(
        &mut self,
        operations: &[Operation],
        resources: &[&'a Dictionary],
        start: State,
        depth: usize,
    ) -> Result<(), ReadError> {
        let mut state = start;
        let mut saved: Vec<State> = Vec::new();
        let (mut text, mut line) = (Matrix::IDENTITY, Matrix::IDENTITY);
        let mut fonts: BTreeMap<Vec<u8>, Font<'a>> = BTreeMap::new();
        for operation in operations {
            self.operations += 1;
            if self.operations > MAX_OPERATIONS {
                return Err(ReadError::TooBig);
            }
            let operands = &operation.operands;
            let first = operands.first().map_or(0.0, number);
            let second = operands.get(1).map_or(0.0, number);
            let mut shown: Vec<&Object> = Vec::new();
            // Moving to a new line, which some showing instructions do first.
            let mut down: Option<(f64, f64)> = None;
            match operation.operator.as_str() {
                "q" if saved.len() < 64 => saved.push(state.clone()),
                "Q" => state = saved.pop().unwrap_or(state),
                "cm" => {
                    if let Some(m) = matrix(operands) {
                        state.ctm = m.then(state.ctm);
                    }
                }
                "BT" => (text, line) = (Matrix::IDENTITY, Matrix::IDENTITY),
                "Tc" => state.char_space = first,
                "Tw" => state.word_space = first,
                "Tz" => state.stretch = first / 100.0,
                "TL" => state.leading = first,
                "Ts" => state.rise = first,
                "Tf" => {
                    if let Some(name) = operands.first().and_then(|o| o.as_name().ok()) {
                        state.font = name.to_vec();
                        state.size = second;
                    }
                }
                "Tm" => {
                    if let Some(m) = matrix(operands) {
                        (text, line) = (m, m);
                    }
                }
                "Td" => down = Some((first, second)),
                "TD" => {
                    state.leading = -second;
                    down = Some((first, second));
                }
                "T*" => down = Some((0.0, -state.leading)),
                "Tj" => shown.extend(operands.first()),
                "'" => {
                    down = Some((0.0, -state.leading));
                    shown.extend(operands.first());
                }
                "\"" => {
                    (state.word_space, state.char_space) = (first, second);
                    down = Some((0.0, -state.leading));
                    shown.extend(operands.get(2));
                }
                "TJ" => {
                    if let Some(parts) = operands.first().and_then(|o| o.as_array().ok()) {
                        shown.extend(parts);
                    }
                }
                "Do" if depth < MAX_DEPTH => {
                    if let Some(name) = operands.first().and_then(|o| o.as_name().ok()) {
                        self.drawing(name, resources, &state, depth)?;
                    }
                }
                _ => {}
            }
            if let Some((x, y)) = down {
                line = Matrix::moved(x, y).then(line);
                text = line;
            }
            if shown.is_empty() {
                continue;
            }
            if !fonts.contains_key(&state.font) {
                let Some(found) = self
                    .resource(resources, b"Font", &state.font)
                    .and_then(|o| o.as_dict().ok())
                else {
                    continue;
                };
                fonts.insert(state.font.clone(), self.font(found));
            }
            let font = &fonts[&state.font];
            for part in shown {
                match part.as_str() {
                    Ok(bytes) => self.show(font, &state, &mut text, bytes)?,
                    // A number between strings moves back by that much.
                    Err(_) => {
                        let back = -number(part) / 1000.0 * state.size * state.stretch;
                        text = Matrix::moved(back, 0.0).then(text);
                    }
                }
            }
        }
        Ok(())
    }

    /// A form drawn on the page, which may hold text of its own.
    fn drawing(
        &mut self,
        name: &[u8],
        resources: &[&'a Dictionary],
        state: &State,
        depth: usize,
    ) -> Result<(), ReadError> {
        let Some(stream) = self
            .resource(resources, b"XObject", name)
            .and_then(|o| o.as_stream().ok())
        else {
            return Ok(());
        };
        if self
            .get(&stream.dict, b"Subtype")
            .and_then(|o| o.as_name().ok())
            != Some(b"Form")
        {
            return Ok(());
        }
        self.operations += DRAWING;
        if self.operations > MAX_OPERATIONS {
            return Err(ReadError::TooBig);
        }
        let bytes = if stream.dict.has(b"Filter") {
            stream
                .decompressed_content_with_limit(MAX_STREAM)
                .map_err(|_| ReadError::Damaged)?
        } else {
            stream.content.clone()
        };
        let content = Content::decode(&bytes).map_err(|_| ReadError::Damaged)?;
        let mut inside = state.clone();
        if let Some(m) = self
            .get(&stream.dict, b"Matrix")
            .and_then(|o| o.as_array().ok())
            .and_then(|a| matrix(a))
        {
            inside.ctm = m.then(inside.ctm);
        }
        let own = self
            .get(&stream.dict, b"Resources")
            .and_then(|o| o.as_dict().ok());
        let resources: Vec<&Dictionary> =
            own.into_iter().chain(resources.iter().copied()).collect();
        self.follow(&content.operations, &resources, inside, depth + 1)
    }
}

/// Every visible character of the pages, with its place.
pub(super) fn read(
    document: &Document,
    pages: &BTreeMap<u32, ObjectId>,
) -> Result<Vec<Char>, ReadError> {
    let mut reader = Reader {
        document,
        page: 0,
        chars: Vec::new(),
        length: 0,
        operations: 0,
    };
    for (&page, &id) in pages {
        reader.page = page;
        let content = document
            .get_page_content_with_limit(id, MAX_STREAM)
            .map_err(|_| ReadError::Damaged)?;
        let content = Content::decode(&content).map_err(|_| ReadError::Damaged)?;
        let (own, inherited) = document
            .get_page_resources(id)
            .map_err(|_| ReadError::Damaged)?;
        let resources: Vec<&Dictionary> = own
            .into_iter()
            .chain(
                inherited
                    .iter()
                    .filter_map(|id| document.get_dictionary(*id).ok()),
            )
            .collect();
        let start = State {
            ctm: Matrix::IDENTITY,
            font: Vec::new(),
            size: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            stretch: 1.0,
            leading: 0.0,
            rise: 0.0,
        };
        reader.follow(&content.operations, &resources, start, 0)?;
    }
    Ok(reader.chars)
}
