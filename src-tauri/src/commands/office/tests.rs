use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::Compression;

use super::*;
use crate::commands::fs::{read_office, FsError};

/// A zip archive of `(name, text, compressed)`. The checksum is left zero: the reader does not use it.
fn zip(parts: &[(&str, &str, bool)]) -> Vec<u8> {
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for (name, text, compressed) in parts {
        let data = if *compressed {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(text.as_bytes()).unwrap();
            encoder.finish().unwrap()
        } else {
            text.as_bytes().to_vec()
        };
        let method: u16 = if *compressed { 8 } else { 0 };
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&data);

        table.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        table.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
        table.extend_from_slice(&method.to_le_bytes());
        table.extend_from_slice(&[0; 8]);
        table.extend_from_slice(&(data.len() as u32).to_le_bytes());
        table.extend_from_slice(&(text.len() as u32).to_le_bytes());
        table.extend_from_slice(&(name.len() as u16).to_le_bytes());
        table.extend_from_slice(&[0; 12]);
        table.extend_from_slice(&offset.to_le_bytes());
        table.extend_from_slice(name.as_bytes());
    }
    let table_at = out.len() as u32;
    out.extend_from_slice(&table);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(table.len() as u32).to_le_bytes());
    out.extend_from_slice(&table_at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fn sheets(bytes: &[u8]) -> Vec<OfficeSheet> {
    match parse("xlsx", bytes, MAX_PART_BYTES).unwrap() {
        FsOffice::Sheets { sheets } => sheets,
        other => panic!("not sheets: {other:?}"),
    }
}

fn blocks(bytes: &[u8]) -> Vec<OfficeBlock> {
    match parse("docx", bytes, MAX_PART_BYTES).unwrap() {
        FsOffice::Document { blocks, .. } => blocks,
        other => panic!("not a document: {other:?}"),
    }
}

const WORKBOOK: &str = r#"<workbook xmlns:r="x"><sheets><sheet name="Sales &amp; Costs" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
const RELS: &str = r#"<Relationships><Relationship Id="rId1" Type="t" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="t" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;
const STRINGS: &str = r#"<sst><si><t>name</t></si><si><r><t>Ada </t></r><r><t>L</t></r><rPh><t>ignored</t></rPh></si><si><t>a &lt; b</t></si></sst>"#;
// Row 3 is missing from the file; D2 is left out of its row; B1 is a boolean, C1 an inline string.
const SHEET1: &str = r#"<worksheet><sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="b"><v>1</v></c><c r="C1" t="inlineStr"><is><t>inline</t></is></c></row>
<row r="2"><c r="A2" t="s"><v>1</v></c><c r="C2"><f>1+1</f><v>2.5</v></c></row>
<row r="4"><c r="A4" t="s"><v>2</v></c></row>
</sheetData></worksheet>"#;

#[test]
fn a_workbook_reads_as_a_table_per_sheet() {
    let book = zip(&[
        ("xl/workbook.xml", WORKBOOK, true),
        ("xl/_rels/workbook.xml.rels", RELS, false),
        ("xl/sharedStrings.xml", STRINGS, true),
        ("xl/worksheets/sheet1.xml", SHEET1, true),
        ("xl/worksheets/sheet2.xml", "<worksheet><sheetData/></worksheet>", false),
    ]);
    let read = sheets(&book);
    assert_eq!(read.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Sales & Costs", "Empty"]);
    let first = &read[0];
    assert_eq!(first.rows[0], ["name", "TRUE", "inline"]);
    // a run split over two parts is one string, and the phonetic guide is left out; the cached value of a formula is shown
    assert_eq!(first.rows[1], ["Ada L", "", "2.5"]);
    // a row the file leaves out is an empty row, and the rows after it keep their place
    assert!(first.rows[2].is_empty());
    assert_eq!(first.rows[3], ["a < b"]);
    assert_eq!(first.total_rows, 4);
    assert!(read[1].rows.is_empty());
}

#[test]
fn a_sheet_is_cut_at_the_row_limit_and_says_how_many_rows_it_has() {
    let mut body = String::from("<worksheet><sheetData>");
    for n in 1..=1_500 {
        body.push_str(&format!(r#"<row r="{n}"><c r="A{n}"><v>{n}</v></c></row>"#));
    }
    body.push_str("</sheetData></worksheet>");
    let book = zip(&[("xl/workbook.xml", WORKBOOK, false), ("xl/_rels/workbook.xml.rels", RELS, false), ("xl/worksheets/sheet1.xml", &body, true)]);
    let first = &sheets(&book)[0];
    assert_eq!(first.rows.len(), MAX_SHEET_ROWS);
    assert_eq!(first.total_rows, 1_500);
}

#[test]
fn a_document_reads_as_headings_paragraphs_list_items_and_tables() {
    let document = r#"<w:document xmlns:w="x"><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Plan</w:t></w:r></w:p>
<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t xml:space="preserve">one </w:t></w:r><w:r><w:t>&amp; two</w:t></w:r><w:r><w:tab/><w:t>three</w:t></w:r></w:p>
<w:p></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>first item</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<w:p><w:r><w:t>after</w:t></w:r></w:p>
</w:body></w:document>"#;
    let read = blocks(&zip(&[("word/document.xml", document, true)]));
    let json = serde_json::to_value(&read).unwrap();
    assert_eq!(
        json,
        serde_json::json!([
            { "kind": "heading", "level": 2, "text": "Plan" },
            // the tab stop in the paragraph's properties is not a tab in its text; the tab run is
            { "kind": "paragraph", "text": "one & two\tthree" },
            { "kind": "listItem", "text": "first item" },
            { "kind": "table", "rows": [["A", "B1\nB2"]] },
            { "kind": "paragraph", "text": "after" }
        ])
    );
}

#[test]
fn a_file_that_is_not_what_its_name_says_is_refused_with_a_reason() {
    assert!(parse("xlsx", b"just some text, not a zip archive at all", MAX_PART_BYTES).unwrap_err().contains("not a valid Office file"));
    assert!(parse("xlsx", &[], MAX_PART_BYTES).is_err());
    // a Word file named .xlsx, and the other way round
    let word = zip(&[("word/document.xml", "<w:document/>", false)]);
    assert!(parse("xlsx", &word, MAX_PART_BYTES).unwrap_err().contains("not an Excel file"));
    let excel = zip(&[("xl/workbook.xml", WORKBOOK, false)]);
    assert!(parse("docx", &excel, MAX_PART_BYTES).unwrap_err().contains("not a Word file"));
    // an archive cut short does not panic
    let book = zip(&[("xl/workbook.xml", WORKBOOK, false)]);
    for cut in [10, 40, book.len() - 30, book.len() - 1] {
        assert!(parse("xlsx", &book[..cut], MAX_PART_BYTES).is_err(), "cut at {cut}");
    }
}

#[test]
fn a_small_file_that_unpacks_to_a_huge_one_is_refused() {
    let zeros = "0".repeat(2_000_000);
    let bomb = zip(&[("word/document.xml", &zeros, true)]);
    assert!(bomb.len() < 10_000, "it is small on disk: {}", bomb.len());
    assert!(parse("docx", &bomb, 1_000_000).unwrap_err().contains("too large once unpacked"));
}

#[test]
fn only_a_spreadsheet_or_document_inside_the_folder_is_read() {
    let dir = std::env::temp_dir().join(format!("dc-office-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.docx"), zip(&[("word/document.xml", "<w:document><w:p><w:r><w:t>hi</w:t></w:r></w:p></w:document>", true)])).unwrap();
    std::fs::write(dir.join("notes.txt"), "text").unwrap();
    assert!(matches!(read_office(&dir, "a.docx").unwrap(), FsOffice::Document { .. }));
    assert!(matches!(read_office(&dir, "notes.txt"), Err(FsError::NotText(_))));
    assert!(matches!(read_office(&dir, "../a.docx"), Err(FsError::PathRefused(_))));
    let _ = std::fs::remove_dir_all(&dir);
}
