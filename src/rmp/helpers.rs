// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
//! Helper routines for RMP fill regions, london-arrow icons, facilities,
//! and native map-layer organization.
use super::labels;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) struct GraphEdge {
    pub from: u64,
    pub to: u64,
    pub geometry: Value,
}

/// RMP's `findShortestClosedPath`: modified BFS from a `fill` node to find the
/// shortest cycle of length < `max_nodes` (default 100).
pub(super) fn find_shortest_closed_path(
    edges: &[GraphEdge],
    start: u64,
    max_nodes: usize,
) -> Option<(Vec<u64>, Vec<usize>)> {
    let mut adj: HashMap<u64, Vec<(u64, usize)>> = HashMap::new();
    for (idx, e) in edges.iter().enumerate() {
        if e.from == e.to {
            continue;
        }
        adj.entry(e.from).or_default().push((e.to, idx));
        adj.entry(e.to).or_default().push((e.from, idx));
    }
    if !adj.contains_key(&start) {
        return None;
    }
    let mut queue = VecDeque::new();
    queue.push_back((start, 1usize));
    let mut visited: HashMap<u64, (Option<u64>, Option<usize>)> = HashMap::new();
    visited.insert(start, (None, None));
    while let Some((u, step)) = queue.pop_front() {
        if step * 2 >= max_nodes {
            break;
        }
        let Some(neighbors) = adj.get(&u) else {
            continue;
        };
        for &(v, edge_idx) in neighbors {
            if !visited.contains_key(&v) {
                visited.insert(v, (Some(u), Some(edge_idx)));
                queue.push_back((v, step + 1));
            } else if visited[&u].0 != Some(v) && v != u {
                let mut nodes_u = vec![u];
                let mut edges_u = Vec::new();
                let mut curr = u;
                while let (Some(p), Some(e)) = visited[&curr] {
                    nodes_u.push(p);
                    edges_u.push(e);
                    curr = p;
                }
                let mut nodes_v = vec![v];
                let mut edges_v = Vec::new();
                let mut curr = v;
                while let (Some(p), Some(e)) = visited[&curr] {
                    nodes_v.push(p);
                    edges_v.push(e);
                    curr = p;
                }
                nodes_v.reverse();
                edges_v.reverse();
                let mut cycle_nodes = nodes_v;
                cycle_nodes.extend(nodes_u);
                let mut cycle_edges = edges_v;
                cycle_edges.push(edge_idx);
                cycle_edges.extend(edges_u);
                if cycle_nodes.len() >= 4 && cycle_nodes.first() == cycle_nodes.last() {
                    return Some((cycle_nodes, cycle_edges));
                }
            }
        }
    }
    None
}

/// Build an inline sanitized SVG for RMP `london-arrow` (`continuation` / `sandwich` / `tube`).
pub(super) fn london_arrow_svg(arrow_type: &str, color: &str) -> (String, f64, &'static str) {
    let hex = labels::normalize_hex(color);
    let d = "M0,0 L-10,-10 L-2.9289,-10 L7.0711,0 L-2.9289,10 L-10,10 Z";
    match arrow_type {
        "sandwich" => (
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-12 -12 24 24\"><path d=\"{d}\" fill=\"{hex}\" stroke=\"#ffffff\" stroke-width=\"2\"/></svg>"
            ),
            12.0,
            "伦敦夹心箭头",
        ),
        "tube" => (
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-12 -12 24 24\"><path d=\"{d}\" fill=\"#ffffff\"/></svg>"
            ),
            6.0,
            "伦敦单向箭头",
        ),
        _ => (
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-12 -12 24 24\"><path d=\"{d}\" fill=\"{hex}\"/></svg>"
            ),
            24.0,
            "伦敦续行箭头",
        ),
    }
}

/// Map RMP facility types to Railability's 6 native built-in icon symbols.
pub(super) fn facility_symbol(facility: &str) -> Option<(&'static str, &'static str)> {
    if facility.starts_with("airport") {
        Some(("airport", "机场"))
    } else if facility.starts_with("railway")
        || facility.starts_with("hsr")
        || facility.starts_with("intercity")
        || facility == "maglev"
        || facility == "taoyuan_airport_mrt"
        || facility == "sentosa_express"
    {
        Some(("train", "铁路换乘"))
    } else if facility.starts_with("coach_station") || facility.starts_with("bus_") {
        Some(("bus", "公交/客运站"))
    } else if facility == "river_craft"
        || facility.starts_with("ferry")
        || facility.starts_with("cruise_")
        || facility.starts_with("shipping_")
    {
        Some(("ferry", "轮渡/码头"))
    } else if facility.starts_with("tram") || facility == "cable_car" || facility == "ngong_ping_360"
    {
        Some(("metro", "有轨电车/缆车"))
    } else {
        None
    }
}

/// Assign native Railability 4 `mapLayers` (地形 0, 道路 3, 线路 1, 文本 2) and `mapLayerId`.
pub(super) fn organize_map_layers(project: &mut Value) {
    let terrain_paths: HashSet<u64> = project["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["kind"] == "terrain")
        .filter_map(|p| p["id"].as_u64())
        .collect();
    let mut terrain_nodes = HashSet::new();
    let mut line_nodes = HashSet::new();
    for path in project["paths"].as_array().into_iter().flatten() {
        let target = if path["kind"] == "terrain" {
            &mut terrain_nodes
        } else {
            &mut line_nodes
        };
        if let Some(ids) = path["nodeIds"].as_array() {
            target.extend(ids.iter().filter_map(Value::as_u64));
        }
    }
    let exclusive_terrain: HashSet<u64> =
        terrain_nodes.difference(&line_nodes).copied().collect();

    project["mapLayers"] = json!([
        {"id": 0, "name": "地形", "role": "terrain"},
        {"id": 3, "name": "道路", "role": "roads"},
        {"id": 1, "name": "线路", "role": "lines"},
        {"id": 2, "name": "文本", "role": "text"}
    ]);
    project["settings"]["activeMapLayer"] = json!(1);

    for path in project["paths"].as_array_mut().into_iter().flatten() {
        path["mapLayerId"] = json!(if path["kind"] == "terrain" { 0 } else { 1 });
    }
    for node in project["nodes"].as_array_mut().into_iter().flatten() {
        let is_terrain_only = node["id"]
            .as_u64()
            .is_some_and(|id| exclusive_terrain.contains(&id))
            && node["station"] != true;
        node["mapLayerId"] = json!(if is_terrain_only { 0 } else { 1 });
    }
    for tag in project["annotations"].as_array_mut().into_iter().flatten() {
        let is_plain_text = tag.get("iconId").is_none()
            && tag.get("image").is_none()
            && tag.get("background").is_none()
            && tag.get("targetId").is_none();
        let is_terrain = tag["targetId"]
            .as_u64()
            .is_some_and(|id| terrain_paths.contains(&id));
        tag["mapLayerId"] = json!(if is_plain_text {
            2
        } else if is_terrain {
            0
        } else {
            1
        });
    }
    for ich in project["interchanges"].as_array_mut().into_iter().flatten() {
        ich["mapLayerId"] = json!(1);
    }
}

fn check_k_and_type(kind: &str, x1: f64, y1: f64, x2: f64, y2: f64) -> bool {
    if ((x1 - x2).abs() == 0. || (y1 - y2).abs() == 0.)
        && matches!(kind, "diagonal" | "perpendicular")
    {
        return true;
    }
    let dx = (x2 - x1).abs();
    let dy = (y2 - y1).abs();
    let tol = f64::EPSILON
        * 8.
        * x1.abs()
            .max(y1.abs())
            .max(x2.abs())
            .max(y2.abs())
            .max(1.);
    dx > 0. && dy > 0. && (dx - dy).abs() <= tol && matches!(kind, "diagonal" | "ro-perp")
}

/// Mirror RMP's `checkSimplePathAvailability` (`util/auto-simple.ts`) for
/// `diagonal`, `perpendicular`, and `ro-perp` edges with endpoint offsets.
/// When an authored edge degenerates to a straight offset segment, encode it as
/// parallel `intersectingRays` (`startAngle == endAngle`) so it stays exact,
/// reversible, and requires no extra `pathStyle`.
pub(super) fn auto_simple_geometry(
    kind: &str,
    start: (f64, f64),
    end: (f64, f64),
    offset_from: f64,
    offset_to: f64,
) -> Option<Value> {
    if !matches!(kind, "diagonal" | "perpendicular" | "ro-perp") {
        return None;
    }
    if offset_from == 0. && offset_to == 0. {
        return None;
    }
    let (x1, y1) = start;
    let (x2, y2) = end;
    if offset_from == offset_to {
        if !check_k_and_type(kind, x1, y1, x2, y2) {
            return None;
        }
        let theta = if (x1 - x2).abs() == 0. {
            0.
        } else if (y1 - y2).abs() == 0. {
            90.
        } else {
            let k = ((y2 - y1) / (x2 - x1)).abs();
            let kk = 1. / k;
            let ux = 1. / (kk * kk + 1.).sqrt();
            let uy = ux * kk * -((x2 - x1) * (y2 - y1)).signum();
            uy.atan2(ux).to_degrees().rem_euclid(360.)
        };
        return Some(json!({
            "kind": "intersectingRays",
            "startAngle": theta,
            "endAngle": theta,
            "offsetStart": offset_from,
            "offsetEnd": offset_to,
            "corner": 0
        }));
    }
    for step in 0..8 {
        let rad1 = step as f64 * std::f64::consts::FRAC_PI_8;
        let (s1, c1) = rad1.sin_cos();
        let dx1 = s1 * offset_from;
        let dy1 = c1 * offset_from;
        for flip in [false, true] {
            let sign = if flip { -1. } else { 1. };
            let dx2 = s1 * sign * offset_to;
            let dy2 = c1 * sign * offset_to;
            if check_k_and_type(kind, x1 + dx1, y1 + dy1, x2 + dx2, y2 + dy2) {
                let theta = (90.0 - step as f64 * 22.5).rem_euclid(360.0);
                return Some(json!({
                    "kind": "intersectingRays",
                    "startAngle": theta,
                    "endAngle": theta,
                    "offsetStart": offset_from,
                    "offsetEnd": sign * offset_to,
                    "corner": 0
                }));
            }
        }
    }
    None
}

/// Insert floating unattached stations (`degree == 0`) that lie directly on a
/// straight rail segment (`polyline` or parallel `intersectingRays`, within 0.5 units).
/// This makes stations genuinely belong to their lines in Railability Editor
/// with zero visual displacement.
pub(super) fn attach_collinear_stations(
    project: &mut Value,
    positions: &HashMap<u64, (f64, f64)>,
    next_id: &mut u64,
) {
    let mut used_in_rail: HashSet<u64> = HashSet::new();
    for p in project["paths"].as_array().into_iter().flatten() {
        if p["kind"] == "terrain" {
            continue;
        }
        for nid in p["nodeIds"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            used_in_rail.insert(nid);
        }
    }
    let floating: Vec<(u64, (f64, f64))> = project["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| n["station"] == true)
        .filter_map(|n| {
            let id = n["id"].as_u64()?;
            if used_in_rail.contains(&id) {
                return None;
            }
            Some((id, *positions.get(&id)?))
        })
        .collect();
    if floating.is_empty() {
        return;
    }

    // Build lookup of geometry pathOverrides per pathId.
    let mut ov_by_path: HashMap<u64, Vec<(u64, u64, Value)>> = HashMap::new();
    for ov in project["pathOverrides"].as_array().into_iter().flatten() {
        if let (Some(pid), Some(s), Some(e), Some(geom)) = (
            ov["pathId"].as_u64(),
            ov["startNodeId"].as_u64(),
            ov["endNodeId"].as_u64(),
            ov.get("geometry"),
        ) {
            ov_by_path.entry(pid).or_default().push((s, e, geom.clone()));
        }
    }

    let straight_span = |geom: &Value, pu: (f64, f64), pv: (f64, f64)| -> Option<((f64, f64), (f64, f64), Option<(f64, f64, f64, f64)>)> {
        match geom.get("kind").and_then(Value::as_str) {
            Some("polyline") => Some((pu, pv, None)),
            Some("intersectingRays") => {
                let sa = geom.get("startAngle").and_then(Value::as_f64).unwrap_or(0.);
                let ea = geom.get("endAngle").and_then(Value::as_f64).unwrap_or(90.);
                if (sa - ea).rem_euclid(180.).abs() > 1e-6 {
                    return None;
                }
                let o1 = geom.get("offsetStart").and_then(Value::as_f64).unwrap_or(0.);
                let o2 = geom.get("offsetEnd").and_then(Value::as_f64).unwrap_or(0.);
                let (s1, c1) = sa.to_radians().sin_cos();
                let (s2, c2) = ea.to_radians().sin_cos();
                let p = (s1, -c1);
                let q = (s2, -c2);
                let a = (pu.0 - p.1 * o1, pu.1 + p.0 * o1);
                let b = (pv.0 - q.1 * o2, pv.1 + q.0 * o2);
                Some((a, b, Some((sa, ea, o1, o2))))
            }
            _ => None,
        }
    };

    let mut new_overrides: Vec<Value> = Vec::new();
    let mut replaced_geom_spans: HashSet<(u64, u64, u64)> = HashSet::new();

    for path in project["paths"].as_array_mut().into_iter().flatten() {
        if path["kind"] == "terrain" {
            continue;
        }
        let Some(pid) = path["id"].as_u64() else {
            continue;
        };
        let default_geom = path
            .get("geometry")
            .cloned()
            .unwrap_or_else(|| json!({"kind": "polyline"}));
        let nids: Vec<u64> = path["nodeIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        if nids.len() < 2 {
            continue;
        }
        let ring = nids.first() == nids.last();
        let mut first_pos: HashMap<u64, usize> = HashMap::new();
        for (i, &nid) in nids.iter().enumerate() {
            first_pos.entry(nid).or_insert(i);
        }
        let mut seg_geoms = vec![default_geom.clone(); nids.len() - 1];
        if let Some(ovs) = ov_by_path.get(&pid) {
            for (s, e, geom) in ovs {
                if let (Some(&a), Some(&b)) = (first_pos.get(s), first_pos.get(e)) {
                    if ring && a >= b {
                        for g in &mut seg_geoms[a..nids.len() - 1] {
                            *g = geom.clone();
                        }
                        for g in &mut seg_geoms[0..b] {
                            *g = geom.clone();
                        }
                    } else if a < b {
                        for g in &mut seg_geoms[a..b] {
                            *g = geom.clone();
                        }
                    }
                }
            }
        }
        let existing: HashSet<u64> = nids.iter().copied().collect();
        let mut new_nids = Vec::with_capacity(nids.len());
        let mut changed = false;
        for seg_idx in 0..nids.len() - 1 {
            let u = nids[seg_idx];
            let v = nids[seg_idx + 1];
            new_nids.push(u);
            let (Some(&pu), Some(&pv)) = (positions.get(&u), positions.get(&v)) else {
                continue;
            };
            let Some(((x1, y1), (x2, y2), ray_info)) = straight_span(&seg_geoms[seg_idx], pu, pv) else {
                continue;
            };
            let vx = x2 - x1;
            let vy = y2 - y1;
            let l2 = vx * vx + vy * vy;
            if l2 < 1e-6 {
                continue;
            }
            let len = l2.sqrt();
            let mut hits: Vec<(f64, u64)> = Vec::new();
            for &(sid, (px, py)) in &floating {
                if existing.contains(&sid) {
                    continue;
                }
                let t = ((px - x1) * vx + (py - y1) * vy) / l2;
                if t > 0.001 && t < 0.999 {
                    let dist = ((px - x1) * vy - (py - y1) * vx).abs() / len;
                    if dist < 0.5 {
                        hits.push((t, sid));
                    }
                }
            }
            if !hits.is_empty() {
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first_s = hits[0].1;
                let last_s = hits.last().unwrap().1;
                for (_, sid) in &hits {
                    new_nids.push(*sid);
                }
                if let Some((sa, ea, o1, o2)) = ray_info {
                    replaced_geom_spans.insert((pid, u, v));
                    let poly = json!({"kind": "polyline"});
                    let g_first = if o1.abs() < 1e-9 {
                        poly.clone()
                    } else {
                        json!({"kind": "intersectingRays", "startAngle": sa, "endAngle": sa, "offsetStart": o1, "offsetEnd": 0.0, "corner": 0})
                    };
                    let g_last = if o2.abs() < 1e-9 {
                        poly.clone()
                    } else {
                        json!({"kind": "intersectingRays", "startAngle": ea, "endAngle": ea, "offsetStart": 0.0, "offsetEnd": o2, "corner": 0})
                    };
                    let mut push_ov = |start: u64, end: u64, g: Value| {
                        let id = *next_id;
                        *next_id += 1;
                        new_overrides.push(json!({
                            "id": id,
                            "name": "线路区间",
                            "pathId": pid,
                            "startNodeId": start,
                            "endNodeId": end,
                            "geometry": g
                        }));
                    };
                    if g_first != default_geom {
                        push_ov(u, first_s, g_first);
                    }
                    if hits.len() >= 2 && poly != default_geom {
                        push_ov(first_s, last_s, poly);
                    }
                    if g_last != default_geom {
                        push_ov(last_s, v, g_last);
                    }
                }
                changed = true;
            }
        }
        new_nids.push(*nids.last().unwrap());
        if changed {
            path["nodeIds"] = json!(new_nids);
        }
    }
    if !replaced_geom_spans.is_empty() {
        if let Some(ovs) = project["pathOverrides"].as_array_mut() {
            // Strip superseded geometry on exact (pid, u, v) overrides; drop if now empty.
            ovs.retain_mut(|ov| {
                let key = (
                    ov["pathId"].as_u64().unwrap_or(0),
                    ov["startNodeId"].as_u64().unwrap_or(0),
                    ov["endNodeId"].as_u64().unwrap_or(0),
                );
                if replaced_geom_spans.contains(&key) {
                    if let Some(obj) = ov.as_object_mut() {
                        obj.remove("geometry");
                        // Keep if it still carries any paint field besides metadata.
                        return obj.keys().any(|k| {
                            !matches!(k.as_str(), "id" | "name" | "pathId" | "startNodeId" | "endNodeId")
                        });
                    }
                }
                true
            });
            ovs.extend(new_overrides);
        }
    }
}

/// Set `settings.defaultPathGeometry` from the map's dominant rail geometry so
/// extending lines in Railability Editor matches the map's style.
pub(super) fn infer_default_path_geometry(project: &mut Value) {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for p in project["paths"].as_array().into_iter().flatten() {
        if p["kind"] == "terrain" {
            continue;
        }
        if let Some(k) = p.pointer("/geometry/kind").and_then(Value::as_str) {
            if matches!(k, "diagonal" | "orthogonal" | "rotatedOrthogonal") {
                *counts.entry(k).or_default() += 1;
            }
        }
    }
    for ov in project["pathOverrides"].as_array().into_iter().flatten() {
        if let Some(k) = ov.pointer("/geometry/kind").and_then(Value::as_str) {
            if matches!(k, "diagonal" | "orthogonal" | "rotatedOrthogonal") {
                *counts.entry(k).or_default() += 1;
            }
        }
    }
    if let Some((&kind, _)) = counts.iter().max_by_key(|(_, &c)| c) {
        let corner = if kind == "diagonal" { 10. } else { 18.33 };
        project["settings"]["defaultPathGeometry"] = json!({
            "kind": kind,
            "corner": corner
        });
    }
}
