// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
//! Declarative RMP stroke primitives. The catalog is indexed by component type,
//! never by a project's city/name. Widths and dashes use native line-width units;
//! arrays are foreground-first. Source: RMP components/svgs/lines/styles.
use serde_json::{json, Value};
use std::sync::OnceLock;

pub(super) fn recipe(kind: &str) -> Option<&'static Value> {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            serde_json::from_str(include_str!("paint.json")).expect("RMP paint catalog")
        })
        .get(kind)
}

pub(super) fn style_name(kind: &str) -> Option<&'static str> {
    recipe(kind)?.get("name")?.as_str()
}

/// For simple single-stroke styles that need no custom pathStyle, return (width, cap).
pub(super) fn base_stroke(kind: &str) -> Option<(f64, &'static str)> {
    let r = recipe(kind)?;
    let width = r.get("baseWidth")?.as_f64()?;
    let cap = r.get("baseCap").and_then(Value::as_str).unwrap_or("round");
    Some((width, cap))
}

pub(super) fn layers(kind: &str, theme: &Value) -> Option<Value> {
    let mut layers = recipe(kind)?.get("layers")?.clone();
    for layer in layers.as_array_mut()? {
        if let Some(c) = layer.get("color").and_then(Value::as_str) {
            layer["color"] = match c {
                "$color" => theme[2].clone(),
                "$background" => {
                    let bg = theme[3].as_str().unwrap_or("#ffffff");
                    if bg.eq_ignore_ascii_case("#fff") {
                        json!("#ffffff")
                    } else if bg.eq_ignore_ascii_case("#000") {
                        json!("#000000")
                    } else {
                        json!(bg)
                    }
                }
                _ => layer["color"].clone(),
            };
        }
    }
    Some(layers)
}
