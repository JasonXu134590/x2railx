// SPDX-License-Identifier: AGPL-3.0-only
use serde_json::{Map, Value};
pub const FIELDS: &[(&str, &str)] = &[
    ("bgColor", "background"),
    ("lineTurnAreaRadius", "cornerRadius"),
    ("lineCarpetWiden", "lineBackdropPadding"),
    ("lineCarpetColor", "lineBackdropColor"),
    ("lineCarpetOpacity", "lineBackdropOpacity"),
    ("ptStaSize", "stationRadius"),
    ("ptStaLineWidth", "stationStrokeWidth"),
    ("ptStaFillColor", "stationFill"),
    ("ptStaExchangeLineColor", "interchangeColor"),
    ("staNameFontSize", "stationNameSize"),
    ("staNameFont", "stationNameFont"),
    ("staNameFontWeight", "stationNameWeight"),
    ("staNameSubFont", "stationSecondaryFont"),
    ("staNameSubFontWeight", "stationSecondaryWeight"),
    ("staNameSubFontSize", "stationSecondaryNameSize"),
    ("staNameRowHeight", "stationNameLineHeight"),
    ("staNameSubRowHeight", "stationSecondaryLineHeight"),
    ("staNameColor", "stationNameColor"),
    ("staNameSubColor", "stationSecondaryColor"),
    ("textTagFontSizeBase", "labelSize"),
    ("textTagSubFontSizeBase", "labelSecondarySize"),
    ("textTagRowHeightBase", "labelLineHeight"),
    ("textTagSubRowHeightBase", "labelSecondaryLineHeight"),
    ("textTagFontColorHex", "labelColor"),
    ("textTagSubFontColorHex", "labelSecondaryColor"),
    ("textTagForLine", "lineBadge"),
    ("textTagForTerrain", "terrainBadge"),
    ("textTagPlain", "labelDefaults"),
    ("snapGridIntv", "gridSpacing"),
    ("snapOctaClingPtNameDist", "stationNameOffset"),
    ("snapOctaClingPtNameThrs", "stationNameSnapDistance"),
    ("snapOctaRayPtNameThrs", "stationNameAxisSnapDistance"),
    ("snapOctaClingPtPtDist", "interchangeSpacing"),
    ("snapOctaClingPtPtThrs", "interchangeSnapDistance"),
    ("lineWidthMapped", "lineScalePresets"),
    ("lineWidth", "lineWidth"),
    ("automaticStationClusters", "automaticStationClusters"),
];
pub fn import(value: &Value) -> Value {
    let mut out = Map::new();
    for (external, native) in FIELDS {
        if let Some(value) = value.get(*external) {
            out.insert((*native).into(), value.clone());
        }
    }
    let mut out = Value::Object(out);
    for (external, native) in [
        ("width", "stationNameHaloWidth"),
        ("color", "stationNameHaloColor"),
        ("opacity", "stationNameHaloOpacity"),
    ] {
        if let Some(v) = value["staNameCarpet"].get(external) {
            out[native] = v.clone();
        }
    }
    for key in ["lineBadge", "terrainBadge", "labelDefaults"] {
        if let Some(map) = out.get_mut(key).and_then(Value::as_object_mut) {
            map.retain(|key, _| {
                [
                    "padding",
                    "fontSize",
                    "subFontSize",
                    "textAlign",
                    "anchorX",
                    "anchorY",
                    "width",
                ]
                .contains(&key.as_str())
            });
        }
    }
    if let Some(presets) = out
        .get_mut("lineScalePresets")
        .and_then(Value::as_object_mut)
    {
        for preset in presets.values_mut() {
            if let Some(map) = preset.as_object_mut() {
                map.retain(|key, _| {
                    ["staSize", "staSnapSize", "staNameSize", "staNameSnapSize"]
                        .contains(&key.as_str())
                });
            }
        }
    }
    // AARC never draws a text halo on rail line badges (stroke = false in defaultTagStyle).
    out["lineBadgeHaloOpacity"] = serde_json::json!(0.0);
    // AARC's default textTagCarpetOpacity is 1.0 (Railability defaults labelHaloOpacity to 0.8).
    if value["textTagCarpet"] == false {
        out["labelHaloOpacity"] = serde_json::json!(0.0);
    } else if let Some(opacity) = value
        .get("textTagCarpetOpacity")
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
        .filter(|v| v.is_finite())
    {
        out["labelHaloOpacity"] = serde_json::json!(opacity.clamp(0., 1.));
    }
    out
}
