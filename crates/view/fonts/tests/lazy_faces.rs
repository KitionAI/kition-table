//! Faces as files of the editor's package (Kition platform E9c): with only Inter here, a Chinese,
//! Korean or emoji character asks for its face's file (`package_wants`) and takes room without being
//! drawn; once the file came the generation moves and it shapes in that face. Its own process: the
//! faces are the process's.

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic, clippy::unwrap_used)]

use kition_fontbook::packaged::describe;
use kition_table_fonts::{
    CHECKOUT_FILES, Family, OpticalSizing, PACKAGE, REGULAR, Role, Run, add_package_font, fonts_from_package, generation, package_wants, role, shape,
};

fn checkout() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("KITION_RESOURCES_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../kition-resources"));
    dir.join(CHECKOUT_FILES[0]).exists().then_some(dir)
}

fn read(dir: &std::path::Path, file: &str) -> Vec<u8> {
    let path = CHECKOUT_FILES.iter().find(|path| path.ends_with(file)).expect("a face of the checkout");
    std::fs::read(dir.join(path)).expect("a font of the checkout")
}

fn runs(text: &str) -> Vec<Run> {
    shape(text, Family::Sans, REGULAR, 13.0, OpticalSizing::Auto)
}

/// Whether some of `text` waits for its face: room for every character, and no glyph to draw.
fn waits(text: &str) -> bool {
    let runs = runs(text);
    assert!(runs.iter().all(|run| !run.tofu), "a face of the package has every character: {runs:?}");
    for run in runs.iter().filter(|run| run.to_come) {
        assert!(run.glyphs.iter().all(|glyph| glyph.id == 0 && glyph.advance > 0.0), "{run:?}");
    }
    runs.iter().any(|run| run.to_come)
}

/// The width `text` takes, in ems.
fn width(text: &str) -> f32 {
    runs(text).iter().map(|run| run.glyphs.iter().map(|glyph| glyph.advance).sum::<f32>() / run.upem).sum()
}

#[test]
fn text_wants_the_faces_it_lacks_and_shapes_in_each_once_it_is_registered() {
    let Some(dir) = checkout() else {
        eprintln!("skipped: no kition-resources checkout (set KITION_RESOURCES_DIR)");
        return;
    };
    let [inter, droid, nanum, emoji] = PACKAGE else { panic!("four faces") };
    for (font, path) in PACKAGE.iter().zip(CHECKOUT_FILES) {
        assert!(path.ends_with(&format!("/{}", font.file)), "the package has the files the executable has");
        assert!(describe(font.file, &read(&dir, font.file)).unwrap() == **font, "{} is described as it is", font.file);
    }
    let add = |file: &str| add_package_font(file, read(&dir, file));

    fonts_from_package();
    let first = generation();
    assert_eq!(package_wants(), [inter.file], "nothing laid out yet: a table is set in Inter");
    assert!(waits("Hello again"));
    assert_eq!(add(inter.file), 1);
    assert!(generation() > first);
    assert!(!waits("Hello again"));
    assert!(package_wants().is_empty(), "Latin needs only Inter");

    assert!(waits("Hello 世界"));
    assert_eq!(package_wants(), [droid.file], "Chinese without its face");
    assert_eq!(add(droid.file), 1);
    assert!(package_wants().is_empty());
    assert!(!waits("Hello 世界"));
    assert_eq!(role(runs("世界")[0].face), Some(Role::Fallback));

    assert!(waits("안녕하세요"), "Droid Sans Fallback has no Hangul");
    assert_eq!(package_wants(), [nanum.file], "Korean without its face");
    let before = width("안녕하세요");
    assert_eq!(add(nanum.file), 1);
    assert!((width("안녕하세요") - before).abs() < 0.001, "text keeps its width when its face comes");
    assert_eq!(role(runs("안녕하세요")[0].face), Some(Role::Hangul));

    assert!(waits("Launch \u{1F680}"));
    assert_eq!(package_wants(), [emoji.file], "an emoji without the emoji face");
    let before = generation();
    assert_eq!(add(emoji.file), 1);
    assert!(generation() > before);
    assert_eq!(runs("Launch \u{1F680}").last().and_then(|run| role(run.face)), Some(Role::Emoji));
    assert!(!waits("Launch \u{1F680}"));
    assert!(package_wants().is_empty(), "every character has its face now");
    // What no face has is still a box.
    assert!(runs("\u{0D9A}").iter().all(|run| run.tofu));

    // The same file again changes nothing.
    let now = generation();
    assert_eq!(add(droid.file), 0);
    assert_eq!(generation(), now);
}
