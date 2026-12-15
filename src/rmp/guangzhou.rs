// SPDX-License-Identifier: GPL-3.0-only
//! Separate layout helpers from real stops before the straight-span recovery pass.
use super::{n, s};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn white(v: &Value) -> bool {
    v["lineCode"].as_str() == Some("")
        && v["stationCode"].as_str() == Some("")
        && v["color"][2]
            .as_str()
            .is_some_and(|c| c.eq_ignore_ascii_case("#ffffff") || c.eq_ignore_ascii_case("#fff"))
}

fn blank_marker(attrs: &Value) -> bool {
    match s(attrs, "type") {
        "gzmtr-basic" | "foshan-metro-basic" => white(&attrs[s(attrs, "type")]),
        "gzmtr-int" => {
            let mut rows = attrs["gzmtr-int"]["transfer"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_array)
                .flatten()
                .peekable();
            rows.peek().is_some()
                && rows.all(|v| {
                    v[4] == ""
                        && v[5] == ""
                        && v[2].as_str().is_some_and(|c| {
                            c.eq_ignore_ascii_case("#ffffff") || c.eq_ignore_ascii_case("#fff")
                        })
                })
        }
        _ => false,
    }
}

fn unnamed(node: &Value) -> bool {
    s(node, "name").trim().is_empty() && s(node, "secondaryName").trim().is_empty()
}

// The largest supported label displacement is three Guangzhou code cells.
// A white placeholder may be offset substantially from the marker for clearance.
const RANGE: f64 = 64.;
fn cell((x, y): (f64, f64)) -> (i64, i64) {
    ((x / RANGE).floor() as i64, (y / RANGE).floor() as i64)
}

pub(super) fn normalize(
    project: &mut Value,
    src: &[Value],
    positions: &mut HashMap<u64, (f64, f64)>,
) {
    let Some(style) = project["stationStyles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|st| st["resourceKey"] == "guangzhou.station.1")
        .and_then(|st| st["id"].as_u64())
    else {
        return;
    };
    let mut used = HashSet::new();
    let mut top = 0_f64;
    for key in ["paths", "interchanges"] {
        for obj in project[key].as_array().unwrap() {
            used.extend(
                obj["nodeIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64),
            );
            if key == "paths" && obj["kind"] == "rail" && obj["visible"] != false {
                top = top.max(n(obj, "layer", 0.));
            }
        }
    }
    let nodes = project["nodes"].as_array_mut().unwrap();
    let mut grid: HashMap<_, Vec<usize>> = HashMap::new();
    let mut labels = Vec::new();
    let mut remove = HashSet::new();
    for (idx, node) in nodes.iter().enumerate() {
        if node["stationStyleId"] != style || node["visible"] == false {
            continue;
        }
        let id = node["id"].as_u64().unwrap();
        let attrs = &src[id as usize - 1]["attributes"];
        if used.contains(&id) {
            if unnamed(node) && !blank_marker(attrs) {
                grid.entry(cell(positions[&id])).or_default().push(idx);
            }
        } else if n(node, "layer", 0.) < 0. {
            let blank = blank_marker(attrs);
            if blank && unnamed(node) {
                remove.insert(id);
            } else if !unnamed(node) && (blank || attrs["type"] == "guangdong-intercity-rwy") {
                labels.push(idx);
            }
        }
    }
    let mut claims = HashMap::<usize, Vec<usize>>::new();
    for idx in labels {
        let label = &nodes[idx];
        let id = label["id"].as_u64().unwrap();
        let (x, y) = positions[&id];
        let (cx, cy) = cell((x, y));
        let mut candidates = vec![];
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &j in grid
                    .get(&(cx.saturating_add(dx), cy.saturating_add(dy)))
                    .into_iter()
                    .flatten()
                {
                    let target = &nodes[j];
                    if n(target, "layer", 0.) <= n(label, "layer", 0.) {
                        continue;
                    }
                    let (tx, ty) = positions[&target["id"].as_u64().unwrap()];
                    let distance = (tx - x).hypot(ty - y);
                    if distance > RANGE {
                        continue;
                    }
                    let mode = s(&label["styleParams"], "kind");
                    let other = s(&target["styleParams"], "kind");
                    if mode == "rail" && other != "rail" || (mode == "tram") != (other == "tram") {
                        continue;
                    }
                    candidates.push((j, distance));
                }
            }
        }
        // A shared tram label can be centred exactly between two platforms.
        // Keep both stops and anchor the text once, preserving its world position.
        match candidates.as_slice() {
            [(j, _)] => claims.entry(*j).or_default().push(idx),
            [(a, d), (b, e)]
                if label["styleParams"]["kind"] == "tram" && (d - e).abs() < 0.01 && *d < 16. =>
            {
                claims.entry(*a.min(b)).or_default().push(idx);
            }
            _ => {}
        }
    }
    for (target, owners) in claims {
        let [idx] = owners.as_slice() else { continue };
        let label = &nodes[*idx];
        let id = label["id"].as_u64().unwrap();
        let (x, y) = positions[&id];
        let (tx, ty) = positions[&nodes[target]["id"].as_u64().unwrap()];
        let mut merged = nodes[target].clone();
        for key in [
            "name",
            "secondaryName",
            "anchor",
            "labelScale",
            "labelOrientation",
        ] {
            if let Some(value) = label.get(key) {
                merged[key] = value.clone();
            }
        }
        let offset = &label["labelOffset"];
        merged["labelOffset"] = json!([
            offset[0].as_f64().unwrap_or(0.) + x - tx,
            offset[1].as_f64().unwrap_or(0.) + y - ty
        ]);
        for key in ["side", "mainSz", "subSz"] {
            merged["styleParams"][key] = label["styleParams"][key].clone();
        }
        nodes[target] = merged;
        remove.insert(id);
    }
    nodes.retain_mut(|node| {
        let id = node["id"].as_u64().unwrap();
        if remove.contains(&id) {
            positions.remove(&id);
            return false;
        }
        if node["stationStyleId"] == style && n(node, "layer", 0.) <= top {
            node["layer"] = json!(top + 1.);
        }
        true
    });
}
