//! View configuration: nested filter trees, sorts, groups, and per-view
//! field layout.

use std::collections::HashMap;

use kition_kdm::{ObjectId, Origin};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::index::Index;
use crate::kdm::commit::view_object;
use crate::kdm::model;
use crate::source::ViewPatch;
use crate::{Result, TableFile, TableFileError};

/// The view config keys the filter tree, sorts, and groups are kept under.
const FILTER_TREE_KEY: &str = "filterTree";
const SORTS_KEY: &str = "sorts";
const GROUPS_KEY: &str = "groups";
/// The hidden columns (`View.hiddenFields`, which `tableView.setField`'s visibility writes too).
const HIDDEN_KEY: &str = "hiddenFieldNames";

/// A new view config that keeps the sorts, groups and hidden columns of `current` unless it
/// names its own:
/// a config written without them (an agent's `tableView.set`) keeps them. The editor names
/// its own, an empty list included.
pub(crate) fn keep_orderings(current: &Map<String, Value>, config: &Value) -> Result<Value> {
    let mut parsed = match config {
        Value::String(raw) if !raw.trim().is_empty() => match serde_json::from_str(raw) {
            Ok(value) => value,
            Err(_) => return Ok(config.clone()),
        },
        other => other.clone(),
    };
    if let Value::Object(map) = &mut parsed {
        for key in [SORTS_KEY, GROUPS_KEY, HIDDEN_KEY] {
            if !map.contains_key(key)
                && let Some(kept) = current.get(key)
            {
                map.insert(key.to_owned(), kept.clone());
            }
        }
    }
    Ok(parsed)
}

fn field_names_by_id(index: &Index, table_id: i64) -> HashMap<i64, String> {
    index.fields(table_id).map(|row| (row.field.id, row.field.name.clone())).collect()
}

fn field_ids_by_name(index: &Index, table_id: i64) -> HashMap<String, i64> {
    index.fields(table_id).map(|row| (row.field.name.clone(), row.field.id)).collect()
}

/// A config entry's field: by `fieldName` when it names a live field, else its `fieldId`.
fn config_field_id(item: &Value, ids: &HashMap<String, i64>) -> i64 {
    item.get("fieldName")
        .and_then(Value::as_str)
        .and_then(|name| ids.get(name).copied())
        .or_else(|| item.get("fieldId").and_then(Value::as_i64))
        .unwrap_or(0)
}

/// A filter tree in the table editor's form: `{id, kind: "group", conjunction, children}` and
/// `{id, kind: "condition", fieldName, operator, value}`, plus the field's integer id.
fn tree_to_config(tree: &FilterTree, names: &HashMap<i64, String>) -> Value {
    let children: Vec<Value> = tree
        .children
        .iter()
        .filter_map(|child| match (&child.group, &child.condition) {
            (Some(group), _) => Some(tree_to_config(group, names)),
            (None, Some(rule)) => Some(json!({
                "id": crate::ids::uuid().to_string(),
                "kind": "condition",
                "fieldName": names.get(&rule.field_id).cloned().unwrap_or_default(),
                "fieldId": rule.field_id,
                "operator": rule.operator,
                "value": rule.value,
            })),
            (None, None) => None,
        })
        .collect();
    json!({
        "id": crate::ids::uuid().to_string(),
        "kind": "group",
        "conjunction": normalize_conjunction(&tree.conjunction),
        "children": children,
    })
}

/// The API form of a config's filter tree; `None` when it holds no group.
fn tree_from_config(value: &Value, ids: &HashMap<String, i64>) -> Option<FilterTree> {
    if value.get("kind").and_then(Value::as_str) != Some("group") {
        return None;
    }
    let children = value
        .get("children")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|child| match child.get("kind").and_then(Value::as_str) {
            Some("group") => tree_from_config(child, ids).map(|group| FilterTreeChild { group: Some(Box::new(group)), condition: None }),
            Some("condition") => Some(FilterTreeChild {
                group: None,
                condition: Some(FilterRule {
                    field_id: config_field_id(child, ids),
                    operator: child.get("operator").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    value: child.get("value").cloned().unwrap_or(Value::Null),
                }),
            }),
            _ => None,
        })
        .collect();
    Some(FilterTree { conjunction: normalize_conjunction(value.get("conjunction").and_then(Value::as_str).unwrap_or_default()).to_owned(), children })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FilterTree {
    #[serde(default)]
    pub conjunction: String,
    #[serde(default)]
    pub children: Vec<FilterTreeChild>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FilterTreeChild {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Box<FilterTree>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<FilterRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FilterRule {
    #[serde(default)]
    pub field_id: i64,
    #[serde(default)]
    pub operator: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ViewSort {
    #[serde(default)]
    pub field_id: i64,
    #[serde(default)]
    pub direction: String,
}

pub type ViewGroup = ViewSort;

/// A column's `visible` as the `hidden` that reads and commands name.
fn serialize_hidden<S: serde::Serializer>(visible: &bool, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_bool(!*visible)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewField {
    pub view_id: i64,
    pub field_id: i64,
    /// Read as `hidden`, as `tableView.setField` writes it.
    #[serde(rename = "hidden", serialize_with = "serialize_hidden")]
    pub visible: bool,
    pub width: i64,
    pub position: i64,
    pub frozen: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ViewFieldPatch {
    pub visible: Option<bool>,
    pub width: Option<i64>,
    pub position: Option<i64>,
    pub frozen: Option<bool>,
}

fn normalize_conjunction(value: &str) -> &'static str {
    if value.trim().eq_ignore_ascii_case("or") { "or" } else { "and" }
}

fn validate_direction(value: &str) -> std::result::Result<(), String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "ascending" | "descending" | "" => Ok(()),
        _ => Err(format!("direction got {value:?}: a direction is ascending or descending")),
    }
}

fn normalize_direction(value: &str) -> &'static str {
    if value.trim().eq_ignore_ascii_case("descending") { "descending" } else { "ascending" }
}

fn validate_tree(tree: &FilterTree) -> Result<()> {
    // Left out, a group's conjunction is `and`; another word is refused, not read as `and`.
    if !matches!(tree.conjunction.trim().to_ascii_lowercase().as_str(), "" | "and" | "or") {
        return Err(TableFileError::InvalidFilterTree(format!("conjunction got {:?}: a conjunction is and or or", tree.conjunction)));
    }
    for (index, child) in tree.children.iter().enumerate() {
        match (&child.group, &child.condition) {
            (None, None) => {
                return Err(TableFileError::InvalidFilterTree(format!("child[{index}] has neither group nor condition")));
            }
            (Some(_), Some(_)) => {
                return Err(TableFileError::InvalidFilterTree(format!("child[{index}] has both group and condition")));
            }
            (Some(group), None) => validate_tree(group)?,
            (None, Some(condition)) => {
                if condition.field_id <= 0 {
                    return Err(TableFileError::InvalidFilterTree(format!("condition[{index}] missing fieldId")));
                }
                if condition.operator.trim().is_empty() {
                    return Err(TableFileError::InvalidFilterTree(format!("condition[{index}] missing operator")));
                }
                if !crate::source::FILTER_OPERATORS.contains(&condition.operator.as_str()) {
                    return Err(TableFileError::InvalidFilterTree(format!(
                        "condition[{index}] operator got {:?}: an operator is one of {}",
                        condition.operator,
                        crate::source::FILTER_OPERATORS.join(", ")
                    )));
                }
            }
        }
    }
    Ok(())
}

impl TableFile {
    fn assert_view_exists(&self, view_id: i64) -> Result<()> {
        self.index.view(view_id).map(|_| ()).ok_or(TableFileError::NotFound)
    }

    fn assert_field_exists(&self, field_id: i64) -> Result<()> {
        self.index.field(field_id).map(|_| ()).ok_or(TableFileError::NotFound)
    }

    /// The view's filter tree, or `None` when it has no filters: the one in the view's config
    /// (`filterTree`, as the table editor writes it).
    pub fn load_filter_tree(&self, view_id: i64) -> Result<Option<FilterTree>> {
        self.assert_view_exists(view_id)?;
        let (table_id, config) = self.view_config(view_id)?;
        Ok(config.get(FILTER_TREE_KEY).and_then(|tree| tree_from_config(tree, &field_ids_by_name(&self.index, table_id))))
    }

    /// Replaces the view's filters; `None` clears them. Written to the view's config
    /// (`filterTree`), in the table editor's form (fields by name).
    pub fn save_filter_tree(&mut self, view_id: i64, tree: Option<&FilterTree>) -> Result<()> {
        self.writable()?;
        self.assert_view_exists(view_id)?;
        if let Some(tree) = tree {
            validate_tree(tree)?;
        }
        let (table_id, config) = self.view_config(view_id)?;
        let names = field_names_by_id(&self.index, table_id);
        let value = tree.map_or(Value::Null, |tree| tree_to_config(tree, &names));
        // The tree the view already holds (a tree read and written back) writes nothing: each
        // write gives its nodes new ids, which would otherwise rewrite every node.
        let ids = field_ids_by_name(&self.index, table_id);
        let current = config.get(FILTER_TREE_KEY).and_then(|tree| tree_from_config(tree, &ids));
        if current == tree_from_config(&value, &ids) {
            return Ok(());
        }
        self.set_view_config_key(view_id, FILTER_TREE_KEY, value)
    }

    pub fn list_view_sorts(&self, view_id: i64) -> Result<Vec<ViewSort>> {
        self.list_ordering(SORTS_KEY, view_id)
    }

    pub fn list_view_groups(&self, view_id: i64) -> Result<Vec<ViewGroup>> {
        self.list_ordering(GROUPS_KEY, view_id)
    }

    /// The sorts or groups (`key`) of the view's config; none when it holds none.
    fn list_ordering(&self, key: &str, view_id: i64) -> Result<Vec<ViewSort>> {
        self.assert_view_exists(view_id)?;
        let (table_id, config) = self.view_config(view_id)?;
        let Some(items) = config.get(key) else {
            return Ok(Vec::new());
        };
        let ids = field_ids_by_name(&self.index, table_id);
        Ok(items
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| ViewSort {
                field_id: config_field_id(item, &ids),
                direction: item.get("direction").and_then(Value::as_str).unwrap_or("ascending").to_owned(),
            })
            .collect())
    }

    pub fn replace_view_sorts(&mut self, view_id: i64, sorts: &[ViewSort]) -> Result<()> {
        self.replace_ordering(SORTS_KEY, "sort", view_id, sorts)
    }

    pub fn replace_view_groups(&mut self, view_id: i64, groups: &[ViewGroup]) -> Result<()> {
        self.replace_ordering(GROUPS_KEY, "group", view_id, groups)
    }

    fn replace_ordering(&mut self, key: &str, label: &str, view_id: i64, items: &[ViewSort]) -> Result<()> {
        self.writable()?;
        self.assert_view_exists(view_id)?;
        for (index, item) in items.iter().enumerate() {
            validate_direction(&item.direction).map_err(|err| TableFileError::invalid(format!("{label}[{index}]: {err}")))?;
            if item.field_id <= 0 {
                return Err(TableFileError::invalid(format!("{label}[{index}]: fieldId is required")));
            }
        }
        let (table_id, _) = self.view_config(view_id)?;
        let names = field_names_by_id(&self.index, table_id);
        let value = Value::Array(
            items
                .iter()
                .map(|item| {
                    let mut entry = Map::new();
                    if let Some(name) = names.get(&item.field_id) {
                        entry.insert("fieldName".into(), Value::String(name.clone()));
                    }
                    entry.insert("fieldId".into(), Value::from(item.field_id));
                    entry.insert("direction".into(), Value::String(normalize_direction(&item.direction).to_owned()));
                    Value::Object(entry)
                })
                .collect(),
        );
        self.set_view_config_key(view_id, key, value)
    }

    /// The view's table and its config, with fields by name and id.
    fn view_config(&self, view_id: i64) -> Result<(i64, Map<String, Value>)> {
        self.index.read_view_config(view_id)
    }

    /// Sets one key of the view's config, in one transaction.
    fn set_view_config_key(&mut self, view_id: i64, key: &str, value: Value) -> Result<()> {
        let (table_id, mut config) = self.view_config(view_id)?;
        config.insert(key.to_owned(), value);
        let view = view_object(&self.index, table_id, view_id)?;
        let patch = ViewPatch { config: Some(Value::Object(config)), ..ViewPatch::default() };
        self.commit(|tx| model::update_view(tx, &view, &patch))?;
        Ok(())
    }

    pub fn list_view_fields(&self, view_id: i64) -> Result<Vec<ViewField>> {
        self.index.read_view_fields(view_id)
    }

    /// Creates or patches one field's layout in a view. Width is clamped to
    /// 40..=1200.
    pub fn upsert_view_field(&mut self, view_id: i64, field_id: i64, patch: &ViewFieldPatch) -> Result<ViewField> {
        self.writable()?;
        self.assert_view_exists(view_id)?;
        self.assert_field_exists(field_id)?;
        let (table_id, _) = self.view_config(view_id)?;
        let view = view_object(&self.index, table_id, view_id)?;
        let field: ObjectId = self.index.field(field_id).map(|row| row.object.clone()).ok_or(TableFileError::NotFound)?;
        // A setting the column already has (a layout read and written back, or the default of a
        // column the view holds nothing for) writes nothing.
        let (was_visible, was_width, was_position, was_frozen) = self.index.read_view_field(view_id, field_id);
        let patch = ViewFieldPatch {
            visible: patch.visible.filter(|visible| *visible != was_visible),
            width: patch.width.filter(|width| (*width).clamp(model::MIN_WIDTH, model::MAX_WIDTH) != was_width),
            position: patch.position.filter(|position| *position != was_position),
            frozen: patch.frozen.filter(|frozen| *frozen != was_frozen),
        };
        if let Some(width) = patch.width {
            // Resizing a column is no undo step.
            self.commit_as(&Origin::system("view-width"), |tx| model::set_view_width(tx, &view, &field, width))?;
        }
        if let Some(visible) = patch.visible {
            self.commit(|tx| model::set_view_hidden(tx, &view, &field, !visible))?;
        }
        if patch.position.is_some() || patch.frozen.is_some() {
            let (_, mut config) = self.view_config(view_id)?;
            let layout = config.entry("fieldLayout").or_insert_with(|| json!({}));
            let layout = layout.as_object_mut().ok_or_else(|| TableFileError::invalid("fieldLayout must be an object"))?;
            let field_layout = layout.entry(field.as_str()).or_insert_with(|| json!({}));
            let field_layout = field_layout.as_object_mut().ok_or_else(|| TableFileError::invalid("a field layout must be an object"))?;
            if let Some(position) = patch.position {
                field_layout.insert("position".into(), json!(position));
            }
            if let Some(frozen) = patch.frozen {
                field_layout.insert("frozen".into(), json!(frozen));
            }
            self.commit(|tx| model::update_view(tx, &view, &ViewPatch { config: Some(Value::Object(config)), ..Default::default() }))?;
        }
        // The column's layout, or the defaults of a column the view holds nothing for (shown, as
        // wide as any): nothing is written outside the KDM state.
        let (visible, width, position, frozen) = self.index.read_view_field(view_id, field_id);
        Ok(ViewField { view_id, field_id, visible, width, position, frozen })
    }
}
