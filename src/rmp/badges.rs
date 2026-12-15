// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
//! Project component label metrics into existing editable annotation fields.
use super::n;
use serde_json::{json, Value};

pub(super) fn apply(tag: &mut Value, kind: &str, attrs: &Value) {
    let p = (
        tag["position"][0].as_f64().unwrap(),
        tag["position"][1].as_f64().unwrap(),
    );
    if kind == "jr-east-line-badge" {
        let name = attrs["names"][0].as_str().unwrap_or("");
        let num = attrs["num"].as_u64().unwrap_or(9);
        tag["text"] = json!(format!("{num}  {name}"));
        if !attrs["color"].is_array() {tag["background"]=json!("#9ACD32");}
        tag["style"] = json!({"size":10./30.,"color":attrs["color"][3].as_str().unwrap_or("#000000"),"weight":"400"});
        tag["secondaryStyle"] = json!({"size":5./16.,"color":"#000000","weight":"400"});
        tag["anchor"] = json!([1, 1]);
        tag["align"] = json!(0);
        return;
    }
    let (main, sub, origin) = match kind {
        "bjsubway-num-line-badge" => {
            let num = tag["text"].as_str().unwrap_or("").to_owned();
            tag["text"] = json!(format!("{num}号线"));
            tag["secondaryText"] = json!(format!("Line {num}"));
            (9., 4., "topLeft")
        }
        "bjsubway-text-line-badge" => (7., 4., "topLeft"),
        "chongqingrt-num-line-badge" | "chongqingrt-num-line-badge-2021" => (16., 4., "circle"),
        "chongqingrt-text-line-badge" | "chongqingrt-text-line-badge-2021" => (6., 2.5, "circle"),
        "gd-intercity-rwy-line-badge" => (8.63, 3.54, "topLeft"),
        "gzmtr-line-badge" if attrs["tram"] == true => (6.5, 3.2, "center"),
        "gzmtr-line-badge" => (12., 6., "center"),
        "chengdurt-line-badge" => (11., 4., "center"),
        "suzhourt-num-line-badge" => (12., 4., "center"),
        "shmetro-num-line-badge" => (14., 4., "center"),
        "shmetro-text-line-badge" => (9., 4., "center"),
        _ => {
            let scale = if attrs["tram"] == true { 0.5 } else { 1. };
            tag["style"]["size"] = json!(n(&tag["style"], "size", 0.6) * scale);
            tag["secondaryStyle"]["size"] = json!(n(&tag["secondaryStyle"], "size", 0.6) * scale);
            return;
        }
    };
    let fg = if kind.starts_with("bjsubway-")
        && matches!(attrs["color"][3].as_str(), Some("#000" | "#000000"))
    {
        "#003670"
    } else {
        attrs["color"][3].as_str().unwrap_or("#ffffff")
    };
    tag["style"] = json!({"size":main/30.,"color":fg});
    tag["secondaryStyle"] = json!({"size":sub/16.,"color":fg});
    if origin == "circle" {
        tag["position"] = json!([p.0 + 10., p.1 + 10.]);
        tag["anchor"] = json!([0, 0]);
    } else if origin == "center" {
        tag["anchor"] = json!([0, 0]);
    } else {
        tag["position"] = json!([p.0 + main * 0.25, p.1 + main * 0.15]);
        tag["anchor"] = json!([1, 1]);
    }
    tag["align"] = json!(0);
}
