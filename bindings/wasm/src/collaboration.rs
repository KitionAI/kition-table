//! Resolve the grid's projection integers at the engine boundary. Only persistent
//! identities cross between sessions. A history entry can name a CellText or Choice.
use serde_json::{Value, json};

use crate::{TableDocument, address, agent_write, place};

impl TableDocument {
    /// The requests an agent's call in the published form makes (`[[method, params]]`, as the
    /// editor makes them), for the leases its step takes; null for a call that is not in that form
    /// or makes no request known beforehand (`file.import`, a read).
    pub fn agent_calls(&self, command: &str, params: &Value) -> Value {
        match agent_write::calls(&self.file, command, params) {
            Ok(calls) if !calls.is_empty() => json!(calls),
            _ => Value::Null,
        }
    }

    pub fn collaboration_ids(&self, request: &Value) -> Result<Value, String> {
        let file = &self.file;
        let ids = |ty: &str, key: &str| {
            request[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|local| Some(json!([local, place::resolve(file, ty, local)?])))
                .collect::<Vec<_>>()
        };
        let mut objects = Vec::new();
        for id in request["objects"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let object = kition_kdm::ObjectId::from_string(id);
            let kdm_state = file.kdm_state();
            let Ok(ty) = kdm_state.object_type(&object) else { continue };
            let local = |ty, value: &Value| address::local(file, ty, value).ok();
            if !kdm_state.exists(&object) {
                continue;
            }
            let owner = |kind: &str, list: &str| {
                kdm_state.objects_of_type(kind).into_iter().find(|item| kdm_state.list(item, list).is_ok_and(|children| children.contains(&object)))
            };
            let target = match ty.as_str() {
                "Base" => json!({"document":true}),
                "Dashboard" => json!({"dashboard":id}),
                "Widget" => {
                    let Some(dashboard) = owner("Dashboard", "widgets") else { continue };
                    json!({"dashboard":dashboard.as_str(), "widget":kdm_state.get(&object, "key").map_err(|e| e.to_string())?})
                }
                "Choice" => {
                    let Some(field) = owner("Field", "choices") else { continue };
                    json!({"field":local("Field", &json!(field.as_str()))})
                }
                "Filter" | "Sort" | "Group" => {
                    let list = match ty.as_str() {
                        "Sort" => "sorts",
                        "Group" => "groups",
                        _ => "filters",
                    };
                    let Some(view) = owner("View", list) else { continue };
                    json!({"view":local("View", &json!(view.as_str()))})
                }
                "CellText" | "Link" => {
                    let record = kdm_state.get(&object, if ty == "Link" { "from" } else { "record" }).map_err(|e| e.to_string())?;
                    let field = kdm_state.get(&object, "field").map_err(|e| e.to_string())?;
                    json!({"record":local("Record",&record), "field":local("Field",&field)})
                }
                "Table" | "Record" | "Field" | "View" => json!({(ty.to_lowercase()):local(&ty,&json!(id))}),
                _ => continue,
            };
            objects.push(json!([id, target]));
        }
        let table = request.get("tableId").and_then(|v| place::resolve(file, "Table", v));
        let mut fields = Vec::new();
        if let Some(id) = request["tableId"].as_i64() {
            for field in file.list_fields(id).map_err(|e| e.to_string())? {
                fields.push(json!([field.id, place::resolve(file, "Field", &json!(field.id)), field.name, field.field_type]));
            }
        }
        Ok(json!({"table":table,"fields":fields,"records":ids("Record","recordIds"),"views":ids("View","viewIds"),"objects":objects}))
    }
}
