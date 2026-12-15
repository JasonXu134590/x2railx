// SPDX-License-Identifier: GPL-3.0-only
//! Recover native per-path station codes and RMP split label/marker pairs.
use super::{n, s};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(super) fn code(v: &Value) -> String {
    match v {
        Value::String(t) => t.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

// Read the final topology (including stations recovered from straight spans).
// A transfer row belongs to one palette, never to every path at this node.
pub(super) fn number(
    path: &mut Value,
    theme: &Value,
    nodes: &[Value],
    aliases: &HashMap<u64, u64>,
) {
    if path["kind"] != "rail" {
        return;
    }
    let mut numbers = serde_json::Map::new();
    let mut prefixes = HashSet::new();
    for id in path["nodeIds"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_u64)
    {
        let source_id = aliases.get(&id).copied().unwrap_or(id);
        let Some(raw) = source_id.checked_sub(1).and_then(|i| nodes.get(i as usize)) else {
            continue;
        };
        let obj = &raw["attributes"];
        let kind = s(obj, "type");
        if !matches!(
            kind,
            "gzmtr-basic"
                | "foshan-metro-basic"
                | "gzmtr-int"
                | "gzmtr-int-2024"
                | "mrt-basic"
                | "mrt-int"
                | "tokyo-metro-basic"
                | "tokyo-metro-int"
        ) {
            continue;
        }
        let a = &obj[kind];
        let (line, value) = if let Some(rows) = a["transfer"].as_array() {
            let Some(entry) = rows
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .filter(|v| v[5].is_string() || v[5].is_number())
                .max_by_key(|v| match_score(v, theme))
                .filter(|v| match_score(v, theme) > 0)
            else {
                continue;
            };
            (code(&entry[4]), code(&entry[5]))
        } else {
            (code(&a["lineCode"]), code(&a["stationCode"]))
        };
        if value.is_empty() || value.len() > 32 || line.len() > 32 {
            continue;
        }
        prefixes.insert(line.clone());
        numbers.insert(id.to_string(), json!([line, value]));
    }
    if numbers.is_empty() {
        return;
    }
    // Some RMP routes mix short codes and a branch code. Keep the exact full
    // string in that case rather than dropping the minority stations.
    let prefix = if prefixes.len() == 1 {
        prefixes.into_iter().next().unwrap()
    } else {
        String::new()
    };
    for v in numbers.values_mut() {
        *v = if prefix.is_empty() {
            json!(format!("{}{}", code(&v[0]), code(&v[1])))
        } else {
            v[1].take()
        };
    }
    path["numbering"] = json!({"prefix":prefix,"enabled":true,"numbers":numbers});
}

fn match_score(v: &Value, theme: &Value) -> u8 {
    let palette = v[1] != "other" && v[1].is_string() && v[1] == theme[1] && v[0] == theme[0];
    let color = v[2]
        .as_str()
        .is_some_and(|c| theme[2].as_str().is_some_and(|t| c.eq_ignore_ascii_case(t)));
    2 * palette as u8 + color as u8
}

// One physical service can split into multiple editable paths at a junction.
// Only collapse duplicate prefix + station number pairs within a path family.
// The collection tracks the current path IDs, so renumbering the project is safe.
pub(super) fn collapse_branch_codes(p: &mut Value) {
    let Some(idx) = p["stationStyles"]
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["resourceKey"] == "guangzhou.station.1")
    else {
        return;
    };
    let mut seen = HashSet::new();
    let mut repeats = HashMap::new();
    for path in p["paths"].as_array().unwrap() {
        let family = path["parentId"].as_u64().or_else(|| path["id"].as_u64());
        let prefix = s(&path["numbering"], "prefix");
        if prefix.is_empty() {
            continue;
        }
        if let Some(map) = path["numbering"]["numbers"].as_object() {
            for (node, value) in map {
                if !seen.insert((family, node, prefix, value.as_str())) {
                    repeats.insert(node.clone(), prefix.to_owned());
                }
            }
        }
    }
    if repeats.is_empty() {
        return;
    }
    let style = &mut p["stationStyles"][idx];
    style["params"].as_array_mut().unwrap().push(json!({"key":"sharedCode","type":"text","label":"共用站号的支线","default":"","i18n":{"en":{"label":"Shared branch code"},"zh-TW":{"label":"共用站號的支線"},"ja":{"label":"支線の共通番号"}}}));
    style["collections"] = json!([
        {"name":"branches","from":"lines","where":"sharedCode != '' && item.number == sharedCode","value":"item.id"},
        {"name":"services","from":"lines","where":"sharedCode == '' || item.number != sharedCode || item.id == branches.min"}
    ]);
    for var in style["let"].as_array_mut().unwrap() {
        if var["name"] == "n" {
            var["expr"] = json!("max(1,grouped ? cluster.lineCount : services.count)");
        }
    }
    for layer in style["layers"].as_array_mut().unwrap() {
        if layer["repeat"]["over"] == "lines" {
            layer["repeat"]["over"] = json!("services");
        }
    }
    let id = style["id"].clone();
    for node in p["nodes"].as_array_mut().unwrap() {
        if node["stationStyleId"] == id {
            if let Some(v) = repeats.get(&node["id"].to_string()) {
                node["styleParams"]["sharedCode"] = json!(v);
            }
        }
    }
}

// Some RMP works draw a white label placeholder on the route and a second,
// detached, nameless 2024 code block a few pixels away. Only fold the latter
// into a unique connected placeholder with the same service palette.
pub(super) fn join_code_overlays(
    p: &mut Value,
    src: &[Value],
    themes: &HashMap<u64, Value>,
    positions: &mut HashMap<u64, (f64, f64)>,
) -> HashMap<u64, u64> {
    let mut aliases = HashMap::new();
    if !src.iter().any(|n| {
        matches!(
            s(&n["attributes"], "type"),
            "gzmtr-int-2024" | "gzmtr-basic"
        )
    }) {
        return aliases;
    }
    let mut used = HashSet::new();
    let mut incident: HashMap<u64, Vec<&Value>> = HashMap::new();
    for key in ["paths", "interchanges"] {
        for path in p[key].as_array().unwrap() {
            for id in path["nodeIds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
            {
                used.insert(id);
                if let Some(theme) = path["id"].as_u64().and_then(|pid| themes.get(&pid)) {
                    incident.entry(id).or_default().push(theme);
                }
            }
        }
    }
    let cell = |(x, y): (f64, f64)| ((x / 20.).floor() as i64, (y / 20.).floor() as i64);
    let mut grid: HashMap<_, Vec<u64>> = HashMap::new();
    let mut detached = Vec::new();
    for node in p["nodes"].as_array().unwrap() {
        if node["station"] != true || node["visible"] == false {
            continue;
        }
        let id = node["id"].as_u64().unwrap();
        let a = &src[id as usize - 1]["attributes"];
        match s(a, "type") {
            "gzmtr-basic" | "gzmtr-int" if !s(node, "name").is_empty() && used.contains(&id) => {
                let attrs = &a[s(a, "type")];
                if code(&attrs["stationCode"]).is_empty()
                    && attrs["transfer"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_array)
                        .flatten()
                        .all(|v| code(&v[5]).is_empty())
                {
                    grid.entry(cell(positions[&id])).or_default().push(id);
                }
            }
            "gzmtr-int-2024" | "gzmtr-basic"
                if !used.contains(&id)
                    && s(node, "name").is_empty()
                    && s(node, "secondaryName").is_empty() =>
            {
                detached.push(id)
            }
            _ => {}
        }
    }
    for id in detached {
        let (x, y) = positions[&id];
        let (cx, cy) = cell((x, y));
        let source = &src[id as usize - 1]["attributes"];
        if source["type"] == "gzmtr-basic" {
            // Some diagrams use a separate, same-position plate on a named
            // endpoint. Require an exact palette match, not merely proximity.
            let plate = &source["gzmtr-basic"];
            if !plate["color"].is_array() || code(&plate["stationCode"]).is_empty() {
                continue;
            }
            let mut matches = grid.get(&(cx, cy)).into_iter().flatten().filter(|&&other| {
                let a = &src[other as usize - 1]["attributes"];
                a["type"] == "gzmtr-basic"
                    && positions[&other] == (x, y)
                    && a["gzmtr-basic"]["color"] == plate["color"]
            });
            if let (Some(&target), None) = (matches.next(), matches.next()) {
                aliases.entry(target).or_insert(id);
            }
            continue;
        }
        let rows = source["gzmtr-int-2024"]["transfer"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .filter(|v| !code(&v[5]).is_empty());
        let codes: Vec<_> = rows.take(33).collect();
        if codes.is_empty() || codes.len() > 32 {
            continue;
        }
        let mut found = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                let key = (cx.saturating_add(dx), cy.saturating_add(dy));
                for &candidate in grid.get(&key).into_iter().flatten() {
                    let (a, b) = positions[&candidate];
                    if (x - a).hypot(y - b) <= 20.
                        && codes.iter().all(|c| {
                            incident
                                .get(&candidate)
                                .is_some_and(|themes| themes.iter().any(|t| match_score(c, t) > 0))
                        })
                    {
                        found.push(candidate);
                    }
                }
            }
        }
        if let [target] = found.as_slice() {
            aliases.entry(*target).or_insert(id);
        }
    }
    let removed: HashSet<_> = aliases.values().copied().collect();
    p["nodes"].as_array_mut().unwrap().retain_mut(|node| {
        let id = node["id"].as_u64().unwrap();
        if removed.contains(&id) {
            positions.remove(&id);
            return false;
        }
        if let Some(&source) = aliases.get(&id) {
            node["styleParams"]["kind"] = json!("auto");
            let layer = n(&src[source as usize - 1]["attributes"], "zIndex", 0.);
            if layer > n(node, "layer", 0.) {
                node["layer"] = json!(layer);
            }
            let attrs = &src[source as usize - 1]["attributes"];
            if attrs["type"] == "gzmtr-basic" {
                if attrs["gzmtr-basic"]["tram"] == true {
                    node["styleParams"]["kind"] = json!("tram");
                }
                return true;
            }
            let a = &attrs["gzmtr-int-2024"];
            node["styleParams"]["arrange"] = json!(if n(a, "columns", 1.) > 1. {
                "pair"
            } else {
                "stack"
            });
        }
        true
    });
    aliases
}
