// SPDX-License-Identifier: AGPL-3.0-only
pub mod vm;
mod cleanup;
mod identifiers;
mod settings;
mod station_scales;
mod tags;
mod validation;

const MAX_ID: u64 = 9_007_199_254_740_991;

use anyhow::Context;
use serde_json::{json, Map, Value};

use crate::model::project::max_id;
use std::collections::{HashMap, HashSet};

/// Import diagnostics are returned separately; no foreign code or settings are
/// hidden in the native document for later replay.
pub fn import_warnings(source: &Value) -> Vec<String> {
    let mut warnings = vec![];
    let config = &source["config"];
    let mut station_scopes = Vec::new();
    if custom_style_chain(&config["staStyleChain"]) {
        station_scopes.push("全局");
    }
    if custom_style_chain(&config["lineGroupDefault"]["staStyleChain"]) {
        station_scopes.push("默认线路组");
    }
    for (key, scope) in [
        ("lineGroups", "线路组"),
        ("lines", "线路"),
        ("points", "控制点"),
    ] {
        if items(source, key)
            .iter()
            .any(|v| custom_style_chain(&v["staStyleChain"]))
        {
            station_scopes.push(scope);
        }
    }
    if !station_scopes.is_empty() {
        warnings.push(format!(
            "自定义车站脚本（{}）需由 AARC 运行，转换后使用原生车站样式。",
            station_scopes.join("、")
        ));
    }
    if custom_style_chain(&config["tagStyleChain"]) {
        warnings.push("自定义标签脚本需由 AARC 运行，转换后使用原生文字样式。".into());
    }
    if !items(source, "timeSlices").is_empty()
        || items(source, "lines").iter().any(|line| {
            line["time"]
                .as_object()
                .is_some_and(|time| !time.is_empty())
        })
    {
        warnings.push("线路时间状态和时间切片未转换，线路按静态地图保留。".into());
    }
    if source["config"]["freePtClusterMode"] == "strict" {
        warnings
            .push("自由点站簇按原生距离规则合并；偏移吸附形成的站簇可使用换乘连接调整。".into());
    }
    if source["config"]["terrainSmooth"] == true
        || source["lines"]
            .as_array()
            .is_some_and(|lines| lines.iter().any(|l| l.get("terrainSmooth").is_some()))
    {
        warnings.push("地形交汇平滑采用原生路径圆角，交汇处外观可能不同。".into());
    }
    let mut members = std::collections::HashSet::new();
    let mut overlaps = false;
    for group in source["selectionGroups"].as_array().into_iter().flatten() {
        for key in ["ptIds", "tagIds"] {
            for id in group[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                overlaps |= !members.insert((key, id));
            }
        }
    }
    if overlaps {
        warnings.push("重叠选区组已合并为原生组合，可取消组合后重新选择。".into());
    }
    if !items(source, "customTools").is_empty() {
        warnings.push("自定义工具脚本需由 AARC 运行，转换后不保留。".into());
    }
    if config["bgRefImage"]["url"]
        .as_str()
        .is_some_and(|url| !url.trim().is_empty())
    {
        warnings.push("背景参考图外部链接未自动下载嵌入，请在编辑器中重新导入底图。".into());
    }
    warnings
}

fn custom_style_chain(chain: &Value) -> bool {
    chain
        .as_array()
        .and_then(|chain| chain.first())
        .and_then(Value::as_str)
        .is_some_and(|key| !key.is_empty() && key != "default")
}

pub fn recognizes(source: &Value) -> bool {
    source["points"].is_array() && source["lines"].is_array()
}

pub fn import_aarc(source: &Value, name: &str) -> anyhow::Result<Value> {
    import_prepared(source, name, None)
}

pub(crate) fn import_prepared(
    source: &Value,
    name: &str,
    request: Option<&mut Option<String>>,
) -> anyhow::Result<Value> {
    source.as_object().context("AARC root must be an object")?;
    if !recognizes(source) {
        anyhow::bail!("不是受支持的 AARC 项目（缺少 points/lines 数组）");
    }
    let normalized = identifiers::normalize(source)?;
    let source = normalized.as_ref().unwrap_or(source);
    let root = source.as_object().unwrap();
    let points = array(root, "points")
        .iter()
        .filter_map(Value::as_object)
        .map(map_point)
        .collect::<Vec<_>>();
    let lines = array(root, "lines")
        .iter()
        .filter_map(Value::as_object)
        .map(map_line)
        .collect::<Vec<_>>();
    let labels = array(root, "textTags")
        .iter()
        .filter_map(Value::as_object)
        .map(map_tag)
        .collect::<Vec<_>>();
    let canvas = root.get("cvsSize").and_then(Value::as_array);
    let canvas_width = canvas
        .and_then(|v| v.first())
        .cloned()
        .unwrap_or(json!(1600));
    let canvas_height = canvas
        .and_then(|v| v.get(1))
        .cloned()
        .unwrap_or(json!(1000));
    let mut document = json!({
        "schema": "railx.project", "version": 4,
        "metadata": {"name": name},
        "canvas": {"width": canvas_width, "height": canvas_height},
        "settings": root.get("config").cloned().unwrap_or_else(|| json!({})),
        "nextEntityId": root.get("idIncre").and_then(Value::as_u64).unwrap_or(1),
        "interchanges": array(root, "pointLinks"), "pathStyles": array(root, "lineStyles"), "pathOverrides": array(root, "styleSlices"),
        "groups": array(root, "lineGroups"), "icons": array(root, "textTagIcons"),
        "toolbox": {}
    });
    // These values are already converted. Move them into the document instead
    // of serializing their complete trees through json! a second time.
    document["nodes"] = Value::Array(points);
    document["paths"] = Value::Array(lines);
    document["annotations"] = Value::Array(labels);
    if let (Some(meta), Some(target)) = (
        root.get("meta").and_then(Value::as_object),
        document
            .pointer_mut("/metadata")
            .and_then(Value::as_object_mut),
    ) {
        for key in ["name", "description", "author"] {
            if let Some(value) = meta.get(key).filter(|value| value.is_string()) {
                target
                    .entry(key.to_owned())
                    .or_insert_with(|| value.clone());
            }
        }
    }
    let required_next = max_id(&document)
        .checked_add(1)
        .context("native identifier space exhausted")?;
    let next = document
        .get("nextEntityId")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(required_next);
    document["nextEntityId"] = json!(next);
    if let Some(origin) = root
        .get("railabilityCanvasOrigin")
        .and_then(Value::as_array)
    {
        if let (Some(x), Some(y)) = (
            origin.first().and_then(Value::as_f64),
            origin.get(1).and_then(Value::as_f64),
        ) {
            if x.is_finite() && y.is_finite() {
                document["canvas"]["x"] = json!(x);
                document["canvas"]["y"] = json!(y);
                for key in ["nodes", "annotations"] {
                    for item in document[key].as_array_mut().unwrap() {
                        if let Some(pos) = item.get("position").and_then(Value::as_array) {
                            if let (Some(px), Some(py)) = (
                                pos.first().and_then(Value::as_f64),
                                pos.get(1).and_then(Value::as_f64),
                            ) {
                                item["position"] = json!([px + x, py + y]);
                            }
                        }
                    }
                }
            }
        }
    }
    materialize_colors(&mut document);
    cleanup::imported(&mut document);
    normalize_style_numbers(&mut document);
    document["settings"] = settings::import(&document["settings"]);
    rename_collection(
        &mut document["interchanges"],
        &[("pts", "nodeIds"), ("type", "connectionType")],
    );
    rename_collection(
        &mut document["pathOverrides"],
        &[
            ("line", "pathId"),
            ("fromPt", "startNodeId"),
            ("toPt", "endNodeId"),
            ("style", "styleId"),
        ],
    );
    normalize_style_references(&mut document);
    complete_import_references(&mut document)?;
    import_properties(source, &mut document, request)?;
    organize_imported_transport(&mut document);
    validation::validate(&document)?;
    crate::model::project::normalize_native(document)
}

fn normalize_style_references(document: &mut Value) {
    let styles: HashSet<_> = items(document, "pathStyles")
        .iter()
        .filter_map(|style| style["id"].as_i64())
        .collect();
    let missing = |style: &Value| {
        style
            .as_i64()
            .is_some_and(|id| id != 0 && id.unsigned_abs() <= MAX_ID && !styles.contains(&id))
    };

    // A deleted AARC style leaves its references behind. A line uses its base
    // stroke, while a style slice falls back to the line's style.
    for path in document["paths"].as_array_mut().unwrap() {
        if path["styleId"] == -1 {
            path["styleId"] = json!("inherit");
        } else if missing(&path["styleId"]) {
            path["styleId"] = json!(0);
        }
    }
    for span in document["pathOverrides"].as_array_mut().unwrap() {
        if span["styleId"] == -1 || missing(&span["styleId"]) {
            span.as_object_mut().unwrap().remove("styleId");
        }
    }
}

// AARC range inputs can persist their values as strings. Convert only the
// known numeric style fields at the exchange boundary, before native validation.
// Null optional values have the same rendering semantics as omitted fields.
fn normalize_style_numbers(document: &mut Value) {
    for style in document["pathStyles"].as_array_mut().unwrap() {
        for layer in style
            .get_mut("layers")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let Some(layer) = layer.as_object_mut() else {
                continue;
            };
            for key in ["width", "offset", "opacity"] {
                if layer.get(key).is_some_and(Value::is_null) {
                    layer.remove(key);
                } else if let Some(number) = layer
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                {
                    layer.insert(key.into(), json!(number));
                }
            }
        }
    }
}

/// Exchange files may omit resource IDs and contain dangling point references.
/// Materialize their existing rendering semantics only at this adapter boundary;
/// native files are validated without repairing or discarding their objects.
fn complete_import_references(document: &mut Value) -> anyhow::Result<()> {
    let nodes: std::collections::HashSet<_> = document["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["id"].as_u64())
        .collect();
    for kind in ["paths", "interchanges"] {
        for item in document[kind].as_array_mut().unwrap() {
            if let Some(ids) = item["nodeIds"].as_array_mut() {
                ids.retain(|id| id.as_u64().is_some_and(|id| nodes.contains(&id)));
            }
        }
    }
    let mut next = document["nextEntityId"].as_u64().unwrap();
    for kind in [
        "nodes",
        "paths",
        "annotations",
        "interchanges",
        "pathStyles",
        "pathOverrides",
        "groups",
        "icons",
    ] {
        for item in document[kind].as_array_mut().unwrap() {
            anyhow::ensure!(item.is_object(), "{kind}: expected an object");
            if item.get("id").is_none() {
                item["id"] = json!(next);
                next = next
                    .checked_add(1)
                    .context("native identifier space exhausted")?;
            }
        }
    }
    document["nextEntityId"] = json!(next);
    Ok(())
}

fn map_point(p: &Map<String, Value>) -> Value {
    mapped(
        p,
        &[
            "id", "pos", "dir", "sta", "name", "nameS", "nameP", "nameSize", "anchorX", "anchorY",
            "noLeader", "free",
        ],
        &[
            ("id", "id"),
            ("pos", "position"),
            ("dir", "direction"),
            ("name", "name"),
            ("nameS", "secondaryName"),
            ("nameP", "labelOffset"),
            ("nameSize", "labelScale"),
            ("noLeader", "noLeader"),
        ],
        |out| {
            out.insert(
                "station".into(),
                json!(p.get("sta").is_some_and(|v| v == 1 || v == true)),
            );
            if p.contains_key("anchorX") || p.contains_key("anchorY") {
                let sign = |v: f64| if v.abs() < 1e-4 { 0. } else { v.signum() };
                let ox = p
                    .get("nameP")
                    .and_then(|v| v.get(0))
                    .and_then(number)
                    .unwrap_or(0.);
                let oy = p
                    .get("nameP")
                    .and_then(|v| v.get(1))
                    .and_then(number)
                    .unwrap_or(-18.);
                out.insert(
                    "anchor".into(),
                    json!([
                        p.get("anchorX").and_then(number).unwrap_or_else(|| sign(ox)),
                        p.get("anchorY").and_then(number).unwrap_or_else(|| sign(oy))
                    ]),
                );
            }
        },
    )
}
fn map_line(p: &Map<String, Value>) -> Value {
    mapped(
        p,
        &[
            "id",
            "pts",
            "name",
            "nameSub",
            "color",
            "colorPre",
            "type",
            "width",
            "ptNameSize",
            "ptNameSnapSize",
            "ptSize",
            "ptSnapSize",
            "style",
            "group",
            "parent",
            "zIndex",
            "isFilled",
            "cap",
            "removeCarpet",
        ],
        &[
            ("id", "id"),
            ("pts", "nodeIds"),
            ("geometry", "geometry"),
            ("name", "name"),
            ("nameSub", "secondaryName"),
            ("color", "color"),
            ("colorPre", "colorPreset"),
            ("width", "width"),
            ("ptNameSize", "stationLabelScale"),
            ("ptNameSnapSize", "stationLabelSnapScale"),
            ("ptSize", "stationScale"),
            ("ptSnapSize", "stationSnapScale"),
            ("style", "styleId"),
            ("group", "groupId"),
            ("parent", "parentId"),
            ("zIndex", "zIndex"),
            ("isFilled", "filled"),
            ("cap", "cap"),
            ("removeCarpet", "removeBackdrop"),
            ("locked", "locked"),
        ],
        |out| {
            out.insert(
                "kind".into(),
                json!(if p.get("type").and_then(Value::as_i64) == Some(1) {
                    "terrain"
                } else {
                    "rail"
                }),
            );
        },
    )
}
fn map_tag(p: &Map<String, Value>) -> Value {
    mapped(
        p,
        &[
            "id",
            "forId",
            "pos",
            "text",
            "textS",
            "textOp",
            "textSOp",
            "padding",
            "textAlign",
            "width",
            "anchorX",
            "anchorY",
            "opacity",
            "removeCarpet",
            "sunken",
            "dropCap",
            "icon",
        ],
        &[
            ("id", "id"),
            ("forId", "targetId"),
            ("pos", "position"),
            ("text", "text"),
            ("textS", "secondaryText"),
            ("textOp", "style"),
            ("textSOp", "secondaryStyle"),
            ("padding", "padding"),
            ("textAlign", "align"),
            ("width", "width"),
            ("opacity", "opacity"),
            ("removeCarpet", "removeBackdrop"),
            ("sunken", "behind"),
            ("dropCap", "dropCap"),
            ("dropCapLength", "dropCapLength"),
            ("icon", "iconId"),
        ],
        |_| {},
    )
}
fn mapped<F: FnOnce(&mut Map<String, Value>)>(
    src: &Map<String, Value>,
    _known: &[&str],
    pairs: &[(&str, &str)],
    extra: F,
) -> Value {
    let mut out = Map::new();
    for (from, to) in pairs {
        if let Some(v) = src.get(*from) {
            out.insert((*to).into(), v.clone());
        }
    }
    extra(&mut out);
    Value::Object(out)
}
fn array<'a>(root: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    root.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
pub(super) fn materialize_colors(document: &mut Value) {
    let settings = document["settings"].clone();
    if let Some(paths) = document.get_mut("paths").and_then(Value::as_array_mut) {
        for path in paths {
            let color = match path["colorPreset"].as_i64() {
                Some(1) => Some(settings["colorPresetArea"].as_str().unwrap_or("#cccccc")),
                Some(2) => Some(settings["colorPresetWater"].as_str().unwrap_or("#c3e5eb")),
                Some(3) => Some(
                    settings["colorPresetGreenland"]
                        .as_str()
                        .unwrap_or("#ceeda4"),
                ),
                Some(4) => Some(
                    settings["colorPresetIsland"]
                        .as_str()
                        .or(settings["bgColor"].as_str())
                        .or(settings["background"].as_str())
                        .unwrap_or("#ffffff"),
                ),
                _ => None,
            };
            if let Some(color) = color {
                path["color"] = json!(color);
            }
            if let Some(map) = path.as_object_mut() {
                map.remove("colorPreset");
            }
        }
    }
}

fn rename_collection(value: &mut Value, fields: &[(&str, &str)]) {
    if let Some(items) = value.as_array_mut() {
        for item in items {
            if let Some(map) = item.as_object_mut() {
                for (source, target) in fields {
                    if let Some(value) = map.remove(*source) {
                        map.insert((*target).into(), value);
                    }
                }
            }
        }
    }
}

// Exchange properties are resolved here into editable native data.
fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn copy(src: &Value, dst: &mut Value, pairs: &[(&str, &str)]) {
    for (a, b) in pairs {
        if let Some(v) = src.get(*a).filter(|v| !v.is_null()) {
            dst[*b] = v.clone();
        }
    }
}

fn import_properties(source: &Value, doc: &mut Value, request: Option<&mut Option<String>>) -> anyhow::Result<()> {
    let config = &source["config"];
    let paths: HashMap<_, _> = items(source, "lines")
        .iter()
        .filter_map(|p| Some((p["id"].as_u64()?, p)))
        .collect();
    let points: HashMap<_, _> = items(source, "points")
        .iter()
        .filter_map(|p| Some((p["id"].as_u64()?, p)))
        .collect();
    let colors: HashMap<_, _> = items(doc, "paths")
        .iter()
        .filter_map(|p| Some((p["id"].as_u64()?, p["color"].as_str()?.to_owned())))
        .collect();
    for path in doc["paths"].as_array_mut().unwrap() {
        let Some(src) = path["id"].as_u64().and_then(|id| paths.get(&id)) else {
            continue;
        };
        if let Some(map) = path.as_object_mut() {
            for key in [
                "stationScale",
                "stationSnapScale",
                "stationLabelScale",
                "stationLabelSnapScale",
            ] {
                if map.get(key).and_then(number).is_some_and(|v| v <= 0.) {
                    map.remove(key);
                }
            }
        }
        backdrop(src, config, path, false);
        if config.get("lineTurn45Ratio").is_some() || config.get("lineTurn135Ratio").is_some() {
            if !path["geometry"].is_object() {
                path["geometry"] = json!({"kind":"auto"});
            }
            // Native angleRadii order is [135° obtuse/gentle, 45° acute/sharp].
            path["geometry"]["angleRadii"] = json!([
                number(&config["lineTurn135Ratio"])
                    .filter(|n| *n > 0.)
                    .unwrap_or(2.414_213_5 * 0.618),
                number(&config["lineTurn45Ratio"])
                    .filter(|n| *n > 0.)
                    .unwrap_or(1. / (2.414_213_5 * 0.618))
            ]);
        }
        if path["kind"] == "terrain" {
            let w = number(&path["width"]).filter(|n| *n > 0.).unwrap_or(1.);
            if (w - 1.).abs() > 1e-6 {
                let base_corner = number(&config["lineTurnAreaRadius"])
                    .filter(|n| *n >= 0.)
                    .unwrap_or(30.);
                let base_lw = number(&config["lineWidth"])
                    .filter(|n| *n > 0.)
                    .unwrap_or(14.);
                if !path["geometry"].is_object() {
                    path["geometry"] = json!({"kind":"auto"});
                }
                if path["geometry"].get("corner").is_none() {
                    path["geometry"]["corner"] = json!(base_corner + base_lw * w / 2.);
                }
            }
        }
        if let Some(prefix) = src["nameShort"].as_str() {
            path["numbering"] = json!({"enabled":true,"prefix":prefix,"numbers":{}});
        }
        for id in items(src, "pts").iter().filter_map(Value::as_u64) {
            let Some(point) = points.get(&id) else {
                continue;
            };
            let key = src["id"].to_string();
            if let Some(corner) = point["turnRadiusPerLine"]
                .get(&key)
                .filter(|v| v.is_object())
            {
                if !path["geometry"].is_object() {
                    path["geometry"] = json!({"kind":"auto"});
                }
                if !path["geometry"]["corners"].is_object() {
                    path["geometry"]["corners"] = json!({});
                }
                let mut native = json!({});
                copy(
                    corner,
                    &mut native,
                    &[
                        ("corner", "radius"),
                        ("segHead", "outgoingRadius"),
                        ("segTail", "incomingRadius"),
                    ],
                );
                path["geometry"]["corners"][id.to_string()] = native;
            }
            if let Some(n) = point["staNumberPerLine"][&key].as_str() {
                if !path["numbering"].is_object() {
                    path["numbering"] = json!({"enabled":true,"numbers":{}});
                }
                path["numbering"]["numbers"][id.to_string()] = json!(n);
            }
            if point["staNumberSkipPerLine"][&key] == true {
                if !path["numbering"].is_object() {
                    path["numbering"] = json!({"enabled":true,"numbers":{}});
                }
                if !path["numbering"]["skip"].is_object() {
                    path["numbering"]["skip"] = json!({});
                }
                path["numbering"]["skip"][id.to_string()] = json!(true);
            }
            if let Some(direction @ (1 | 2)) = point["runningDirPerLine"][&key].as_u64() {
                if !path["stationDirections"].is_object() {
                    path["stationDirections"] = json!({});
                }
                path["stationDirections"][id.to_string()] =
                    json!(if direction == 1 { "forward" } else { "reverse" });
            }
        }
        if src["gradient"].is_object()
            && src["parent"].as_u64().is_some_and(|id| id != 0)
            && path["kind"] != "terrain"
        {
            if let Some(paint) = gradient(src, &paths, &points, &colors) {
                path["paint"] = paint;
            }
        }
    }
    import_styles(source, doc);
    for node in doc["nodes"].as_array_mut().unwrap() {
        if let Some(src) = node["id"].as_u64().and_then(|id| points.get(&id)) {
            if src["noCluster"] == true
                || (src["free"] == true && config["freePtClusterMode"] == "off")
            {
                node["separateCluster"] = json!(true);
            }
        }
    }
    let (effective_scales, clusters) = station_scales::resolve_scales(source, doc);
    if let Some(slot) = request {
        *slot = vm::request(source, &clusters)?;
    }
    let settings = doc["settings"].clone();
    let mut nodes = doc["nodes"].take();
    for node in nodes.as_array_mut().unwrap() {
        let Some(id) = node["id"].as_u64() else {
            continue;
        };
        let Some(src) = points.get(&id) else {
            continue;
        };
        halo(&src["nameCarpet"], node);
        if node.get("labelScale").and_then(number).is_some_and(|v| v <= 0.) {
            node.as_object_mut().unwrap().remove("labelScale");
        }
        let main_count = node["name"]
            .as_str()
            .unwrap_or("")
            .lines()
            .filter(|s| !s.trim().is_empty())
            .count() as f64;
        let sub_count = node["secondaryName"]
            .as_str()
            .unwrap_or("")
            .lines()
            .filter(|s| !s.trim().is_empty())
            .count() as f64;
        if main_count == 0. && sub_count == 0. {
            continue;
        }
        let eff = effective_scales.get(&id).copied().unwrap_or_default();
        let ratio = number(&src["nameSize"])
            .filter(|n| *n > 0.)
            .unwrap_or(eff.name);
        let secondary = number(&src["nameSSize"])
            .filter(|n| *n > 0.)
            .or_else(|| (eff.secondary_name > 0.).then_some(eff.secondary_name))
            .unwrap_or(ratio);
        let has_transform = [
            "nameAngle",
            "nameScaleX",
            "nameScaleY",
            "nameSScaleX",
            "nameSScaleY",
        ]
        .iter()
        .any(|k| src.get(*k).is_some());
        let needs_layout = (secondary - ratio).abs() > 1e-6 || has_transform;
        // Railability clamps inherited station label scales to >= 1.0, so materialize
        // sub-1.0 scales (and any node with independent layout) directly on labelScale.
        if ratio < 1. - 1e-6 || needs_layout {
            node["labelScale"] = json!(ratio);
        }
        if !needs_layout {
            continue;
        }
        let mut layout = initial_layout(doc, node);
        let angle = number(&src["nameAngle"]).unwrap_or(0.).to_degrees();
        let main_size = number(&settings["stationNameSize"]).unwrap_or(26.);
        let main_row = number(&settings["stationNameLineHeight"])
            .unwrap_or(30.)
            .max(main_size * 1.16);
        let sub_size =
            number(&settings["stationSecondaryNameSize"]).unwrap_or(18.) * secondary / ratio;
        let sub_row = (number(&settings["stationSecondaryLineHeight"]).unwrap_or(20.) * secondary
            / ratio)
            .max(sub_size * 1.16);
        let sign = |v: f64| if v.abs() < 1e-4 { 0. } else { v.signum() };
        let anchor = node["anchor"][1]
            .as_f64()
            .unwrap_or_else(|| sign(number(&node["labelOffset"][1]).unwrap_or(-18.)));
        let height = main_row * main_count + sub_row * sub_count;
        let top = if anchor < 0. {
            let bottom_margin = if sub_count > 0. {
                sub_row - sub_size
            } else {
                main_row - main_size
            };
            -height + bottom_margin / 2.
        } else if anchor > 0. {
            let top_margin = if main_count > 0. {
                main_row - main_size
            } else {
                sub_row - sub_size
            };
            -top_margin / 2.
        } else {
            -height / 2.
        };
        layout["secondary"]["size"] = json!(sub_size);
        layout["secondary"]["lineHeight"] = json!(sub_row);
        for (part, xkey, ykey, y) in [
            ("main", "nameScaleX", "nameScaleY", top),
            (
                "secondary",
                "nameSScaleX",
                "nameSScaleY",
                top + main_count * main_row,
            ),
        ] {
            let sx = number(&src[xkey])
                .or_else(|| number(&src["nameScaleX"]))
                .unwrap_or(1.);
            let sy = number(&src[ykey])
                .or_else(|| number(&src["nameScaleY"]))
                .unwrap_or(1.);
            let (sin, cos) = angle.to_radians().sin_cos();
            layout[part]["offset"] = json!([-y * sin, y * cos]);
            layout[part]["rotation"] = json!(angle);
            layout[part]["scaleX"] = json!(sx);
            layout[part]["scaleY"] = json!(sy);
        }
        node["labelLayout"] = layout;
    }
    doc["nodes"] = nodes;
    import_sub_unit_station_styles(doc, &effective_scales)?;
    let tags: HashMap<_, _> = items(source, "textTags")
        .iter()
        .filter_map(|p| Some((p["id"].as_u64()?, p)))
        .collect();
    for tag in doc["annotations"].as_array_mut().unwrap() {
        let Some(src) = tag["id"].as_u64().and_then(|id| tags.get(&id)) else {
            continue;
        };
        if let Some(angle) = number(&src["angle"]) {
            tag["rotation"] = json!(angle.to_degrees());
        }
        if let Some(z) = number(&src["zIndex"]) {
            tag["layer"] = json!(z);
        }
        let line_id = src["forId"].as_u64().filter(|id| *id != 0);
        let line = line_id.and_then(|id| paths.get(&id).copied());
        let line_color = line_id.and_then(|id| colors.get(&id).map(String::as_str));
        tags::import_defaults(src, config, line, line_color, tag);
        if line.is_none() {
            backdrop(src, config, tag, true);
        }
    }
    import_groups(source, doc)?;
    resolve_intervals(doc)?;
    import_free_point_overrides(source, doc)?;
    Ok(())
}

fn normalize_hex6(color: &str, fallback: &str) -> String {
    let trimmed = color.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return format!("#{}", hex.to_ascii_lowercase());
        }
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let b: Vec<char> = hex.chars().collect();
            return format!(
                "#{0}{0}{1}{1}{2}{2}",
                b[0].to_ascii_lowercase(),
                b[1].to_ascii_lowercase(),
                b[2].to_ascii_lowercase()
            );
        }
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "white" => "#ffffff".into(),
        "black" => "#000000".into(),
        _ => fallback.into(),
    }
}

fn import_sub_unit_station_styles(
    doc: &mut Value,
    effective_scales: &HashMap<u64, station_scales::EffectiveScales>,
) -> anyhow::Result<()> {
    let base_radius = number(&doc["settings"]["stationRadius"])
        .filter(|n| *n > 0.)
        .unwrap_or(10.);
    let base_stroke = number(&doc["settings"]["stationStrokeWidth"])
        .filter(|n| *n >= 0.)
        .unwrap_or(4.);
    let fill = normalize_hex6(
        doc["settings"]["stationFill"].as_str().unwrap_or("#ffffff"),
        "#ffffff",
    );
    let interchange_color = normalize_hex6(
        doc["settings"]["interchangeColor"]
            .as_str()
            .unwrap_or("#999999"),
        "#999999",
    );
    let bg = normalize_hex6(
        doc["settings"]["background"].as_str().unwrap_or("#ffffff"),
        "#ffffff",
    );

    let mut next = doc["nextEntityId"].as_u64().unwrap_or(1);
    let mut style_ids = HashMap::<u32, u64>::new();
    let mut created_styles = Vec::<Value>::new();

    for node in doc["nodes"].as_array_mut().unwrap() {
        if node["station"] != true || node.get("stationStyleId").is_some() {
            continue;
        }
        let Some(id) = node["id"].as_u64() else {
            continue;
        };
        let scale = effective_scales.get(&id).map_or(1., |s| s.station);
        if scale >= 1. - 1e-4 || scale <= 0. {
            continue;
        }
        let key = (scale * 1000.).round() as u32;
        let style_id = if let Some(&existing) = style_ids.get(&key) {
            existing
        } else {
            anyhow::ensure!(next < MAX_ID, "native identifier space exhausted");
            let sid = next;
            next += 1;
            let s = key as f64 / 1000.;
            let radius = (base_radius * s).max(0.5);
            let diameter = radius * 2.;
            let stroke = (base_stroke * s).clamp(0., 100.);
            let outer = diameter + stroke * 2.;
            created_styles.push(json!({
                "id": sid,
                "name": format!("站点缩放 {}%", (s * 100.).round() as u32),
                "layers": [{
                    "shape": "ellipse",
                    "width": diameter,
                    "height": diameter,
                    "fill": fill,
                    "stroke": "#64748b",
                    "strokeMode": "line",
                    "strokeWidth": stroke
                }],
                "interchange": {
                    "layers": [
                        {
                            "shape": "ellipse",
                            "width": diameter,
                            "height": diameter,
                            "fill": fill,
                            "stroke": interchange_color,
                            "strokeMode": "custom",
                            "strokeWidth": stroke
                        },
                        {
                            "shape": "ellipse",
                            "width": outer,
                            "height": outer,
                            "fill": bg,
                            "stroke": "none",
                            "strokeWidth": 0
                        }
                    ]
                },
                "cluster": {
                    "layers": [{
                        "shape": "roundedRect",
                        "width": diameter,
                        "height": diameter,
                        "radius": radius,
                        "fill": fill,
                        "stroke": interchange_color,
                        "strokeMode": "custom",
                        "strokeWidth": stroke
                    }]
                }
            }));
            style_ids.insert(key, sid);
            sid
        };
        node["stationStyleId"] = json!(style_id);
    }

    if !created_styles.is_empty() {
        if !doc["stationStyles"].is_array() {
            doc["stationStyles"] = json!([]);
        }
        doc["stationStyles"]
            .as_array_mut()
            .unwrap()
            .extend(created_styles);
        doc["nextEntityId"] = json!(next);
    }
    Ok(())
}

fn import_free_point_overrides(source: &Value, doc: &mut Value) -> anyhow::Result<()> {
    let free_ids: HashSet<u64> = items(source, "points")
        .iter()
        .filter(|p| p["free"] == true)
        .filter_map(|p| p["id"].as_u64())
        .collect();
    if free_ids.is_empty() {
        return Ok(());
    }
    let base_corner = number(&doc["settings"]["cornerRadius"])
        .filter(|n| *n >= 0.)
        .unwrap_or(30.);
    let base_lw = number(&doc["settings"]["lineWidth"])
        .filter(|n| *n > 0.)
        .unwrap_or(14.);
    let mut next = doc["nextEntityId"].as_u64().unwrap_or(1);
    let mut added = Vec::new();
    for path in items(doc, "paths") {
        let Some(path_id) = path["id"].as_u64() else {
            continue;
        };
        let node_ids = items(path, "nodeIds");
        let vertex_ids = items(path, "vertexIds");
        if node_ids.len() < 2 || node_ids.len() != vertex_ids.len() {
            continue;
        }
        let width = number(&path["width"]).filter(|n| *n > 0.).unwrap_or(1.);
        let corner = path["geometry"]["corner"].as_f64().unwrap_or_else(|| {
            if path["kind"] == "terrain" {
                base_corner + base_lw * width / 2.
            } else {
                base_corner * width + base_lw * width / 2.
            }
        });
        let mut i = 0;
        while i + 1 < node_ids.len() {
            let touches_free = |idx: usize| {
                node_ids[idx]
                    .as_u64()
                    .is_some_and(|id| free_ids.contains(&id))
                    || node_ids[idx + 1]
                        .as_u64()
                        .is_some_and(|id| free_ids.contains(&id))
            };
            if !touches_free(i) {
                i += 1;
                continue;
            }
            let start = i;
            while i + 1 < node_ids.len() && touches_free(i) {
                i += 1;
            }
            let end = i;
            anyhow::ensure!(next < MAX_ID, "native identifier space exhausted");
            added.push(json!({
                "id": next,
                "pathId": path_id,
                "startNodeId": node_ids[start],
                "endNodeId": node_ids[end],
                "startVertexId": vertex_ids[start],
                "endVertexId": vertex_ids[end],
                "geometry": {
                    "kind": "polyline",
                    "corner": corner
                }
            }));
            next += 1;
        }
    }
    if !added.is_empty() {
        doc["pathOverrides"]
            .as_array_mut()
            .unwrap()
            .extend(added);
        doc["nextEntityId"] = json!(next);
    }
    Ok(())
}

fn resolve_intervals(doc: &mut Value) -> anyhow::Result<()> {
    for path in doc["paths"].as_array_mut().unwrap() {
        let count = items(path, "nodeIds").len() as u64;
        path["vertexIds"] = json!((1..=count).collect::<Vec<_>>());
        path["nextVertexId"] = json!(count + 1);
    }
    let paths: HashMap<_, _> = items(doc, "paths")
        .iter()
        .filter_map(|p| Some((p["id"].as_u64()?, p)))
        .collect();
    let mut resolved = vec![];
    for mut span in items(doc, "pathOverrides").to_vec() {
        let Some(path) = span["pathId"].as_u64().and_then(|id| paths.get(&id)) else {
            continue;
        };
        if span["startNodeId"] == span["endNodeId"] {
            continue;
        }
        let positions = |key: &str| {
            items(path, "nodeIds")
                .iter()
                .enumerate()
                .filter_map(|(i, id)| (*id == span[key]).then_some(i))
                .collect::<Vec<_>>()
        };
        let a = positions("startNodeId");
        let b = positions("endNodeId");
        let pair = match (a.as_slice(), b.as_slice()) {
            ([a], [b]) => Some(((*a).min(*b), (*a).max(*b))),
            ([a], bs) => bs.iter().copied().filter(|b| b > a).min().map(|b| (*a, b)),
            (as_, [b]) => as_.iter().copied().filter(|a| a < b).max().map(|a| (a, *b)),
            _ => None,
        };
        if let Some((a, b)) = pair {
            span["startNodeId"] = path["nodeIds"][a].clone();
            span["endNodeId"] = path["nodeIds"][b].clone();
            span["startVertexId"] = path["vertexIds"][a].clone();
            span["endVertexId"] = path["vertexIds"][b].clone();
            resolved.push(span);
        }
    }
    doc["pathOverrides"] = json!(resolved);
    Ok(())
}
fn halo(src: &Value, dst: &mut Value) {
    copy(
        src,
        dst,
        &[
            ("width", "labelHaloWidth"),
            ("color", "labelHaloColor"),
            ("opacity", "labelHaloOpacity"),
        ],
    );
}
fn backdrop(src: &Value, config: &Value, dst: &mut Value, text: bool) {
    let enabled = src["carpet"]
        .as_bool()
        .or_else(|| src["removeCarpet"].as_bool().map(|b| !b))
        .or_else(|| config[if text { "textTagCarpet" } else { "lineCarpet" }].as_bool());
    if text {
        if enabled == Some(false) {
            dst["labelHaloOpacity"] = json!(0.);
        } else if let Some(v) =
            number(&src["carpetOpacity"]).or_else(|| number(&config["textTagCarpetOpacity"]))
        {
            dst["labelHaloOpacity"] = json!(v);
        }
        if let Some(v) = src
            .get("carpetWidth")
            .filter(|v| !v.is_null())
            .or_else(|| config.get("textTagCarpetWidth"))
        {
            dst["labelHaloWidth"] = number(v).map_or_else(|| v.clone(), |n| json!(n));
        }
        // Modern carpet controls the text outline, independently of badge fill.
        if src.get("carpet").is_some() {
            dst.as_object_mut().unwrap().remove("removeBackdrop");
        }
    } else {
        if let Some(enabled) = enabled {
            dst["removeBackdrop"] = json!(!enabled);
        }
        copy(
            src,
            dst,
            &[
                ("carpetWidth", "backdropPadding"),
                ("carpetOpacity", "backdropOpacity"),
            ],
        );
    }
}

fn gradient(
    line: &Value,
    lines: &HashMap<u64, &Value>,
    points: &HashMap<u64, &Value>,
    colors: &HashMap<u64, String>,
) -> Option<Value> {
    let g = &line["gradient"];
    let ids = items(line, "pts");
    let first = points.get(&ids.first()?.as_u64()?)?;
    let last = points.get(&ids.last()?.as_u64()?)?;
    let connected = |id: &Value| {
        lines
            .values()
            .filter(|p| p["id"] != line["id"] && p["type"] != 1 && items(p, "pts").contains(id))
            .min_by_key(|p| (p["id"] == line["parent"], p["id"].as_u64().unwrap_or(0)))
            .copied()
    };
    let ends = if ids.first() == ids.last() {
        [None, None]
    } else {
        [connected(ids.first()?), connected(ids.last()?)]
    };
    let automatic = (0..2)
        .filter(|i| ends[*i].is_some())
        .min_by_key(|i| (ends[*i].unwrap()["id"] == line["parent"], 1 - i));
    let specified = g["targetLine"]
        .as_u64()
        .and_then(|id| lines.get(&id).copied());
    let explicit_color = g["targetLine"]
        .as_u64()
        .is_none()
        .then(|| g["targetColor"].as_str())
        .flatten();
    let resolved_color = |p: &Value| colors.get(&p["id"].as_u64()?).map(String::as_str);
    let target_color = specified
        .and_then(resolved_color)
        .or(explicit_color)
        .or_else(|| automatic.and_then(|i| ends[i]).and_then(resolved_color))?;
    let target_end = specified
        .and_then(|p| {
            if items(p, "pts").contains(ids.last()?) {
                Some(1)
            } else if items(p, "pts").contains(ids.first()?) {
                Some(0)
            } else {
                None
            }
        })
        .or_else(|| {
            automatic.map(|i| {
                // A manual color on a branch attached only to its parent belongs at
                // the free end; the parent color remains at the connection.
                if explicit_color.is_some() && ends[i].unwrap()["id"] == line["parent"] {
                    1 - i
                } else {
                    i
                }
            })
        });
    let dx = number(&last["pos"][0])? - number(&first["pos"][0])?;
    let dy = number(&last["pos"][1])? - number(&first["pos"][1])?;
    let sign = if target_end == Some(0) { -1. } else { 1. };
    let mut angle = number(&g["angle"]).unwrap_or_else(|| (dy * sign).atan2(dx * sign));
    if target_end.is_some() && (angle.cos() * dx + angle.sin() * dy) * sign < 0. {
        angle += std::f64::consts::PI;
    }
    let range = match (number(&g["range"][0]), number(&g["range"][1])) {
        (Some(a), Some(b)) if 0. <= a && a <= b && b <= 1. => [a, b],
        _ => [0.25, 0.75],
    };
    Some(
        json!({"kind":"linear","angle":angle.to_degrees().rem_euclid(360.),"start":range[0],"end":range[1],"color":target_color}),
    )
}

fn import_styles(source: &Value, doc: &mut Value) {
    let styles: HashMap<_, _> = items(source, "lineStyles")
        .iter()
        .filter_map(|s| Some((s["id"].as_u64()?, s)))
        .collect();
    let patterns: HashMap<_, _> = items(source, "patterns")
        .iter()
        .filter_map(|s| Some((s["id"].as_u64()?, s)))
        .collect();
    for style in doc["pathStyles"].as_array_mut().unwrap() {
        let Some(src) = style["id"].as_u64().and_then(|id| styles.get(&id)) else {
            continue;
        };
        for (layer, original) in style["layers"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(items(src, "layers"))
        {
            if original["colorMode"] == "bg" {
                layer["colorMode"] = json!("background");
            }
            let pattern = original
                .get("patternEmbedded")
                .filter(|v| v.is_object())
                .or_else(|| {
                    original["pattern"]
                        .as_u64()
                        .and_then(|id| patterns.get(&id).copied())
                });
            if let Some(p) = pattern {
                let grid = &p["grid"];
                let mut angles = vec![];
                for (key, angle) in [
                    ("horizontal", 0.),
                    ("vertical", 90.),
                    ("rise27", -26.565051177),
                    ("rise45", -45.),
                    ("rise63", -63.434948823),
                    ("fall27", 26.565051177),
                    ("fall45", 45.),
                    ("fall63", 63.434948823),
                ] {
                    if grid[key] == true {
                        angles.push(angle);
                    }
                }
                layer["hatch"] = json!({"width":number(&p["width"]).unwrap_or(10.),"height":number(&p["height"]).unwrap_or(10.),"strokeWidth":number(&grid["width"]).unwrap_or(1.),"color":grid["color"].as_str().unwrap_or("#000000"),"opacity":number(&grid["opacity"]).unwrap_or(1.),"angles":angles});
            }
        }
    }
}

fn import_groups(source: &Value, doc: &mut Value) -> anyhow::Result<()> {
    // A native combination has one owner. Overlapping saved selections become
    // their connected union rather than silently overwriting earlier membership.
    let mut sets: Vec<(HashSet<(bool, u64)>, String)> = vec![];
    for group in items(source, "selectionGroups") {
        let mut members: HashSet<_> = [(false, "ptIds"), (true, "tagIds")]
            .into_iter()
            .flat_map(|(tag, key)| {
                items(group, key)
                    .iter()
                    .filter_map(move |v| Some((tag, v.as_u64()?)))
            })
            .collect();
        let mut name = group["name"].as_str().unwrap_or("").to_owned();
        let mut i = 0;
        while i < sets.len() {
            if !sets[i].0.is_disjoint(&members) {
                let (old, old_name) = sets.remove(i);
                members.extend(old);
                if name.is_empty() {
                    name = old_name;
                }
                i = 0;
            } else {
                i += 1;
            }
        }
        if !members.is_empty() {
            sets.push((members, name));
        }
    }
    let mut next = doc["nextEntityId"].as_u64().unwrap_or(1);
    for (members, name) in sets {
        anyhow::ensure!(next < MAX_ID, "native identifier space exhausted");
        for (tag, key) in [(false, "nodes"), (true, "annotations")] {
            for item in doc[key].as_array_mut().unwrap() {
                if item["id"]
                    .as_u64()
                    .is_some_and(|id| members.contains(&(tag, id)))
                {
                    item["combinationId"] = json!(next);
                    if !name.is_empty() {
                        item["combinationName"] = json!(name);
                    }
                }
            }
        }
        next += 1;
    }
    doc["nextEntityId"] = json!(next);
    Ok(())
}

fn initial_layout(project: &Value, node: &Value) -> Value {
    let scale = node["labelScale"]
        .as_f64()
        .filter(|v| *v > 0.)
        .unwrap_or(1.);
    let setting = |key: &str, fallback: f64| {
        crate::model::project::station_text_number(project, node, key, fallback)
    };
    let main = setting("stationNameSize", 26.);
    let sub = setting("stationSecondaryNameSize", 18.);
    let main_row = setting("stationNameLineHeight", 30.).max(main * 1.16);
    let sub_row = setting("stationSecondaryLineHeight", 20.).max(sub * 1.16);
    let rows = |key: &str| {
        node[key]
            .as_str()
            .unwrap_or("")
            .lines()
            .filter(|s| !s.trim().is_empty())
            .count() as f64
    };
    let offset = node["labelOffset"].as_array();
    let ox = offset
        .and_then(|a| a.first())
        .and_then(Value::as_f64)
        .unwrap_or(0.);
    let oy = offset
        .and_then(|a| a.get(1))
        .and_then(Value::as_f64)
        .unwrap_or(-18.);
    let sign = |v: f64| if v.abs() < 1e-4 { 0. } else { v.signum() };
    let ax = node["anchor"][0].as_f64().unwrap_or(sign(ox));
    let ay = node["anchor"][1].as_f64().unwrap_or(sign(oy));
    let height = rows("name") * main_row + rows("secondaryName") * sub_row;
    let top = if ay < 0. {
        -height + (sub_row - sub) / 2.
    } else if ay > 0. {
        -(main_row - main) / 2.
    } else {
        -height / 2.
    };
    let vertical = node["labelOrientation"] == "vertical";
    let part = |size: f64, row: f64, y: f64, color: &str, weight: &str| {
        json!({
            "size":size,"lineHeight":row,"offset":[0,y + if offset.is_none() { -18. / scale } else { 0. }],
            "anchor":[ax,1],"rotation":0,"vertical":vertical,"lineShift":0,"trimLines":true,
            "color":crate::model::project::station_text_setting(project,node,color,if weight=="700" {"#000000"}else{"#888888"}),
            "font":crate::model::project::station_text_setting(project,node,if weight=="700" {"stationNameFont"}else{"stationSecondaryFont"},"system-ui"),
            "weight":crate::model::project::station_text_setting(project,node,if weight=="700" {"stationNameWeight"}else{"stationSecondaryWeight"},weight)
        })
    };
    let mut layout = json!({"main":part(main,main_row,top,"stationNameColor","700"),
        "secondary":part(sub,sub_row,top+rows("name")*main_row,"stationSecondaryColor","500")});
    if vertical {
        let width = rows("name") * main * 1.2 + rows("secondaryName") * sub * 1.2;
        let max_height = |key: &str, advance: f64| {
            node[key]
                .as_str()
                .unwrap_or("")
                .lines()
                .map(|s| s.trim().chars().count() as f64 * advance)
                .fold(0., f64::max)
        };
        let height = max_height("name", main_row).max(max_height("secondaryName", sub_row));
        let left = -if ax < 0. {
            width
        } else if ax > 0. {
            0.
        } else {
            width / 2.
        };
        let top = -if ay < 0. {
            height
        } else if ay > 0. {
            0.
        } else {
            height / 2.
        };
        let mut right = left + width;
        for (key, text, size, advance) in [
            ("main", "name", main, main_row),
            ("secondary", "secondaryName", sub, sub_row),
        ] {
            let span = rows(text) * size * 1.2;
            layout[key]["offset"] = json!([
                right - span / 2.,
                top + if offset.is_none() { -18. / scale } else { 0. }
            ]);
            layout[key]["anchor"] = json!([0, 1]);
            layout[key]["lineHeight"] = json!(size * 1.2);
            layout[key]["glyphAdvance"] = json!(advance);
            right -= span;
        }
    }
    layout
}
fn default_layers() -> Value {
    json!([{"id":0,"name":"地形","role":"terrain"},{"id":3,"name":"道路","role":"roads"},{"id":1,"name":"线路","role":"lines"},{"id":2,"name":"文本","role":"text"}])
}

/// Initial organization at an exchange-import boundary, before publishing the
/// document. Object locks and every geometry/reference field remain untouched.
fn organize_imported_transport(p: &mut Value) {
    let terrain_paths: HashSet<_> = items(p, "paths")
        .iter()
        .filter(|v| v["kind"] == "terrain")
        .filter_map(|v| v["id"].as_u64())
        .collect();
    let mut terrain_nodes = HashSet::new();
    let mut line_nodes = HashSet::new();
    for path in items(p, "paths") {
        let nodes = if path["kind"] == "terrain" {
            &mut terrain_nodes
        } else {
            &mut line_nodes
        };
        nodes.extend(items(path, "nodeIds").iter().filter_map(Value::as_u64));
    }
    let exclusive: HashSet<_> = terrain_nodes.difference(&line_nodes).copied().collect();
    p["mapLayers"] = default_layers();
    p["settings"]["activeMapLayer"] = json!(1);
    for kind in &["nodes", "paths", "annotations", "interchanges"] {
        for v in p[*kind].as_array_mut().into_iter().flatten() {
            let terrain = match *kind {
                "paths" => v["kind"] == "terrain",
                "nodes" => v["id"].as_u64().is_some_and(|id| exclusive.contains(&id)),
                "annotations" => v["targetId"]
                    .as_u64()
                    .is_some_and(|id| terrain_paths.contains(&id)),
                "interchanges" => {
                    !items(v, "nodeIds").is_empty()
                        && items(v, "nodeIds")
                            .iter()
                            .all(|id| id.as_u64().is_some_and(|id| exclusive.contains(&id)))
                }
                _ => false,
            };
            v["mapLayerId"] = json!(if *kind == "annotations"
                && (!v["image"].is_object()
                    && v["iconId"].as_u64().is_none()
                    && v["targetId"].as_u64().is_none())
            {
                2
            } else if terrain {
                0
            } else {
                1
            });
        }
    }
}
