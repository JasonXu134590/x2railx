// SPDX-License-Identifier: GPL-3.0-only
//! Section paint keys and endpoint-relative geometry reversal for x2railx.

use serde_json::{json, Value};

pub const PAINT: &[&str] = &[
    "styleId",
    "color",
    "width",
    "removeBackdrop",
    "cap",
    "opacity",
];

/// Reverse endpoint-relative geometry parameters when a segment's direction is flipped.
pub fn reverse_geometry(g: &mut Value) {
    let num = |key: &str, default: f64| g[key].as_f64().unwrap_or(default);
    match g["kind"].as_str().unwrap_or("auto") {
        "diagonal" | "orthogonal" | "rotatedOrthogonal" => {
            let start = num("offsetStart", 0.);
            let end = num("offsetEnd", 0.);
            g["reverse"] = json!(g["reverse"] != true);
            g["offsetStart"] = json!(end);
            g["offsetEnd"] = json!(start);
        }
        "intersectingRays" => {
            let start_angle = num("startAngle", 0.);
            let end_angle = num("endAngle", 90.);
            let start = num("offsetStart", 0.);
            let end = num("offsetEnd", 0.);
            g["startAngle"] = json!(end_angle);
            g["endAngle"] = json!(start_angle);
            g["offsetStart"] = json!(end);
            g["offsetEnd"] = json!(start);
        }
        "quadratic" => {
            let along = num("along", 0.5);
            let normal = num("normal", -0.35);
            g["along"] = json!(1. - along);
            g["normal"] = json!(-normal);
        }
        _ => {}
    }
}
