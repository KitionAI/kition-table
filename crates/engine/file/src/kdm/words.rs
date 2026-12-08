//! The words the document stores (`KitModel` M28, M29), which are the words commands, the API and
//! the editor use: lower camel case (`longText`, `targetTableId`, `rowHeight`).
//!
//! Commands and the document use one spelling for a field's `type`, the members of a field's
//! `options`, a view's `config`, a dashboard's `config` and a widget's `query`, `settings` and
//! `layout`, and the words they hold. What changes where a value is written to the replica or read
//! from it:
//!
//! - the shape an AI action is told apart by: `options.aiConfig.type` is stored as
//!   `aiConfig.kind` (M28(c));
//! - a member that is not set is left out (M28(d)): `null` is never written inside a value.
//!
//! A member the kit does not know is stored as it was written and read back the same.
//! A field's and a table's `meta` belong to the host that wrote them and are stored as given.
//! Times are ISO 8601 UTC strings ([`super::times`]); attachments are asset references
//! ([`crate::assets`]) and document links `kdm.Link` values ([`super::cells`]).

use serde_json::{Map, Value};

/// The stored word of a field type: the word itself.
pub fn stored_field_type(word: &str) -> String {
    word.to_owned()
}

/// The stored field types, in the order of [`crate::FIELD_TYPES`] (the schema's `Field.type`).
pub fn stored_field_types() -> Vec<&'static str> {
    crate::FIELD_TYPES.to_vec()
}

/// A field's `type` as read from the replica (empty when unset).
pub fn field_type_of(stored: &Value) -> String {
    stored.as_str().unwrap_or_default().to_owned()
}

/// The member of an AI config that names its action: `type` in commands, `kind` stored (M28(c)).
const AI_ACTION: (&str, &str) = ("type", "kind");
/// The key of an AI config.
const AI_CONFIG: &str = "aiConfig";

/// The stored form of an option or config value (the document's form, [`super::options`] and
/// [`super::view_refs`]: tables and fields by object id): an AI action's `type` as `kind`, and no
/// `null` member. Values that are not objects or arrays are answered as they are (a `null` value
/// stays `null`: nothing set).
pub fn to_stored(value: &Value) -> Value {
    convert(value, true, false)
}

/// [`to_stored`] in reverse: a stored option or config value as commands write it.
pub fn from_stored(value: &Value) -> Value {
    convert(value, false, false)
}

fn convert(value: &Value, to_store: bool, in_ai_config: bool) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (key, member) in map {
                if to_store && member.is_null() {
                    continue;
                }
                let (from, to) = if to_store { AI_ACTION } else { (AI_ACTION.1, AI_ACTION.0) };
                let renamed = if in_ai_config && key == from { to } else { key.as_str() };
                out.insert(renamed.to_owned(), convert(member, to_store, key == AI_CONFIG));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|item| convert(item, to_store, false)).collect()),
        other => other.clone(),
    }
}

/// `options` (the document's form) without its `null` members, as [`to_stored`] leaves them
/// out, so that a value compared with a stored one read back compares equal.
pub fn without_nulls(value: &Value) -> Value {
    from_stored(&to_stored(value))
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
    fn options_and_configs_round_trip_in_lower_camel_case() {
        let options = json!({
            "targetTable": "t", "allowMultiple": false, "symmetricField": null, "dateFormat": "yearMonthDayDash",
            "aiConfig": { "type": "imageGeneration", "sourceField": "f", "imageUseCase": "coverIllustration", "aspectRatio": "16:9" },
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
        assert_eq!(from_stored(&stored), back);
        assert_eq!(without_nulls(&options), back);
        let config = json!({ "rowHeight": "extraTall", "frozenColumnCount": 2, "coverField": null });
        assert_eq!(to_stored(&config), json!({ "rowHeight": "extraTall", "frozenColumnCount": 2 }));
        let query = json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "notEquals", "value": null }] });
        let stored_query = to_stored(&query);
        assert_eq!(stored_query, json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "notEquals" }] }));
        assert_eq!(
            from_stored(&stored_query),
            json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "notEquals" }] })
        );
        // A view filter's operator is stored as it is written.
        assert_eq!(from_stored(&json!({ "operator": "isNot" })), json!({ "operator": "isNot" }));
    }
}
