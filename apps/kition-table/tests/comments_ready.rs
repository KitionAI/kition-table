//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend
//! `kition-table` serves (case `table.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::path::Path;

use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, RunAsAgent, Selection};
use kition_headless::{Headless, KitInfo};
use kition_kit::comments::CommentMembers;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

/// The commands `kition-table` serves through lent files (its `SANDBOXED`).
const SANDBOXED: &[&str] = &["file.previewImport", "file.runImport", "file.import"];

/// The first table of `conformance/basic.ktable` as `table_inspect` reads it: a thread on a cell of its
/// first record and one on its second field, then the first record deleted.
fn places(run: &mut RunAsAgent<'_>) -> Result<CommentPlaces, String> {
    let read = run("file.inspect", json!({}))?;
    let table = &read["tables"][0];
    let (cell, field) = (&table["fields"][0]["id"], &table["fields"][1]["id"]);
    let record = &table["records"]["records"][0]["id"];
    // The table is filled in.
    let on = |anchor: Value| {
        let mut listed = anchor.clone();
        listed["page"] = table["id"].clone();
        CommentPlace { listed, ..CommentPlace::new(anchor) }
    };
    Ok(CommentPlaces {
        anchor: on(json!({ "ids": [record], "field": cell })),
        elsewhere: on(json!({ "ids": [field] })),
        orphan: Orphan::After(vec![("record.delete".to_owned(), json!({ "ids": [record] }))]),
    })
}

#[test]
fn an_agents_comments_are_as_in_every_kit() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    kition_table_fonts::fonts_from_package();
    kition_headless::give_resources::<TableDocument>(repo).unwrap();
    let kit = KitInfo::from_manifest(MANIFEST, SANDBOXED, kition_table_kit::EDITOR_STATE).unwrap();
    let comments = Comments {
        file: "basic.ktable",
        places,
        select: Selection::Never("the cells selected are the page's: the engine is not told of them"),
        role: |doc: &mut TableDocument, role| doc.set_comment_role(role),
        undoes: true,
    };
    if let Err(failures) =
        comments_ready::check(MANIFEST, repo, || Headless::<TableDocument>::with_kdm_state_port(kit.clone()).with_comment_members(), comments)
    {
        panic!("{failures:#?}");
    }
}
