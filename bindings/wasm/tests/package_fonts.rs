//! The page has the kit's fonts as files (Kition platform E9c): a table's bands ask for the files
//! their text needs, leave room for it until they came, and are then those of an engine that had
//! every file. A test binary of its own, in one test: the faces are the process's.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_table_display::{Face, Layer, Op, decode};
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for TableDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).unwrap_or_default().to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    TableDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

fn read(file: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("KITION_RESOURCES_DIR")
        .map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-resources")), PathBuf::from);
    kition_table_fonts::CHECKOUT_FILES.iter().find(|path| path.ends_with(file)).and_then(|path| std::fs::read(dir.join(path)).ok())
}

fn call(doc: &mut TableDocument, method: &str, params: Value) -> Value {
    doc.call(method, &params).unwrap_or_else(|error| panic!("{method}: {error}"))["result"].clone()
}

/// A table whose primary field holds `titles`.
fn document(titles: &[&str]) -> TableDocument {
    let mut doc = TableDocument::create("Fonts.ktable", 0, 0).unwrap();
    let table = call(&mut doc, "file.get", json!({}))["tables"][0].clone();
    let primary = table["fields"].as_array().unwrap().iter().find(|field| field["isPrimary"] == true).unwrap()["name"].as_str().unwrap().to_owned();
    let records: Vec<Value> = titles.iter().map(|title| json!({ primary.clone(): title })).collect();
    call(&mut doc, "edit.transact", json!({ "ops": [{ "op": "records.create", "tableId": table["id"], "at": null, "records": records }] }));
    doc
}

/// The ops of the grid's first bands, in every layer.
fn bands(doc: &mut TableDocument) -> Vec<Op> {
    let table = call(doc, "file.get", json!({}))["tables"][0].clone();
    let (table_id, view) = (&table["id"], &table["views"][0]["id"]);
    let axis = doc.grid_open(&json!({ "tableId": table_id, "viewId": view })).unwrap();
    let axes = doc.grid_axes(&axis, &json!({ "tableId": table_id, "viewId": view, "theme": "light" })).unwrap();
    let epoch = u32::try_from(axes["epoch"].as_u64().unwrap()).unwrap();
    let keys: Vec<u32> =
        [Layer::Body, Layer::Frozen, Layer::Header, Layer::HeaderFrozen, Layer::RowHead].iter().flat_map(|layer| [*layer as u32, 0, 0]).collect();
    let batch = doc.grid_bands(epoch, &keys, 2.0, 1, false).unwrap();
    // The batch's items: a kind, a length, and the bytes padded to 4 (kind 1 is a display list).
    let word = |at: usize| u32::from_le_bytes(batch[at..at + 4].try_into().unwrap()) as usize;
    let (mut at, mut ops) = (12, Vec::new());
    for _ in 0..word(8) {
        let length = word(at + 4);
        if batch[at] == 1 {
            ops.extend(decode(&batch[at + 8..at + 8 + length]).unwrap().ops);
        }
        at += 8 + length.next_multiple_of(4);
    }
    ops
}

/// How many text runs are set in `face`.
fn count(ops: &[Op], face: Face) -> usize {
    ops.iter().filter(|op| matches!(op, Op::Text { face: used, .. } if *used == face)).count()
}

#[test]
fn bands_ask_for_the_files_their_text_needs_and_are_drawn_as_with_every_file() {
    if kition_table_fonts::PACKAGE.iter().any(|font| read(font.file).is_none()) {
        eprintln!("skipped: no kition-resources checkout (set KITION_RESOURCES_DIR)");
        return;
    }
    kition_table_fonts::fonts_from_package();
    let give = |file: &str| assert!(give_font(file, read(file).unwrap()), "{file}");

    let mut latin = document(&["Quarterly planning", "Office move"]);
    assert_eq!(latin.fonts_wanted(), ["inter/Inter-Variable.ttf"], "before anything is laid out");
    // The whole picture too, for a host that gives the files it is asked for (case
    // regressions/issue-picture-text-after-fonts): drawn before the font came it has no text.
    latin.mark_saved();
    let picture = |doc: &TableDocument| doc.render(0.0, 0.0, 1.0, doc.width(), doc.height()).unwrap();
    let blank = picture(&latin);
    give("inter/Inter-Variable.ttf");
    let revision = latin.revision();
    latin.resources_came();
    assert!(picture(&latin) != blank, "the picture is drawn again with its text");
    assert!(latin.revision() > revision && !latin.dirty(), "a new picture of a document nobody changed");
    let (shown, revision) = (picture(&latin), latin.revision());
    assert_eq!((picture(&latin) == shown, latin.revision()), (true, revision), "and kept while nothing changes");
    let drawn = bands(&mut latin);
    assert!(count(&drawn, Face::Sans) > 0);
    assert!(latin.fonts_wanted().is_empty(), "a table in Latin needs no other");

    // Chinese brings one file, not the emoji's and the Korean one too.
    let mut chinese = document(&["季度计划 Q3", "Office move"]);
    let before = bands(&mut chinese);
    assert!(count(&before, Face::Sans) > 0 && count(&before, Face::Fallback) == 0, "the first bands have what is here");
    assert!(!before.iter().any(|op| matches!(op, Op::Tofu { .. })), "and no box for what is on its way");
    assert_eq!(chinese.fonts_wanted(), ["droid-sans-fallback/DroidSansFallbackFull.ttf"]);
    give("droid-sans-fallback/DroidSansFallbackFull.ttf");
    let after = bands(&mut chinese);
    assert!(count(&after, Face::Fallback) > 0);
    assert!(chinese.fonts_wanted().is_empty());

    let mut mixed = document(&["서울 지사", "Launch \u{1F680}"]);
    bands(&mut mixed);
    assert_eq!(mixed.fonts_wanted(), ["nanum-gothic/NanumGothic-Regular.ttf", "noto-color-emoji/Noto-COLRv1.ttf"]);
    for file in mixed.fonts_wanted() {
        give(&file);
    }
    let all = bands(&mut mixed);
    assert!(count(&all, Face::Hangul) > 0 && all.iter().any(|op| matches!(op, Op::Emoji { .. })));

    // Every file is here now: the bands drawn before the last ones came are the same.
    assert_eq!(format!("{:?}", bands(&mut latin)), format!("{drawn:?}"));
    assert_eq!(format!("{:?}", bands(&mut chinese)), format!("{after:?}"));
}
