//! The ids the premise guard reads objects by (KitObjectModel OM9): the schema gives a table, a
//! field, a choice, a view, its filters, sorts and groups, a record and a dashboard a tool id, `<type>:<object id>` (`"toolId": {"field":
//! "$id", "prefix": "record:"}`), so others' change sets, conflicts, receipts and `table_query`
//! name them so. Every answer the kit gives the guard (`under`: objects, premises, windows, orders; `covered`; `derived`) goes through [`under`], [`covered`] and
//! [`derived`] here, which name each such object by that typed id, and every id the guard asks
//! about comes back to the object id the engine keeps ([`object_id`]). The engine and the editor
//! keep object ids; only this boundary types them.

use kition_kdm::ObjectId;
use kition_kit::{CoveredAsk, CoveredAt, DerivedValues, Under};
use kition_table_file::TableFile;
use serde_json::Value;

/// The tool-id prefix the schema gives objects of type `ty`, if any.
fn prefix_of(ty: &str) -> Option<String> {
    let schema = kition_table_file::kdm::schema();
    let def = schema.type_def(ty).ok()?.tool_id.as_ref()?;
    (def.field == "$id" && !def.prefix.is_empty()).then(|| def.prefix.clone())
}

/// Every tool-id prefix the schema declares.
fn prefixes() -> impl Iterator<Item = String> {
    let schema = kition_table_file::kdm::schema();
    schema.types.keys().filter_map(|ty| prefix_of(ty)).collect::<Vec<_>>().into_iter()
}

/// Whether `text` already starts with a tool-id prefix the schema declares.
fn is_typed(text: &str) -> bool {
    prefixes().any(|prefix| text.starts_with(prefix.as_str()))
}

/// `id` as the guard reads it: the typed id of an object whose type has a tool id (live or
/// deleted), every other text as it is.
pub fn typed_id(file: &TableFile, id: &str) -> String {
    if id.is_empty() || is_typed(id) {
        return id.to_owned();
    }
    match file.kdm_state().object_type(&ObjectId::from_string(id.to_owned())).ok().as_deref().and_then(prefix_of) {
        Some(prefix) => format!("{prefix}{id}"),
        None => id.to_owned(),
    }
}

/// The object id inside a typed id; any other text as it is.
pub fn object_id(text: &str) -> &str {
    for prefix in prefixes() {
        if let Some(rest) = text.strip_prefix(prefix.as_str())
            && !rest.is_empty()
        {
            return rest;
        }
    }
    text
}

fn typed_value(file: &TableFile, value: &Value) -> Value {
    match value.as_str() {
        Some(text) => Value::String(typed_id(file, text)),
        None => value.clone(),
    }
}

fn object_value(value: &Value) -> Value {
    match value.as_str() {
        Some(text) => Value::String(object_id(text).to_owned()),
        None => value.clone(),
    }
}

/// [`kition_kit::KitDocument::under`]'s answer with every object named by its typed id.
pub fn under(file: &TableFile, mut under: Under) -> Under {
    for object in &mut under.objects {
        *object = typed_value(file, object);
    }
    for within in &mut under.within {
        within.parent = typed_value(file, &within.parent);
    }
    for order in &mut under.orders {
        order.parent = typed_value(file, &order.parent);
        for object in &mut order.objects {
            *object = typed_value(file, object);
        }
    }
    for premise in &mut under.premises {
        // Its paths (`values.<field id>`) stay: change sets name a map's keys as stored.
        premise.id = typed_value(file, &premise.id);
    }
    for content in &mut under.content {
        content.id = typed_value(file, &content.id);
    }
    under
}

/// The objects the guard asks about, by the object ids the engine keeps.
pub fn asks(asks: &[CoveredAsk]) -> Vec<CoveredAsk> {
    asks.iter().map(|ask| CoveredAsk { id: object_value(&ask.id), ..ask.clone() }).collect()
}

/// [`kition_kit::KitDocument::covered`]'s answer with every object named by its typed id, each
/// object asked about by the id the guard asked with (`asked`).
pub fn covered(file: &TableFile, asked: &[CoveredAsk], mut at: CoveredAt) -> CoveredAt {
    for object in &mut at.under {
        *object = typed_value(file, object);
    }
    for covered in &mut at.covered {
        covered.id =
            asked.iter().find(|ask| object_value(&ask.id) == covered.id).map_or_else(|| typed_value(file, &covered.id), |ask| ask.id.clone());
    }
    at
}

/// The ids the guard asks derived values of, by the object ids the engine keeps.
pub fn ids(ids: &[Value]) -> Vec<Value> {
    ids.iter().map(object_value).collect()
}

/// [`kition_kit::KitDocument::derived`]'s answer with every object named by its typed id.
pub fn derived(file: &TableFile, mut values: Vec<DerivedValues>) -> Vec<DerivedValues> {
    for value in &mut values {
        value.id = typed_value(file, &value.id);
    }
    values
}
