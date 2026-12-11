//! The document's pixels: the editor's view of it ([`kition_table_picture`]), for hosts' renders
//! and thumbnails and the agent's preview (`file.render`, the manifest's `agent.render`: a
//! diagnostic's target, a table, a view or a range of its rows, a scale, and a size budget; KHP
//! A39, Kition platform K21). `preview.show` picks the table, view or dashboard the picture shows.

use base64::Engine as _;
use kition_table_file::TableFile;
use kition_table_picture::{Focus, Picture, Shown};
use serde_json::{Value, json};

use crate::agent_ids::{Kind, bare, local, of_local, owner};

/// The largest scale and size `file.render` takes (A39).
pub const MAX_SCALE: f64 = 2.0;
pub const MAX_SIZE: u32 = 4096;
/// The area around a focused cell a preview shows, at most.
const FOCUS_AREA: (f64, f64) = (1280.0, 720.0);

/// The render command (`kit.json` `agent.render`).
pub const RENDER_COMMAND: &str = "file.render";

/// The form of a target, for messages.
const TARGET_FORM: &str =
    "`{\"objectId\": \"view:…\"}`: a table, view, field, record or dashboard by its id, or a diagnostic's target as table_check gives it";

/// What a `target` shows: `objectId`, an object's typed id (a table as the editor opens it, a view
/// as it shows its records, a dashboard; a field or record outlined among the table's every
/// field and record, the picture framed around it), and with a record `path`, `values.field:…`,
/// one of its values outlined: a diagnostic's target as `table_check` gives it.
pub fn target_of(file: &TableFile, target: &Value) -> Result<(Shown, Option<Focus>), String> {
    let members = target.as_object().ok_or_else(|| format!("`target` is {target}: {TARGET_FORM}"))?;
    if let Some(other) = members.keys().find(|key| !matches!(key.as_str(), "objectId" | "path")) {
        return Err(format!("`target.{other}` is not taken: {TARGET_FORM}"));
    }
    let id = members.get("objectId").ok_or_else(|| format!("`target` has no `objectId`: {TARGET_FORM}"))?;
    let text = id.as_str().ok_or_else(|| format!("`target.objectId` is {id}: {TARGET_FORM}"))?;
    let kind = match text.split_once(':').map(|(kind, _)| kind) {
        Some("table") => Kind::Table,
        Some("view") => Kind::View,
        Some("field") => Kind::Field,
        Some("record") => Kind::Record,
        Some("dashboard") => Kind::Dashboard,
        _ => return Err(format!("`target.objectId` is {id}: {TARGET_FORM}")),
    };
    let path = members.get("path");
    if path.is_some() && kind != Kind::Record {
        return Err("`target.path` goes with a record's `objectId`: `values.field:…` names one of its values".into());
    }
    if kind == Kind::Dashboard {
        let key = bare(kind, id, "target.objectId")?;
        if !file.list_dashboards().map_err(|error| error.to_string())?.iter().any(|dashboard| dashboard.id == key) {
            return Err(format!("`target.objectId`: no dashboard has the id {id}"));
        }
        return Ok((Shown { dashboard: Some(key.to_owned()), ..Shown::default() }, None));
    }
    let local = local(file, kind, id, "target.objectId")?;
    let table = if kind == Kind::Table { local } else { owner(file, kind, local).ok_or("the object has no table")? };
    match kind {
        Kind::Table => Ok((Shown { table: Some(table), ..Shown::default() }, None)),
        Kind::View => Ok((Shown { table: Some(table), view: Some(local), ..Shown::default() }, None)),
        _ => {
            let (record, field) = if kind == Kind::Record { (Some(local), None) } else { (None, Some(local)) };
            let field = match path {
                None => field,
                Some(path) => {
                    let named = path
                        .as_str()
                        .and_then(|path| path.strip_prefix("values."))
                        .ok_or_else(|| format!("`target.path` is {path}: `values.field:…`, one of the record's values"))?;
                    let field = crate::agent_ids::local(file, Kind::Field, &json!(named), "target.path")?;
                    if owner(file, Kind::Field, field) != Some(table) {
                        return Err("`target.path` names a field of another table".into());
                    }
                    Some(field)
                }
            };
            // An outlined cell or field shows the table plain, so no filter of a view hides it.
            let focus = Focus { field, record };
            Ok((Shown { table: Some(table), plain: true, ..Shown::default() }, Some(focus)))
        }
    }
}

/// PNG bytes of RGBA8 pixels.
pub fn png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(rgba).map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())?;
    Ok(out)
}

/// The area of `picture` a preview shows: all of it, or the part around its focused cell.
fn area_of(picture: &Picture) -> (f64, f64, f64, f64) {
    let (width, height) = (f64::from(picture.width()), f64::from(picture.height()));
    match picture.focus {
        Some(focus) if width > FOCUS_AREA.0 || height > FOCUS_AREA.1 => {
            let (w, h) = (width.min(FOCUS_AREA.0), height.min(FOCUS_AREA.1));
            let x = (focus.x0 - (w - focus.width()) / 2.0).clamp(0.0, width - w);
            let y = (focus.y0 - (h - focus.height()) / 2.0).clamp(0.0, height - h);
            (x, y, w, h)
        }
        _ => (0.0, 0.0, width, height),
    }
}

/// `file.render`: `{ target?, scale?, maxSize? }` answers the picture of `target`
/// ([`target_of`]; `{ slide }` alone is the table at that position, counted from 1, a host's part
/// preview), else what the editor opens (the first table's first view), never what the
/// document's picture shows (`preview.show`, editor state), at `scale` device pixels per document pixel (default 1, up to
/// 2), shrunk so its longer side is at most `maxSize` (default and at most 4096), as
/// `{ png (base64), mimeType, width, height, scale, tableId, viewId }` at the top of the answer,
/// where the kits server reads it (K21). It is never an edit.
pub fn render(file: &TableFile, params: &Value) -> Result<Value, String> {
    let scale = match params.get("scale") {
        None | Some(Value::Null) => 1.0,
        Some(value) => {
            value.as_f64().filter(|scale| *scale > 0.0 && *scale <= MAX_SCALE).ok_or("invalid params: scale is a number above 0, up to 2")?
        }
    };
    let max_size = match params.get("maxSize") {
        None | Some(Value::Null) => MAX_SIZE,
        Some(value) => value
            .as_u64()
            .and_then(|size| u32::try_from(size).ok())
            .filter(|size| (1..=MAX_SIZE).contains(size))
            .ok_or("invalid params: maxSize is an integer from 1 to 4096")?,
    };
    let (shown, focus) = match params.get("target") {
        Some(target) => target_of(file, target)?,
        None => (Shown::default(), None),
    };
    let picture = kition_table_picture::draw(file, &shown, focus)?;
    let (x, y, area_width, area_height) = area_of(&picture);
    let scale = scale.min(f64::from(max_size) / area_width.max(area_height));
    let width = ((area_width * scale).round() as u32).max(1);
    let height = ((area_height * scale).round() as u32).max(1);
    let rgba = picture.render(x, y, scale, width, height);
    let bytes = png(&rgba, width, height)?;
    let mut answer = json!({
        "png": base64::engine::general_purpose::STANDARD.encode(bytes),
        "mimeType": "image/png",
        "pixelWidth": width,
        "pixelHeight": height,
        "scale": scale,
    });
    // The table and view drawn; left out for a dashboard, and the view for a table without one.
    for (key, kind, member) in [("tableId", Kind::Table, "table"), ("viewId", Kind::View, "view")] {
        if let Some(id) = picture.shown.get(key).and_then(Value::as_i64) {
            answer[member] = of_local(file, kind, id);
        }
    }
    Ok(answer)
}

/// Its parameters (a `ParameterSchemaSpec`, KHP A5).
pub fn input_schema() -> Value {
    json!({
        "target": {
            "type": "object",
            "additionalProperties": false,
            "description": "What to draw: an object by its id (`objectId`): a table as the editor opens it, a view as it shows its records (filtered and in its order), a dashboard, or a field or record outlined among the table's every field and record; a record's `path` (`values.field:…`) outlines one of its values. A diagnostic's target as table_check gives it is such a target. Left out: the first table's first view.",
            "properties": {
                "objectId": { "type": "string", "required": true, "description": "`table:…`, `view:…`, `field:…`, `record:…` or `dashboard:…`, as table_inspect lists it." },
                "path": { "type": "string", "description": "With a record: `values.field:…`, the value outlined." },
            },
        },
        "scale": { "type": "number", "description": "Device pixels per document pixel, above 0 and up to 2; default 1." },
        "maxSize": { "type": "integer", "description": "The longest side in pixels, 1 to 4096; default 4096." },
    })
}

/// Its answer (a `ValueSchemaSpec`, KHP A1), or `{ error }` (A18).
pub fn output_schema(error_spec: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "png": { "type": "string", "description": "Base64 of the PNG." },
            "mimeType": { "type": "string", "description": "image/png." },
            "pixelWidth": { "type": "integer", "unit": "px", "description": "Its width in pixels." },
            "pixelHeight": { "type": "integer", "unit": "px", "description": "Its height in pixels." },
            "scale": { "type": "number", "description": "The scale it was drawn at." },
            "table": { "type": "string", "description": "The table drawn, by its id; left out for a dashboard." },
            "view": { "type": "string", "description": "The view drawn, by its id; left out without one." },
            "error": error_spec,
        },
    })
}

/// `preview.show`: `{ tableId?, viewId?, dashboardId? }` makes the picture show a table (its
/// first view without `viewId`), a view (of its table), or a dashboard; `{}` shows what the editor
/// opens. Answers what is shown: `{ tableId, table, viewId, view, viewKind, dashboardId,
/// records }` (`dashboard` instead of the table's keys for a dashboard).
pub fn show(file: &TableFile, params: &Value) -> Result<(Shown, Value), String> {
    let id = |key: &str| -> Result<Option<i64>, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_i64().filter(|id| *id > 0).map(Some).ok_or_else(|| format!("invalid params: {key} is a positive integer")),
        }
    };
    let dashboard = match params.get("dashboardId") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(_) => return Err("invalid params: dashboardId is a dashboard's id".into()),
    };
    let (table, view) = (id("tableId")?, id("viewId")?);
    if dashboard.is_some() && (table.is_some() || view.is_some()) {
        return Err("invalid params: name a dashboard, or a table and a view, not both".into());
    }
    // A view alone names its table.
    let table = match (table, view) {
        (None, Some(view_id)) => {
            let tables = file.list_tables().map_err(|error| error.to_string())?;
            let owner =
                tables.iter().find(|table| table.views.iter().any(|view| view.id == view_id)).ok_or_else(|| format!("not found: view {view_id}"))?;
            Some(owner.id)
        }
        (table, _) => table,
    };
    let shown = Shown { table, view, dashboard, ..Shown::default() };
    let picture = kition_table_picture::draw(file, &shown, None)?;
    Ok((shown, picture.shown))
}
