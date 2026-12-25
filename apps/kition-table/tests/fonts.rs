//! `kition-table` draws with the fonts the kit brings (KHP A39), with no environment variable naming a
//! font folder. They are files the kit's lock lists, beside the executable or in the machine's folder for
//! all kits, and the executable holds none of them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_kition-table");

/// The preview an agent gets of a new table with a field named `title`; a kit's process is started with
/// an empty environment.
async fn drawn(kits: &KitManager, title: &str) -> Vec<u8> {
    let path = format!("{title}.ktable");
    let call = async |tool: &str, input: Value| {
        let answer = tools::call_as(kits, tool, &input, CallOptions::default(), "agent-fonts").await.unwrap_or_else(|| panic!("{tool} is no tool"));
        answer.unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    };
    call("table_create", json!({ "path": path })).await;
    let table = call("table_inspect", json!({ "path": path })).await.output["details"]["tables"][0]["id"].clone();
    let step = json!({ "command": "field.add", "params": { "table": table, "title": title } });
    call("table_run", json!({ "path": path, "steps": [step] })).await;
    call("table_inspect", json!({ "path": path, "preview": true })).await.previews.remove(0).png
}

#[tokio::test(flavor = "multi_thread")]
async fn text_is_drawn_with_the_kits_fonts_without_an_environment_variable() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(root), vec![(kit, Some(PathBuf::from(PROGRAM)))]);
    // Two words of as many characters in each script.
    for (one, other) in [("Hello", "Plans"), ("中文", "字体"), ("한국", "문서")] {
        assert!(drawn(&kits, one).await != drawn(&kits, other).await, "{one} and {other} draw alike: neither has glyphs");
    }
    kits.shutdown().await;
}

#[test]
fn the_executable_holds_no_font() {
    let program = std::fs::read(PROGRAM).unwrap();
    let files = kition_resources::RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    for path in files.paths() {
        let font = files.read(path).unwrap();
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = &font[font.len() / 2..font.len() / 2 + 64];
        assert!(!program.windows(part.len()).any(|window| window == part), "{path} is compiled in");
    }
}
