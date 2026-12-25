//! A face whose file came after the grid shaped text (the editor's package fonts, Kition platform
//! E9c): the shaper's remembered lines were made without it, so it shapes again, and characters it
//! left room for draw in their face. Its own process: the faces are the process's.

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_table_display::Face;
use kition_table_fonts::{CHECKOUT_FILES, PACKAGE, add_package_font, fonts_from_package};
use kition_table_grid::text::{Kind, Shaper};

fn checkout() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("KITION_RESOURCES_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../kition-resources"));
    dir.join(CHECKOUT_FILES[0]).exists().then_some(dir)
}

fn kinds(shaper: &mut Shaper, text: &str, max: f32) -> Vec<Kind> {
    shaper.line(text, 400, 13.0, max).pieces.iter().map(|piece| piece.kind).collect()
}

#[test]
fn the_shaper_forgets_lines_shaped_before_a_face_came() {
    let Some(dir) = checkout() else {
        eprintln!("skipped: no kition-resources checkout (set KITION_RESOURCES_DIR)");
        return;
    };
    let add = |at: usize| {
        let bytes = std::fs::read(dir.join(CHECKOUT_FILES[at])).expect("a font of the checkout");
        assert_eq!(add_package_font(PACKAGE[at].file, bytes), 1);
    };
    fonts_from_package();
    add(0);
    let mut shaper = Shaper::default();
    let text = "Plan 世界";
    // Shaped twice: the second answer is the remembered line, and so is a cut one.
    for _ in 0..2 {
        assert_eq!(kinds(&mut shaper, text, f32::INFINITY), [Kind::Text(Face::Sans), Kind::ToCome]);
        assert!(kinds(&mut shaper, "Plan 世界世界世界世界", 60.0).contains(&Kind::ToCome));
    }
    add(1);
    assert_eq!(kinds(&mut shaper, text, f32::INFINITY), [Kind::Text(Face::Sans), Kind::Text(Face::Fallback)]);
    assert!(!kinds(&mut shaper, "Plan 世界世界世界世界", 60.0).iter().any(|kind| matches!(kind, Kind::ToCome | Kind::Tofu)));
}
