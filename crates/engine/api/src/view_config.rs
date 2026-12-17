//! View configuration: filter trees, sorts, groups, grid settings, per-view field layout, and
//! bulk record operations.

use kition_table_file::{FilterRule, FilterTree, FilterTreeChild, TableFile, TableFileError, ViewFieldPatch, ViewPatch, ViewSort};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::coerce::nullable;
use crate::{ApiError, ApiResult, ParamIssue};

/// Not-found becomes `<Resource> not found`; anything else a 500.
fn view_config_error(resource: &str) -> impl Fn(TableFileError) -> ApiError + '_ {
    move |err| match err {
        TableFileError::NotFound => {
            let title = resource
                .split(' ')
                .map(|word| {
                    let mut chars = word.chars();
                    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ");
            ApiError::NotFound(format!("{title} not found"))
        }
        // A request the file refused says why, not that the file failed.
        TableFileError::Invalid(reason) => ApiError::bad_request(reason),
        _ => ApiError::Internal(format!("Failed to access {resource}")),
    }
}

fn tree_response(tree: Option<&FilterTree>) -> Value {
    let Some(tree) = tree else { return Value::Null };
    let children: Vec<Value> = tree
        .children
        .iter()
        .filter_map(|child| match (&child.group, &child.condition) {
            (Some(group), _) => Some(json!({ "group": tree_response(Some(group)) })),
            (None, Some(c)) => Some(json!({ "condition": { "fieldId": c.field_id, "operator": c.operator, "value": c.value } })),
            _ => None,
        })
        .collect();
    json!({ "conjunction": tree.conjunction, "children": children })
}

/// The form of a filter tree's child, for refusals.
const CHILD_FORM: &str = "`{\"condition\": {\"fieldId\", \"operator\", \"value\"}}` or `{\"group\": {\"conjunction\", \"children\"}}`";
/// The form of a sort or grouping entry, for refusals.
const ITEM_FORM: &str = "`{\"fieldId\": 2, \"direction\": \"ascending\"}`";

/// One wrong member of a request: its JSON Pointer, its path as written, what was given, and what
/// the request takes there.
fn issue(pointer: &str, at: &str, given: &Value, expected: &str) -> ParamIssue {
    let mut shown = given.to_string();
    if shown.chars().count() > 60 {
        shown = format!("{}…", shown.chars().take(60).collect::<String>());
    }
    ParamIssue { path: pointer.to_owned(), message: format!("`{at}` is {shown}: {expected}"), expected: expected.to_owned() }
}

/// A field id as a request gives it: a whole number, or its decimal text.
fn is_field_id(value: &Value) -> bool {
    value.as_i64().is_some_and(|id| id > 0) || value.as_str().is_some_and(|text| text.parse::<i64>().is_ok_and(|id| id > 0))
}

/// Refuses a `tableView.setFilterTree` whose `tree`, at any depth, is not in the form the method
/// reads: a member it does not name, a list where a group or condition is an object, a child that
/// is neither or both a condition and a group. Each would otherwise be dropped or read by
/// position, and the view would filter by something else than was asked.
pub(crate) fn refuse_malformed_tree(params: &Map<String, Value>) -> ApiResult<()> {
    let mut issues = Vec::new();
    if let Some(tree) = params.get("tree").filter(|tree| !tree.is_null()) {
        check_group(tree, "/tree", "tree", &mut issues);
    }
    if issues.is_empty() { Ok(()) } else { Err(ApiError::InvalidParams(issues)) }
}

fn check_group(group: &Value, pointer: &str, at: &str, issues: &mut Vec<ParamIssue>) {
    let Some(members) = group.as_object() else {
        issues.push(issue(pointer, at, group, "a group is `{\"conjunction\": \"and\", \"children\": [...]}`"));
        return;
    };
    for (key, value) in members {
        let (pointer, here) = (format!("{pointer}/{key}"), format!("{at}.{key}"));
        match key.as_str() {
            "conjunction" if !value.is_null() && !value.is_string() => issues.push(issue(&pointer, &here, value, "`and` or `or`")),
            "children" if !value.is_null() => match value.as_array() {
                Some(children) => {
                    for (index, child) in children.iter().enumerate() {
                        check_child(child, &format!("{pointer}/{index}"), &format!("{here}[{index}]"), issues);
                    }
                }
                None => issues.push(issue(&pointer, &here, value, &format!("a list of children, each {CHILD_FORM}"))),
            },
            "conjunction" | "children" => {}
            _ => issues.push(issue(&pointer, &here, value, "not a member of a group: a group is `{\"conjunction\", \"children\"}`")),
        }
    }
}

fn check_child(child: &Value, pointer: &str, at: &str, issues: &mut Vec<ParamIssue>) {
    let Some(members) = child.as_object() else {
        issues.push(issue(pointer, at, child, &format!("a child is {CHILD_FORM}")));
        return;
    };
    let given: Vec<&String> = members.keys().filter(|key| !members[key.as_str()].is_null()).collect();
    if let Some(other) = members.keys().find(|key| !matches!(key.as_str(), "group" | "condition")) {
        issues.push(issue(
            &format!("{pointer}/{other}"),
            &format!("{at}.{other}"),
            &members[other.as_str()],
            &format!("not a member of a child: a child is {CHILD_FORM}"),
        ));
        return;
    }
    if given.len() != 1 {
        issues.push(issue(pointer, at, child, &format!("a child is one of {CHILD_FORM}")));
        return;
    }
    if let Some(group) = members.get("group").filter(|group| !group.is_null()) {
        check_group(group, &format!("{pointer}/group"), &format!("{at}.group"), issues);
    }
    if let Some(condition) = members.get("condition").filter(|condition| !condition.is_null()) {
        let (pointer, at) = (format!("{pointer}/condition"), format!("{at}.condition"));
        let Some(members) = condition.as_object() else {
            issues.push(issue(&pointer, &at, condition, "a condition is `{\"fieldId\": 2, \"operator\": \"is\", \"value\": …}`"));
            return;
        };
        for (key, value) in members {
            let (pointer, here) = (format!("{pointer}/{key}"), format!("{at}.{key}"));
            match key.as_str() {
                "fieldId" if !is_field_id(value) => issues.push(issue(&pointer, &here, value, "the field's id, a whole number")),
                "operator" if !value.is_string() => issues.push(issue(&pointer, &here, value, "the comparison, a word such as `is`")),
                "fieldId" | "operator" | "value" => {}
                _ => {
                    issues.push(issue(&pointer, &here, value, "not a member of a condition: a condition is `{\"fieldId\", \"operator\", \"value\"}`"))
                }
            }
        }
    }
}

/// Refuses a `tableView.setSorts` or `tableView.setGroups` whose `items` are not each
/// `{fieldId, direction?}` with a direction of `ascending` or `descending` (left out, ascending).
pub(crate) fn refuse_malformed_items(params: &Map<String, Value>) -> ApiResult<()> {
    let mut issues = Vec::new();
    match params.get("items") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for (index, item) in items.iter().enumerate() {
                let (pointer, at) = (format!("/items/{index}"), format!("items[{index}]"));
                let Some(members) = item.as_object() else {
                    issues.push(issue(&pointer, &at, item, &format!("an entry is {ITEM_FORM}")));
                    continue;
                };
                if !members.contains_key("fieldId") {
                    issues.push(issue(&pointer, &at, item, &format!("an entry names its field: {ITEM_FORM}")));
                }
                for (key, value) in members {
                    let (pointer, here) = (format!("{pointer}/{key}"), format!("{at}.{key}"));
                    match key.as_str() {
                        "fieldId" if !is_field_id(value) => issues.push(issue(&pointer, &here, value, "the field's id, a whole number")),
                        "direction" if !value.is_null() && !matches!(value.as_str(), Some("ascending" | "descending")) => {
                            issues.push(issue(&pointer, &here, value, "`ascending` or `descending`"));
                        }
                        "fieldId" | "direction" => {}
                        _ => issues.push(issue(&pointer, &here, value, &format!("not a member of an entry: an entry is {ITEM_FORM}"))),
                    }
                }
            }
        }
        Some(other) => issues.push(issue("/items", "items", other, &format!("a list of entries, each {ITEM_FORM}"))),
    }
    if issues.is_empty() { Ok(()) } else { Err(ApiError::InvalidParams(issues)) }
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct TreePayload {
    #[serde(default, deserialize_with = "nullable")]
    pub conjunction: String,
    #[serde(default, deserialize_with = "nullable")]
    pub children: Vec<ChildPayload>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ChildPayload {
    #[serde(default)]
    pub group: Option<TreePayload>,
    #[serde(default)]
    pub condition: Option<ConditionPayload>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConditionPayload {
    #[serde(default, deserialize_with = "nullable")]
    pub field_id: i64,
    /// The comparison, one of is, isNot, isEmpty, isNotEmpty, contains, doesNotContain, isGreater,
    /// isGreaterEqual, isLess, isLessEqual, isAnyOf, isNoneOf, hasAnyOf, hasAllOf, isExactly,
    /// isNotExactly, hasNoneOf, isWithIn, isBefore, isAfter, isOnOrBefore, isOnOrAfter; the editor
    /// offers the ones that suit the field's kind. Another word is refused.
    #[serde(default, deserialize_with = "nullable")]
    pub operator: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct TreeRequest {
    #[serde(default)]
    pub tree: Option<TreePayload>,
}

fn payload_to_tree(payload: TreePayload) -> FilterTree {
    FilterTree {
        conjunction: payload.conjunction.trim().to_lowercase(),
        children: payload
            .children
            .into_iter()
            .filter_map(|child| match (child.group, child.condition) {
                (Some(group), _) => Some(FilterTreeChild { group: Some(Box::new(payload_to_tree(group))), condition: None }),
                (None, Some(c)) => Some(FilterTreeChild {
                    group: None,
                    condition: Some(FilterRule { field_id: c.field_id, operator: c.operator.trim().to_owned(), value: c.value }),
                }),
                _ => None,
            })
            .collect(),
    }
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ItemsRequest {
    #[serde(default, deserialize_with = "nullable")]
    pub items: Vec<ItemPayload>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemPayload {
    #[serde(default, deserialize_with = "nullable")]
    pub field_id: i64,
    #[serde(default, deserialize_with = "nullable")]
    pub direction: String,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPatch {
    #[serde(default)]
    pub row_height: Option<String>,
    #[serde(default)]
    pub frozen_column_count: Option<i64>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ViewFieldRequest {
    #[serde(default)]
    pub hidden: Option<bool>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub frozen: Option<bool>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkRequest {
    #[serde(default, deserialize_with = "nullable")]
    pub row_keys: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub target_position: i64,
}

/// `GET /views/{viewId}/filter-tree`.
pub fn get_filter_tree(file: &TableFile, view_id: i64) -> ApiResult<Value> {
    let tree = file.load_filter_tree(view_id).map_err(view_config_error("filter tree"))?;
    Ok(tree_answer(tree.as_ref()))
}

/// `PUT /views/{viewId}/filter-tree`: answers the tree as stored.
pub fn put_filter_tree(file: &mut TableFile, view_id: i64, request: TreeRequest) -> ApiResult<Value> {
    let tree = request.tree.map(payload_to_tree);
    file.save_filter_tree(view_id, tree.as_ref()).map_err(|err| match err {
        TableFileError::InvalidFilterTree(_) => ApiError::bad_request(err.to_string()),
        other => view_config_error("filter tree")(other),
    })?;
    let reloaded = file.load_filter_tree(view_id).map_err(view_config_error("filter tree"))?;
    Ok(tree_answer(reloaded.as_ref()))
}

/// `{ tree }`, or `{}` for a view without a filter.
fn tree_answer(tree: Option<&FilterTree>) -> Value {
    match tree {
        Some(tree) => json!({ "tree": tree_response(Some(tree)) }),
        None => json!({}),
    }
}

fn items_response(items: &[ViewSort]) -> Value {
    json!({ "items": items.iter().map(|i| json!({ "fieldId": i.field_id, "direction": i.direction })).collect::<Vec<_>>() })
}

fn sort_items(request: ItemsRequest) -> Vec<ViewSort> {
    request.items.into_iter().map(|i| ViewSort { field_id: i.field_id, direction: i.direction }).collect()
}

/// `GET /views/{viewId}/sorts`.
pub fn get_sorts(file: &TableFile, view_id: i64) -> ApiResult<Value> {
    Ok(items_response(&file.list_view_sorts(view_id).map_err(view_config_error("sorts"))?))
}

/// `PUT /views/{viewId}/sorts`.
pub fn put_sorts(file: &mut TableFile, view_id: i64, request: ItemsRequest) -> ApiResult<Value> {
    let items = sort_items(request);
    file.replace_view_sorts(view_id, &items).map_err(view_config_error("sorts"))?;
    Ok(items_response(&items))
}

/// `GET /views/{viewId}/groups`.
pub fn get_groups(file: &TableFile, view_id: i64) -> ApiResult<Value> {
    Ok(items_response(&file.list_view_groups(view_id).map_err(view_config_error("groups"))?))
}

/// `PUT /views/{viewId}/groups`.
pub fn put_groups(file: &mut TableFile, view_id: i64, request: ItemsRequest) -> ApiResult<Value> {
    let items = sort_items(request);
    file.replace_view_groups(view_id, &items).map_err(view_config_error("groups"))?;
    Ok(items_response(&items))
}

/// The row heights a view takes (`View.config.rowHeight`).
const ROW_HEIGHTS: [&str; 4] = ["short", "medium", "tall", "extraTall"];

/// `PATCH /views/{viewId}/config`: row height and frozen columns; a blank text value removes its
/// key. The search is the editor's own state, never stored in the document.
pub fn patch_config(file: &mut TableFile, table_id: i64, view_id: i64, request: ConfigPatch) -> ApiResult<Value> {
    let table = file.get_table(table_id).map_err(|_| ApiError::not_found("Table does not exist"))?;
    let view = table.views.iter().find(|view| view.id == view_id).ok_or_else(|| ApiError::not_found("View does not exist"))?;
    let mut config = view.config.clone();
    let mut set_text = |key: &str, value: Option<String>| {
        if let Some(value) = value {
            let value = value.trim().to_owned();
            if value.is_empty() {
                config.remove(key);
            } else {
                config.insert(key.to_owned(), Value::String(value));
            }
        }
    };
    if let Some(height) = request.row_height.as_deref().map(str::trim).filter(|height| !height.is_empty())
        && !ROW_HEIGHTS.contains(&height)
    {
        return Err(ApiError::bad_request(format!("rowHeight got {height:?}: a row height is one of {}", ROW_HEIGHTS.join(", "))));
    }
    set_text("rowHeight", request.row_height);
    if let Some(count) = request.frozen_column_count {
        if count < 0 {
            return Err(ApiError::bad_request("frozenColumnCount must be >= 0"));
        }
        config.insert("frozenColumnCount".to_owned(), Value::from(count));
    }
    let updated = file
        .update_view(table_id, view_id, &ViewPatch { config: Some(Value::Object(config)), ..ViewPatch::default() })
        .map_err(view_config_error("view config"))?;
    Ok(json!({ "config": updated.config }))
}

/// `GET /views/{viewId}/view-fields`.
pub fn list_view_fields(file: &TableFile, view_id: i64) -> ApiResult<Value> {
    let items = file.list_view_fields(view_id).map_err(view_config_error("view fields"))?;
    Ok(json!({ "items": items }))
}

/// `PATCH /views/{viewId}/view-fields/{fieldId}`.
pub fn patch_view_field(file: &mut TableFile, view_id: i64, field_id: i64, request: ViewFieldRequest) -> ApiResult<Value> {
    let patch =
        ViewFieldPatch { visible: request.hidden.map(|hidden| !hidden), width: request.width, position: request.position, frozen: request.frozen };
    let field = file.upsert_view_field(view_id, field_id, &patch).map_err(view_config_error("view field"))?;
    Ok(serde_json::to_value(field)?)
}

/// `POST /records/bulk-delete`.
pub fn bulk_delete(file: &mut TableFile, table_id: i64, request: BulkRequest) -> ApiResult<Value> {
    let result = file.bulk_delete_records(table_id, &request.row_keys).map_err(|err| ApiError::bad_request(err.to_string()))?;
    Ok(json!({ "deletedCount": result.deleted_count, "missingKeys": result.missing_keys }))
}

/// `POST /records/bulk-copy`.
pub fn bulk_copy(file: &mut TableFile, table_id: i64, request: BulkRequest) -> ApiResult<Value> {
    let result =
        file.bulk_copy_records(table_id, &request.row_keys, request.target_position).map_err(|err| ApiError::bad_request(err.to_string()))?;
    Ok(json!({ "copiedCount": result.copied_count, "newRowKeys": result.new_row_keys }))
}
