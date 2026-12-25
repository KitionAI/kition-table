//! A file of the package that cannot be read (Kition platform E9c): its text is set in the other
//! faces. Its own process: the faces are the process's.
#![allow(clippy::expect_used)]

use kition_table_fonts::{Family, OpticalSizing, REGULAR, add_package_font, fonts_from_package, package_wants, shape};

#[test]
fn a_file_that_cannot_be_read_is_done_without() {
    fonts_from_package();
    let wide = |text: &str| shape(text, Family::Sans, REGULAR, 13.0, OpticalSizing::Auto);
    assert!(wide("世界").iter().all(|run| run.to_come));
    let wanted = package_wants();
    assert_eq!(wanted, ["inter/Inter-Variable.ttf", "droid-sans-fallback/DroidSansFallbackFull.ttf"]);
    for file in wanted {
        assert_eq!(add_package_font(file, Vec::new()), 0);
    }
    assert!(wide("世界").iter().all(|run| run.tofu), "no other face has it: a box");
    assert!(package_wants().is_empty(), "not asked for again");
    assert_eq!(add_package_font("Arial.ttf", Vec::new()), 0, "no file of the package");
}
