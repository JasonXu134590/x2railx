// SPDX-License-Identifier: GPL-3.0-only
//! Native quadratic corner spans, tangent to both adjacent straight sections.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub(super) fn round_corners(project: &mut Value) -> usize {
    let original: BTreeMap<_, _> = project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_u64().unwrap(), n.clone()))
        .collect();
    let mut protected: BTreeSet<_> = original
        .iter()
        .filter(|(_, n)| n["station"] == true)
        .map(|(&id, _)| id)
        .collect();
    for span in project["pathOverrides"].as_array().unwrap() {
        for key in ["startNodeId", "endNodeId"] {
            if let Some(id) = span[key].as_u64() {
                protected.insert(id);
            }
        }
    }
    let position = |id: u64| {
        [
            original[&id]["position"][0].as_f64().unwrap(),
            original[&id]["position"][1].as_f64().unwrap(),
        ]
    };
    let mut next = project["nextEntityId"].as_u64().unwrap();
    let mut nodes = vec![];
    let mut overrides = vec![];
    for path in project["paths"].as_array_mut().unwrap() {
        let old: Vec<_> = path["nodeIds"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_u64)
            .collect();
        let mut ids = vec![];
        for (i, &id) in old.iter().enumerate() {
            if i == 0 || i + 1 == old.len() || protected.contains(&id) {
                ids.push(id);
                continue;
            }
            let a = position(old[i - 1]);
            let b = position(id);
            let c = position(old[i + 1]);
            let u = [a[0] - b[0], a[1] - b[1]];
            let v = [c[0] - b[0], c[1] - b[1]];
            let la = u[0].hypot(u[1]);
            let lc = v[0].hypot(v[1]);
            if la < 1. || lc < 1. || (u[0] * v[1] - u[1] * v[0]).abs() < 1e-5 {
                ids.push(id);
                continue;
            }
            // Short segments and near reversals cannot support a useful radius.
            if (u[0] * v[0] + u[1] * v[1]) / (la * lc) > 0.8 {
                ids.push(id);
                continue;
            }
            let trim = 24f64.min(la * 0.4).min(lc * 0.4);
            if trim < 0.5 {
                ids.push(id);
                continue;
            }
            let start = [b[0] + u[0] * trim / la, b[1] + u[1] * trim / la];
            let end = [b[0] + v[0] * trim / lc, b[1] + v[1] * trim / lc];
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let den = dx * dx + dy * dy;
            if den < 1e-8 {
                ids.push(id);
                continue;
            }
            let along = ((b[0] - start[0]) * dx + (b[1] - start[1]) * dy) / den;
            let normal = ((b[1] - start[1]) * dx - (b[0] - start[0]) * dy) / den;
            let first = next;
            next += 1;
            let last = next;
            next += 1;
            nodes.push(json!({"id":first,"position":start,"station":false}));
            nodes.push(json!({"id":last,"position":end,"station":false}));
            overrides.push(json!({"id":next,"pathId":path["id"],"startNodeId":first,"endNodeId":last,"geometry":{"kind":"quadratic","along":along,"normal":normal}}));
            next += 1;
            ids.extend([first, last]);
        }
        path["nodeIds"] = json!(ids);
    }
    let used: BTreeSet<_> = project["paths"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| {
            p["nodeIds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
        })
        .collect();
    project["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["station"] == true || used.contains(&n["id"].as_u64().unwrap()));
    project["nodes"].as_array_mut().unwrap().extend(nodes);
    let count = overrides.len();
    project["pathOverrides"]
        .as_array_mut()
        .unwrap()
        .extend(overrides);
    project["nextEntityId"] = json!(next);
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corner_is_a_tangent_native_curve_and_stations_do_not_move() {
        let mut p = crate::model::project::empty();
        p["nodes"] = json!([{"id":1,"position":[0.,0.],"station":true},{"id":2,"position":[100.,0.],"station":false},{"id":3,"position":[100.,100.],"station":true}]);
        p["paths"] = json!([{"id":4,"nodeIds":[1,2,3]}]);
        p["nextEntityId"] = json!(5);
        assert_eq!(round_corners(&mut p), 1);
        assert_eq!(p["nodes"][0]["position"], json!([0., 0.]));
        assert_eq!(p["nodes"][1]["position"], json!([100., 100.]));
        let span = &p["pathOverrides"][0];
        assert_eq!(span["geometry"]["kind"], "quadratic");
        let find = |id: &Value| {
            let n = p["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == *id)
                .unwrap();
            (
                n["position"][0].as_f64().unwrap(),
                n["position"][1].as_f64().unwrap(),
            )
        };
        let a = find(&span["startNodeId"]);
        let b = find(&span["endNodeId"]);
        let points = crate::geometry::native_geometry::resolve(span, &[a, b]).unwrap();
        assert!(points.len() > 3);
        assert_eq!(points.first(), Some(&a));
        assert_eq!(points.last(), Some(&b));
        assert!(points.iter().all(|p| p.0 <= 100. && p.1 >= 0.));
        let encoded = crate::storage::railx::encode(&p).unwrap();
        assert_eq!(crate::storage::railx::decode(&encoded).unwrap(), p);
    }
}
