//! The ids the table mints for its objects are UUIDs v7 in the KDM's compact form (22 base-62
//! digits), as `ObjectId::new` makes them, and sort in the order they were made.

use kition_kdm::ObjectId;
use kition_table_file::ids;

#[test]
fn object_and_record_ids_are_in_the_compact_form_and_sort_in_order() {
    let first = ids::object();
    let second = ids::record();
    for id in [&first, &second] {
        assert_eq!(id.as_str().len(), 22, "{id:?}");
        assert!(!id.as_str().contains('-'), "{id:?}");
        assert!(ObjectId::is_minted_form(id.as_str()), "{id:?}");
        assert_eq!(ObjectId::from_u128(id.to_u128().unwrap_or_default()), *id);
    }
    assert!(first < second, "{first:?} then {second:?}");
}
