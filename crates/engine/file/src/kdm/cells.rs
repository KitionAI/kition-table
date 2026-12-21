//! What a record's cells and a field's choices hold in the document, and the plain values
//! readers and writers see.
//!
//! Most cells hold their value (`Record.cells`, keyed by field object id). Three kinds of field
//! keep their content in objects, so concurrent edits merge inside it:
//!
//! - A select's options are `Choice` objects (`{name, color}`, the color one of the editor's named
//!   tones, `{"preset": "green"}`) its `Field.choices` lists in
//!   order. A `singleSelect` cell holds a choice id, a `multiSelect` cell a list of choice ids, so
//!   renaming an option renames it in every cell, and two KDM states adding options both keep
//!   theirs. A value that names no option of the field is a choice the field does not list (an
//!   "unlisted" choice, which is what a removed option becomes): its cells keep showing it, and the
//!   kit's check reports it (`table.select-option-missing`). Values that are no text (a number
//!   written to a select) are stored as they are.
//! - A `longText` cell holds the id of a `CellText` object (`{record, field, text}`), whose `text`
//!   merges per character: two KDM states typing in one cell both keep their typing.
//! - A field's AI prompt is its `aiPrompt` text.
//!
//! Two kinds of value are stored in the shape every kit stores them (`KitModel` M30, `KitLinks`
//! LR-S1): an attachment as an asset reference ([`crate::assets::attachment_to_stored`]), and a
//! document link (a path) as a `kdm.Link`, `{"kind": "link", "target": {"path": ...}}`.
//!
//! Readers ([`decode`]) answer the plain values (option names, the text); writers give plain
//! values and [`Encoder`] stores them. The index, the API and the editor only see
//! plain values, and a field's options in the index list its choices by name
//! (`options.choices`, and `options.choiceTones` by name for the colors, each `{"preset": "<tone>"}`).

use std::collections::HashMap;

use kition_kdm::{KdmState, ObjectId, Tx};
use serde_json::{Map, Value, json};

use super::model::{CELL_TEXT, CHOICE, Listing, is_a, require, string};
use crate::{Result, TableFileError};

/// How a field's cells are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// The value itself.
    Plain,
    /// A choice id (`singleSelect`).
    Single,
    /// A list of choice ids (`multiSelect`).
    Multi,
    /// A `CellText` id (`longText`).
    LongText,
    /// Asset references (`attachment`).
    Attachment,
    /// A `kdm.Link` (`documentLink`).
    DocumentLink,
}

impl CellKind {
    pub fn of(field_type: &str) -> Self {
        match field_type {
            "singleSelect" => Self::Single,
            "multiSelect" => Self::Multi,
            "longText" => Self::LongText,
            "attachment" => Self::Attachment,
            "documentLink" => Self::DocumentLink,
            _ => Self::Plain,
        }
    }

    pub fn is_select(self) -> bool {
        matches!(self, Self::Single | Self::Multi)
    }
}

/// Whether a field of `field_type` lists its choices in its options even when it has none.
pub fn always_lists_choices(field_type: &str) -> bool {
    CellKind::of(field_type).is_select()
}

/// One of a field's choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceData {
    pub id: ObjectId,
    pub name: String,
    /// The name of its tone (the stored `{"preset": name}`); `None` when it has no color.
    pub color: Option<String>,
}

/// The tone a stored color names: the `preset` of `{"preset": name}`.
fn stored_tone(value: &Value) -> Option<String> {
    value.get("preset").and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_owned)
}

/// A color as the document stores it and readers see it: `{"preset": name}`.
pub fn tone_value(name: &str) -> Value {
    json!({ "preset": name })
}

/// The colours the kit's choices, columns and widgets take, `{"preset": "<name>"}`: one palette,
/// each a name of the shared `kdm.Color` presets.
pub const TONES: [&str; 6] = ["green", "blue", "yellow", "red", "purple", "gray"];

/// A choice's color as writers give it, at `at`: [`tone_param`], one of [`TONES`].
fn choice_tone(value: &Value, at: &str) -> Result<Option<String>> {
    named_tone(value, at, "a choice's", &TONES)
}

/// Refuses options whose `columnTone` is not `{"preset": "<name>"}` with one of [`TONES`]
/// (`null` is none). Options are otherwise unchanged.
pub fn check_column_tone(options: &Value) -> Result<()> {
    if let Some(tone) = options.get("columnTone") {
        named_tone(tone, "options.columnTone", "a column's", &TONES)?;
    }
    Ok(())
}

/// A color as writers give it, at `at`: [`tone_param`], and its tone one of `tones` (`whose`
/// names the palette in the error).
pub fn named_tone(value: &Value, at: &str, whose: &str, tones: &[&str]) -> Result<Option<String>> {
    let tone = tone_param(value, at)?;
    if let Some(name) = &tone
        && !tones.contains(&name.as_str())
    {
        return Err(TableFileError::invalid(format!(
            "{at}.preset is {}; {whose} tone is one of {}",
            json!(name),
            tones.iter().map(|tone| format!("\"{tone}\"")).collect::<Vec<_>>().join(", ")
        )));
    }
    Ok(tone)
}

/// A color as writers give it, at `at` (for the error): `{"preset": "<tone>"}`, or `null` for
/// none. A bare name, or anything else, is [`TableFileError::Invalid`] saying how to write it.
pub fn tone_param(value: &Value, at: &str) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::Object(map) if map.len() == 1 && map.get("preset").and_then(Value::as_str).is_some_and(|name| !name.trim().is_empty()) => {
            Ok(map.get("preset").and_then(Value::as_str).map(|name| name.trim().to_owned()))
        }
        Value::String(name) => Err(TableFileError::invalid(format!(
            "{at} takes a colour as {{\"preset\": \"<tone>\"}}, got the bare string {value}; write {{\"preset\": {}}}",
            json!(name.trim())
        ))),
        other => Err(TableFileError::invalid(format!("{at} takes a colour as {{\"preset\": \"<tone>\"}} or null, got {other}"))),
    }
}

/// The choices `Field.choices` lists, in order (live and first occurrence only).
pub fn listed_choices(kdm_state: &KdmState, field: &ObjectId) -> Result<Vec<ChoiceData>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for id in kdm_state.list(field, "choices")? {
        if !seen.insert(id.clone()) || !kdm_state.object_type(&id).is_ok_and(|ty| ty == CHOICE) {
            continue;
        }
        out.push(ChoiceData {
            name: kdm_state.get(&id, "name")?.as_str().unwrap_or_default().to_owned(),
            color: stored_tone(&kdm_state.get(&id, "color")?),
            id,
        });
    }
    Ok(out)
}

/// A field's options as readers see them: the stored options with `choices` (the listed choices'
/// names, in order) and, when any choice has a color, `choiceTones` (color by name, each
/// `{"preset": "<tone>"}`). A select
/// field always has `choices`; another field only when it lists some.
pub fn options_with_choices(stored: &Value, field_type: &str, choices: &[ChoiceData]) -> Value {
    if choices.is_empty() && !always_lists_choices(field_type) {
        return stored.clone();
    }
    let mut options = match stored {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    options.insert("choices".into(), Value::Array(choices.iter().map(|choice| json!(choice.name)).collect()));
    let tones: Map<String, Value> =
        choices.iter().filter_map(|choice| choice.color.as_ref().map(|color| (choice.name.clone(), tone_value(color)))).collect();
    if !tones.is_empty() {
        options.insert("choiceTones".into(), Value::Object(tones));
    }
    Value::Object(options)
}

/// The plain value of a stored cell: option names for the choices it names, the text of the
/// `CellText` it names. Whatever the field's type, so a cell written under another type (by a
/// KDM state that had not seen a type change yet) still reads as its value. A stored value that
/// names no choice or text is answered as it is.
pub fn decode(kdm_state: &KdmState, raw: &Value) -> Value {
    match raw {
        Value::Array(items) => Value::Array(items.iter().map(|item| choice_name(kdm_state, item)).collect()),
        Value::String(text) => {
            let id = ObjectId::from_string(text.clone());
            match kdm_state.object_type(&id).as_deref() {
                Ok(CHOICE) => kdm_state.get(&id, "name").unwrap_or(Value::Null),
                Ok(CELL_TEXT) => Value::String(kdm_state.text(&id, "text").unwrap_or_default()),
                _ => raw.clone(),
            }
        }
        other => plain(other),
    }
}

fn choice_name(kdm_state: &KdmState, raw: &Value) -> Value {
    match raw.as_str().map(ObjectId::from_string) {
        Some(id) if kdm_state.object_type(&id).is_ok_and(|ty| ty == CHOICE) => kdm_state.get(&id, "name").unwrap_or(Value::Null),
        _ => plain(raw),
    }
}

/// The plain value of a stored value that names no object: the attachment value of an asset
/// reference, the path of a `kdm.Link`, else the value itself.
fn plain(raw: &Value) -> Value {
    crate::assets::attachment_from_stored(raw).or_else(|| link_path(raw)).unwrap_or_else(|| raw.clone())
}

/// The kinds of a `kdm.Link` (`KitLinks` LR-S1).
const LINK_KINDS: [&str; 4] = ["link", "embed", "card", "media"];

/// The stored form of a document link cell's value: a path (a text that is not empty) as a
/// `kdm.Link` to it; any other value as it is.
pub fn link_to_stored(value: &Value) -> Value {
    match value {
        Value::String(path) if !path.is_empty() => json!({ "kind": "link", "target": { "path": path } }),
        other => other.clone(),
    }
}

/// What a stored `kdm.Link` names, as a document link cell reads it: its target's path, else its
/// name or web address. `None` for a value that is no link.
fn link_path(raw: &Value) -> Option<Value> {
    let map = raw.as_object()?;
    let kind = map.get("kind")?.as_str()?;
    if !LINK_KINDS.contains(&kind) {
        return None;
    }
    let target = map.get("target")?.as_object()?;
    ["path", "name", "url"].iter().find_map(|key| target.get(*key).filter(|value| value.is_string()).cloned())
}

/// The stored form of an attachment cell's value: each attachment value that names bytes by hash
/// as its asset reference; the others as they are.
pub fn attachments_to_stored(value: &Value) -> Value {
    let one = |item: &Value| crate::assets::attachment_to_stored(item).unwrap_or_else(|| item.clone());
    match value {
        Value::Array(items) => Value::Array(items.iter().map(one).collect()),
        Value::Object(_) => one(value),
        other => other.clone(),
    }
}

/// The `CellText` objects a stored cell names (none for other fields).
pub fn cell_text_of(kdm_state: &KdmState, raw: &Value) -> Option<ObjectId> {
    raw.as_str().map(ObjectId::from_string).filter(|id| kdm_state.object_type(id).is_ok_and(|ty| ty == CELL_TEXT))
}

/// The texts a write may edit, read from the KDM state before its transaction (a transaction reads
/// a text's length, not its characters): a write that knows a text's characters changes only the
/// part that differs, so concurrent typing elsewhere in it stays; one that does not replaces it.
#[derive(Debug, Clone, Default)]
pub struct Texts(HashMap<(ObjectId, &'static str), String>);

impl Texts {
    /// The `CellText`s of `records`' cells.
    pub fn of_records<'a>(kdm_state: &KdmState, records: impl IntoIterator<Item = &'a ObjectId>) -> Self {
        let mut texts = Self::default();
        for record in records {
            for (_, raw) in kdm_state.map_entries(record, "values").unwrap_or_default() {
                if let Some(id) = cell_text_of(kdm_state, &raw) {
                    texts.read(kdm_state, &id, "text");
                }
            }
        }
        texts
    }

    /// Adds the text `field` of `id`.
    pub fn read(&mut self, kdm_state: &KdmState, id: &ObjectId, field: &'static str) {
        if let Ok(text) = kdm_state.text(id, field) {
            self.0.insert((id.clone(), field), text);
        }
    }

    pub fn get(&self, id: &ObjectId, field: &'static str) -> Option<&str> {
        self.0.get(&(id.clone(), field)).map(String::as_str)
    }
}

/// Makes the text `field` of `id` read `now`. When `texts` knows what it reads now (and the
/// transaction has not changed its length), only the changed middle is deleted and inserted;
/// otherwise the whole text is replaced. Answers whether anything was written.
pub fn write_text(tx: &mut Tx<'_>, id: &ObjectId, field: &'static str, texts: &Texts, now: &str) -> Result<bool> {
    let len = tx.text_len(id, field)?;
    let was = texts.get(id, field).filter(|was| was.chars().count() == len);
    let Some(was) = was else {
        if len == 0 && now.is_empty() {
            return Ok(false);
        }
        if len > 0 {
            tx.text_delete(id, field, 0, len)?;
        }
        if !now.is_empty() {
            tx.text_insert(id, field, 0, now)?;
        }
        return Ok(true);
    };
    if was == now {
        return Ok(false);
    }
    let a: Vec<char> = was.chars().collect();
    let b: Vec<char> = now.chars().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix =
        a.get(prefix..).unwrap_or_default().iter().rev().zip(b.get(prefix..).unwrap_or_default().iter().rev()).take_while(|(x, y)| x == y).count();
    let removed = a.len() - prefix - suffix;
    if removed > 0 {
        tx.text_delete(id, field, prefix, removed)?;
    }
    let inserted: String = b.get(prefix..b.len() - suffix).unwrap_or_default().iter().collect();
    if !inserted.is_empty() {
        tx.text_insert(id, field, prefix, &inserted)?;
    }
    Ok(true)
}

/// A field's choices in a transaction: its options (`choices`) in order, then the values it does
/// not list (`otherChoices`), each live and once.
fn field_choices(tx: &Tx<'_>, field: &ObjectId) -> Result<(Vec<ObjectId>, Vec<ObjectId>)> {
    let listed = Listing::read(tx, field, "choices")?.ids();
    let unlisted = Listing::read(tx, field, "otherChoices")?.ids().into_iter().filter(|id| !listed.contains(id)).collect();
    Ok((listed, unlisted))
}

/// A choice as options name it: its name, and its tone's name (`None`: none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedChoice {
    pub name: String,
    pub color: Option<String>,
}

/// Takes the choices out of options as writers give them: `choices` is a list of names or of
/// `{name, color}` objects, and `choiceTones` gives colors by name; a color is
/// `{"preset": "<tone>"}` ([`tone_param`]: a bare name is refused). Answers the options left
/// (`null` when nothing is left) and the choices; options are replaced whole, so options without
/// `choices` name none.
pub fn split_choices(options: &Value) -> Result<(Value, Vec<WantedChoice>)> {
    let Value::Object(map) = options else {
        return Ok((options.clone(), Vec::new()));
    };
    let mut rest = map.clone();
    let tones = rest.remove("choiceTones").and_then(|tones| tones.as_object().cloned()).unwrap_or_default();
    let items = match rest.remove("choices") {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    let mut wanted = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let (name, own) = match item {
            Value::String(name) => (name.clone(), None),
            Value::Object(object) => {
                let Some(name) = object.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let own = match object.get("color") {
                    Some(color) => choice_tone(color, &format!("options.choices[{index}].color"))?,
                    None => None,
                };
                (name.to_owned(), own)
            }
            Value::Number(_) | Value::Bool(_) => (crate::json::to_text(item), None),
            _ => continue,
        };
        let color = match own {
            Some(color) => Some(color),
            None => match tones.get(&name) {
                Some(tone) => choice_tone(tone, &format!("options.choiceTones[{}]", json!(name)))?,
                None => None,
            },
        };
        wanted.push(WantedChoice { name, color });
    }
    Ok((if rest.is_empty() && !map.is_empty() { Value::Null } else { Value::Object(rest) }, wanted))
}

/// Makes `field` list `wanted`, in order. A wanted name the field has a choice of (listed first,
/// else unlisted) keeps that choice; a wanted name at the place of a listed choice no wanted name
/// kept renames that choice (an option renamed in place keeps its cells); the other names are new
/// choices. Listed choices nobody wants are no longer listed: the cells holding them keep showing
/// them. Colors are written where given.
pub fn write_choices(tx: &mut Tx<'_>, field: &ObjectId, wanted: &[WantedChoice]) -> Result<()> {
    require(tx, field, super::model::FIELD)?;
    let (listed, unlisted) = field_choices(tx, field)?;
    let mut taken: Vec<bool> = vec![false; listed.len()];
    let mut taken_unlisted: Vec<bool> = vec![false; unlisted.len()];
    let mut chosen: Vec<Option<ObjectId>> = vec![None; wanted.len()];
    // Same name, listed.
    for (slot, choice) in chosen.iter_mut().zip(wanted) {
        for (index, id) in listed.iter().enumerate() {
            if !taken.get(index).copied().unwrap_or(true) && string(tx, id, "name")? == choice.name {
                taken[index] = true;
                *slot = Some(id.clone());
                break;
            }
        }
    }
    // Same name, unlisted: listed again.
    for (slot, choice) in chosen.iter_mut().zip(wanted) {
        if slot.is_some() {
            continue;
        }
        for (index, id) in unlisted.iter().enumerate() {
            if !taken_unlisted.get(index).copied().unwrap_or(true) && string(tx, id, "name")? == choice.name {
                taken_unlisted[index] = true;
                *slot = Some(id.clone());
                break;
            }
        }
    }
    // Renamed in place.
    for (index, (slot, choice)) in chosen.iter_mut().zip(wanted).enumerate() {
        if slot.is_some() {
            continue;
        }
        if let Some(id) = listed.get(index)
            && !taken.get(index).copied().unwrap_or(true)
        {
            taken[index] = true;
            tx.set(id, "name", json!(choice.name))?;
            *slot = Some(id.clone());
        }
    }
    // New.
    for (slot, choice) in chosen.iter_mut().zip(wanted) {
        if slot.is_none() {
            *slot = Some(create_choice(tx, field, &choice.name)?);
        }
    }
    let order: Vec<ObjectId> = chosen.into_iter().flatten().collect();
    // Colors.
    for (id, choice) in order.iter().zip(wanted) {
        let value = choice.color.as_deref().map_or(Value::Null, tone_value);
        if tx.get(id, "color")? != value {
            tx.set(id, "color", value)?;
        }
    }
    // The lists: what is no longer wanted moves to the other choices, what is listed again leaves
    // them; then the options are put in order.
    let items = tx.list_items(field, "choices")?;
    let mut dropped: Vec<ObjectId> = Vec::new();
    for (index, item) in items.iter().enumerate().rev() {
        if !order.contains(item) {
            tx.list_remove(field, "choices", index)?;
            if !dropped.contains(item) {
                dropped.push(item.clone());
            }
        }
    }
    let others = tx.list_items(field, "otherChoices")?;
    for (index, item) in others.iter().enumerate().rev() {
        if order.contains(item) {
            tx.list_remove(field, "otherChoices", index)?;
        }
    }
    for item in dropped.iter().rev() {
        if tx.exists(item) && !others.contains(item) {
            let len = tx.list_items(field, "otherChoices")?.len();
            tx.list_insert(field, "otherChoices", len, item)?;
        }
    }
    let present = tx.list_items(field, "choices")?;
    for id in &order {
        if !present.contains(id) {
            let len = tx.list_items(field, "choices")?.len();
            tx.list_insert(field, "choices", len, id)?;
        }
    }
    let raw = tx.list_items(field, "choices")?;
    super::model::place_items(tx, field, "choices", raw, &order, None)?;
    Ok(())
}

/// A new choice of `field`, one of its other choices (not one of its options) until listed.
fn create_choice(tx: &mut Tx<'_>, field: &ObjectId, name: &str) -> Result<ObjectId> {
    let mut values = Map::new();
    values.insert("name".into(), json!(name));
    let id = tx.create_with_id(CHOICE, &crate::ids::object(), values)?;
    let len = tx.list_items(field, "otherChoices")?.len();
    tx.list_insert(field, "otherChoices", len, &id)?;
    Ok(id)
}

/// Stores plain cell values in a transaction: it finds a field's choices once per write and makes
/// the choices and texts the values need.
#[derive(Default)]
pub struct Encoder {
    /// Each field's choices by name: listed first, then unlisted.
    choices: HashMap<ObjectId, Vec<(String, ObjectId)>>,
}

impl Encoder {
    /// The id of `field`'s choice named `name`, made (unlisted) when it has none.
    fn choice(&mut self, tx: &mut Tx<'_>, field: &ObjectId, name: &str) -> Result<ObjectId> {
        if !self.choices.contains_key(field) {
            let (listed, unlisted) = field_choices(tx, field)?;
            let mut named = Vec::with_capacity(listed.len() + unlisted.len());
            for id in listed.into_iter().chain(unlisted) {
                named.push((string(tx, &id, "name")?, id));
            }
            self.choices.insert(field.clone(), named);
        }
        if let Some((_, id)) = self.choices.get(field).and_then(|named| named.iter().find(|(known, _)| known == name)) {
            return Ok(id.clone());
        }
        let id = create_choice(tx, field, name)?;
        self.choices.entry(field.clone()).or_default().push((name.to_owned(), id.clone()));
        Ok(id)
    }

    /// The value to store for the plain `value` (not `null`) of `field`'s cell of `record`, which
    /// holds `current` now: what the cell should hold (unchanged when it is `current`). A long
    /// text's characters are written into its `CellText` (made when the cell has none).
    #[allow(clippy::too_many_arguments, reason = "the cell's place, its kind, its value before and after, and the texts read first")]
    pub fn encode(
        &mut self,
        tx: &mut Tx<'_>,
        record: &ObjectId,
        field: &ObjectId,
        kind: CellKind,
        current: &Value,
        value: &Value,
        texts: &Texts,
    ) -> Result<Value> {
        match kind {
            CellKind::Plain => Ok(value.clone()),
            CellKind::Attachment => Ok(attachments_to_stored(value)),
            CellKind::DocumentLink => Ok(link_to_stored(value)),
            CellKind::Single => match value {
                Value::String(name) if !name.is_empty() => Ok(json!(self.choice(tx, field, name)?.as_str())),
                other => Ok(other.clone()),
            },
            CellKind::Multi => match value {
                Value::Array(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        out.push(match item {
                            Value::String(name) if !name.is_empty() => json!(self.choice(tx, field, name)?.as_str()),
                            other => other.clone(),
                        });
                    }
                    Ok(Value::Array(out))
                }
                other => Ok(other.clone()),
            },
            CellKind::LongText => {
                let Value::String(text) = value else {
                    return Ok(value.clone());
                };
                if let Some(id) = own_text(tx, record, field, current) {
                    write_text(tx, &id, "text", texts, text)?;
                    return Ok(current.clone());
                }
                if text.is_empty() {
                    return Ok(value.clone());
                }
                let mut values = Map::new();
                values.insert("record".into(), json!(record.as_str()));
                values.insert("field".into(), json!(field.as_str()));
                let id = tx.create_with_id(CELL_TEXT, &crate::ids::object(), values)?;
                tx.text_insert(&id, "text", 0, text)?;
                Ok(json!(id.as_str()))
            }
        }
    }
}

/// Allocate storage only for a real edit to an as-yet unmaterialized text.
pub(crate) fn prepare_live_texts(tx: &mut Tx<'_>, record: &ObjectId, values: &Map<String, Value>) -> Result<()> {
    for (key, value) in values {
        if value.as_str().is_none_or(str::is_empty) {
            continue;
        }
        let field = ObjectId::from_string(key);
        if super::words::field_type_of(&tx.get(&field, "kind")?) != "longText" {
            continue;
        }
        let current = tx.map_get(record, "values", key)?;
        if own_text(tx, record, &field, &current).is_some() {
            continue;
        }
        let id = live_text_id(record, key);
        let mut fields = Map::new();
        fields.insert("record".into(), json!(record.as_str()));
        fields.insert("field".into(), json!(key));
        tx.create_with_id(CELL_TEXT, &id, fields)?;
        tx.map_set(record, "values", key, json!(id.as_str()))?;
    }
    Ok(())
}

/// The id of the `CellText` [`prepare_live_texts`] makes for `record`'s text of the field `key`:
/// derived from the two ([`ObjectId::derived`]), so two sessions that make it at once make the
/// same object.
fn live_text_id(record: &ObjectId, key: &str) -> ObjectId {
    ObjectId::derived(CELL_TEXT, &format!("{}/{key}", record.as_str()))
}

/// The `CellText` a stored cell names when it is this record's text of this field.
fn own_text(tx: &Tx<'_>, record: &ObjectId, field: &ObjectId, current: &Value) -> Option<ObjectId> {
    let id = current.as_str().map(ObjectId::from_string)?;
    if !is_a(tx, &id, CELL_TEXT) {
        return None;
    }
    let names =
        |key: &str, wanted: &ObjectId| tx.get(&id, key).ok().and_then(|value| value.as_str().map(ObjectId::from_string)).as_ref() == Some(wanted);
    (names("record", record) && names("field", field)).then_some(id)
}

/// The `CellText` a stored cell names, if any (in a transaction).
pub fn cell_text_in(tx: &Tx<'_>, raw: &Value) -> Option<ObjectId> {
    raw.as_str().map(ObjectId::from_string).filter(|id| is_a(tx, id, CELL_TEXT))
}

/// The plain value of a stored cell in a transaction: what [`decode`] answers. A long text whose
/// characters `texts` does not know is [`TableFileError::Invalid`].
pub fn decode_in(tx: &Tx<'_>, raw: &Value, texts: &Texts) -> Result<Value> {
    let name = |raw: &Value| -> Result<Value> {
        match raw.as_str().map(ObjectId::from_string) {
            Some(id) if is_a(tx, &id, CHOICE) => Ok(tx.get(&id, "name")?),
            _ => Ok(plain(raw)),
        }
    };
    match raw {
        Value::Array(items) => Ok(Value::Array(items.iter().map(name).collect::<Result<Vec<_>>>()?)),
        Value::String(_) => match cell_text_in(tx, raw) {
            Some(id) => {
                let text = texts.get(&id, "text").ok_or_else(|| TableFileError::invalid("the long text of a cell was not read before the write"))?;
                Ok(json!(text))
            }
            None => name(raw),
        },
        other => Ok(plain(other)),
    }
}

/// Every choice of `field`, listed or not: its options in order, then its other choices.
pub fn all_choices(kdm_state: &KdmState, field: &ObjectId) -> Vec<ObjectId> {
    let mut ids: Vec<ObjectId> = Vec::new();
    for list in ["choices", "otherChoices"] {
        for id in kdm_state.list(field, list).unwrap_or_default() {
            if !ids.contains(&id) && kdm_state.object_type(&id).is_ok_and(|ty| ty == CHOICE) {
                ids.push(id);
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_text_id_is_a_derived_id_in_the_compact_form() {
        let record = ObjectId::new();
        let id = live_text_id(&record, "fld");
        assert_eq!(id.as_str().len(), 22, "{id:?}");
        assert!(ObjectId::is_minted_form(id.as_str()), "{id:?}");
        assert_eq!(id, live_text_id(&record, "fld"), "the same record and field give the same id");
        assert_ne!(id, live_text_id(&record, "other"));
        assert_ne!(id, live_text_id(&ObjectId::new(), "fld"));
    }

    #[test]
    fn a_choice_colour_is_a_preset_and_a_bare_name_is_refused() {
        let (_, wanted) = split_choices(&json!({
            "choices": ["Open", { "name": "Done", "color": { "preset": "green" } }],
            "choiceTones": { "Open": { "preset": "red" } },
        }))
        .unwrap();
        assert_eq!(
            wanted,
            vec![WantedChoice { name: "Open".into(), color: Some("red".into()) }, WantedChoice { name: "Done".into(), color: Some("green".into()) }]
        );
        let refused = |options: Value| match split_choices(&options) {
            Err(TableFileError::Invalid(message)) => message,
            other => panic!("{options} was not refused: {other:?}"),
        };
        let bare = refused(json!({ "choices": ["Open"], "choiceTones": { "Open": "red" } }));
        assert!(bare.contains("options.choiceTones[\"Open\"]") && bare.contains(r#"{"preset": "red"}"#), "{bare}");
        let own = refused(json!({ "choices": [{ "name": "Done", "color": "green" }] }));
        assert!(own.contains("options.choices[0].color"), "{own}");
        let unknown = refused(json!({ "choices": ["Open"], "choiceTones": { "Open": { "preset": "lime" } } }));
        assert!(unknown.contains("\"gray\""), "{unknown}");
        let (_, none) = split_choices(&json!({ "choices": ["Open"], "choiceTones": { "Open": null } })).unwrap();
        assert_eq!(none[0].color, None);
    }

    #[test]
    fn a_column_tone_is_a_preset_of_the_column_palette() {
        assert!(check_column_tone(&json!({ "columnTone": { "preset": "blue" } })).is_ok());
        assert!(check_column_tone(&json!({ "description": "no tone" })).is_ok());
        let refused = |options: Value| match check_column_tone(&options) {
            Err(TableFileError::Invalid(message)) => message,
            other => panic!("{options} was not refused: {other:?}"),
        };
        let bare = refused(json!({ "columnTone": "blue" }));
        assert!(bare.contains("options.columnTone") && bare.contains(r#"{"preset": "blue"}"#), "{bare}");
        let unknown = refused(json!({ "columnTone": { "preset": "lime" } }));
        assert!(unknown.contains("\"gray\""), "{unknown}");
    }
}
