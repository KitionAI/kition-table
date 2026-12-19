//! The words the document stores (`KitModel` M28, M29), which are the words commands, the API and
//! the editor use: lower camel case (`longText`, `targetTable`, `rowHeight`).
//!
//! Commands and the document use one spelling for a field's `kind`, the members of a field's
//! `options` (an AI action is told apart by `options.aiConfig.kind`), a view's `config`, a
//! dashboard's `config` and a widget's `query`, `settings` and `layout`, and the words they hold.
//! The one thing that changes where a value is written to the KDM state: a member that is not set
//! is left out (M28(d)), so `null` is never written inside a value.
//!
//! A member the kit does not know is stored as it was written and read back the same.
//! A field's and a table's `meta` belong to the host that wrote them and are stored as given.
//! Times are ISO 8601 UTC strings ([`super::times`]); attachments are asset references
//! ([`crate::assets`]) and document links `kdm.Link` values ([`super::cells`]).

use serde_json::Value;

/// The stored word of a field type: the word itself.
pub fn stored_field_type(word: &str) -> String {
    word.to_owned()
}

/// The stored field types, in the order of [`crate::FIELD_TYPES`] (the schema's `Field.kind`).
pub fn stored_field_types() -> Vec<&'static str> {
    crate::FIELD_TYPES.to_vec()
}

/// A field's `kind` as read from the KDM state (empty when unset).
pub fn field_type_of(stored: &Value) -> String {
    stored.as_str().unwrap_or_default().to_owned()
}

/// The stored form of an option or config value (the document's form, [`super::options`] and
/// [`super::view_refs`]: tables and fields by object id): the value without its `null` members.
/// Values that are not objects or arrays are answered as they are (a `null` value stays `null`:
/// nothing set).
pub fn to_stored(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            Value::Object(map.iter().filter(|(_, member)| !member.is_null()).map(|(key, member)| (key.clone(), to_stored(member))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(to_stored).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_field_type_is_stored_as_commands_write_it() {
        assert_eq!(stored_field_types(), crate::FIELD_TYPES);
        for word in crate::FIELD_TYPES {
            assert_eq!(stored_field_type(word), word);
            assert_eq!(field_type_of(&json!(word)), word);
            assert!(word.bytes().all(|byte| byte.is_ascii_alphanumeric()) && word.as_bytes()[0].is_ascii_lowercase(), "{word}");
        }
        assert_eq!(stored_field_type("unknownType"), "unknownType");
    }

    #[test]
    fn options_and_configs_are_stored_as_written_without_nulls() {
        let options = json!({
            "targetTable": "t", "allowMultiple": false, "symmetricField": null, "dateFormat": "yearMonthDayDash",
            "aiConfig": { "kind": "imageGeneration", "sourceField": "f", "imageUseCase": "coverIllustration", "aspectRatio": "16:9" },
            "action": { "kind": "openUrl", "url": "https://example.com" },
            "showAs": "markdown", "unknown_key": "kept_as_is",
        });
        let stored = to_stored(&options);
        assert_eq!(
            stored,
            json!({
                "targetTable": "t", "allowMultiple": false, "dateFormat": "yearMonthDayDash",
                "aiConfig": { "kind": "imageGeneration", "sourceField": "f", "imageUseCase": "coverIllustration", "aspectRatio": "16:9" },
                "action": { "kind": "openUrl", "url": "https://example.com" },
                "showAs": "markdown", "unknown_key": "kept_as_is",
            })
        );
        let mut back = options.clone();
        back.as_object_mut().map(|map| map.remove("symmetricField"));
        assert_eq!(to_stored(&stored), back);
        let config = json!({ "rowHeight": "extraTall", "frozenColumnCount": 2, "coverField": null });
        assert_eq!(to_stored(&config), json!({ "rowHeight": "extraTall", "frozenColumnCount": 2 }));
        let query = json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "isNot", "value": null }] });
        let stored_query = to_stored(&query);
        assert_eq!(stored_query, json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "isNot" }] }));
        assert_eq!(to_stored(&stored_query), stored_query);
        // A view filter's operator is stored as it is written.
        assert_eq!(to_stored(&json!({ "operator": "isNot" })), json!({ "operator": "isNot" }));
    }
}
