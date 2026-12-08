//! Dashboards: the base's own KDM objects (see `kition_table_file::Dashboard`), in the frontend's
//! `DataDashboard` shape.

use kition_table_file::{Dashboard, TableFile};
use serde_json::{Map, Value, json};

use crate::{ApiError, ApiResult};

/// A dashboard in the frontend's shape (`src/types/dataDocument.ts`'s `DataDashboard`): `title`
/// is the KDM dashboard's `name`; `order`, `sourceTable`, and `layout` are its `config`;
/// `widgets` is its widgets map, as an array (each widget already carries its own `id`).
pub fn dashboard_json(dashboard: &Dashboard) -> Value {
    let config = dashboard.config.as_object().cloned().unwrap_or_default();
    let mut widgets: Vec<Value> = dashboard.widgets.values().cloned().collect();
    widgets.sort_by(|a, b| {
        let id = |v: &Value| v.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        id(a).cmp(&id(b))
    });
    let mut value = json!({
        "id": dashboard.id,
        "title": dashboard.name,
        "order": config.get("order").cloned().unwrap_or(json!(0)),
        "layout": config.get("layout").cloned().unwrap_or(json!([])),
        "widgets": widgets,
    });
    // A dashboard without a table of its own has no `sourceTable`.
    if let Some(table) = config.get("sourceTable").filter(|table| !table.is_null()) {
        value["sourceTable"] = table.clone();
    }
    value
}

/// The `name`, `config`, and widgets map a PUT body's `DataDashboard` splits into, the inverse
/// of [`dashboard_json`].
pub fn dashboard_from_request(body: &Map<String, Value>) -> (String, Value, Map<String, Value>) {
    let title = body.get("title").and_then(Value::as_str).unwrap_or_default().to_owned();
    let mut config = json!({
        "order": body.get("order").cloned().unwrap_or(json!(0)),
        "layout": body.get("layout").cloned().unwrap_or(json!([])),
    });
    if let Some(table) = body.get("sourceTable").filter(|table| !table.is_null()) {
        config["sourceTable"] = table.clone();
    }
    let widgets: Map<String, Value> = body
        .get("widgets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|widget| {
            let id = widget.get("id").and_then(Value::as_str)?.to_owned();
            Some((id, widget.clone()))
        })
        .collect();
    (title, config, widgets)
}

/// `GET /dashboards`.
pub fn list(file: &TableFile) -> ApiResult<Value> {
    let items: Vec<Value> = file.list_dashboards().map_err(|err| ApiError::internal(err.to_string()))?.iter().map(dashboard_json).collect();
    Ok(json!({ "items": items, "total": items.len() }))
}

/// `PUT /dashboards/{dashboardId}`: creates or replaces the dashboard.
pub fn upsert(file: &mut TableFile, dashboard_id: &str, request: &Map<String, Value>) -> ApiResult<Value> {
    check_widget_operators(request)?;
    let (title, config, widgets) = dashboard_from_request(request);
    let dashboard = file.upsert_dashboard(Some(dashboard_id), &title, config, &widgets).map_err(|err| ApiError::bad_request(err.to_string()))?;
    Ok(dashboard_json(&dashboard))
}

/// The aggregations a widget's query takes (`WidgetQuery.aggregation`).
const WIDGET_AGGREGATIONS: [&str; 2] = ["count", "countTrue"];

/// Refuses a widget query filter whose operator is not one of
/// [`kition_table_file::WIDGET_FILTER_OPERATORS`], and a query aggregation not one of
/// [`WIDGET_AGGREGATIONS`], naming where it is, what it got and the words it takes.
fn check_widget_operators(request: &Map<String, Value>) -> ApiResult<()> {
    let widgets = request.get("widgets").and_then(Value::as_array).into_iter().flatten();
    for (index, widget) in widgets.enumerate() {
        // Left out, a widget counts its records; another word is refused, not counted.
        if let Some(aggregation) = widget.get("query").and_then(|query| query.get("aggregation")).filter(|word| !word.is_null())
            && !aggregation.as_str().is_some_and(|word| WIDGET_AGGREGATIONS.contains(&word))
        {
            return Err(ApiError::bad_request(format!(
                "widgets[{index}].query.aggregation got {aggregation}: a widget's aggregation is one of {}",
                WIDGET_AGGREGATIONS.join(", ")
            )));
        }
        let filters = widget.get("query").and_then(|query| query.get("filters")).and_then(Value::as_array).into_iter().flatten();
        for (at, filter) in filters.enumerate() {
            let Some(operator) = filter.get("operator").filter(|operator| !operator.is_null()) else { continue };
            if !operator.as_str().is_some_and(|word| kition_table_file::WIDGET_FILTER_OPERATORS.contains(&word)) {
                return Err(ApiError::bad_request(format!(
                    "widgets[{index}].query.filters[{at}].operator got {operator}: a widget filter's operator is one of {}",
                    kition_table_file::WIDGET_FILTER_OPERATORS.join(", ")
                )));
            }
        }
    }
    Ok(())
}

/// `DELETE /dashboards/{dashboardId}`.
pub fn delete(file: &mut TableFile, dashboard_id: &str) -> ApiResult<Value> {
    file.delete_dashboard(dashboard_id).map_err(|err| ApiError::bad_request(err.to_string()))?;
    Ok(json!({ "deleted": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_json_round_trips_through_the_request_shape() {
        let dashboard = Dashboard {
            id: "d1".into(),
            name: "Overview".into(),
            config: json!({ "order": 2, "sourceTable": 7, "layout": [{ "widgetId": "w1" }] }),
            widgets: Map::from_iter([("w1".to_owned(), json!({ "id": "w1", "title": "Count", "kind": "metric" }))]),
        };
        let json = dashboard_json(&dashboard);
        assert_eq!(json["id"], "d1");
        assert_eq!(json["title"], "Overview");
        assert_eq!(json["order"], 2);
        assert_eq!(json["sourceTable"], 7);
        assert_eq!(json["widgets"], json!([{ "id": "w1", "title": "Count", "kind": "metric" }]));

        let body = json.as_object().cloned().unwrap_or_default();
        let (title, config, widgets) = dashboard_from_request(&body);
        assert_eq!(title, "Overview");
        assert_eq!(config["sourceTable"], 7);
        assert_eq!(widgets.get("w1"), dashboard.widgets.get("w1"));
    }

    #[test]
    fn a_widget_filter_takes_only_the_plain_operators() {
        let body = |operator: &str| {
            json!({ "widgets": [{ "id": "w1", "query": { "filters": [{ "fieldName": "done", "operator": operator }] } }] })
                .as_object()
                .cloned()
                .unwrap_or_default()
        };
        for operator in kition_table_file::WIDGET_FILTER_OPERATORS {
            assert!(check_widget_operators(&body(operator)).is_ok(), "{operator}");
        }
        let refused = check_widget_operators(&body("equals")).err().map(|error| format!("{error:?}")).unwrap_or_default();
        assert!(
            refused.contains("widgets[0].query.filters[0].operator") && refused.contains("equals") && refused.contains("isNotEmpty"),
            "{refused}"
        );
    }
}
