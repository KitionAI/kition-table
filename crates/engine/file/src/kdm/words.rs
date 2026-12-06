//! The words the document stores (`KitModel` M28, M29) and the words commands, the API and the
//! editor use.
//!
//! Commands, the API, the editor and the relational projection keep their words (`long_text`,
//! `target_table_id`, `row_height`); the document stores lower camel case (`longText`,
//! `targetTable`, `rowHeight`). The words change only here, where a value is written to the
//! replica or read from it:
//!
//! - a field's `type` ([`FIELD_TYPES`]: the 24 field types);
//! - the members of a field's `options`, a view's `config`, a dashboard's `config` and a widget's
//!   `query`, `settings` and `layout` ([`KEYS`]), and the words some of them hold ([`WORDS`],
//!   in the members [`WORD_KEYS`] name);
//! - the shape an AI action is told apart by: `options.ai_config.type` is stored as
//!   `aiConfig.kind` (M28(c));
//! - a member that is not set is left out (M28(d)): `null` is never written inside a value.
//!
//! A member or a word the kit does not know is stored as it was written and read back the same.
//! A field's and a table's `meta` belong to the host that wrote them and are stored as given.
//! Times are ISO 8601 UTC strings ([`super::times`]); attachments are asset references
//! ([`crate::assets`]) and document links `kdm.Link` values ([`super::cells`]).

use serde_json::{Map, Value};

/// The field types: `(the word of commands and the editor, the stored word)`, in the order of
/// [`crate::FIELD_TYPES`].
pub const FIELD_TYPES: [(&str, &str); 24] = [
    ("text", "text"),
    ("long_text", "longText"),
    ("number", "number"),
    ("date", "date"),
    ("datetime", "datetime"),
    ("single_select", "singleSelect"),
    ("multi_select", "multiSelect"),
    ("checkbox", "checkbox"),
    ("url", "url"),
    ("attachment", "attachment"),
    ("document_link", "documentLink"),
    ("formula", "formula"),
    ("ai", "ai"),
    ("rating", "rating"),
    ("user", "user"),
    ("link_to_record", "linkToRecord"),
    ("lookup", "lookup"),
    ("rollup", "rollup"),
    ("button", "button"),
    ("created_time", "createdTime"),
    ("last_modified_time", "lastModifiedTime"),
    ("created_by", "createdBy"),
    ("last_modified_by", "lastModifiedBy"),
    ("auto_number", "autoNumber"),
];

/// The members of options and configs: `(the key commands and the editor write, the stored key)`.
/// The keys that name a table or a field hold its object id ([`super::options`]).
pub const KEYS: &[(&str, &str)] = &[
    // Field options: link_to_record, lookup, rollup.
    ("target_table", "targetTable"),
    ("symmetric_field", "symmetricField"),
    ("link_field", "linkField"),
    ("target_field", "targetField"),
    ("allow_multiple", "allowMultiple"),
    ("multi_value_mode", "multiValueMode"),
    // date, datetime, auto_number, button, select tones.
    ("date_format", "dateFormat"),
    ("start_at", "startAt"),
    ("workflow_id", "workflowId"),
    ("column_tone", "columnTone"),
    ("choice_tones", "choiceTones"),
    // AI fields.
    ("ai_config", "aiConfig"),
    ("source_field", "sourceField"),
    ("source_field_name", "sourceFieldName"),
    ("auto_update", "autoUpdate"),
    ("runtime_model", "runtimeModel"),
    ("aspect_ratio", "aspectRatio"),
    ("image_use_case", "imageUseCase"),
    ("image_size", "imageSize"),
    ("image_count", "imageCount"),
    ("image_quality", "imageQuality"),
    ("max_words", "maxWords"),
    ("target_language", "targetLanguage"),
    ("extract_instruction", "extractInstruction"),
    ("improve_instruction", "improveInstruction"),
    ("summary_instruction", "summaryInstruction"),
    ("custom_prompt", "customPrompt"),
    ("action_type", "actionType"),
    ("output_format", "outputFormat"),
    // View configs.
    ("row_height", "rowHeight"),
    ("frozen_column_count", "frozenColumnCount"),
    ("cover_field", "coverField"),
    // Dashboards and widgets.
    ("source_table", "sourceTable"),
    ("group_by_field", "groupByField"),
    ("min_w", "minW"),
    ("min_h", "minH"),
    ("value_label", "valueLabel"),
    ("category_order", "categoryOrder"),
];

/// The stored keys whose string values are words of [`WORDS`].
pub const WORD_KEYS: &[&str] = &["dateFormat", "imageUseCase", "rowHeight", "aggregation", "operator", "kind", "actionType"];

/// The words of fixed sets that options and configs hold: `(the word commands and the editor
/// write, the stored word)`. Words of one letter run (`asc`, `count`, `isNot`) are the same in both.
pub const WORDS: &[(&str, &str)] = &[
    // `date_format`.
    ("year_month_day_slash", "yearMonthDaySlash"),
    ("year_month_day_time_slash", "yearMonthDayTimeSlash"),
    ("year_month_day_time_zone_slash", "yearMonthDayTimeZoneSlash"),
    ("year_month_day_dash", "yearMonthDayDash"),
    ("year_month_day_time_dash", "yearMonthDayTimeDash"),
    ("year_month_day_time_zone_dash", "yearMonthDayTimeZoneDash"),
    ("month_day_dash", "monthDayDash"),
    ("month_day_year_slash", "monthDayYearSlash"),
    ("day_month_year_slash", "dayMonthYearSlash"),
    // A view's `row_height`.
    ("extra_tall", "extraTall"),
    // An AI action (`ai_config.type`, stored as `aiConfig.kind`) and its image use.
    ("text_generation", "textGeneration"),
    ("image_generation", "imageGeneration"),
    ("image_customization", "imageCustomization"),
    ("cover_illustration", "coverIllustration"),
    ("inline_illustration", "inlineIllustration"),
    ("infographic_diagram", "infographicDiagram"),
    ("product_showcase", "productShowcase"),
    ("icon_brand", "iconBrand"),
    // A button's action (`action.kind`).
    ("open_url", "openUrl"),
    ("run_workflow", "runWorkflow"),
    // A widget's query: its aggregation and its filters' operators.
    ("count_true", "countTrue"),
    ("not_equals", "notEquals"),
];

/// The other spellings a view filter's operator is taken in (`crate::view_config`), with the
/// operator each one means: a filter stores that operator (M28(b)), so it reads back in it.
const OPERATOR_SPELLINGS: &[(&str, &str)] = &[
    ("not_equals", "isNot"),
    ("not_contains", "doesNotContain"),
    ("is_empty", "isEmpty"),
    ("is_not_empty", "isNotEmpty"),
    ("not_empty", "isNotEmpty"),
    ("greater_than", "isGreater"),
    ("less_than", "isLess"),
    ("not_in", "isNoneOf"),
];

/// The operator a view filter stores for `operator` (a text value; anything else as it is): an
/// operator spelled in snake case is stored as the operator it means.
pub fn stored_operator(operator: &Value) -> Value {
    match operator.as_str().and_then(|word| OPERATOR_SPELLINGS.iter().find(|(spelling, _)| *spelling == word)) {
        Some((_, stored)) => Value::String((*stored).to_owned()),
        None => operator.clone(),
    }
}

/// The member of an AI config that names its action: `type` in commands, `kind` stored (M28(c)).
const AI_ACTION: (&str, &str) = ("type", "kind");
/// The stored key of an AI config.
const AI_CONFIG: &str = "aiConfig";

/// The other word of `word` among `pairs`: the stored one when `to_store`, else the one of
/// commands.
fn lookup<'a>(pairs: &[(&'a str, &'a str)], word: &str, to_store: bool) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(command, stored)| if to_store { *command == word } else { *stored == word })
        .map(|(command, stored)| if to_store { *stored } else { *command })
}

/// The stored word of a field type; a word that is no field type is stored as it is.
pub fn stored_field_type(word: &str) -> String {
    lookup(&FIELD_TYPES, word, true).unwrap_or(word).to_owned()
}

/// The field type a stored word names, in the words of commands; an unknown word as it is.
pub fn field_type(stored: &str) -> String {
    lookup(&FIELD_TYPES, stored, false).unwrap_or(stored).to_owned()
}

/// The stored field types, in the order of [`crate::FIELD_TYPES`] (the schema's `Field.type`).
pub fn stored_field_types() -> Vec<&'static str> {
    FIELD_TYPES.iter().map(|(_, stored)| *stored).collect()
}

/// A field's `type` as read from the replica (`null` when unset), in the words of commands.
pub fn field_type_of(stored: &Value) -> String {
    field_type(stored.as_str().unwrap_or_default())
}

/// The stored form of an option or config value (the document's form, [`super::options`] and
/// [`super::view_refs`]: tables and fields by object id): its members by [`KEYS`], the words
/// they hold by [`WORDS`], an AI action's `type` as `kind`, and no `null` member. Values that are
/// not objects or arrays are answered as they are (a `null` value stays `null`: nothing set).
pub fn to_stored(value: &Value) -> Value {
    convert(value, true, false)
}

/// [`to_stored`] in reverse: a stored option or config value in the words of commands.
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
                let renamed = if in_ai_config && key == from { to } else { lookup(KEYS, key, to_store).unwrap_or(key) };
                let stored_key = if to_store { renamed } else { key.as_str() };
                let converted = match member {
                    Value::String(word) if WORD_KEYS.contains(&stored_key) => Value::String(lookup(WORDS, word, to_store).unwrap_or(word).to_owned()),
                    other => convert(other, to_store, stored_key == AI_CONFIG),
                };
                out.insert(renamed.to_owned(), converted);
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
    fn every_field_type_has_one_stored_word() {
        let commands: Vec<&str> = FIELD_TYPES.iter().map(|(word, _)| *word).collect();
        assert_eq!(commands, crate::FIELD_TYPES);
        for (word, stored) in FIELD_TYPES {
            assert_eq!(stored_field_type(word), stored);
            assert_eq!(field_type(stored), word);
            assert!(stored.bytes().all(|byte| byte.is_ascii_alphanumeric()) && stored.as_bytes()[0].is_ascii_lowercase(), "{stored}");
        }
        assert_eq!(stored_field_type("unknown_type"), "unknown_type");
    }

    #[test]
    fn keys_and_words_are_one_to_one_and_lower_camel_case() {
        for pairs in [KEYS, WORDS] {
            for (index, (word, stored)) in pairs.iter().enumerate() {
                assert!(word.contains('_'), "{word}");
                assert!(!stored.contains('_') && stored.as_bytes()[0].is_ascii_lowercase(), "{stored}");
                assert!(pairs.iter().skip(index + 1).all(|(other, other_stored)| other != word && other_stored != stored), "{word}");
            }
        }
    }

    #[test]
    fn options_and_configs_round_trip_in_lower_camel_case() {
        let options = json!({
            "target_table": "t", "allow_multiple": false, "symmetric_field": null, "date_format": "year_month_day_dash",
            "ai_config": { "type": "image_generation", "source_field": "f", "image_use_case": "cover_illustration", "aspect_ratio": "16:9" },
            "action": { "kind": "open_url", "url": "https://example.com" },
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
        back.as_object_mut().map(|map| map.remove("symmetric_field"));
        assert_eq!(from_stored(&stored), back);
        assert_eq!(without_nulls(&options), back);
        let config = json!({ "row_height": "extra_tall", "frozen_column_count": 2, "cover_field": null });
        assert_eq!(to_stored(&config), json!({ "rowHeight": "extraTall", "frozenColumnCount": 2 }));
        let query =
            json!({ "aggregation": "count_true", "group_by_field": "g", "filters": [{ "field": "f", "operator": "not_equals", "value": null }] });
        let stored_query = to_stored(&query);
        assert_eq!(stored_query, json!({ "aggregation": "countTrue", "groupByField": "g", "filters": [{ "field": "f", "operator": "notEquals" }] }));
        assert_eq!(
            from_stored(&stored_query),
            json!({ "aggregation": "count_true", "group_by_field": "g", "filters": [{ "field": "f", "operator": "not_equals" }] })
        );
        // A view filter's operator spelled in snake case is stored as the operator it means.
        assert_eq!(stored_operator(&json!("greater_than")), json!("isGreater"));
        assert_eq!(stored_operator(&json!("isNotEmpty")), json!("isNotEmpty"));
        assert!(OPERATOR_SPELLINGS.iter().all(|(_, stored)| !stored.contains('_')));
        // Other view filter operators are one letter run already.
        assert_eq!(from_stored(&json!({ "operator": "isNot" })), json!({ "operator": "isNot" }));
    }
}
