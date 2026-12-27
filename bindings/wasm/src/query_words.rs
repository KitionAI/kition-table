//! The words a view's filter, sort and grouping, and a summary of values are written in, for
//! agents (decision B6 of the one-way-per-thing batch 1, 2026-12-10): one form each, whole plain
//! words, read as they are written.
//!
//! - A filter is a group, `{kind: "group", conjunction, children}`, whose children are conditions
//!   `{kind: "condition", field, operator, value?}` and groups. `conjunction` is `and` (every child
//!   holds) or `or` (one child holds). `value` is left out by the operators that take none
//!   (`isEmpty`, `isNotEmpty`).
//! - A sort or grouping is a list of `{field, direction}`, first to last; `direction` is
//!   `ascending` or `descending`.
//! - A summary of several values is one of [`AGGREGATIONS`].
//!
//! The module knows no kit: a field is named by the string the caller gives (`field` of a
//! condition or a sort item), which the kit checks. It is shaped so it can move to kition-sdk
//! unchanged, where Sheet would take the same words.

use serde_json::{Map, Value, json};

/// How a group's children combine.
pub const CONJUNCTIONS: [&str; 2] = ["and", "or"];

/// The order of a sort or a grouping.
pub const DIRECTIONS: [&str; 2] = ["ascending", "descending"];

/// The comparisons a condition makes.
pub const OPERATORS: [&str; 22] = [
    "is",
    "isNot",
    "isEmpty",
    "isNotEmpty",
    "contains",
    "doesNotContain",
    "isGreater",
    "isGreaterEqual",
    "isLess",
    "isLessEqual",
    "isAnyOf",
    "isNoneOf",
    "hasAnyOf",
    "hasAllOf",
    "isExactly",
    "isNotExactly",
    "hasNoneOf",
    "isWithIn",
    "isBefore",
    "isAfter",
    "isOnOrBefore",
    "isOnOrAfter",
];

/// The operators that compare with no value.
pub const VALUELESS: [&str; 2] = ["isEmpty", "isNotEmpty"];

/// How several values are summed up into one.
pub const AGGREGATIONS: [&str; 8] = ["count", "sum", "average", "minimum", "maximum", "and", "or", "concatenate"];

/// A condition: a field, how it compares, and with what.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub field: String,
    pub operator: String,
    pub value: Option<Value>,
}

/// A child of a filter group.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Group(Group),
    Condition(Condition),
}

/// A filter group.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub conjunction: String,
    pub children: Vec<Node>,
}

/// A sort or grouping entry.
#[derive(Clone, Debug, PartialEq)]
pub struct SortItem {
    pub field: String,
    pub direction: String,
}

fn object<'v>(value: &'v Value, at: &str, form: &str) -> Result<&'v Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("`{at}` is {value}: write it as {form}"))
}

fn only(map: &Map<String, Value>, at: &str, members: &[&str], form: &str) -> Result<(), String> {
    match map.keys().find(|key| !members.contains(&key.as_str())) {
        Some(key) => Err(format!("`{at}` has `{key}`, which it does not take: write it as {form}")),
        None => Ok(()),
    }
}

fn word<'v>(map: &'v Map<String, Value>, key: &str, at: &str, words: &[&str]) -> Result<&'v str, String> {
    let listed = || words.iter().map(|word| format!("`{word}`")).collect::<Vec<_>>().join(", ");
    match map.get(key) {
        Some(Value::String(text)) if words.contains(&text.as_str()) => Ok(text),
        Some(other) => Err(format!("`{at}.{key}` is {other}: it is one of {}", listed())),
        None => Err(format!("`{at}` has no `{key}`: give one of {}", listed())),
    }
}

fn field<'v>(map: &'v Map<String, Value>, at: &str) -> Result<&'v str, String> {
    match map.get("field") {
        Some(Value::String(text)) if !text.is_empty() => Ok(text),
        Some(other) => Err(format!("`{at}.field` is {other}: a field is named by its id, as the read lists it")),
        None => Err(format!("`{at}` has no `field`: name the field by its id")),
    }
}

/// The form of a filter group, for messages.
pub const GROUP_FORM: &str =
    r#"{"kind": "group", "conjunction": "and", "children": [{"kind": "condition", "field": "field:…", "operator": "is", "value": "Done"}]}"#;
/// The form of a sort or grouping entry, for messages.
pub const SORT_FORM: &str = r#"{"field": "field:…", "direction": "ascending"}"#;

/// A filter group as written (`at` names it in messages).
pub fn parse_group(value: &Value, at: &str) -> Result<Group, String> {
    parse_group_keeping(value, at, &[])
}

/// [`parse_group`] over a filter that is there already: a condition in `kept`, as [`group_json`]
/// writes it, is taken as it was read, also one that still has no value.
pub fn parse_group_keeping(value: &Value, at: &str, kept: &[Value]) -> Result<Group, String> {
    let map = object(value, at, GROUP_FORM)?;
    if map.get("kind") != Some(&json!("group")) {
        return Err(format!("`{at}.kind` is {}: a filter is a group, {GROUP_FORM}", map.get("kind").unwrap_or(&Value::Null)));
    }
    only(map, at, &["kind", "conjunction", "children"], GROUP_FORM)?;
    let conjunction = word(map, "conjunction", at, &CONJUNCTIONS)?.to_owned();
    let children =
        map.get("children").and_then(Value::as_array).ok_or_else(|| format!("`{at}.children` is a list of conditions and groups: {GROUP_FORM}"))?;
    let children = children
        .iter()
        .enumerate()
        .map(|(index, child)| {
            let at = format!("{at}.children[{index}]");
            match child.get("kind").and_then(Value::as_str) {
                Some("group") => parse_group_keeping(child, &at, kept).map(Node::Group),
                Some("condition") => parse_condition(child, &at, kept.contains(child)).map(Node::Condition),
                _ => Err(format!(
                    "`{at}.kind` is {}: a child is a condition (`\"condition\"`) or a group (`\"group\"`)",
                    child.get("kind").unwrap_or(&Value::Null)
                )),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Group { conjunction, children })
}

const CONDITION_FORM: &str = r#"{"kind": "condition", "field": "field:…", "operator": "is", "value": "Done"}"#;

fn parse_condition(value: &Value, at: &str, kept: bool) -> Result<Condition, String> {
    let map = object(value, at, CONDITION_FORM)?;
    only(map, at, &["kind", "field", "operator", "value"], CONDITION_FORM)?;
    let field = field(map, at)?.to_owned();
    let operator = word(map, "operator", at, &OPERATORS)?.to_owned();
    let value = map.get("value").cloned();
    if VALUELESS.contains(&operator.as_str()) && value.is_some() {
        return Err(format!("`{at}.value` is given, and `{operator}` compares with no value: leave `value` out"));
    }
    if !kept && !VALUELESS.contains(&operator.as_str()) && value.as_ref().is_none_or(Value::is_null) {
        return Err(format!("`{at}` has no `value`: `{operator}` compares the field with a value"));
    }
    Ok(Condition { field, operator, value })
}

/// A filter group as it is read and written.
pub fn group_json(group: &Group) -> Value {
    let children: Vec<Value> = group
        .children
        .iter()
        .map(|child| match child {
            Node::Group(group) => group_json(group),
            Node::Condition(condition) => condition_json(condition),
        })
        .collect();
    json!({ "kind": "group", "conjunction": group.conjunction, "children": children })
}

/// A condition as it is read and written.
pub fn condition_json(condition: &Condition) -> Value {
    let mut entry = json!({ "kind": "condition", "field": condition.field, "operator": condition.operator });
    if let Some(value) = &condition.value {
        entry["value"] = value.clone();
    }
    entry
}

/// The conditions of a filter, in all its groups.
pub fn conditions(group: &Group) -> Vec<&Condition> {
    group
        .children
        .iter()
        .flat_map(|child| match child {
            Node::Group(group) => conditions(group),
            Node::Condition(condition) => vec![condition],
        })
        .collect()
}

/// A sort or grouping as written: a list of [`SortItem`]s (`at` names it in messages).
pub fn parse_sorts(value: &Value, at: &str) -> Result<Vec<SortItem>, String> {
    let items = value.as_array().ok_or_else(|| format!("`{at}` is {value}: a list of entries, each {SORT_FORM}"))?;
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let at = format!("{at}[{index}]");
            let map = object(item, &at, SORT_FORM)?;
            only(map, &at, &["field", "direction"], SORT_FORM)?;
            Ok(SortItem { field: field(map, &at)?.to_owned(), direction: word(map, "direction", &at, &DIRECTIONS)?.to_owned() })
        })
        .collect()
}

/// A sort or grouping as it is read and written.
pub fn sorts_json(items: &[SortItem]) -> Value {
    Value::Array(items.iter().map(|item| json!({ "field": item.field, "direction": item.direction })).collect())
}

/// An aggregation word as written (`at` names it in messages).
pub fn parse_aggregation(value: &Value, at: &str, words: &[&str]) -> Result<String, String> {
    match value.as_str() {
        Some(word) if words.contains(&word) => Ok(word.to_owned()),
        _ => Err(format!("`{at}` is {value}: it is one of {}", words.iter().map(|word| format!("`{word}`")).collect::<Vec<_>>().join(", "))),
    }
}

/// The `ParameterSchemaSpec` of a filter group (KHP A5), its nested groups described in words.
pub fn group_schema(description: &str) -> Value {
    let condition = json!({
        "type": "object",
        "additionalProperties": false,
        "description": "A condition, or a nested group written as this group is.",
        "properties": {
            "kind": { "type": "string", "required": true, "enum": ["condition", "group"], "description": "`condition`, or `group` for a nested group (with `conjunction` and `children` instead of `field`, `operator` and `value`)." },
            "field": { "type": "string", "description": "A condition's field, by its id (`field:…`)." },
            "operator": { "type": "string", "enum": OPERATORS, "description": "A condition's comparison, one the field's kind takes: another is refused, naming those it takes. `isEmpty` and `isNotEmpty` take no `value`." },
            "value": { "type": "json", "description": "What a condition compares with, written as the field's values are, and not blank (`\"\"`, `[]`); left out for `isEmpty` and `isNotEmpty`." },
            "conjunction": { "type": "string", "enum": CONJUNCTIONS, "description": "A nested group's: `and` (every child holds) or `or` (one child holds)." },
            "children": { "type": "array", "items": { "type": "json" }, "description": "A nested group's conditions and groups." },
        },
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": format!("{description} Written {GROUP_FORM}."),
        "properties": {
            "kind": { "type": "string", "required": true, "enum": ["group"], "description": "Always `group`." },
            "conjunction": { "type": "string", "required": true, "enum": CONJUNCTIONS, "description": "`and`: every child holds; `or`: one child holds." },
            "children": { "type": "array", "required": true, "items": condition, "description": "Its conditions and nested groups." },
        },
    })
}

/// The `ParameterSchemaSpec` of a sort or grouping.
pub fn sorts_schema(description: &str) -> Value {
    json!({
        "type": "array",
        "description": format!("{description} Each entry {SORT_FORM}, first to last; `[]` for none."),
        "items": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "field": { "type": "string", "required": true, "description": "The field, by its id (`field:…`)." },
                "direction": { "type": "string", "required": true, "enum": DIRECTIONS, "description": "`ascending` or `descending`." },
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_and_a_sort_read_as_they_are_written() {
        let filter = json!({ "kind": "group", "conjunction": "or", "children": [
            { "kind": "condition", "field": "field:a", "operator": "is", "value": "Done" },
            { "kind": "group", "conjunction": "and", "children": [{ "kind": "condition", "field": "field:b", "operator": "isEmpty" }] },
        ] });
        assert_eq!(group_json(&parse_group(&filter, "filter").unwrap_or_else(|error| panic!("{error}"))), filter);
        let sorts = json!([{ "field": "field:a", "direction": "descending" }]);
        assert_eq!(sorts_json(&parse_sorts(&sorts, "sorts").unwrap_or_else(|error| panic!("{error}"))), sorts);
    }

    #[test]
    fn a_condition_that_is_there_without_a_value_is_taken_as_it_was_read() {
        let unfinished = json!({ "kind": "condition", "field": "field:a", "operator": "contains" });
        let filter = json!({ "kind": "group", "conjunction": "and", "children": [
            { "kind": "group", "conjunction": "or", "children": [unfinished] },
        ] });
        let group = parse_group_keeping(&filter, "filter", std::slice::from_ref(&unfinished)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(group_json(&group), filter);
        assert_eq!(conditions(&group).into_iter().map(condition_json).collect::<Vec<_>>(), [unfinished]);
        // One that is not there is refused, on another field too.
        let other = json!({ "kind": "condition", "field": "field:b", "operator": "contains" });
        assert!(parse_group_keeping(&filter, "filter", &[other]).unwrap_err().contains("`filter.children[0].children[0]` has no `value`"));
    }

    #[test]
    fn another_spelling_is_refused_naming_the_one_form() {
        let refused = |value: Value| parse_group(&value, "filter").unwrap_err();
        assert!(refused(json!({ "kind": "group", "conjunction": "AND", "children": [] })).contains("`and`, `or`"));
        assert!(refused(json!({ "conjunction": "and", "children": [] })).contains("a filter is a group"));
        let condition = |child: Value| refused(json!({ "kind": "group", "conjunction": "and", "children": [child] }));
        assert!(condition(json!({ "kind": "condition", "fieldId": 3, "operator": "is", "value": 1 })).contains("`fieldId`"));
        assert!(condition(json!({ "kind": "condition", "field": "field:a", "operator": "equals", "value": 1 })).contains("`isNot`"));
        assert!(condition(json!({ "kind": "condition", "field": "field:a", "operator": "isEmpty", "value": null })).contains("leave `value` out"));
        assert!(condition(json!({ "kind": "condition", "field": "field:a", "operator": "is" })).contains("no `value`"));
        let sort = parse_sorts(&json!([{ "field": "field:a", "direction": "asc" }]), "sorts").unwrap_err();
        assert!(sort.contains("`ascending`, `descending`"), "{sort}");
        // The whole word in its one case: any other case is another spelling.
        for direction in ["Ascending", "DESCENDING", " ascending"] {
            let sort = parse_sorts(&json!([{ "field": "field:a", "direction": direction }]), "sorts").unwrap_err();
            assert!(sort.contains("`ascending`, `descending`"), "{direction}: {sort}");
        }
        assert!(parse_aggregation(&json!("avg"), "aggregation", &AGGREGATIONS).unwrap_err().contains("`average`"));
    }
}
