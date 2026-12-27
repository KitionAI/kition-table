//! Parsing import sources (CSV, TSV, and the workbooks XLSX, XLSM, XLS, ODS) into rows and inferring a schema. Pure: bytes in, rows
//! and a preview out.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor};
use std::sync::OnceLock;

use calamine::{Data, Ods, Reader, Sheet, SheetVisible, Xls, Xlsx, XlsxError};
use kition_table_file::{checkbox_word, date_wall};
use kition_time::Zone;
use quick_xml::events::{BytesStart, Event};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

pub const SAMPLE_LIMIT: usize = 20;

/// The most cells of a workbook sheet an import lays out, counted from A1 to the last row and the
/// last column that hold something: one stray cell far away makes a small file a huge sheet.
pub const MAX_SHEET_CELLS: u64 = 5_000_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSource {
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub workspace_path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub upload_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportWarning {
    pub code: String,
    pub message: String,
    pub severity: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub row: i64,
    #[serde(skip_serializing_if = "is_zero")]
    pub column: i64,
}

pub(crate) fn is_zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportField {
    pub index: usize,
    pub title: String,
    #[serde(rename = "kind")]
    pub field_type: String,
    pub nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Map<String, Value>>,
    pub sample_values: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSheet {
    pub name: String,
    pub index: usize,
    pub hidden: bool,
    pub row_count: usize,
    pub field_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub import_token: String,
    /// Unix milliseconds; `0` (left out) when the preview does not expire, as in the kit, which
    /// keeps no previews (the run carries the file again).
    #[serde(skip_serializing_if = "is_zero")]
    pub expires_at: i64,
    pub source: ImportSource,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filename: String,
    pub format: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub encoding: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub delimiter: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub selected_sheet: String,
    pub row_count: usize,
    pub field_count: usize,
    pub fields: Vec<ImportField>,
    pub sample_rows: Vec<Vec<Value>>,
    pub warnings: Vec<ImportWarning>,
    pub sheets: Vec<ImportSheet>,
    /// The sheets that cannot be imported, whichever is selected.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread_sheets: Vec<UnreadSheet>,
}

/// A sheet of a workbook that is not read, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnreadSheet {
    pub name: String,
    pub message: String,
}

fn date_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^(\d{4})[-/](\d{1,2})[-/](\d{1,2})$").unwrap_or_else(|err| panic!("{err}")))
}

fn datetime_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^(\d{4})[-/](\d{1,2})[-/](\d{1,2})[T\s](\d{1,2}):(\d{2})(:\d{2}(?:\.\d+)?)?(?:(Z)|([+-]\d{2}):?(\d{2}))?$")
            .unwrap_or_else(|err| panic!("{err}"))
    })
}

/// Parses a source file by extension into a preview (without token).
pub fn parse(filename: &str, source: ImportSource, selected_sheet: &str, raw: &[u8]) -> Result<ImportPreview, String> {
    let extension = std::path::Path::new(filename).extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    match extension.as_str() {
        ".csv" | ".tsv" => {
            let (rows, delimiter) = parse_delimited(raw, &extension)?;
            let (_, encoding) = decode(raw)?;
            let mut preview = build_preview(source, filename, &extension[1..], encoding, &delimiter, "", rows, Vec::new());
            preview.warnings.extend(decoded_warning(encoding));
            Ok(preview)
        }
        ".xlsx" | ".xlsm" | ".xls" | ".ods" => {
            let format = &extension[1..];
            let workbook = parse_workbook(raw, format, selected_sheet)?;
            if let Some(refused) = &workbook.refused
                && workbook.sheets.len() < 2
            {
                return Err(refused.clone());
            }
            let mut preview = build_preview(source, filename, format, "", "", &workbook.selected, workbook.rows, workbook.sheets);
            preview.unread_sheets = workbook.unread;
            // The other sheets can still be chosen: the preview lists them and says why this one is not read.
            let unread = |code: &str, message| vec![ImportWarning { code: code.into(), message, severity: "error".into(), row: 0, column: 0 }];
            if let Some(refused) = workbook.refused {
                preview.warnings = unread(SHEET_TOO_LARGE, refused);
            } else if preview.fields.is_empty() && preview.sheets.iter().any(|sheet| sheet.field_count > 0) {
                let other = workbook.another.map(|name| format!(" Import another sheet of the workbook, such as \"{name}\"."));
                let message = format!("The sheet \"{}\" is empty.{}", workbook.selected, other.unwrap_or_default());
                preview.warnings = unread(SHEET_EMPTY, message);
            }
            Ok(preview)
        }
        _ => Err("Only CSV, TSV, XLSX, XLSM, XLS, and ODS files can be imported".to_owned()),
    }
}

/// The code of the warning a preview has in place of the rows of a sheet too large to read.
pub(crate) const SHEET_TOO_LARGE: &str = "sheet_too_large";

/// The code of the warning a preview of an empty sheet has, when another sheet of the workbook holds
/// something.
pub(crate) const SHEET_EMPTY: &str = "sheet_empty";

/// The normalized data rows (header first) for the preview's source.
pub fn data_rows(raw: &[u8], filename: &str, selected_sheet: &str) -> Vec<Vec<String>> {
    let lower = filename.to_lowercase();
    if let Some(format) = WORKBOOK_FORMATS.iter().find(|format| lower.ends_with(&format!(".{format}"))) {
        return parse_workbook(raw, format, selected_sheet).map(|workbook| normalize_rows(&workbook.rows)).unwrap_or_default();
    }
    let extension = if lower.ends_with(".tsv") { ".tsv" } else { ".csv" };
    parse_delimited(raw, extension).map(|(rows, _)| normalize_rows(&rows)).unwrap_or_default()
}

pub fn parse_delimited(raw: &[u8], extension: &str) -> Result<(Vec<Vec<String>>, String), String> {
    let (content, _) = decode(raw)?;
    let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
    let delimiters: [u8; 3] = if extension == ".tsv" { *b"\t,;" } else { *b",\t;" };
    // A delimiter must beat -1, the score of a source without data rows.
    let (mut best_score, mut rows, mut delimiter) = (-1.0, Vec::new(), b',');
    for candidate in delimiters {
        let parsed = parse_tolerant(content, candidate);
        let score = score_rows(&parsed);
        if score > best_score {
            best_score = score;
            rows = parsed;
            delimiter = candidate;
        }
    }
    if rows.is_empty() {
        return Err("invalid delimited file".to_owned());
    }
    check_filling(&rows)?;
    for row in &mut rows {
        for value in row.iter_mut() {
            *value = value.trim().to_owned();
        }
    }
    Ok((rows, char::from(delimiter).to_string()))
}

/// Every row is filled up to the widest one: refuses a file where one far cell makes that more than
/// [`MAX_SHEET_CELLS`] empty ones.
fn check_filling(rows: &[Vec<String>]) -> Result<(), String> {
    let (columns, count) = (widest(rows), rows.iter().filter(|row| !row_blank(row)).count());
    let held: usize = rows.iter().map(|row| row.len().min(columns)).sum();
    if (columns as u64).saturating_mul(count as u64).saturating_sub(held as u64) <= MAX_SHEET_CELLS {
        return Ok(());
    }
    Err(format!(
        "The file is too large to import: one of its {count} rows reaches column {columns}, and at most {MAX_SHEET_CELLS} empty cells are filled in. \
         Delete the cells far from the data and import the file again."
    ))
}

/// A delimited file's text and the encoding it is in: UTF-8; UTF-16 when it starts with its mark;
/// else the encoding Excel saves a CSV in on the computer it runs on, GB18030 (GBK, on a Chinese
/// Windows) or Windows-1252 (on a western one). Refuses bytes that are none of them, and a file
/// that says it is UTF-8 by its mark and is not: it is damaged, not in another encoding.
fn decode(raw: &[u8]) -> Result<(Cow<'_, str>, &'static str), String> {
    if let Ok(text) = std::str::from_utf8(raw) {
        return Ok((Cow::Borrowed(text), "utf-8"));
    }
    let read = |encoding: &'static encoding_rs::Encoding| {
        let (text, malformed) = encoding.decode_with_bom_removal(raw);
        // Windows-1252 has no character for five bytes, which decode as control characters: other
        // text, Japanese for one, is full of them.
        (!malformed && !text.contains(|c| ('\u{80}'..='\u{9f}').contains(&c))).then_some(text)
    };
    let (encoding, name) = match encoding_rs::Encoding::for_bom(raw) {
        Some((encoding, _)) if encoding == encoding_rs::UTF_16BE => (encoding, "utf-16be"),
        Some((encoding, _)) if encoding == encoding_rs::UTF_16LE => (encoding, "utf-16le"),
        Some(_) => return Err(NOT_UTF8.to_owned()),
        _ if reads_as_chinese(raw) && read(encoding_rs::GB18030).is_some() => (encoding_rs::GB18030, "gb18030"),
        _ => (encoding_rs::WINDOWS_1252, "windows-1252"),
    };
    read(encoding).map(|text| (text, name)).ok_or_else(|| NOT_UTF8.to_owned())
}

const NOT_UTF8: &str = "CSV and TSV imports must use UTF-8 encoding";

/// Whether the bytes past ASCII are Chinese text in GBK rather than accented letters. Most Chinese
/// text is the common characters and the punctuation of GB 2312, two bytes past ASCII each, while
/// an accented letter stands alone between ASCII letters, or beside one other (`çã`, `ÇÃ`, `Öß`):
/// such a pair inside a word says nothing, unless it is a capital with a small letter or a sign
/// after it, which no word has (`Äã`, the bytes of 你). A pair with an ASCII letter for its second
/// byte speaks against.
fn reads_as_chinese(raw: &[u8]) -> bool {
    let letter = |at: Option<usize>| at.and_then(|at| raw.get(at)).is_some_and(u8::is_ascii_alphabetic);
    let (mut common, mut other) = (0_usize, 0_usize);
    let mut at = 0;
    while let Some(&lead) = raw.get(at) {
        if lead <= 0x80 {
            at += 1;
            continue;
        }
        let trail = raw.get(at + 1).copied().unwrap_or_default();
        let in_word = letter(at.checked_sub(1)) && letter(Some(at + 2));
        let no_word = matches!(lead, 0xc0..=0xd7) && !matches!(trail, 0xc0..=0xdf);
        if matches!(lead, 0xa1..=0xa3 | 0xb0..=0xd7) && trail >= 0xa1 && (!in_word || no_word) {
            common += 1;
        } else {
            other += 1;
        }
        at += 2;
    }
    common > other
}

/// Says that a file was not UTF-8 and what it was read as, since bytes alone do not tell for sure.
pub(crate) fn decoded_warning(encoding: &str) -> Option<ImportWarning> {
    let name = match encoding {
        "gb18030" => "GB18030 (Chinese)",
        "windows-1252" => "Windows-1252 (Western European)",
        _ => return None,
    };
    Some(ImportWarning {
        code: "decoded_text".into(),
        message: format!("The file is not UTF-8. It was read as {name}: if its text looks wrong, save it as CSV UTF-8 and import it again."),
        severity: "warning".into(),
        row: 0,
        column: 0,
    })
}

/// RFC 4180-ish parsing that never fails: quotes open only at the start of
/// a field, `""` escapes a quote, CR, LF, and CRLF end a row.
fn parse_tolerant(content: &str, delimiter: u8) -> Vec<Vec<String>> {
    let bytes = content.as_bytes();
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut value: Vec<u8> = Vec::new();
    let mut quoted = false;
    let mut index = 0;
    let finish_value = |row: &mut Vec<String>, value: &mut Vec<u8>| {
        row.push(String::from_utf8_lossy(value).into_owned());
        value.clear();
    };
    while index < bytes.len() {
        let ch = bytes[index];
        if quoted {
            if ch == b'"' {
                if bytes.get(index + 1) == Some(&b'"') {
                    value.push(b'"');
                    index += 1;
                } else {
                    quoted = false;
                }
            } else {
                value.push(ch);
            }
        } else if ch == b'"' && String::from_utf8_lossy(&value).trim().is_empty() {
            quoted = true;
        } else if ch == delimiter {
            finish_value(&mut row, &mut value);
        } else if ch == b'\n' || ch == b'\r' {
            if ch == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
                index += 1;
            }
            finish_value(&mut row, &mut value);
            rows.push(std::mem::take(&mut row));
        } else {
            value.push(ch);
        }
        index += 1;
    }
    if !value.is_empty() || !row.is_empty() {
        finish_value(&mut row, &mut value);
        rows.push(row);
    }
    rows
}

fn row_blank(row: &[String]) -> bool {
    row.iter().all(|value| value.trim().is_empty())
}

/// Favors delimiters that give many rows the same (wide) width.
fn score_rows(rows: &[Vec<String>]) -> f64 {
    let mut counts: HashMap<usize, usize> = HashMap::new();
    let mut total = 0;
    for row in rows {
        if total >= 100 || row_blank(row) {
            continue;
        }
        *counts.entry(row.len()).or_default() += 1;
        total += 1;
    }
    if total == 0 {
        return -1.0;
    }
    let (mut mode_width, mut mode_count) = (0, 0);
    for (width, count) in counts {
        if count > mode_count || (count == mode_count && width > mode_width) {
            mode_width = width;
            mode_count = count;
        }
    }
    if mode_width <= 1 {
        // A heading and at least one row that this delimiter splits nowhere are a table of one
        // column, below every reading with more of them. A heading alone is no table, and a row of
        // nothing but delimiters, which another one leaves whole, is no row.
        let written = |c: char| !c.is_whitespace() && !matches!(c, ',' | ';' | '\t');
        let filled = rows.iter().filter(|row| row.iter().any(|value| value.contains(written))).count();
        let one_column = filled > 1 && rows.iter().all(|row| row.len() <= 1 || row_blank(row));
        return if one_column { 0.0 } else { mode_count as f64 - 1000.0 };
    }
    mode_count as f64 / total as f64 * 1000.0 + mode_width.min(100) as f64
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(text) | Data::DateTimeIso(text) | Data::DurationIso(text) => text.clone(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => crate::format_float(*value),
        Data::Bool(true) => "TRUE".to_owned(),
        Data::Bool(false) => "FALSE".to_owned(),
        Data::Error(error) => format!("{error}"),
        Data::DateTime(value) => match value.as_datetime() {
            Some(datetime) if datetime.time() == chrono::NaiveTime::MIN => datetime.format("%Y-%m-%d").to_string(),
            Some(datetime) => datetime.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => value.as_f64().to_string(),
        },
    }
}

/// What an import reads of a workbook.
pub struct ParsedWorkbook {
    /// The selected sheet's rows; none when it is refused.
    pub rows: Vec<Vec<String>>,
    /// The selected sheet's name.
    pub selected: String,
    /// Every sheet's summary.
    pub sheets: Vec<ImportSheet>,
    /// Why the selected sheet is not read: it is too large.
    pub refused: Option<String>,
    /// Every sheet that is too large to read.
    pub unread: Vec<UnreadSheet>,
    /// The first other sheet a person can choose and import: one that is shown, holds something and fits.
    pub another: Option<String>,
}

/// The workbook formats the import reads, by extension: Excel's (`xlsx`, `xlsm` with macros,
/// which are not run, and the legacy binary `xls`) and OpenDocument's `ods`.
pub const WORKBOOK_FORMATS: &[&str] = &["xlsx", "xlsm", "xls", "ods"];

/// How far a sheet's cells that hold something (spaces alone are nothing) reach, from A1.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    rows: u64,
    columns: u64,
}

impl Reach {
    /// Takes in a cell that holds something, by its zero-based row and column.
    fn cover(&mut self, row: u64, column: u64) {
        self.rows = self.rows.max(row.saturating_add(1));
        self.columns = self.columns.max(column.saturating_add(1));
    }

    fn fits(self) -> bool {
        self.rows.saturating_mul(self.columns) <= MAX_SHEET_CELLS
    }

    /// Refuses more than [`MAX_SHEET_CELLS`].
    fn check(self, sheet: &str) -> Result<(), String> {
        if self.fits() {
            return Ok(());
        }
        Err(format!(
            "The sheet \"{sheet}\" is too large to import: its cells reach row {} and column {}, and at most {MAX_SHEET_CELLS} cells are read. \
             Delete the cells far from the data and import the file again.",
            self.rows, self.columns
        ))
    }
}

/// A sheet's rows from A1, each up to its last cell that holds something (none at all when only
/// its size was asked for, or when it is too large), and how far its cells reach.
type SheetRows = (Vec<Vec<String>>, Reach);

/// Rows of the selected (or first visible) sheet, laid out from cell A1, of a workbook in `format`
/// (one of [`WORKBOOK_FORMATS`]). A sheet of more than [`MAX_SHEET_CELLS`] is not laid out: it is
/// `refused` when it is the selected one, and the others are read without it.
pub fn parse_workbook(raw: &[u8], format: &str, selected: &str) -> Result<ParsedWorkbook, String> {
    let cursor = Cursor::new(raw);
    let invalid = || format!("invalid {} workbook", format.to_uppercase());
    match format {
        "xls" => {
            let mut workbook: Xls<_> = calamine::open_workbook_from_rs(cursor).map_err(|_| invalid())?;
            let sheets = workbook.sheets_metadata().to_vec();
            read_workbook(&sheets, selected, |name, wanted| laid_out_rows(&mut workbook, name, wanted))
        }
        "ods" => {
            // Its reader lays every sheet out as it opens the file: it is given the file without the
            // rows of the sheets too large for that.
            let large = large_ods_sheets(raw);
            let emptied = if large.is_empty() { None } else { Some(with_sheets_emptied(raw, &large).ok_or_else(invalid)?) };
            let cursor = Cursor::new(emptied.as_deref().unwrap_or(raw));
            let mut workbook: Ods<_> = calamine::open_workbook_from_rs(cursor).map_err(|_| invalid())?;
            let sheets = workbook.sheets_metadata().to_vec();
            read_workbook(&sheets, selected, |name, wanted| match large.get(name) {
                Some(reach) => Ok((Vec::new(), *reach)),
                None => laid_out_rows(&mut workbook, name, wanted),
            })
        }
        _ => {
            let mut workbook: Xlsx<_> = calamine::open_workbook_from_rs(cursor).map_err(|_| invalid())?;
            let sheets = workbook.sheets_metadata().to_vec();
            read_workbook(&sheets, selected, |name, wanted| xlsx_rows(&mut workbook, name, wanted))
        }
    }
}

const UNREADABLE_SHEET: &str = "failed to read workbook sheet";

/// The selected sheet's rows and every sheet's summary; `read` answers a sheet, with its rows when
/// they are wanted.
fn read_workbook(
    metadata: &[Sheet],
    selected: &str,
    mut read: impl FnMut(&str, bool) -> Result<SheetRows, String>,
) -> Result<ParsedWorkbook, String> {
    let visible = |sheet: &Sheet| matches!(sheet.visible, SheetVisible::Visible);
    let first = metadata.iter().find(|sheet| visible(sheet)).or(metadata.first()).ok_or("workbook does not contain any sheets")?;
    let selected = if selected.is_empty() { first.name.as_str() } else { selected };
    if !metadata.iter().any(|sheet| sheet.name == selected) {
        return Err("selected workbook sheet does not exist".to_owned());
    }
    let mut sheets = Vec::with_capacity(metadata.len());
    let (mut rows, mut unread, mut refused, mut another) = (Vec::new(), Vec::new(), None, None);
    for (index, sheet) in metadata.iter().enumerate() {
        let wanted = sheet.name == selected;
        let (sheet_rows, reach) = read(&sheet.name, wanted)?;
        let too_large = reach.check(&sheet.name).err();
        unread.extend(too_large.clone().map(|message| UnreadSheet { name: sheet.name.clone(), message }));
        if wanted {
            refused = too_large;
        } else if another.is_none() && visible(sheet) && reach.columns > 0 && reach.fits() {
            another = Some(sheet.name.clone());
        }
        let count = |cells: u64| usize::try_from(cells).unwrap_or(usize::MAX);
        sheets.push(ImportSheet {
            name: sheet.name.clone(),
            index,
            hidden: !visible(sheet),
            row_count: count(reach.rows).saturating_sub(1),
            field_count: count(reach.columns),
        });
        if wanted {
            rows = sheet_rows;
        }
    }
    Ok(ParsedWorkbook { rows, selected: selected.to_owned(), sheets, refused, unread, another })
}

/// Puts a cell into rows laid out from A1.
fn put_cell(rows: &mut Vec<Vec<String>>, row: usize, column: usize, text: String) {
    if rows.len() <= row {
        rows.resize_with(row + 1, Vec::new);
    }
    if let Some(cells) = rows.get_mut(row) {
        if cells.len() <= column {
            cells.resize_with(column + 1, String::new);
        }
        if let Some(cell) = cells.get_mut(column) {
            *cell = text;
        }
    }
}

/// A sheet of an Excel workbook (`xlsx`, `xlsm`), read cell by cell as the file lists them, so a
/// sheet that is only counted, or is refused, is never laid out.
fn xlsx_rows(workbook: &mut Xlsx<Cursor<&[u8]>>, name: &str, wanted: bool) -> Result<SheetRows, String> {
    let mut cells = match workbook.worksheet_cells_reader(name) {
        Ok(cells) => cells,
        // A chart's sheet has no cells.
        Err(XlsxError::NotAWorksheet(_)) => return Ok(SheetRows::default()),
        Err(_) => return Err(UNREADABLE_SHEET.to_owned()),
    };
    let (mut rows, mut reach) = SheetRows::default();
    while let Some(cell) = cells.next_cell().map_err(|_| UNREADABLE_SHEET.to_owned())? {
        let text = cell_text(&Data::from(cell.get_value().clone()));
        if text.trim().is_empty() {
            continue;
        }
        let (row, column) = cell.get_position();
        reach.cover(row.into(), column.into());
        if !reach.fits() {
            rows = Vec::new();
        } else if wanted {
            put_cell(&mut rows, row as usize, column as usize, text);
        }
    }
    Ok((rows, reach))
}

/// A sheet of a workbook whose reader laid every sheet out when it opened it: `ods`, but for its
/// [`large_ods_sheets`], and `xls`, whose format ends at row 65,536 and column 256.
fn laid_out_rows<'a, R: Reader<Cursor<&'a [u8]>>>(workbook: &mut R, name: &str, wanted: bool) -> Result<SheetRows, String> {
    let range = workbook.worksheet_range(name).map_err(|_| UNREADABLE_SHEET.to_owned())?;
    let Some((first_row, first_column)) = range.start() else { return Ok(SheetRows::default()) };
    let (mut rows, mut reach) = SheetRows::default();
    for (row, column, cell) in range.used_cells() {
        let text = cell_text(cell);
        if text.trim().is_empty() {
            continue;
        }
        let (row, column) = (first_row as usize + row, first_column as usize + column);
        reach.cover(row as u64, column as u64);
        if !reach.fits() {
            rows = Vec::new();
        } else if wanted {
            put_cell(&mut rows, row, column, text);
        }
    }
    Ok((rows, reach))
}

/// The part of an OpenDocument file that holds the document.
const ODS_CONTENT: &str = "content.xml";

/// The sheets of an OpenDocument workbook of more than [`MAX_SHEET_CELLS`], by name, and how far
/// the cells of each reach, known before its reader lays the sheets out: a cell or a row stands for
/// as many as its `number-…-repeated` says. A file that cannot be read is left to the reader to
/// refuse.
fn large_ods_sheets(raw: &[u8]) -> HashMap<String, Reach> {
    let mut large = HashMap::new();
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(raw)) else { return large };
    let Ok(content) = archive.by_name(ODS_CONTENT) else { return large };
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(content));
    let config = reader.config_mut();
    config.expand_empty_elements = true;
    config.check_end_names = false;
    let (mut sheet, mut reach) = (String::new(), Reach::default());
    // The row being read: where it is, how many rows it stands for, its next column, whether a cell holds something.
    let (mut row, mut repeated, mut column, mut used) = (0_u64, 1_u64, 0_u64, false);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let Ok(event) = reader.read_event_into(&mut buffer) else { return large };
        match event {
            Event::Start(element) => {
                let decoder = reader.decoder();
                let attribute = |name: &str| ods_attribute(&element, name, decoder);
                let repeats = |name: &str| attribute(name).and_then(|count| count.parse::<u64>().ok()).unwrap_or(1);
                match element.name().as_ref() {
                    b"table:table" => {
                        (sheet, reach) = (attribute("table:name").unwrap_or_default(), Reach::default());
                        row = 0;
                    }
                    b"table:table-row" => (repeated, column, used) = (repeats("table:number-rows-repeated"), 0, false),
                    b"table:table-cell" | b"table:covered-table-cell" => {
                        let after = column.saturating_add(repeats("table:number-columns-repeated"));
                        if attribute("office:value-type").is_some() || attribute("table:formula").is_some() {
                            reach.cover(row, after.saturating_sub(1));
                            used = true;
                        }
                        column = after;
                    }
                    _ => {}
                }
            }
            Event::End(element) if element.name().as_ref() == b"table:table-row" => {
                row = row.saturating_add(repeated);
                if used {
                    reach.cover(row.saturating_sub(1), 0);
                    if !reach.fits() {
                        large.insert(sheet.clone(), reach);
                    }
                }
            }
            Event::Eof => return large,
            _ => {}
        }
    }
}

fn ods_attribute(element: &BytesStart<'_>, name: &str, decoder: quick_xml::Decoder) -> Option<String> {
    let value = element.try_get_attribute(name).ok().flatten()?;
    value.decode_and_unescape_value(decoder).ok().map(Cow::into_owned)
}

/// The OpenDocument workbook `raw`, of the parts its reader looks at, with the sheets `emptied`
/// kept and their rows left out; `None` when it cannot be read.
fn with_sheets_emptied(raw: &[u8], emptied: &HashMap<String, Reach>) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(raw)).ok()?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for name in ["mimetype", "META-INF/manifest.xml"] {
        if let Ok(mut part) = archive.by_name(name) {
            out.start_file(name, options).ok()?;
            std::io::copy(&mut part, &mut out).ok()?;
        }
    }
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(archive.by_name(ODS_CONTENT).ok()?));
    reader.config_mut().check_end_names = false;
    out.start_file(ODS_CONTENT, options).ok()?;
    let mut writer = quick_xml::Writer::new(out);
    let mut buffer = Vec::new();
    let mut inside = false;
    loop {
        buffer.clear();
        let event = reader.read_event_into(&mut buffer).ok()?;
        match &event {
            Event::Eof => break,
            Event::End(element) if element.name().as_ref() == b"table:table" => inside = false,
            _ if inside => continue,
            Event::Start(element) if element.name().as_ref() == b"table:table" => {
                inside = ods_attribute(element, "table:name", reader.decoder()).is_some_and(|name| emptied.contains_key(&name));
            }
            _ => {}
        }
        writer.write_event(event).ok()?;
    }
    writer.into_inner().finish().ok().map(Cursor::into_inner)
}

/// How many columns the row that reaches furthest has, up to its last cell that is not blank.
fn widest(rows: &[Vec<String>]) -> usize {
    rows.iter().filter_map(|row| row.iter().rposition(|v| !v.trim().is_empty()).map(|i| i + 1)).max().unwrap_or(0)
}

/// Trims cells, pads rows to the widest non-blank column, drops blank rows.
pub fn normalize_rows(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let columns = widest(rows);
    if columns == 0 {
        return Vec::new();
    }
    rows.iter()
        .map(|row| (0..columns).map(|i| row.get(i).map_or(String::new(), |v| v.trim().to_owned())).collect::<Vec<_>>())
        .filter(|row| !row_blank(row))
        .collect()
}

fn unique_headers(headers: &[String]) -> Vec<String> {
    let mut used = HashSet::new();
    headers
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            let base = match raw.trim() {
                "" => format!("Column {}", index + 1),
                trimmed => trimmed.to_owned(),
            };
            let mut title = base.clone();
            let mut suffix = 2;
            while used.contains(&title.to_lowercase()) {
                title = format!("{base} {suffix}");
                suffix += 1;
            }
            used.insert(title.to_lowercase());
            title
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_preview(
    source: ImportSource,
    filename: &str,
    format: &str,
    encoding: &str,
    delimiter: &str,
    selected_sheet: &str,
    raw_rows: Vec<Vec<String>>,
    sheets: Vec<ImportSheet>,
) -> ImportPreview {
    let mut preview = ImportPreview {
        import_token: String::new(),
        expires_at: 0,
        source,
        filename: filename.to_owned(),
        format: format.to_owned(),
        encoding: encoding.to_owned(),
        delimiter: delimiter.to_owned(),
        selected_sheet: selected_sheet.to_owned(),
        row_count: 0,
        field_count: 0,
        fields: Vec::new(),
        sample_rows: Vec::new(),
        warnings: Vec::new(),
        sheets,
        unread_sheets: Vec::new(),
    };
    let rows = normalize_rows(&raw_rows);
    if rows.is_empty() {
        preview.warnings.push(ImportWarning {
            code: "empty_source".into(),
            message: "The import source is empty".into(),
            severity: "error".into(),
            row: 0,
            column: 0,
        });
        return preview;
    }
    let headers = unique_headers(&rows[0]);
    let data = &rows[1..];
    for (index, title) in headers.iter().enumerate() {
        let values: Vec<&str> = data.iter().map(|row| row.get(index).map_or("", String::as_str)).collect();
        let nullable = values.iter().any(|v| v.is_empty());
        let (field_type, options) = infer_field(&values);
        let sample_values = values.iter().filter(|v| !v.is_empty()).take(SAMPLE_LIMIT).map(|v| coerce_value(v, &field_type)).collect();
        preview.fields.push(ImportField { index, title: title.clone(), field_type, nullable, options, sample_values });
    }
    preview.sample_rows = data
        .iter()
        .take(SAMPLE_LIMIT)
        .map(|row| {
            preview
                .fields
                .iter()
                .enumerate()
                .map(|(i, field)| match row.get(i) {
                    Some(v) if !v.is_empty() => coerce_value(v, &field.field_type),
                    _ => Value::Null,
                })
                .collect()
        })
        .collect();
    preview.row_count = data.len();
    preview.field_count = preview.fields.len();
    preview
}

fn infer_field(values: &[&str]) -> (String, Option<Map<String, Value>>) {
    let populated: Vec<&str> = values.iter().copied().filter(|v| !v.is_empty()).collect();
    if populated.is_empty() {
        return ("text".into(), None);
    }
    let checkbox_tokens: HashSet<String> = populated.iter().map(|v| v.to_lowercase()).collect();
    if checkbox_tokens.iter().all(|t| matches!(t.as_str(), "true" | "false" | "yes" | "no")) && checkbox_tokens.len() <= 2 {
        return ("checkbox".into(), None);
    }
    if populated.iter().all(|v| parse_float(v).is_some()) {
        // Codes that only look like numbers (`00123`, `+8613800138000`, a 19-digit card number)
        // are text: a number field would give them back as other values.
        let kind = if populated.iter().all(|v| number_keeps(v)) { "number" } else { "text" };
        return (kind.into(), None);
    }
    if populated.iter().all(|v| datetime_pattern().is_match(v)) {
        return ("datetime".into(), None);
    }
    if populated.iter().all(|v| date_pattern().is_match(v)) {
        return ("date".into(), None);
    }
    if populated.iter().all(|v| is_web_url(v)) {
        return ("url".into(), None);
    }
    let mut max_length = 0;
    let mut total_length = 0;
    for value in &populated {
        if value.contains('\n') {
            return ("longText".into(), None);
        }
        let length = value.chars().count();
        max_length = max_length.max(length);
        total_length += length;
    }
    if max_length > 120 || total_length / populated.len() > 80 {
        return ("longText".into(), None);
    }
    let unique: HashSet<&str> = populated.iter().copied().collect();
    if populated.len() >= 8 && unique.len() <= 50 && unique.len() as f64 / populated.len() as f64 <= 0.2 && max_length <= 80 {
        let mut seen = HashSet::new();
        let choices: Vec<Value> = populated.iter().filter(|v| seen.insert(**v)).map(|v| Value::String((*v).to_owned())).collect();
        let mut options = Map::new();
        options.insert("choices".into(), Value::Array(choices));
        return ("singleSelect".into(), Some(options));
    }
    ("text".into(), None)
}

/// Decimal or scientific notation, plus `inf`/`nan` spellings.
pub fn parse_float(value: &str) -> Option<f64> {
    value.parse::<f64>().ok()
}

/// Whether a number field gives `text` (which [`parse_float`] reads) back as the value it says: it
/// has no leading `+` or zeros, and no more digits than a number holds. Notation is not a part of
/// the value: a decimal's trailing zeros and an exponent do not make a column text.
pub fn number_keeps(text: &str) -> bool {
    let Some(number) = parse_float(text).filter(|number| number.is_finite()) else { return false };
    let digits = text.strip_prefix('-').unwrap_or(text);
    let leading_zero = digits.strip_prefix('0').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if digits.starts_with('+') || leading_zero {
        return false;
    }
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        return number.abs().to_string() == digits;
    }
    let significant = |text: &str| -> String {
        let mantissa: String = text.split(['e', 'E']).next().unwrap_or_default().chars().filter(char::is_ascii_digit).collect();
        mantissa.trim_matches('0').to_owned()
    };
    let written = significant(digits);
    // 17 significant digits tell every number from every other.
    written.len() <= 17 && significant(&format!("{:.*e}", written.len().saturating_sub(1), number.abs())) == written
}

fn is_web_url(value: &str) -> bool {
    url::Url::parse(value).ok().is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()))
}

/// A date the import recognises, as a cell stores it: `2024/1/3` is `2024-01-03`, `2024/1/3 9:05` is
/// `2024-01-03T09:05:00`, with its offset when the file gives one. `None` for any other text, and
/// for a day or a time there is not (`2024/2/30`): the cell keeps what the file says.
fn stored_date(text: &str) -> Option<String> {
    let parts = datetime_pattern().captures(text).or_else(|| date_pattern().captures(text))?;
    let part = |group: usize| parts.get(group).map(|part| part.as_str());
    let mut date = format!("{}-{:0>2}-{:0>2}", part(1)?, part(2)?, part(3)?);
    if let (Some(hour), Some(minute)) = (part(4), part(5)) {
        date += &format!("T{hour:0>2}:{minute}{}{}", part(6).unwrap_or(":00"), part(7).unwrap_or_default());
        if let (Some(hours), Some(minutes)) = (part(8), part(9)) {
            date += &format!("{hours}:{minutes}");
        }
    }
    date_wall(&Value::String(date.clone()), &Zone::default()).map(|_| date)
}

/// The JSON value for one imported cell of the given field type; `null` for a checkbox's cell that
/// says neither yes nor no.
pub fn coerce_value(value: &str, field_type: &str) -> Value {
    if value.is_empty() {
        return Value::Null;
    }
    match field_type {
        "number" => match parse_float(value) {
            Some(number) => crate::float_value(number),
            None => Value::String(value.to_owned()),
        },
        "checkbox" => checkbox_word(value).map_or(Value::Null, Value::Bool),
        "multiSelect" => {
            Value::Array(value.split(',').map(str::trim).filter(|item| !item.is_empty()).map(|item| Value::String(item.to_owned())).collect())
        }
        "date" | "datetime" => Value::String(stored_date(value).unwrap_or_else(|| value.to_owned())),
        _ => Value::String(value.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn detects_delimiters_and_quotes() {
        let (rows, delimiter) = parse_delimited("\u{feff}a;b;c\n1;\"x;y\";3\r\n4;5;6".as_bytes(), ".csv").unwrap_or_default();
        assert_eq!(delimiter, ";");
        assert_eq!(rows[1], ["1", "x;y", "3"]);
        let (_, delimiter) = parse_delimited(b"a\tb\n1\t2\n", ".csv").unwrap_or_default();
        assert_eq!(delimiter, "\t");
        assert!(parse_delimited(&[0xff, 0xfe], ".csv").is_err());
    }

    #[test]
    fn infers_types() {
        let infer = |values: &[&str]| infer_field(values).0;
        assert_eq!(infer(&["1", "2.5", "-3e2"]), "number");
        assert_eq!(infer(&["yes", "No"]), "checkbox");
        assert_eq!(infer(&["2024-01-02", "2024/1/3"]), "date");
        assert_eq!(infer(&["2024-01-02 10:00", "2024-01-02T10:00:00Z"]), "datetime");
        assert_eq!(infer(&["https://a.com", "http://b.org/x"]), "url");
        assert_eq!(infer(&["", ""]), "text");
        assert_eq!(infer(&["a\nb"]), "longText");
        let statuses = ["Open", "Done", "Open", "Done", "Open", "Done", "Open", "Done", "Open", "Done"];
        let (kind, options) = infer_field(&statuses);
        assert_eq!(kind, "singleSelect");
        assert_eq!(options.map(Value::Object), Some(json!({"choices": ["Open", "Done"]})));
    }

    /// A date is stored as the engine reads it; what is no date, or may be one of two, stays as the
    /// file has it (case regressions/issue-import-dates-as-stored).
    #[test]
    fn a_recognised_date_is_stored_as_a_cell_holds_dates() {
        for (text, stored) in [
            ("2024-01-03", "2024-01-03"),
            ("2024/1/3", "2024-01-03"),
            ("2024-1-3", "2024-01-03"),
            ("2024/12/31", "2024-12-31"),
            ("2024/1/3 9:05", "2024-01-03T09:05:00"),
            ("2024-01-03 10:00:30", "2024-01-03T10:00:30"),
            ("2024-01-03T10:00:30.25Z", "2024-01-03T10:00:30.25Z"),
            ("2024/1/3 10:00+0800", "2024-01-03T10:00:00+08:00"),
            ("2024-01-03T10:00:00-05:30", "2024-01-03T10:00:00-05:30"),
        ] {
            assert_eq!(coerce_value(text, "date"), json!(stored), "{text}");
            assert_eq!(coerce_value(text, "datetime"), json!(stored), "{text}");
            assert_eq!(coerce_value(text, "text"), json!(text), "a text field keeps {text}");
        }
        for text in ["3/4/2024", "2024/2/30", "2024/13/1", "2024/1/3 25:00", "2024-01-03T10:00:00+25:99", "2024/1", "next week"] {
            assert_eq!(coerce_value(text, "date"), json!(text), "{text}");
            assert_eq!(coerce_value(text, "datetime"), json!(text), "{text}");
        }
        assert_eq!(infer_field(&["3/4/2024", "5/6/2024"]).0, "text");
    }

    /// A column a number field would give back otherwise than it was written is text; notation (a
    /// decimal's trailing zeros, an exponent) and empty cells keep it a number.
    #[test]
    fn numbers_that_would_not_come_back_as_written_are_text() {
        let infer = |values: &[&str]| infer_field(values).0;
        for values in [
            &["01000", "00020"][..],
            &["1000", "", "00020"],
            &["00"],
            &["-007", "12"],
            &["00.5"],
            &["+8613800138000", "13900139000"],
            &["6222021234567890123", "6222021234567890131"],
            // A number holds this one, but shows it as 6222021234567890000.
            &["6222021234567890112"],
            &["9007199254740993"],
            &["3.14159265358979323846"],
            &["1.5", "NaN"],
            &["1e400"],
            &["1e-400"],
        ] {
            assert_eq!(infer(values), "text", "{values:?}");
        }
        for values in [
            &["0", "0.5", "-0.5", ""][..],
            &["10", "20", "-30"],
            &["0.0", "1.50", "12.50000000000000000000"],
            &["1.5e-7", "1E5"],
            &["1234567890123456"],
            &["1000000000000000000"],
            &["0.30000000000000004", "0.10000000000000001"],
        ] {
            assert_eq!(infer(values), "number", "{values:?}");
        }
        // Rows of a few codes are codes, not a list of choices.
        assert_eq!(infer(&["01000"; 12]), "text");
    }

    #[test]
    fn builds_preview_with_unique_headers() {
        let rows = vec![
            vec!["Name".into(), "name".into(), String::new()],
            vec!["a".into(), "1".into(), String::new()],
            vec![String::new(), String::new(), String::new()],
            vec!["b".into(), String::new(), String::new()],
        ];
        let preview = build_preview(ImportSource::default(), "x.csv", "csv", "utf-8", ",", "", rows, Vec::new());
        assert_eq!(preview.fields.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["Name", "name 2"]);
        assert_eq!(preview.row_count, 2);
        assert_eq!(preview.fields[1].field_type, "number");
        assert!(preview.fields[1].nullable);
        assert_eq!(preview.sample_rows[0], vec![json!("a"), json!(1)]);
    }

    #[test]
    fn a_checkbox_reads_the_words_files_write_it_with() {
        for (texts, value) in [
            (["TRUE", "yes", "1", " on ", "是", "☑", "x"], json!(true)),
            (["false", "No", "0", "off", "否", "☐", "n"], json!(false)),
            (["maybe", "2", "n/a", "10", "-", "done?", "xx"], Value::Null),
        ] {
            for text in texts {
                assert_eq!(coerce_value(text, "checkbox"), value, "{text}");
            }
        }
    }

    #[test]
    fn rejects_unknown_formats() {
        assert!(parse("a.xls", ImportSource::default(), "", b"").is_err());
        assert!(parse("a.txt", ImportSource::default(), "", b"").is_err());
        assert!(parse("a.xlsx", ImportSource::default(), "", b"not a zip").is_err());
    }
}
