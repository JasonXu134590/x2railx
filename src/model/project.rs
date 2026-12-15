// SPDX-License-Identifier: GPL-3.0-only
//! Minimal `railx.project` v4 document helpers for x2railx.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

const COLLECTIONS: &[&str] = &[
    "nodes",
    "paths",
    "annotations",
    "interchanges",
    "pathStyles",
    "pathOverrides",
    "stationStyles",
    "groups",
    "mapLayers",
    "icons",
];

/// Parse UTF-8 JSON text (stripping BOM and unwrapping up to 3 JSON-string layers).
pub fn parse_json_text(text: &str) -> Result<Value> {
    let mut val: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    for _ in 0..3 {
        let Some(inner) = val.as_str() else {
            break;
        };
        val = serde_json::from_str(inner)?;
    }
    val.as_object().context("JSON root must be an object")?;
    Ok(val)
}

/// Create an empty normalized `railx.project` v4 document.
pub fn empty() -> Value {
    normalize_native(json!({
        "schema": "railx.project",
        "version": 4,
        "metadata": { "name": "未命名线路图" },
        "canvas": { "width": 1600, "height": 1000 },
        "settings": { "background": "#ffffff", "lineWidth": 10 },
        "nextEntityId": 1
    }))
    .unwrap()
}

/// Normalize a `railx.project` v4 document produced by a converter adapter.
pub fn normalize_native(mut doc: Value) -> Result<Value> {
    let root = doc
        .as_object_mut()
        .context("project root must be an object")?;
    if root.get("schema").and_then(Value::as_str) != Some("railx.project") {
        bail!("not a Railability project");
    }
    if root.get("version").and_then(Value::as_u64) != Some(4) {
        bail!("unsupported Railability project version");
    }
    for &col in COLLECTIONS {
        match root.get(col) {
            Some(v) if !v.is_array() => bail!("collection '{col}' must be an array"),
            None => {
                root.insert(col.to_owned(), json!([]));
            }
            _ => {}
        }
    }
    root.entry("metadata").or_insert_with(|| json!({}));
    root.entry("settings").or_insert_with(|| json!({}));
    if root.get("toolbox").is_some_and(|v| !v.is_object()) {
        bail!("toolbox must be an object");
    }
    root.entry("toolbox").or_insert_with(|| json!({}));
    root.entry("canvas")
        .or_insert_with(|| json!({ "width": 1600, "height": 1000 }));
    root.remove("extensions");

    let min_next = max_id(&doc)
        .checked_add(1)
        .context("entity id space exhausted")?;
    let next_id = doc
        .get("nextEntityId")
        .and_then(Value::as_u64)
        .unwrap_or(min_next)
        .max(min_next);

    if let Some(nodes) = doc["nodes"].as_array_mut() {
        for node in nodes {
            if let Some(obj) = node.as_object_mut() {
                obj.remove("free");
            }
        }
    }
    doc["nextEntityId"] = json!(next_id);
    Ok(doc)
}

/// Return the highest entity ID present across all collections.
pub fn max_id(doc: &Value) -> u64 {
    COLLECTIONS
        .iter()
        .flat_map(|col| doc.get(*col).and_then(Value::as_array).into_iter().flatten())
        .filter_map(|item| item.get("id").and_then(Value::as_u64))
        .max()
        .unwrap_or(0)
}

fn parse_finite_number(val: &Value) -> Option<f64> {
    val.as_f64()
        .or_else(|| val.as_str()?.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

pub fn station_text_number(project: &Value, node: &Value, key: &str, fallback: f64) -> f64 {
    parse_finite_number(&node[key])
        .or_else(|| parse_finite_number(&project["settings"][key]))
        .unwrap_or(fallback)
}

pub fn station_text_setting<'a>(
    project: &'a Value,
    node: &'a Value,
    key: &str,
    fallback: &'a str,
) -> &'a str {
    node[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            project["settings"][key]
                .as_str()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or(fallback)
}
