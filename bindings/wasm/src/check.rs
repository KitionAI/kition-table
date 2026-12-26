//! `file.check` (KHP A20, A38): what is wrong with a table document, as diagnostics with a
//! target and a fix command. The codes are catalogued in `agent/checks.json`, each with a fixture
//! in `conformance/` that reports it.
//!
//! Targets name the object by its typed id (`objectId`: `field:…`, `record:…`, `dashboard:…`),
//! a record's value with the value's path in it too (`path: "values.field:…"`), as the reads and
//! the commands name them. A fix is an agent's command as `<prefix>_run` takes it, given only when it
//! runs as it is and loses nothing. Where the right value is the author's to choose (a formula, a
//! required value, the number a word in a number field means) there is none: the message says which
//! command takes the value.

use std::collections::{BTreeMap, BTreeSet};

use kition_kit::diagnostics::{Diagnostic, ObjectRef, Severity, Target};

use crate::agent_ids::{Kind, of_local, typed};
use kition_table_file::{Field, Record, Table, TableFile, date_wall, formula_references};
use kition_table_import::parse::number_keeps;
use kition_time::Zone;
use serde_json::{Map, Value, json};

const FORMULA_ERROR: &str = "#ERROR:";

/// Field types whose values the engine derives; their values are never the author's.
const DERIVED: [&str; 8] = ["formula", "lookup", "rollup", "linkToRecord", "createdTime", "lastModifiedTime", "createdBy", "lastModifiedBy"];

/// A typed id, as a diagnostic's `objectId`.
fn object(id: Value) -> Option<ObjectRef> {
    id.as_str().map(|id| ObjectRef::Text(id.to_owned()))
}

fn field_target(file: &TableFile, field: &Field) -> Target {
    Target { object_id: object(of_local(file, Kind::Field, field.id)), ..Target::default() }
}

/// A record's value of a field: the record, and the value's path in it (`values.field:…`), as
/// the read and `record.set` name it.
fn cell_target(file: &TableFile, record: &Record, field: &Field) -> Target {
    Target {
        object_id: Some(ObjectRef::Text(typed(Kind::Record, &record.row_key))),
        path: of_local(file, Kind::Field, field.id).as_str().map(|id| format!("values.{id}")),
        ..Target::default()
    }
}

fn record_id(record: &Record) -> String {
    typed(Kind::Record, &record.row_key)
}

fn label(field: &Field) -> &str {
    if field.title.is_empty() { &field.name } else { &field.title }
}

fn blank(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.trim().is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        Some(_) => false,
    }
}

/// Whether `record.set` takes `value` for `field` of `record`: it refuses a record one of whose
/// required fields is left empty, whichever field it writes.
fn takes(fields: &[Field], record: &Record, field: &Field, value: &Value) -> bool {
    fields.iter().filter(|other| other.required).all(|other| {
        let written = if other.id == field.id { Some(value) } else { record.values.get(&other.name) };
        !matches!(written, None | Some(Value::Null)) && !written.and_then(Value::as_str).is_some_and(|text| text.trim().is_empty())
    })
}

fn option_id(options: &Map<String, Value>, key: &str) -> Option<i64> {
    match options.get(key)? {
        Value::Number(number) => number.as_i64().filter(|id| *id > 0),
        Value::String(text) => text.parse().ok().filter(|id: &i64| *id > 0),
        _ => None,
    }
}

/// Whether a field of the type holds `value` (every type holds nothing, `null`). A date is what
/// the grid shows as one and a filter compares as one ([`date_wall`]).
fn fits(field_type: &str, value: &Value) -> bool {
    value.is_null()
        || match field_type {
            "number" | "rating" => value.is_number(),
            "checkbox" => value.is_boolean(),
            "date" | "datetime" => date_wall(value, &Zone::default()).is_some(),
            "multiSelect" => value.as_array().is_some_and(|items| items.iter().all(Value::is_string)),
            "singleSelect" | "text" | "longText" | "url" => value.is_string(),
            _ => true,
        }
}

/// A value of the type that says what `value`, which the type does not hold, says: a number
/// written as text, a number or a flag as text, nothing for a blank one. `None` where only the
/// author can tell: a fix never drops what a cell holds.
fn converted(field_type: &str, value: &Value) -> Option<Value> {
    if blank(Some(value)) {
        return Some(Value::Null);
    }
    match field_type {
        "number" | "rating" => {
            let text = value.as_str().map(str::trim).filter(|text| number_keeps(text))?;
            text.parse().ok().and_then(serde_json::Number::from_f64).map(Value::Number)
        }
        "text" | "longText" | "url" | "singleSelect" if value.is_number() || value.is_boolean() => Some(Value::String(value.to_string())),
        _ => None,
    }
}

fn choices(field: &Field) -> Vec<String> {
    field
        .options
        .get("choices")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Names no record of a table has in its primary field, for the records that share one.
#[derive(Default)]
struct FreeNames {
    /// The primary field holds text.
    text: bool,
    /// The values the records have and the ones [`Self::after`] gave.
    taken: BTreeSet<String>,
    /// The number to try next after a value.
    next: BTreeMap<String, u64>,
}

impl FreeNames {
    fn of(primary: Option<&Field>, records: &[Record]) -> Self {
        let Some(primary) = primary.filter(|field| matches!(field.field_type.as_str(), "text" | "longText")) else { return Self::default() };
        let taken = records.iter().filter_map(|record| record.values.get(&primary.name)?.as_str().map(str::to_owned)).collect();
        Self { text: true, taken, next: BTreeMap::new() }
    }

    /// `name` with the first number from 2 after it that makes a name no record has, a different
    /// one each time.
    fn after(&mut self, name: Option<&str>) -> Option<String> {
        let name = name.filter(|_| self.text)?;
        let number = self.next.entry(name.to_owned()).or_insert(2);
        loop {
            let free = format!("{} {number}", name.trim_end());
            *number += 1;
            if self.taken.insert(free.clone()) {
                return Some(free);
            }
        }
    }
}

struct Checker<'f> {
    file: &'f TableFile,
    tables: &'f [Table],
    fields: &'f BTreeMap<i64, Vec<Field>>,
    found: Vec<Diagnostic>,
}

impl Checker<'_> {
    /// A field's typed id.
    fn field(&self, field: &Field) -> Value {
        of_local(self.file, Kind::Field, field.id)
    }

    /// A field's typed id as a key of a record's `values`.
    fn field_key(&self, field: &Field) -> String {
        self.field(field).as_str().unwrap_or_default().to_owned()
    }

    /// How an agent gives a record a value of `field`, for a message.
    fn set_value(&self, field: &Field) -> String {
        format!("set values[\"{}\"] with record.set {{records: [{{id, values}}]}}", self.field_key(field))
    }

    /// The field's options as an agent writes them, with `key` set to `value`.
    fn options_with(&self, field: &Field, key: &str, value: Value) -> Value {
        let mut options = crate::agent_read::options_json(self.file, &field.options);
        options.insert(key.to_owned(), value);
        Value::Object(options)
    }

    fn field_by_id(&self, field_id: i64) -> Option<&Field> {
        self.fields.values().flatten().find(|field| field.id == field_id)
    }

    fn table_exists(&self, table_id: i64) -> bool {
        self.tables.iter().any(|table| table.id == table_id)
    }

    /// Whether a link field reaches a live table.
    fn link_resolves(&self, field: &Field) -> bool {
        option_id(&field.options, "targetTable").is_some_and(|table| self.table_exists(table))
    }

    fn fields(&mut self, table: &Table, fields: &[Field]) {
        let names: BTreeSet<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        for field in fields {
            match field.field_type.as_str() {
                "linkToRecord" if !self.link_resolves(field) => {
                    let fallback = self.tables.first().map_or(table.id, |first| first.id);
                    self.found.push(
                        Diagnostic::new(
                            "table.broken-link",
                            Severity::Error,
                            format!(
                                "The link field \"{}\" of \"{}\" points at a table that does not exist; set options.targetTable to a table.",
                                label(field),
                                table.title
                            ),
                        )
                        .on(field_target(self.file, field))
                        .fix("field.set", Some(json!({ "id": self.field(field), "options": self.options_with(field, "targetTable", of_local(self.file, Kind::Table, fallback)) }))),
                    );
                }
                "lookup" | "rollup" => self.lookup(table, field),
                "formula" => {
                    let unknown: Vec<String> = formula_references(&field.formula).into_iter().filter(|name| !names.contains(name.as_str())).collect();
                    if !unknown.is_empty() {
                        self.found.push(
                            Diagnostic::new(
                                "table.formula-unknown-field",
                                Severity::Error,
                                format!(
                                    "The formula of \"{}\" in \"{}\" names fields that do not exist ({}); rewrite it with field.set {{id, formula}}.",
                                    label(field),
                                    table.title,
                                    unknown.join(", ")
                                ),
                            )
                            .on(field_target(self.file, field)),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn lookup(&mut self, table: &Table, field: &Field) {
        let link = option_id(&field.options, "linkField").and_then(|id| self.field_by_id(id));
        let problem = match link {
            None => Some("its link field does not exist"),
            Some(link) if link.field_type != "linkToRecord" || link.table_id != table.id => Some("its link field is not a link field of this table"),
            // A broken link is reported once, on the link field (table.broken-link).
            Some(link) if !self.link_resolves(link) => None,
            Some(link) => {
                let target_table = option_id(&link.options, "targetTable");
                let target = option_id(&field.options, "targetField");
                // A count rollup counts the linked records: it reads no field.
                let counts = field.field_type == "rollup" && field.options.get("aggregation").and_then(Value::as_str) == Some("count");
                match target.and_then(|id| self.field_by_id(id)) {
                    Some(target) if Some(target.table_id) == target_table => None,
                    None if target.is_none() && counts => None,
                    _ => Some("the field it reads does not exist in the linked table"),
                }
            }
        };
        if let Some(problem) = problem {
            self.found.push(
                Diagnostic::new(
                    "table.broken-lookup",
                    Severity::Error,
                    format!(
                        "The {} field \"{}\" of \"{}\" shows nothing: {problem}; set options.linkField and options.targetField, or delete the field.",
                        field.field_type,
                        label(field),
                        table.title
                    ),
                )
                .on(field_target(self.file, field))
                .fix("field.delete", Some(json!({ "id": self.field(field) }))),
            );
        }
    }

    fn records(&mut self, table: &Table, fields: &[Field], records: &[Record]) {
        let mut primaries: BTreeMap<String, String> = BTreeMap::new();
        let primary = fields.iter().find(|field| field.is_primary);
        let mut names = FreeNames::of(primary, records);
        for record in records {
            for field in fields {
                let value = record.values.get(&field.name);
                let derived = DERIVED.contains(&field.field_type.as_str());
                if field.field_type == "formula" {
                    if let Some(message) = value.and_then(Value::as_str).and_then(|text| text.strip_prefix(FORMULA_ERROR)) {
                        self.found.push(
                            Diagnostic::new(
                                "table.formula-error",
                                Severity::Error,
                                format!(
                                    "The formula of \"{}\" in \"{}\" fails on record {}:{message}; rewrite it with field.set {{id, formula}}.",
                                    label(field),
                                    table.title,
                                    record_id(record)
                                ),
                            )
                            .on(cell_target(self.file, record, field)),
                        );
                    }
                    continue;
                }
                if derived {
                    continue;
                }
                if let Some(value) = value.filter(|value| !fits(&field.field_type, value)) {
                    let mut found = Diagnostic::new(
                        "table.field-type-mismatch",
                        Severity::Error,
                        format!(
                            "Record {} of \"{}\" holds {} in the {} field \"{}\"; {}.",
                            record_id(record),
                            table.title,
                            value,
                            field.field_type,
                            label(field),
                            self.set_value(field)
                        ),
                    )
                    .on(cell_target(self.file, record, field));
                    if let Some(fixed) = converted(&field.field_type, value).filter(|fixed| takes(fields, record, field, fixed)) {
                        found = found
                            .fix("record.set", Some(json!({ "records": [{ "id": record_id(record), "values": { self.field_key(field): fixed } }] })));
                    }
                    self.found.push(found);
                    continue;
                }
                if field.field_type == "singleSelect" || field.field_type == "multiSelect" {
                    let known = choices(field);
                    let values: Vec<&str> = match value {
                        Some(Value::String(text)) if !text.is_empty() => vec![text.as_str()],
                        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
                        _ => Vec::new(),
                    };
                    let missing: Vec<&str> = values.into_iter().filter(|value| !known.iter().any(|choice| choice == value)).collect();
                    if !missing.is_empty() {
                        let mut all = known.clone();
                        all.extend(missing.iter().map(|value| (*value).to_owned()));
                        let mut options = crate::agent_read::options_json(self.file, &field.options);
                        let mut listed: Vec<Value> = options.get("choices").and_then(Value::as_array).cloned().unwrap_or_default();
                        listed.extend(missing.iter().map(|value| json!({ "name": value })));
                        options.insert("choices".into(), Value::Array(listed));
                        self.found.push(
                            Diagnostic::new(
                                "table.select-option-missing",
                                Severity::Warning,
                                format!(
                                    "Record {} of \"{}\" selects {} in \"{}\", which is not one of its options.",
                                    record_id(record),
                                    table.title,
                                    missing.join(", "),
                                    label(field)
                                ),
                            )
                            .on(cell_target(self.file, record, field))
                            .fix("field.set", Some(json!({ "id": self.field(field), "options": options }))),
                        );
                    }
                }
                if field.required && blank(value) {
                    self.found.push(
                        Diagnostic::new(
                            "table.required-empty",
                            Severity::Warning,
                            format!(
                                "Record {} of \"{}\" leaves the required field \"{}\" empty; {}.",
                                record_id(record),
                                table.title,
                                label(field),
                                self.set_value(field)
                            ),
                        )
                        .on(cell_target(self.file, record, field)),
                    );
                }
            }
            if let Some(primary) = primary {
                let value = record.values.get(&primary.name);
                if !blank(value) {
                    let key = value.map(Value::to_string).unwrap_or_default();
                    if let Some(first) = primaries.get(&key) {
                        let mut found = Diagnostic::new(
                            "table.duplicate-primary",
                            Severity::Warning,
                            format!(
                                "Records {first} and {} of \"{}\" have the same {} {key}, so links and lookups cannot tell them apart; in one of them, {}.",
                                record_id(record),
                                table.title,
                                label(primary),
                                self.set_value(primary)
                            ),
                        )
                        .on(cell_target(self.file, record, primary));
                        // A text is told apart by a number after it; what sets two numbers or
                        // dates apart is the author's to say, so those get the message alone.
                        let free = names.after(value.and_then(Value::as_str));
                        if let Some(free) = free.map(Value::String).filter(|free| takes(fields, record, primary, free)) {
                            found = found.fix(
                                "record.set",
                                Some(json!({ "records": [{ "id": record_id(record), "values": { self.field_key(primary): free } }] })),
                            );
                        }
                        self.found.push(found);
                    } else {
                        primaries.insert(key, record_id(record));
                    }
                }
            }
        }
    }
}

/// The document's diagnostics, errors first ([`kition_kit::diagnostics::report`] sorts the same).
pub fn check(file: &TableFile) -> Vec<Diagnostic> {
    let Ok(tables) = file.list_tables() else {
        return vec![Diagnostic::new("table.unreadable", Severity::Error, "The document's tables cannot be read.")];
    };
    let fields: BTreeMap<i64, Vec<Field>> = tables.iter().map(|table| (table.id, file.list_fields(table.id).unwrap_or_default())).collect();
    let mut checker = Checker { file, tables: &tables, fields: &fields, found: Vec::new() };
    for table in &tables {
        let table_fields = fields.get(&table.id).map(Vec::as_slice).unwrap_or_default();
        checker.fields(table, table_fields);
        let records = file.list_records(table.id).unwrap_or_default();
        checker.records(table, table_fields, &records);
    }
    for dashboard in file.list_dashboards().unwrap_or_default() {
        let Some(config) = dashboard.config.as_object() else { continue };
        if !config.contains_key("sourceTable") || option_id(config, "sourceTable").is_some_and(|table| checker.table_exists(table)) {
            continue;
        }
        let mut found = Diagnostic::new(
            "table.dashboard-missing-table",
            Severity::Error,
            format!("The dashboard \"{}\" reads a table that does not exist; set its sourceTable to a table.", dashboard.name),
        )
        .on(Target { object_id: Some(ObjectRef::Text(typed(Kind::Dashboard, &dashboard.id))), ..Target::default() });
        if let Some(first) = tables.first() {
            found = found.fix(
                "dashboard.set",
                Some(json!({ "id": typed(Kind::Dashboard, &dashboard.id), "sourceTable": of_local(file, Kind::Table, first.id) })),
            );
        }
        checker.found.push(found);
    }
    let mut found = checker.found;
    found.sort_by_key(|diagnostic| diagnostic.severity);
    found
}
