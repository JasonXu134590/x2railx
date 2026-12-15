// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
use anyhow::{bail, Context};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
mod badges;
mod helpers;
mod guangzhou;
mod jr;
mod labels;
mod paint;
mod numbering;
pub mod store;

pub struct Imported {
    pub project: Value,
    pub notes: Vec<String>,
}

pub fn recognizes(value: &Value) -> bool {
    value.get("graph").is_some()
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn n(v: &Value, key: &str, fallback: f64) -> f64 {
    v[key]
        .as_f64()
        .filter(|n| n.is_finite())
        .unwrap_or(fallback)
}
fn color(theme: &Value) -> &str {
    theme[2].as_str().unwrap_or("#64748b")
}
fn position(a: &Value) -> anyhow::Result<(f64, f64)> {
    let x = a["x"].as_f64().context("RMP 节点缺少有效 x 坐标")?;
    let y = a["y"].as_f64().context("RMP 节点缺少有效 y 坐标")?;
    if !x.is_finite() || !y.is_finite() || x.abs().max(y.abs()) > 1e9 {
        bail!("RMP 节点坐标超出支持范围");
    }
    Ok((x, y))
}
fn take_id(next: &mut u64) -> u64 {
    let id = *next;
    *next += 1;
    id
}

fn set_layer(obj: &mut Value, z: f64) {
    if z != 0. {
        obj["layer"] = json!(z);
    }
}

struct Edge {
    from: u64,
    to: u64,
    paint: Value,
    layers: Option<Value>,
    style_name: Option<String>,
    geometry: Value,
    rmp_style: String,
    store_key: Option<(&'static str, usize)>,
}

/// Composite coincident `bjsubway-single-color` white-halo underlays into their
/// matching same-theme overlay edge (e.g. `london-sandwich` / `london-dangleway`
/// / `london-rail` / `single-color` bridge-over halos in RMP maps).
fn composite_underlays(edges: &mut Vec<Edge>, store: &mut store::Store) {
    let mut removed = vec![false; edges.len()];
    for under_idx in 0..edges.len() {
        if removed[under_idx] || edges[under_idx].rmp_style != "bjsubway-single-color" {
            continue;
        }
        let uz = edges[under_idx]
            .paint
            .get("layer")
            .and_then(Value::as_f64)
            .unwrap_or(0.);
        let mut best_over: Option<(f64, usize)> = None;
        for over_idx in 0..edges.len() {
            if over_idx == under_idx
                || removed[over_idx]
                || edges[over_idx].rmp_style == "bjsubway-single-color"
            {
                continue;
            }
            let same_endpoints = (edges[under_idx].from == edges[over_idx].from
                && edges[under_idx].to == edges[over_idx].to)
                || (edges[under_idx].from == edges[over_idx].to
                    && edges[under_idx].to == edges[over_idx].from);
            if !same_endpoints
                || edges[under_idx].paint["visible"] != edges[over_idx].paint["visible"]
            {
                continue;
            }
            let oz = edges[over_idx]
                .paint
                .get("layer")
                .and_then(Value::as_f64)
                .unwrap_or(0.);
            if !(uz < oz || (uz == oz && under_idx < over_idx)) {
                continue;
            }
            let (under_geom, _) = directed(&edges[under_idx], edges[over_idx].from);
            if under_geom != edges[over_idx].geometry {
                continue;
            }
            if best_over.is_none_or(|(bz, bi)| oz < bz || (oz == bz && over_idx < bi)) {
                best_over = Some((oz, over_idx));
            }
        }
        let Some((_, over_idx)) = best_over else {
            continue;
        };
        let (under_style_name, halo) = if let Some(recipe) = store.recipe(("beijing", 2)) {
            (Some(s(recipe, "name").to_owned()), recipe["layers"][1].clone())
        } else {
            (
                Some("跨线描边".to_owned()),
                json!({"color":"#ffffff","width":1.6,"cap":"round"}),
            )
        };
        let over = &mut edges[over_idx];
        if let Some(key) = over.store_key.take() {
            if let Some(recipe) = store.recipe(key) {
                over.layers = Some(recipe["layers"].clone());
                over.style_name = Some(s(recipe, "name").to_owned());
            }
        }
        if let Some(arr) = over.layers.as_mut().and_then(Value::as_array_mut) {
            let already_has_halo = arr.last().is_some_and(|l| {
                s(l, "color").eq_ignore_ascii_case(s(&halo, "color"))
                    && n(l, "width", 0.) >= n(&halo, "width", 0.)
            });
            if !already_has_halo {
                arr.push(halo);
            }
            if let Some(name) = over.style_name.as_mut() {
                if !name.ends_with(" (描边)") {
                    name.push_str(" (描边)");
                }
            }
        } else {
            let base_w = n(&over.paint, "width", 1.);
            let base_cap = s(&over.paint, "cap").to_owned();
            let cap = if base_cap.is_empty() {
                "round"
            } else {
                base_cap.as_str()
            };
            over.layers = Some(json!([
                {"colorMode": "line", "width": base_w, "cap": cap},
                halo
            ]));
            over.style_name = under_style_name;
        }
        removed[under_idx] = true;
    }
    let mut idx = 0;
    edges.retain(|_| {
        let keep = !removed[idx];
        idx += 1;
        keep
    });
    // Drop accidental exact same-direction duplicate edges on non-isolated pairs
    // (preserving intentional isolated 2-node parallel loops).
    if edges.len() > 2 {
        let mut deg: HashMap<u64, usize> = HashMap::new();
        for e in edges.iter() {
            *deg.entry(e.from).or_default() += 1;
            *deg.entry(e.to).or_default() += 1;
        }
        let mut seen = HashSet::new();
        edges.retain(|e| {
            let isolated_pair = deg[&e.from] == 2 && deg[&e.to] == 2;
            if isolated_pair {
                return true;
            }
            let sig = (
                e.from,
                e.to,
                e.rmp_style.clone(),
                e.paint.to_string(),
                e.layers.as_ref().map(Value::to_string),
                e.geometry.to_string(),
            );
            seen.insert(sig)
        });
    }
}

/// Geometry and parallel paint must reverse together when walking graph edges.
fn directed(edge: &Edge, start: u64) -> (Value, Option<Value>) {
    let mut g = edge.geometry.clone();
    let mut layers = edge.layers.clone();
    if start == edge.from {
        return (g, layers);
    }
    crate::geometry::sections::reverse_geometry(&mut g);
    if let Some(layers) = layers.as_mut().and_then(Value::as_array_mut) {
        for layer in layers {
            if layer.get("offset").is_some() {
                layer["offset"] = json!(-n(layer, "offset", 0.));
            }
        }
    }
    (g, layers)
}

pub fn import_rmp(source: &Value, filename: &str) -> anyhow::Result<Imported> {
    let graph = source["graph"]
        .as_object()
        .context("不是受支持的 RMP 项目（缺少 graph 对象）")?;
    let nodes = graph
        .get("nodes")
        .and_then(Value::as_array)
        .context("RMP 缺少 nodes 数组")?;
    let edges = graph
        .get("edges")
        .and_then(Value::as_array)
        .context("RMP 缺少 edges 数组")?;
    let mut project = crate::model::project::empty();
    project["metadata"]["name"] = json!(source
        .pointer("/graph/attributes/name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(filename));
    project["settings"] = json!({"background":"#ffffff","lineWidth":5,"stationRadius":4,"stationStrokeWidth":1.5,
        "stationNameSize":labels::MAIN_SIZE,"stationSecondaryNameSize":labels::SECONDARY_SIZE,
        "stationNameLineHeight":labels::MAIN_SIZE,"stationSecondaryLineHeight":labels::SECONDARY_SIZE,
        "stationNameHaloOpacity":0,"labelHaloOpacity":0,"lineBadgeHaloOpacity":0,
        "cornerRadius":0,"automaticStationClusters":false});
    let mut next = nodes.len() as u64 + 1;
    let mut ids = HashMap::new();
    let mut positions = HashMap::new();
    let mut notes = BTreeSet::new();
    let mut skipped = BTreeMap::<String, usize>::new();
    let mut station_styles = HashMap::new();
    let mut store = store::Store::default();
    store.sh_facilities = nodes.iter().any(|node| s(&node["attributes"],"type").starts_with("shmetro-"));
    store.hk_facilities = nodes.iter().any(|node| node["attributes"]["type"] == "mtr");
    let mut jr_stations = jr::Stations::default();
    let mut facility_icons = HashMap::new();
    let mut arrow_icons = HashMap::new();
    let mut fill_nodes: Vec<(u64, String, f64, f64, bool)> = Vec::new();
    let mut line_stroke_stations: HashMap<u64, (String, String, Value)> = HashMap::new();
    let mut line_fill_stations: HashMap<u64, (String, String, Value)> = HashMap::new();
    let mut badge_names: HashMap<u64, String> = HashMap::new();
    for (node_index, node) in nodes.iter().enumerate() {
        let key = node["key"].as_str().context("RMP 节点缺少字符串 key")?;
        if ids.contains_key(key) {
            bail!("RMP 节点标识重复：{key}");
        }
        let a = &node["attributes"];
        let p = position(a)?;
        let kind = s(a, "type");
        if kind.is_empty() {
            bail!("RMP 节点缺少 type：{key}");
        }
        let attrs = &a[kind];
        let id = node_index as u64 + 1;
        let z = n(a, "zIndex", 0.);
        ids.insert(key.to_owned(), id);
        positions.insert(id, p);
        let station = key.starts_with("stn_")
            || (attrs["names"].is_array() && !key.starts_with("misc_node_"));
        if station || matches!(kind, "virtual" | "fill" | "london-arrow") {
            let mut item = json!({"id":id,"position":[p.0,p.1],"station":station,"visible":a["visible"] != false});
            set_layer(&mut item, z);
            if station {
                let raw_main = attrs["names"][0].as_str().unwrap_or("");
                let raw_sub = attrs["names"][1].as_str().unwrap_or("");
                item["name"] = json!(raw_main);
                item["secondaryName"] = json!(raw_sub);
                let is_jr = jr_stations.register(id, kind, attrs, &mut next);
                if !is_jr {
                    labels::apply(&mut item, kind, attrs);
                }
                let native = !is_jr && store.bind(&mut item, kind, attrs, &mut project, &mut next);
                if !is_jr && !native && !labels::supported(kind) {
                    notes.insert(format!(
                        "站点组件 {kind} 的专属排版暂不支持，使用普通站点近似"
                    ));
                }
                let layers = if is_jr || native {
                    None
                } else if kind == "shmetro-int" {
                    Some(
                        json!([{"shape":"roundedRect","width":n(attrs,"width",13.).clamp(0.1,1000.),"height":n(attrs,"height",10.).clamp(0.1,1000.),"rotation":n(attrs,"rotate",0.),"radius":n(attrs,"height",10.)/2.,"fill":"#ffffff","stroke":"#393332","strokeWidth":1,"opacity":1}]),
                    )
                } else {
                    labels::marker(kind, attrs)
                };
                let style_label = labels::style_name(kind, attrs);
                if let Some(layers) = layers {
                    if labels::uses_line_stroke(kind) {
                        line_stroke_stations.insert(
                            id,
                            (
                                style_label.clone(),
                                labels::normalize_hex(color(&attrs["color"])),
                                layers.clone(),
                            ),
                        );
                    } else if let Some(fill_hex) = labels::line_fill_color(kind, attrs) {
                        line_fill_stations.insert(id, (style_label.clone(), fill_hex, layers.clone()));
                    }
                    let key = serde_json::to_string(&layers)?;
                    let style_id = *station_styles.entry(key).or_insert_with(|| {
                        let style_id = take_id(&mut next);
                        let style_obj = if layers.is_object() && layers["schema"] == 2 {
                            let mut obj = layers.clone();
                            obj["id"] = json!(style_id);
                            obj
                        } else {
                            json!({"id":style_id,"name":style_label,"layers":layers})
                        };
                        project["stationStyles"]
                            .as_array_mut()
                            .unwrap()
                            .push(style_obj);
                        style_id
                    });
                    item["stationStyleId"] = json!(style_id);
                }
                if !native && (attrs.get("stationCode").is_some() || attrs.get("transfer").is_some()) {
                    notes.insert("编号站点及复合换乘图形使用可编辑基础外形近似；站点编号、内嵌箭头和多色分区暂未转换".to_owned());
                }
                if matches!(kind, "bjsubway-basic" | "bjsubway-int") {
                    let status = if attrs["open"] == false {
                        "（暂缓开通）"
                    } else if attrs["construction"] == true {
                        "（施工封闭）"
                    } else if attrs["outOfStation"] == true {
                        "（站内换乘暂缓开通）"
                    } else {
                        ""
                    };
                    if !status.is_empty() {
                        item["secondaryName"] = json!(format!(
                            "{}\n{}",
                            item["secondaryName"].as_str().unwrap_or(""),
                            status
                        ));
                        // Keep this important operational notice attached to the station.
                        labels::apply(&mut item, kind, attrs);
                    }
                }
                // Trim source padding spaces after offset compensation so editing station names is clean.
                if !is_jr {
                    item["name"] = json!(labels::clean_name(item["name"].as_str().unwrap_or("")));
                    item["secondaryName"] = json!(labels::clean_name(
                        item["secondaryName"].as_str().unwrap_or("")
                    ));
                }
                notes.insert(
                    "站名保留源组件方向和锚点，字体及字距可能与原图有所差异".to_owned(),
                );
            } else if kind == "fill" {
                fill_nodes.push((
                    id,
                    labels::normalize_hex(color(&attrs["color"])),
                    n(attrs, "opacity", 0.5).clamp(0., 1.),
                    z,
                    a["visible"] != false,
                ));
            } else if kind == "london-arrow" {
                let arrow_type = s(attrs, "type");
                let arrow_color = labels::normalize_hex(color(&attrs["color"]));
                let (svg, width, icon_name) = helpers::london_arrow_svg(arrow_type, &arrow_color);
                let icon_key = format!("{arrow_type}:{arrow_color}");
                let icon_id = *arrow_icons.entry(icon_key).or_insert_with(|| {
                    let icon_id = take_id(&mut next);
                    project["icons"].as_array_mut().unwrap().push(json!({
                        "id": icon_id,
                        "name": icon_name,
                        "svg": svg,
                        "width": width,
                        "height": width
                    }));
                    icon_id
                });
                let mut ann = json!({
                    "id": take_id(&mut next),
                    "position": [p.0, p.1],
                    "iconId": icon_id,
                    "rotation": n(attrs, "rotate", 0.),
                    "visible": a["visible"] != false
                });
                set_layer(&mut ann, z);
                project["annotations"].as_array_mut().unwrap().push(ann);
            }
            project["nodes"].as_array_mut().unwrap().push(item);
        } else if kind == "image" {
            let uri = source["images"]
                .as_array()
                .and_then(|images| images.iter().find(|image| image["id"] == attrs["href"]))
                .and_then(|image| image["base64"].as_str());
            if let Some((uri, (width, height))) =
                uri.and_then(crate::assets::raster_asset::normalize)
            {
                let scale = n(attrs, "scale", 1.);
                if scale <= 0. || scale > 10000. {
                    bail!("RMP 图片缩放无效");
                }
                let (w, h) = (width as f64 * scale, height as f64 * scale);
                let rotation = n(attrs, "rotate", 0.);
                let angle = rotation.to_radians();
                let mut ann = json!({"id":id,
                    "position":[p.0+w/2.*angle.cos()-h/2.*angle.sin(),p.1+w/2.*angle.sin()+h/2.*angle.cos()],
                    "image":{"source":uri,"width":w,"height":h},"rotation":rotation,"opacity":n(attrs,"opacity",1.).clamp(0.,1.),
                    "visible":a["visible"]!=false});
                set_layer(&mut ann, z);
                project["annotations"].as_array_mut().unwrap().push(ann);
            } else {
                *skipped
                    .entry("缺少嵌入资源或非 PNG/JPEG 的图片".into())
                    .or_default() += 1;
            }
        } else if kind == "facilities" {
            let facility = s(attrs, "type");
            if let Some(icon_id) = store.facility(facility, &mut project, &mut next) {
                let mut ann = json!({"id":id,"position":[p.0,p.1],"iconId":icon_id,"visible":a["visible"]!=false});
                set_layer(&mut ann, z);
                project["annotations"].as_array_mut().unwrap().push(ann);
            } else if let Some((symbol, name)) = helpers::facility_symbol(facility) {
                let icon_id = *facility_icons.entry(name.to_owned()).or_insert_with(|| {
                    let icon_id = take_id(&mut next);
                    project["icons"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"id":icon_id,"name":name,"symbol":symbol,"width":25}));
                    icon_id
                });
                let mut ann = json!({"id":id,"position":[p.0,p.1],"iconId":icon_id,"visible":a["visible"]!=false});
                set_layer(&mut ann, z);
                project["annotations"].as_array_mut().unwrap().push(ann);
            } else {
                *skipped.entry(format!("设施 {facility}")).or_default() += 1;
            }
        } else if kind == "text" || kind == "i18n-text" {
            let text = if kind == "text" {
                s(attrs, "content")
            } else {
                attrs
                    .pointer("/contents/zh-Hans")
                    .or_else(|| attrs.pointer("/contents/zh"))
                    .or_else(|| attrs.pointer("/contents/en"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
            };
            let size = n(attrs, "fontSize", 16.).max(0.1);
            let line_height = n(attrs, "lineHeight", 16.);
            let rotation = n(attrs, "rotate", 0.);
            let angle = rotation.to_radians();
            let anchor = match s(attrs, "textAnchor") {
                "start" => 1,
                "end" => -1,
                _ => 0,
            };
            let baseline = match s(attrs, "dominantBaseline") {
                "auto" | "alphabetic" => -size * 0.35,
                "hanging" | "text-before-edge" => size * 0.4,
                "text-after-edge" | "ideographic" => -size * 0.5,
                _ => 0.,
            };
            let style = json!({
                "size": size / 30.,
                "color": color(&attrs["color"]),
                "weight": if attrs["bold"] == true || s(attrs, "bold") == "bold" || n(attrs, "bold", 0.) >= 600. { "bold" } else { "normal" },
                "style": if attrs["italic"] == true || matches!(s(attrs, "italic"), "italic" | "oblique") { "italic" } else { "normal" }
            });
            let raw_rows: Vec<&str> = text.split('\n').collect();
            let has_blank_row = raw_rows.iter().any(|r| r.trim().is_empty());
            let standard_leading = line_height >= size * 0.85 && line_height <= size * 1.45;
            let outline = n(attrs, "outline", 0.);
            let apply_outline = |ann: &mut Value| {
                if outline > 0. {
                    ann["labelHaloOpacity"] = json!(1.0);
                    ann["labelHaloWidth"] = json!((4.0 * outline / size).clamp(0.05, 100.0));
                    ann["labelHaloColor"] = json!("#ffffff");
                }
            };
            if raw_rows.len() > 1 && !has_blank_row && standard_leading {
                // Keep standard multiline text as a single editable native annotation.
                let dy = 2. + ((raw_rows.len() - 1) as f64 / 2.) * line_height + baseline;
                let mut ann = json!({
                    "id": id,
                    "position": [p.0 - dy * angle.sin(), p.1 + dy * angle.cos()],
                    "text": text,
                    "visible": a["visible"] != false,
                    "rotation": rotation,
                    "anchor": [anchor, 0],
                    "align": anchor,
                    "style": style
                });
                apply_outline(&mut ann);
                set_layer(&mut ann, z);
                project["annotations"].as_array_mut().unwrap().push(ann);
            } else {
                // Preserve empty row gaps or custom tight/wide leading by splitting rows.
                for (row, row_text) in raw_rows.iter().enumerate() {
                    if row_text.trim().is_empty() {
                        continue;
                    }
                    let dy = 2. + row as f64 * line_height + baseline;
                    let row_id = if row == 0 { id } else { take_id(&mut next) };
                    let mut ann = json!({
                        "id": row_id,
                        "position": [p.0 - dy * angle.sin(), p.1 + dy * angle.cos()],
                        "text": row_text,
                        "visible": a["visible"] != false,
                        "rotation": rotation,
                        "anchor": [anchor, 0],
                        "align": anchor,
                        "style": style
                    });
                    apply_outline(&mut ann);
                    set_layer(&mut ann, z);
                    project["annotations"].as_array_mut().unwrap().push(ann);
                }
                if text.contains('\n') {
                    notes.insert(
                        "多行独立文本按原行距拆为可编辑的逐行文本；字体基线采用近似换算".to_owned(),
                    );
                }
            }
        } else if kind.contains("line-badge") {
            let text = attrs
                .get("num")
                .or_else(|| attrs.get("text"))
                .or_else(|| attrs.get("content").filter(|v| v.is_string() || v.is_number()))
                .or_else(|| attrs.get("name"))
                .or_else(|| attrs.get("names").and_then(|v| v.get(0)));
            let text = text
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .unwrap_or_default();
            if text.is_empty() {
                *skipped.entry(format!("对象 {kind}")).or_default() += 1;
            } else {
                let mut ann = json!({
                    "id":id,"position":[p.0,p.1],"text":text,"secondaryText":attrs["names"][1].as_str().unwrap_or(""),"background":color(&attrs["color"]),
                    "visible":a["visible"]!=false,
                    "style":{"size":0.6,"color":attrs["color"][3].as_str().unwrap_or("#ffffff")},
                    "secondaryStyle":{"size":0.6,"color":attrs["color"][3].as_str().unwrap_or("#ffffff")}
                });
                set_layer(&mut ann, z);
                badges::apply(&mut ann, kind, attrs);
                let raw_badge_name = if kind == "jr-east-line-badge" {
                    attrs["names"][0]
                        .as_str()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or_else(|| s(&ann, "text"))
                } else {
                    let main = s(&ann, "text");
                    if !main.trim().is_empty() {
                        main
                    } else {
                        s(&ann, "secondaryText")
                    }
                };
                let clean_badge_name = raw_badge_name
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !clean_badge_name.is_empty() {
                    badge_names.insert(id, clean_badge_name);
                }
                project["annotations"].as_array_mut().unwrap().push(ann);
                notes.insert(
                    "线路标识使用带底色文字，并匹配附近同色线路；专属外形采用近似".to_owned(),
                );
            }
        } else {
            *skipped.entry(format!("对象 {kind}")).or_default() += 1;
        }
    }
    let retained: HashSet<u64> = project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["id"].as_u64())
        .collect();
    let stations: HashSet<u64> = project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["station"] == true)
        .filter_map(|v| v["id"].as_u64())
        .collect();
    let mut themes = BTreeMap::<String, (Value, Vec<Edge>)>::new();
    let mut edge_keys = HashSet::new();
    let mut all_edges: Vec<helpers::GraphEdge> = Vec::new();
    for edge in edges {
        let key = edge["key"].as_str().context("RMP 线段缺少字符串 key")?;
        if !edge_keys.insert(key) {
            bail!("RMP 线段标识重复：{key}");
        }
        let from = *ids
            .get(s(edge, "source"))
            .with_context(|| format!("RMP 线段 {key} 的起点不存在"))?;
        let to = *ids
            .get(s(edge, "target"))
            .with_context(|| format!("RMP 线段 {key} 的终点不存在"))?;
        let a = &edge["attributes"];
        let z = n(a, "zIndex", 0.);
        let style = s(a, "style");
        if !retained.contains(&from) || !retained.contains(&to) {
            *skipped.entry("连接至未支持对象的线段".into()).or_default() += 1;
            continue;
        }
        let transfer_paint = matches!(
            style,
            "shmetro-virtual-int"
                | "gzmtr-virtual-int"
                | "mtr-paid-area"
                | "mtr-unpaid-area"
                | "london-tube-internal-int"
                | "london-tube-10-min-walk"
                | "chengdurt-outside-fare-gates"
                | "taipei-metro-out-of-station"
                | "taipei-maokong-gondola-transfer"
        );
        if transfer_paint && stations.contains(&from) && stations.contains(&to) {
            let mut ich = json!({"id":take_id(&mut next),"nodeIds":[from,to],"connectionType":1,"visible":a["visible"]!=false});
            // Keep real transfer links routable and independently editable.
            // Paired Tube stops distinguish a white-core passage from a walk.
            if style.starts_with("london-tube-") && [from,to].iter().any(|&id|
                s(&nodes[id as usize - 1]["attributes"], "type").starts_with("london-")) {
                project["settings"]["interchangeColor"] = json!("#231F20");
                if style == "london-tube-internal-int" {
                    ich["connectionType"] = json!(0);
                }
            }
            set_layer(&mut ich, z);
            project["interchanges"].as_array_mut().unwrap().push(ich);
            notes.insert("换乘连接已转换为本项目连接样式".to_owned());
            continue;
        }
        let fallback = json!(["rmp", style, "#808080", "#ffffff"]);
        let suburban = json!(["shanghai", "市域铁路", "#898989", "#ffffff"]);
        let default_theme;
        let theme = if style == "sh-sub-rwy" {
            &suburban
        } else if style == "dual-color" || style == "mrt-tape-out" {
            &a[style]["colorA"]
        } else if style == "london-rail" {
            &a[style]["colorBackground"]
        } else if style == "generic" {
            // Prefer the topmost colored (non-neutral) layer so multi-layer outlined
            // routes (e.g. navy outline + route-colored inner stroke) bucket by route color.
            a[style]["layers"]
                .as_array()
                .and_then(|arr| {
                    arr.iter()
                        .rev()
                        .find(|l| {
                            n(l, "width", 5.) > 0.
                                && n(l, "opacity", 1.) > 0.
                                && l.pointer("/color/2").and_then(Value::as_str).is_some_and(|c| {
                                    let h = labels::normalize_hex(c).to_ascii_lowercase();
                                    !matches!(h.as_str(), "#ffffff" | "#000000" | "#001f50")
                                })
                        })
                        .or_else(|| arr.last())
                        .map(|l| &l["color"])
                })
                .unwrap_or(&a[style]["layers"][0]["color"])
        } else if a[style].get("color").is_none() {
            default_theme = store::default_theme(style);
            if let Some(theme) = default_theme.as_ref().or_else(|| paint::recipe(style)?.get("theme")) {
                theme
            } else {
                notes.insert(format!(
                    "线条样式 {style} 缺少颜色定义，保留连接并使用灰色近似"
                ));
                &fallback
            }
        } else {
            &a[style]["color"]
        };
        if !theme.is_array() || theme.as_array().unwrap().len() < 4 || !theme[2].is_string() {
            *skipped.entry(format!("线条样式 {style}")).or_default() += 1;
            continue;
        }
        let kind = s(a, "type");
        if !matches!(
            kind,
            "simple"
                | "diagonal"
                | "perpendicular"
                | "ro-perp"
                | "ray-guided"
                | "bezier"
                | "freeform"
        ) || from == to
        {
            *skipped
                .entry(format!("路径 {}", if from == to { "自连接" } else { kind }))
                .or_default() += 1;
            continue;
        }
        let attrs = &a[kind];
        let reverse = s(attrs, "startFrom") == "to";
        let (u, v) = (n(attrs, "offsetFrom", 0.), n(attrs, "offsetTo", 0.));
        let mut geometry = if let Some(simple_geom) =
            helpers::auto_simple_geometry(kind, positions[&from], positions[&to], u, v)
        {
            simple_geom
        } else {
            let mut g = json!({"kind":match kind {"diagonal"=>"diagonal","perpendicular"=>"orthogonal","ro-perp"=>"rotatedOrthogonal","ray-guided"=>"intersectingRays","bezier"=>"quadratic",_=>"polyline"},"reverse":reverse,"corner":n(attrs,"roundCornerFactor",if kind=="diagonal" {10.}else{18.33})});
            let swap = reverse && matches!(kind, "perpendicular" | "ro-perp");
            g["offsetStart"] = json!(if swap { v } else { u });
            g["offsetEnd"] = json!(if swap { u } else { v });
            g
        };
        if n(a, "parallelIndex", -1.) >= 0. || !s(a, "reconcileId").is_empty() {
            notes.insert("已保留线段偏移；自动平行分配与跨区间拼接仍采用逐段近似".to_owned());
        }
        if kind == "simple" || kind == "freeform" {
            geometry["corner"] = json!(0);
        }
        if kind == "freeform" {
            if let Some(pts) = attrs["points"].as_array() {
                if pts.len() == 3 {
                    let along = n(&pts[1], "x", 0.5);
                    let normal = n(&pts[1], "y", 0.0);
                    if normal.abs() > 1e-6 {
                        geometry = json!({"kind":"quadratic","along":along,"normal":normal});
                    }
                }
            }
            notes.insert("自由曲线路径使用原生折线/二次曲线近似".to_owned());
        }
        if kind == "ray-guided" {
            geometry["startAngle"] = json!(n(attrs, "startAngle", 0.));
            geometry["endAngle"] = json!(n(attrs, "endAngle", 90.));
        }
        if kind == "bezier" {
            geometry["along"] = json!(n(attrs, "along", 0.5));
            geometry["normal"] = json!(n(attrs, "normal", -0.35));
            if attrs.get("sourceOffset").is_some() || attrs.get("targetOffset").is_some() {
                notes.insert("贝塞尔曲线端点偏移未保留".to_owned());
            }
        }
        let points = crate::geometry::native_geometry::resolve(
            &json!({"geometry":&geometry}),
            &[positions[&from], positions[&to]],
        )
        .unwrap();
        if points
            .iter()
            .any(|(x, y)| !x.is_finite() || !y.is_finite() || x.abs().max(y.abs()) > 1e9)
        {
            bail!("RMP 线段 {key} 的几何超出支持范围");
        }
        // Straight spans need no directional turn parameters. This also lets
        // straight and diagonal source edges merge without adding control nodes.
        let start = positions[&from];
        let end = positions[&to];
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let length = dx.hypot(dy);
        if length > 0.
            && points.iter().all(|p| {
                let along = ((p.0 - start.0) * dx + (p.1 - start.1) * dy) / (length * length);
                ((p.0 - start.0) * dy - (p.1 - start.1) * dx).abs() / length < 1e-8
                    && (0.0..=1.0).contains(&along)
            })
        {
            geometry = json!({"kind":"polyline"});
        }
        all_edges.push(helpers::GraphEdge {
            from,
            to,
            geometry: geometry.clone(),
        });
        let terrain = style == "river" || transfer_paint;
        if !matches!(s(&a[style], "decoration"), "" | "none") {
            notes.insert("线路端点装饰暂未转换，保留原线路与端点位置".to_owned());
        }
        let mut style_name = paint::style_name(style).map(str::to_owned);
        let mut base_width = if terrain {
            n(&a[style], "width", 5.) / 5.
        } else {
            1.
        };
        let mut base_cap = "round";
        let mut store_key = store::path_key(style, theme);
        let mut layers = if store_key.is_some() {
            None
        } else if style == "mtr-light-rail" {
            // Other systems borrow this stroke with their own route color.
            base_width = store
                .recipe(("mtr", 1))
                .map_or(1., |recipe| n(&recipe["layers"][0], "width", 1.));
            None
        } else if style == "london-sandwich" {
            if let Some(recipe) = store.recipe(("london-underground", 1)) {
                let mut layers = recipe["layers"].clone();
                layers[1].as_object_mut().unwrap().remove("color");
                layers[1]["colorMode"] = json!("line");
                style_name = Some("伦敦双层线".to_owned());
                Some(layers)
            } else {
                None
            }
        } else if style == "dual-color" || style == "mrt-tape-out" {
            style_name = Some("双色并行线".to_owned());
            Some(
                json!([{"color":labels::normalize_hex(color(&a[style]["colorA"])),"width":0.5,"offset":-1.25,"cap":"round"},{"color":labels::normalize_hex(color(&a[style]["colorB"])),"width":0.5,"offset":1.25,"cap":"round"}]),
            )
        } else if style == "london-rail" {
            let fg = labels::normalize_hex(
                a[style]
                    .pointer("/colorForeground/2")
                    .and_then(Value::as_str)
                    .unwrap_or("#ffffff"),
            );
            let limited = a[style]["limitedService"] == true;
            if limited {
                style_name = Some("伦敦铁路线 (限定班次)".to_owned());
                Some(json!([
                    {"colorMode":"line","width":0.4,"cap":"butt","dash":"1.4 0.6"},
                    {"color":fg,"width":0.85,"cap":"round"},
                    {"colorMode":"line","width":1.0,"cap":"round"}
                ]))
            } else {
                style_name = Some("伦敦铁路线".to_owned());
                Some(json!([
                    {"color":fg,"width":0.4,"cap":"butt","dash":"1.4 0.6"},
                    {"colorMode":"line","width":1.0,"cap":"round"}
                ]))
            }
        } else if style == "generic" {
            let mut layers = Vec::new();
            let raw_layers = a[style]["layers"]
                .as_array()
                .context("RMP 通用样式缺少图层")?;
            let primary_hex = labels::normalize_hex(color(theme));
            let mut any_visible = false;
            for layer in raw_layers {
                let width = n(layer, "width", 5.);
                let opacity = n(layer, "opacity", 1.);
                if !(0.0..=10000.).contains(&width) || !(0.0..=1.).contains(&opacity) {
                    bail!("RMP 通用样式的线宽或透明度无效");
                }
                if width > 0. && opacity > 0. {
                    any_visible = true;
                }
                let hex = labels::normalize_hex(color(&layer["color"]));
                let dash = if n(layer, "dash", 0.) > 0. {
                    format!("{} {}", n(layer, "dash", 0.) / 5., n(layer, "gap", 0.) / 5.)
                } else {
                    String::new()
                };
                let mut item = json!({
                    "color": hex,
                    "width": width / 5.,
                    "opacity": opacity,
                    "cap": if s(layer, "linecap") == "round" { "round" } else { "butt" },
                    "dash": dash
                });
                if hex.eq_ignore_ascii_case(&primary_hex) {
                    item["colorMode"] = json!("line");
                }
                layers.push(item);
            }
            // Zero-width/zero-opacity generic edges are invisible fill boundaries;
            // they are already in `all_edges` for fill cycle BFS and need no fake rail path.
            if !any_visible {
                continue;
            }
            // Native style arrays are foreground-first; SVG draws later layers on top.
            layers.reverse();
            if layers.len() == 1
                && layers[0]["dash"].as_str().unwrap_or("").is_empty()
                && (n(&layers[0], "opacity", 1.) - 1.).abs() < 1e-6
                && layers[0]["colorMode"] == "line"
            {
                base_width = n(&layers[0], "width", 1.);
                base_cap = if layers[0]["cap"] == "round" {
                    "round"
                } else {
                    "butt"
                };
                None
            } else {
                style_name = Some("自定义多层样式".to_owned());
                Some(json!(layers))
            }
        } else if let Some((w, cap)) = paint::base_stroke(style) {
            if !terrain {
                base_width = w;
            }
            base_cap = cap;
            None
        } else {
            paint::layers(style, theme)
        };
        if store_key.is_none() && layers.is_none() && paint::recipe(style).is_none()
            && !matches!(
                style,
                "single-color"
                    | "river"
                    | "generic"
                    | "china-railway"
                    | "dual-color"
                    | "mrt-tape-out"
                    | "london-rail"
                    | "sh-sub-rwy"
                    | "bjsubway-tram"
                    | "bjsubway-single-color"
                    | "mtr-light-rail"
            )
        {
            notes.insert("特殊线条装饰已简化为单色线".to_owned());
        }
        if kind == "simple" && n(attrs, "offset", 0.) != 0. {
            if let Some(key) = store_key.take() {
                if let Some(recipe) = store.recipe(key) {
                    layers = Some(recipe["layers"].clone());
                    style_name = Some(format!("{} (偏移)", s(recipe, "name")));
                }
            }
            let sign = if dy.abs() < 1e-12 {
                dx.signum()
            } else {
                -dy.signum()
            };
            let offset = n(attrs, "offset", 0.) * sign;
            let layers = layers.get_or_insert_with(|| {
                json!([{"colorMode":"line","width":base_width,"cap":base_cap}])
            });
            for layer in layers.as_array_mut().unwrap() {
                layer["offset"] = json!(n(layer, "offset", 0.) + offset);
            }
            if style_name.is_none() {
                style_name = Some("偏移线路样式".to_owned());
            }
        }
        if store_key.is_some() {
            base_width = 1.;
        }
        let mut paint = json!({
            "removeBackdrop": true,
            "color": labels::normalize_hex(color(theme)),
            "width": base_width,
            "cap": base_cap,
            "kind": if terrain { "terrain" } else { "rail" },
            "visible": a["visible"] != false
        });
        set_layer(&mut paint, z);
        let theme_key = if style == "dual-color" || style == "mrt-tape-out" {
            // Multi-colour styles carry two palettes; legacy saves mix custom
            // and palette IDs for the same visual pair. Match the unordered
            // normalized colour pair, while preserving each edge's order.
            let mut colors = [
                color(&a[style]["colorA"]).to_ascii_lowercase(),
                color(&a[style]["colorB"]).to_ascii_lowercase(),
            ];
            colors.sort();
            serde_json::to_string(&json!([style, colors]))?
        } else {
            serde_json::to_string(&json!([theme, terrain]))?
        };
        themes
            .entry(theme_key)
            .or_insert_with(|| (theme.clone(), vec![]))
            .1
            .push(Edge {
                from,
                to,
                paint,
                layers,
                style_name,
                geometry,
                rmp_style: style.to_owned(),
                store_key,
            });
    }
    let mut route_themes = HashMap::new();
    let mut style_ids = HashMap::new();
    for (_, (theme, mut edges)) in themes {
        composite_underlays(&mut edges, &mut store);
        let mut adjacency = BTreeMap::<u64, Vec<usize>>::new();
        for (i, e) in edges.iter().enumerate() {
            adjacency.entry(e.from).or_default().push(i);
            adjacency.entry(e.to).or_default().push(i);
        }
        let mut assigned = HashSet::new();
        let mut components: Vec<Vec<u64>> = Vec::new();
        for &root in adjacency.keys() {
            if !assigned.insert(root) {
                continue;
            }
            let mut stack = vec![root];
            let mut component = Vec::new();
            while let Some(u) = stack.pop() {
                component.push(u);
                for &i in &adjacency[&u] {
                    let e = &edges[i];
                    let v = if e.from == u { e.to } else { e.from };
                    if assigned.insert(v) {
                        stack.push(v);
                    }
                }
            }
            component.sort_unstable();
            components.push(component);
        }
        // A disconnected legend can have only virtual endpoints. Borrow the
        // service only from a confirmed route in this same palette bucket.
        let jinshan_legend = theme[0] == "shanghai" && theme[1] == "jsr"
            && components.iter().any(|ids| store::component_key(&theme, ids, nodes).is_some());
        let multi_component = components.len() > 1;
        let base_label = theme[1]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("导入线路");
        let mut used = HashSet::new();
        for (comp_idx, component) in components.into_iter().enumerate() {
            let service = store::component_key(&theme, &component, nodes).or_else(|| {
                (jinshan_legend && component.iter().all(|&id| {
                    nodes[id as usize - 1]["attributes"]["type"] == "virtual"
                })).then_some(("shanghai", 4))
            });
            let group_id = take_id(&mut next);
            let name = if multi_component {
                format!("{base_label} · {}", comp_idx + 1)
            } else {
                base_label.to_owned()
            };
            project["groups"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":group_id,"name":name}));
            // At degree-2 nodes, split only on visibility changes (and layer changes on terrain).
            // At degree>=3 junctions, pair the two straightest same-visibility edges so main
            // trunks stay continuous through branches instead of shattering into 3 fragments.
            let is_terrain = edges[adjacency[&component[0]][0]].paint["kind"] == "terrain";
            let mut next_through: HashMap<(u64, usize), usize> = HashMap::new();
            for &u in &component {
                let incident = &adjacency[&u];
                if incident.len() == 2 {
                    let (a, b) = (incident[0], incident[1]);
                    let other_a = if edges[a].from == u { edges[a].to } else { edges[a].from };
                    let other_b = if edges[b].from == u { edges[b].to } else { edges[b].from };
                    let parallel_dead_end = other_a == other_b && adjacency[&other_a].len() != 2;
                    let same_vis = edges[a].paint["visible"] == edges[b].paint["visible"];
                    let same_layer = !is_terrain || edges[a].paint.get("layer") == edges[b].paint.get("layer");
                    if !parallel_dead_end && same_vis && same_layer {
                        next_through.insert((u, a), b);
                        next_through.insert((u, b), a);
                    }
                } else if incident.len() >= 3 {
                    let pu = positions[&u];
                    let dir_of = |ei: usize| -> Option<(f64, f64)> {
                        let e = &edges[ei];
                        let other = if e.from == u { e.to } else { e.from };
                        let po = positions[&other];
                        let dx = po.0 - pu.0;
                        let dy = po.1 - pu.1;
                        let len = dx.hypot(dy);
                        (len > 1e-9).then_some((dx / len, dy / len))
                    };
                    let mut best: Option<(f64, bool, f64, usize, usize)> = None;
                    for ai in 0..incident.len() {
                        for bi in (ai + 1)..incident.len() {
                            let (a, b) = (incident[ai], incident[bi]);
                            if edges[a].paint["visible"] != edges[b].paint["visible"] {
                                continue;
                            }
                            if is_terrain && edges[a].paint.get("layer") != edges[b].paint.get("layer") {
                                continue;
                            }
                            let (Some(da), Some(db)) = (dir_of(a), dir_of(b)) else {
                                continue;
                            };
                            // Opposite directions (dot == -1) mean a perfectly straight 180-degree continuation.
                            let straightness = -(da.0 * db.0 + da.1 * db.1);
                            // Require turn angle <= 120 deg (straightness >= -0.5) so parallel edges don't fold back.
                            if straightness > -0.5 {
                                let same_style = edges[a].rmp_style == edges[b].rmp_style;
                                let z_sum = edges[a].paint.get("layer").and_then(Value::as_f64).unwrap_or(0.)
                                    + edges[b].paint.get("layer").and_then(Value::as_f64).unwrap_or(0.);
                                let better = best.is_none_or(|(s, ss, zs, _, _)| {
                                    if (straightness - s).abs() > 1e-9 {
                                        straightness > s
                                    } else if same_style != ss {
                                        same_style
                                    } else {
                                        z_sum > zs
                                    }
                                });
                                if better {
                                    best = Some((straightness, same_style, z_sum, a, b));
                                }
                            }
                        }
                    }
                    if let Some((_, _, _, a, b)) = best {
                        next_through.insert((u, a), b);
                        next_through.insert((u, b), a);
                    }
                }
            }
            // Start from termini (deg == 1) first so main trunks walk end-to-end,
            // then branch junctions / split points, then pure degree-2 cycles.
            let mut starts: Vec<u64> = component
                .iter()
                .copied()
                .filter(|u| adjacency[u].len() == 1)
                .collect();
            starts.extend(
                component
                    .iter()
                    .copied()
                    .filter(|u| adjacency[u].len() != 1 && adjacency[u].len() != 2),
            );
            starts.extend(
                component
                    .iter()
                    .copied()
                    .filter(|u| adjacency[u].len() == 2 && !next_through.contains_key(&(*u, adjacency[u][0]))),
            );
            starts.extend(component.iter().copied());
            let mut family = None;
            let mut branch = 0;
            for start in starts {
                for &first in &adjacency[&start] {
                    if used.contains(&first) {
                        continue;
                    }
                    // At a junction, don't start in the middle of a paired trunk until all termini are exhausted;
                    // if this edge is paired at `start` and its partner is also unused, a terminus will walk it.
                    if adjacency[&start].len() >= 3
                        && next_through
                            .get(&(start, first))
                            .is_some_and(|partner| !used.contains(partner))
                    {
                        continue;
                    }
                    let mut node_ids = vec![start];
                    let mut visited = HashMap::new();
                    visited.insert(start, 0usize);
                    let mut parts = Vec::new();
                    let mut split_at = None;
                    let mut u = start;
                    let mut i = first;
                    loop {
                        used.insert(i);
                        let e = &edges[i];
                        let v = if e.from == u { e.to } else { e.from };
                        parts.push((u, v, i));
                        node_ids.push(v);
                        if v == start {
                            break;
                        }
                        if let Some(&idx) = visited.get(&v) {
                            split_at = Some(idx);
                            break;
                        }
                        visited.insert(v, node_ids.len() - 1);
                        let Some(&following) = next_through.get(&(v, i)).filter(|j| !used.contains(*j))
                        else {
                            break;
                        };
                        u = v;
                        i = following;
                    }
                    // Split P-shaped lassos at the loop junction so every emitted path is either
                    // a simple path or a pure cycle, keeping node-pair pathOverrides unambiguous.
                    let walks: Vec<(Vec<u64>, Vec<(u64, u64, usize)>)> = if let Some(k) = split_at {
                        vec![
                            (node_ids[..=k].to_vec(), parts[..k].to_vec()),
                            (node_ids[k..].to_vec(), parts[k..].to_vec()),
                        ]
                    } else {
                        vec![(node_ids, parts)]
                    };
                    for (node_ids, parts) in walks {
                    let first_edge = parts[0].2;
                    branch += 1;
                    let id = take_id(&mut next);
                    // Resolve every segment's directed geometry and style, then pick the most
                    // frequent geometry, style, and layer on this path as its default.
                    let mut resolved_parts = Vec::with_capacity(parts.len());
                    let mut geom_counts: HashMap<String, (usize, usize, Value)> = HashMap::new();
                    let mut style_counts: HashMap<Option<u64>, (usize, usize)> = HashMap::new();
                    let mut layer_counts: HashMap<i64, (usize, f64)> = HashMap::new();
                    for (pos_idx, &(from, to, edge_index)) in parts.iter().enumerate() {
                        let edge = &edges[edge_index];
                        let z = edge.paint.get("layer").and_then(Value::as_f64).unwrap_or(0.);
                        layer_counts
                            .entry((z * 1000.).round() as i64)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, z));
                        let (geometry, layers) = directed(edge, from);
                        let key = edge.store_key.or_else(|| {
                            match edge.rmp_style.as_str() {
                                "china-railway" if service == Some(("shanghai", 4)) => service,
                                "single-color" if layers.is_none() => service,
                                _ => None,
                            }
                        });
                        let style = if let Some(key) = key {
                            store.path(key, &mut project, &mut next)
                        } else if let Some(layers) = layers {
                            let key = serde_json::to_string(&layers)?;
                            let style_label = edge
                                .style_name
                                .clone()
                                .unwrap_or_else(|| format!("{name} 样式"));
                            Some(*style_ids.entry(key).or_insert_with(|| {
                                let style_id = take_id(&mut next);
                                project["pathStyles"].as_array_mut().unwrap().push(json!({
                                    "id": style_id,
                                    "name": style_label,
                                    "noBase": true,
                                    "layers": layers
                                }));
                                style_id
                            }))
                        } else {
                            None
                        };
                        let gkey = serde_json::to_string(&geometry)?;
                        geom_counts
                            .entry(gkey)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, pos_idx, geometry.clone()));
                        style_counts
                            .entry(style)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, pos_idx));
                        resolved_parts.push((from, to, edge_index, geometry, style));
                    }
                    let default_geometry = geom_counts
                        .into_values()
                        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                        .map(|(_, _, g)| g)
                        .unwrap_or_else(|| json!({"kind":"polyline"}));
                    let default_style = style_counts
                        .into_iter()
                        .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then_with(|| b.1 .1.cmp(&a.1 .1)))
                        .map(|(s, _)| s)
                        .unwrap_or(None);
                    let default_layer = layer_counts
                        .into_values()
                        .max_by_key(|(c, _)| *c)
                        .map(|(_, z)| z)
                        .unwrap_or(0.);

                    let mut path = edges[first_edge].paint.clone();
                    path.as_object_mut().unwrap().remove("layer");
                    set_layer(&mut path, default_layer);
                    path["id"] = json!(id);
                    path["nodeIds"] = json!(node_ids);
                    path["name"] = json!(if branch == 1 {
                        name.clone()
                    } else {
                        format!("{name} / {branch}")
                    });
                    path["groupId"] = json!(group_id);
                    path["geometry"] = default_geometry;
                    if let Some(style_id) = default_style {
                        path["styleId"] = json!(style_id);
                    }
                    // Paint and geometry changes stay inside the native path.
                    let mut pending: Option<Value> = None;
                    for (from, to, edge_index, geometry, style) in resolved_parts {
                        let edge = &edges[edge_index];
                        let mut span = json!({"pathId":id,"startNodeId":from,"endNodeId":to});
                        if geometry != path["geometry"] {
                            span["geometry"] = geometry;
                        }
                        for key in crate::geometry::sections::PAINT {
                            if *key != "styleId" && edge.paint.get(*key) != path.get(*key) {
                                span[*key] = edge.paint.get(*key).cloned().unwrap_or(Value::Null);
                            }
                        }
                        if style != path["styleId"].as_u64() {
                            span["styleId"] = json!(style.unwrap_or(0));
                        }
                        if span.as_object().unwrap().len() == 3 {
                            if let Some(previous) = pending.take() {
                                project["pathOverrides"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(previous);
                            }
                            continue;
                        }
                        let same = pending.as_ref().is_some_and(|p| {
                            p["endNodeId"] == from
                                && crate::geometry::sections::PAINT
                                    .iter()
                                    .copied()
                                    .chain(["geometry"])
                                    .all(|k| p.get(k) == span.get(k))
                        });
                        if same {
                            pending.as_mut().unwrap()["endNodeId"] = json!(to);
                        } else {
                            if let Some(previous) = pending.take() {
                                project["pathOverrides"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(previous);
                            }
                            span["id"] = json!(take_id(&mut next));
                            span["name"] = json!("线路区间");
                            pending = Some(span);
                        }
                    }
                    if let Some(previous) = pending {
                        project["pathOverrides"]
                            .as_array_mut()
                            .unwrap()
                            .push(previous);
                    }
                    if path["kind"] == "rail" {
                        route_themes.insert(id, theme.clone());
                    }
                    if let Some(parent) = family {
                        path["parentId"] = json!(parent);
                    } else {
                        family = Some(id);
                    }
                    project["paths"].as_array_mut().unwrap().push(path);
                    }
                }
            }
        }
    }
    // Convert RMP `fill` nodes into editable native filled terrain polygons.
    for (fill_node_id, fill_color, fill_opacity, fill_layer, fill_visible) in fill_nodes {
        if let Some((cycle_nodes, cycle_edges)) =
            helpers::find_shortest_closed_path(&all_edges, fill_node_id, 100)
        {
            let path_id = take_id(&mut next);
            let mut directed_geoms = Vec::with_capacity(cycle_edges.len());
            let mut geom_counts: HashMap<String, (usize, usize, Value)> = HashMap::new();
            for (idx, &eidx) in cycle_edges.iter().enumerate() {
                let ge = &all_edges[eidx];
                let from = cycle_nodes[idx];
                let mut g = ge.geometry.clone();
                if from != ge.from {
                    crate::geometry::sections::reverse_geometry(&mut g);
                }
                let gkey = serde_json::to_string(&g)?;
                geom_counts
                    .entry(gkey)
                    .and_modify(|e| e.0 += 1)
                    .or_insert((1, idx, g.clone()));
                directed_geoms.push((from, cycle_nodes[idx + 1], g));
            }
            let default_geom = geom_counts
                .into_values()
                .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                .map(|(_, _, g)| g)
                .unwrap_or_else(|| json!({"kind":"polyline"}));
            let mut fill_path = json!({
                "id": path_id,
                "name": "填充区域",
                "kind": "terrain",
                "filled": true,
                "color": fill_color,
                "opacity": fill_opacity,
                "visible": fill_visible,
                "nodeIds": cycle_nodes,
                "geometry": default_geom
            });
            set_layer(&mut fill_path, fill_layer);
            let mut pending: Option<Value> = None;
            for (from, to, g) in directed_geoms {
                if g == fill_path["geometry"] {
                    if let Some(prev) = pending.take() {
                        project["pathOverrides"].as_array_mut().unwrap().push(prev);
                    }
                    continue;
                }
                let same = pending
                    .as_ref()
                    .is_some_and(|p| p["endNodeId"] == from && p["geometry"] == g);
                if same {
                    pending.as_mut().unwrap()["endNodeId"] = json!(to);
                } else {
                    if let Some(prev) = pending.take() {
                        project["pathOverrides"].as_array_mut().unwrap().push(prev);
                    }
                    pending = Some(json!({
                        "id": take_id(&mut next),
                        "name": "填充边界区间",
                        "pathId": path_id,
                        "startNodeId": from,
                        "endNodeId": to,
                        "geometry": g
                    }));
                }
            }
            if let Some(prev) = pending {
                project["pathOverrides"].as_array_mut().unwrap().push(prev);
            }
            project["paths"].as_array_mut().unwrap().push(fill_path);
        }
    }
    // Attach floating unattached stations that sit directly on straight rail segments.
    let aliases = numbering::join_code_overlays(&mut project, nodes, &route_themes, &mut positions);
    if let Some(shanghai) = project["stationStyles"].as_array().unwrap().iter()
        .find(|st| st["stylePackage"]["packageName"] == "railability.shanghai")
        .and_then(|st| st["id"].as_u64())
    {
        let top = project["paths"].as_array().unwrap().iter()
            .filter(|p| p["kind"] == "rail" && p["visible"] != false)
            .map(|p| n(p, "layer", 0.)).fold(0_f64, f64::max);
        for node in project["nodes"].as_array_mut().unwrap() {
            if node["stationStyleId"] == shanghai && n(node, "layer", 0.) <= top {
                node["layer"] = json!(top + 1.);
            }
        }
    }
    guangzhou::normalize(&mut project, nodes, &mut positions);
    helpers::attach_collinear_stations(&mut project, &positions, &mut next);
    for path in project["paths"].as_array_mut().unwrap() {
        if let Some(theme) = path["id"].as_u64().and_then(|id| route_themes.get(&id)) {
            numbering::number(path, theme, nodes, &aliases);
        }
    }
    // Upgrade `$color`-stroke and single-track `london-tube-basic` fill station styles to
    // native `strokeMode: "line"` / `fillMode: "line"` when all incident rail paths match.
    if !line_stroke_stations.is_empty() || !line_fill_stations.is_empty() {
        let mut node_line_colors: HashMap<u64, HashSet<String>> = HashMap::new();
        for p in project["paths"].as_array().unwrap() {
            if p["kind"] == "terrain" {
                continue;
            }
            let c = s(p, "color").to_ascii_lowercase();
            for nid in p["nodeIds"].as_array().unwrap().iter().filter_map(Value::as_u64) {
                node_line_colors.entry(nid).or_default().insert(c.clone());
            }
        }
        let mut dynamic_style_ids: HashMap<String, u64> = HashMap::new();
        let mut new_station_styles: Vec<Value> = Vec::new();
        for node in project["nodes"].as_array_mut().unwrap() {
            let Some(nid) = node["id"].as_u64() else {
                continue;
            };
            let Some(colors) = node_line_colors.get(&nid) else {
                continue;
            };
            if colors.len() != 1 {
                continue;
            }
            let upgraded = if let Some((style_label, expected_hex, mut layers)) =
                line_stroke_stations.remove(&nid)
            {
                if colors.contains(&expected_hex.to_ascii_lowercase()) {
                    if let Some(arr) = layers.as_array_mut() {
                        for layer in arr {
                            layer["strokeMode"] = json!("line");
                            if let Some(obj) = layer.as_object_mut() {
                                obj.remove("stroke");
                            }
                        }
                    }
                    Some((style_label, layers))
                } else {
                    None
                }
            } else if let Some((style_label, expected_hex, mut layers)) =
                line_fill_stations.remove(&nid)
            {
                if colors.contains(&expected_hex.to_ascii_lowercase()) {
                    if let Some(arr) = layers.as_array_mut() {
                        for layer in arr {
                            layer["fillMode"] = json!("line");
                            if let Some(obj) = layer.as_object_mut() {
                                obj.remove("fill");
                            }
                        }
                    }
                    Some((style_label, layers))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((style_label, layers)) = upgraded {
                let key = serde_json::to_string(&layers)?;
                let sid = *dynamic_style_ids.entry(key).or_insert_with(|| {
                    let sid = take_id(&mut next);
                    new_station_styles.push(json!({
                        "id": sid,
                        "name": style_label,
                        "layers": layers
                    }));
                    sid
                });
                node["stationStyleId"] = json!(sid);
            }
        }
        project["stationStyles"]
            .as_array_mut()
            .unwrap()
            .extend(new_station_styles);
        // Drop any stationStyles that became unreferenced after upgrading to dynamic styles.
        let used_sstyles: HashSet<u64> = project["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["stationStyleId"].as_u64())
            .collect();
        project["stationStyles"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["id"].as_u64().is_some_and(|id| used_sstyles.contains(&id)));
    }
    // Imported badges already carry explicit text/background. Associate them
    // with the closest same-colour route for native category defaults/editing.
    let targets: Vec<_> = project["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["id"].as_u64().unwrap(),
                s(p, "color").to_ascii_lowercase(),
                p["nodeIds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|v| positions.get(&v.as_u64()?).copied())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut path_badges: HashMap<u64, (f64, String)> = HashMap::new();
    for tag in project["annotations"].as_array_mut().unwrap() {
        let Some(background) = tag["background"].as_str() else {
            continue;
        };
        // Whitespace-only decorative badges must not bind to a path or Railability
        // will display the path's internal name instead of blank text.
        if s(tag, "text").trim().is_empty() && s(tag, "secondaryText").trim().is_empty() {
            continue;
        }
        let x = tag["position"][0].as_f64().unwrap();
        let y = tag["position"][1].as_f64().unwrap();
        let dist_to = |pts: &Vec<(f64, f64)>| {
            pts.iter()
                .map(|p| (p.0 - x).hypot(p.1 - y))
                .fold(f64::INFINITY, f64::min)
        };
        if let Some((id, _, pts)) = targets
            .iter()
            .filter(|(_, c, _)| c.eq_ignore_ascii_case(background))
            .min_by(|a, b| dist_to(&a.2).total_cmp(&dist_to(&b.2)))
        {
            tag["targetId"] = json!(id);
            tag["removeBackdrop"] = json!(true);
            if let Some(tag_id) = tag["id"].as_u64() {
                if let Some(badge_name) = badge_names.get(&tag_id) {
                    let d = dist_to(pts);
                    path_badges
                        .entry(*id)
                        .and_modify(|cur| {
                            if d < cur.0 {
                                *cur = (d, badge_name.clone());
                            }
                        })
                        .or_insert_with(|| (d, badge_name.clone()));
                }
            }
        }
    }
    if !path_badges.is_empty() {
        let mut trunk_badges: HashMap<u64, String> = HashMap::new();
        let mut group_counts: HashMap<u64, usize> = HashMap::new();
        let mut group_badges: HashMap<u64, (bool, f64, String)> = HashMap::new();
        for p in project["paths"].as_array().unwrap() {
            let Some(pid) = p["id"].as_u64() else {
                continue;
            };
            let is_trunk = p.get("parentId").is_none();
            if let Some(gid) = p["groupId"].as_u64() {
                *group_counts.entry(gid).or_default() += 1;
            }
            if let Some((dist, bname)) = path_badges.get(&pid) {
                if is_trunk {
                    trunk_badges.insert(pid, bname.clone());
                }
                if let Some(gid) = p["groupId"].as_u64() {
                    group_badges
                        .entry(gid)
                        .and_modify(|cur| {
                            if (is_trunk && !cur.0) || (is_trunk == cur.0 && *dist < cur.1) {
                                *cur = (is_trunk, *dist, bname.clone());
                            }
                        })
                        .or_insert_with(|| (is_trunk, *dist, bname.clone()));
                }
            }
        }
        // Compute candidate new names for badged paths (and unbadged branches of badged trunks).
        let mut new_path_names: HashMap<u64, String> = HashMap::new();
        for p in project["paths"].as_array().unwrap() {
            let Some(pid) = p["id"].as_u64() else {
                continue;
            };
            if let Some((_, bname)) = path_badges.get(&pid) {
                new_path_names.insert(pid, bname.clone());
            } else if let Some(trunk_id) = p["parentId"].as_u64() {
                if let Some(bname) = trunk_badges.get(&trunk_id) {
                    let old_name = s(p, "name");
                    let renamed = if let Some((_, suffix)) = old_name.rsplit_once(" / ") {
                        format!("{bname} / {suffix}")
                    } else {
                        bname.clone()
                    };
                    new_path_names.insert(pid, renamed);
                }
            }
        }
        // Disambiguate duplicate names among badge-renamed paths.
        let mut name_totals: HashMap<String, usize> = HashMap::new();
        for name in new_path_names.values() {
            *name_totals.entry(name.clone()).or_default() += 1;
        }
        let mut name_seen: HashMap<String, usize> = HashMap::new();
        for p in project["paths"].as_array_mut().unwrap() {
            let Some(pid) = p["id"].as_u64() else {
                continue;
            };
            if let Some(base) = new_path_names.get(&pid) {
                let final_name = if name_totals.get(base).copied().unwrap_or(0) > 1 {
                    let idx = name_seen.entry(base.clone()).or_default();
                    *idx += 1;
                    format!("{base} · {idx}")
                } else {
                    base.clone()
                };
                p["name"] = json!(final_name);
            }
        }
        // Update group names where the trunk (or sole path) was named by a badge.
        let mut new_group_names: HashMap<u64, String> = HashMap::new();
        for (gid, (is_trunk, _, bname)) in group_badges {
            if is_trunk || group_counts.get(&gid).copied().unwrap_or(0) == 1 {
                new_group_names.insert(gid, bname);
            }
        }
        let mut gname_totals: HashMap<String, usize> = HashMap::new();
        for name in new_group_names.values() {
            *gname_totals.entry(name.clone()).or_default() += 1;
        }
        let mut gname_seen: HashMap<String, usize> = HashMap::new();
        for g in project["groups"].as_array_mut().unwrap() {
            let Some(gid) = g["id"].as_u64() else {
                continue;
            };
            if let Some(base) = new_group_names.get(&gid) {
                let final_name = if gname_totals.get(base).copied().unwrap_or(0) > 1 {
                    let idx = gname_seen.entry(base.clone()).or_default();
                    *idx += 1;
                    format!("{base} · {idx}")
                } else {
                    base.clone()
                };
                g["name"] = json!(final_name);
            }
        }
    }
    numbering::collapse_branch_codes(&mut project);
    jr_stations.finish(&mut project, &mut positions, &mut next);
    helpers::organize_map_layers(&mut project);
    helpers::infer_default_path_geometry(&mut project);
    if !edges.is_empty()
        && project["paths"].as_array().unwrap().is_empty()
        && project["interchanges"].as_array().unwrap().is_empty()
    {
        notes.insert("文件中的线段均未能转换".to_owned());
    }
    for (kind, count) in skipped {
        notes.insert(format!("已跳过 {kind}：{count} 个"));
    }
    if !project["paths"].as_array().unwrap().is_empty() {
        notes.insert("转角、曲线和位移使用原生几何参数，不新增采样节点；圆角仍有近似".to_owned());
    }
    if let Some(first) = positions.values().next() {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (first.0, first.1, first.0, first.1);
        for &(x, y) in positions.values() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        project["canvas"] = json!({"x":min_x-80.,"y":min_y-80.,"width":(max_x-min_x+160.).max(320.),"height":(max_y-min_y+160.).max(240.)});
    }
    project["nextEntityId"] = json!(next);
    Ok(Imported {
        project: crate::model::project::normalize_native(project)?,
        notes: notes.into_iter().collect(),
    })
}
