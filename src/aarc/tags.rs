// SPDX-License-Identifier: AGPL-3.0-only
use serde_json::{json, Map, Value};

fn positive(value: &Value) -> Option<f64> {
    super::number(value).filter(|n| *n > 0.)
}

fn parse_hex_rgb(color: &str) -> Option<(f64, f64, f64)> {
    let hex = color.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(hex, 16).ok()?;
    let (r, g, b) = match hex.len() {
        3 => (((v >> 8) & 0xf) * 17, ((v >> 4) & 0xf) * 17, (v & 0xf) * 17),
        6 => ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff),
        _ => return None,
    };
    Some((r as f64 / 255., g as f64 / 255., b as f64 / 255.))
}

fn srgb_luminosity(color: &str) -> Option<f64> {
    let (r, g, b) = parse_hex_rgb(color)?;
    let lin = |c: f64| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

fn terrain_tag_text_color(terrain_color: &str) -> &'static str {
    if srgb_luminosity(terrain_color).is_some_and(|l| l > 0.9) {
        "#999999"
    } else {
        "#ffffff"
    }
}

pub(super) fn import_defaults(
    src: &Value,
    config: &Value,
    line: Option<&Value>,
    line_color: Option<&str>,
    tag: &mut Value,
) {
    if tag.get("targetId").and_then(Value::as_u64) == Some(0) {
        tag.as_object_mut().unwrap().remove("targetId");
    }
    let rail = line.filter(|line| line["type"] != 1);
    let terrain = line.is_some() && rail.is_none();
    let defaults = &config[if rail.is_some() {
        "textTagForLine"
    } else if terrain {
        "textTagForTerrain"
    } else {
        "textTagPlain"
    }];

    let anchor = ["anchorX", "anchorY"].map(|key| {
        super::number(&src[key])
            .or_else(|| super::number(&defaults[key]))
            .unwrap_or(0.)
    });
    if src.get("anchorX").is_some() || src.get("anchorY").is_some() {
        tag["anchor"] = json!(anchor);
    }
    if let Some(align) = src.get("textAlign").or_else(|| defaults.get("textAlign")) {
        if let Some(value) = super::number(align).or_else(|| align.is_null().then_some(anchor[0])) {
            tag["align"] = json!(value);
        }
    }

    if tag.get("width").and_then(super::number).is_some_and(|v| v <= 0.) {
        tag.as_object_mut().unwrap().remove("width");
    }

    // In AARC, textOp.size == 0 / textSOp.size == 0 falls back to category default.
    for style_key in ["style", "secondaryStyle"] {
        if let Some(map) = tag.get_mut(style_key).and_then(Value::as_object_mut) {
            if map.get("size").and_then(super::number).is_some_and(|v| v <= 0.) {
                map.remove("size");
            }
            if rail.is_some() || terrain {
                // AARC's renderForCommonLine and renderForTerrainLine ignore textOp.color/textSOp.color.
                map.remove("color");
            }
        }
    }

    let forced_color = if let Some(rail_line) = rail {
        rail_line["tagTextColor"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
    } else if terrain {
        let bg = line_color.unwrap_or("#cccccc");
        tag["labelHaloColor"] = json!(bg);
        tag["labelHaloWidth"] = json!(1.0);
        tag["labelHaloOpacity"] = json!(1.0);
        Some(terrain_tag_text_color(bg).to_owned())
    } else {
        None
    };

    if rail.is_some() {
        if src.get("dropCap").is_none() && config["textTagForLineDropCap"] == false {
            tag["dropCap"] = json!(false);
        }
        // AARC's default (edgeAnchorOutsidePadding = false) places the anchor on the inner text box;
        // Railability always anchors the outer padded box. Offset when anchored to an edge.
        if defaults["edgeAnchorOutsidePadding"] != true && (anchor[0] != 0. || anchor[1] != 0.) {
            let line_w = positive(&config["lineWidth"]).unwrap_or(14.0);
            let pad_mult = positive(&src["padding"])
                .or_else(|| positive(&defaults["padding"]))
                .unwrap_or(1.0);
            let pad = line_w * pad_mult / 2.0;
            if let (Some(px), Some(py)) = (
                tag["position"][0].as_f64(),
                tag["position"][1].as_f64(),
            ) {
                let dx = -anchor[0] * pad;
                let dy = -anchor[1] * pad;
                let angle = super::number(&src["angle"]).unwrap_or(0.);
                let (sin, cos) = angle.sin_cos();
                tag["position"] = json!([px + dx * cos - dy * sin, py + dx * sin + dy * cos]);
            }
        }
    }

    for (style, font, weight, slant) in [
        (
            "style",
            "textTagFont",
            "textTagFontWeight",
            "textTagFontStyle",
        ),
        (
            "secondaryStyle",
            "textTagSubFont",
            "textTagSubFontWeight",
            "textTagSubFontStyle",
        ),
    ] {
        let mut additions = Map::new();
        for (key, source) in [("font", font), ("weight", weight), ("style", slant)] {
            if let Some(value) = config[source].as_str().filter(|v| !v.trim().is_empty()) {
                if !tag[style][key]
                    .as_str()
                    .is_some_and(|v| !v.trim().is_empty())
                {
                    additions.insert(key.into(), json!(value));
                }
            }
        }
        if let Some(color) = forced_color.as_deref() {
            additions.insert("color".into(), json!(color));
        }
        if !additions.is_empty() {
            if let Some(native) = tag[style].as_object_mut() {
                native.extend(additions);
            } else {
                tag[style] = Value::Object(additions);
            }
        }
    }
}
