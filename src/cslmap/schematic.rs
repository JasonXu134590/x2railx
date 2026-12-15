// SPDX-License-Identifier: GPL-3.0-only
//! Geographic metro styling: fixed station positions, local track corridors,
//! octilinear routing and explicit non-transfer crossings.
use super::rounding::round_corners;
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
};
type Cell = (i32, i32);
const DIR: [Cell; 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
const PITCH: f64 = 12.;
#[derive(Clone)]
struct Span {
    path: usize,
    from: u64,
    to: u64,
    a: usize,
    b: usize,
    guide: Vec<[f64; 2]>,
}
fn root(parent: &[usize], mut i: usize) -> usize {
    while parent[i] != i {
        i = parent[i];
    }
    i
}
fn cheb(a: Cell, b: Cell) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}
fn turn(a: usize, b: usize) -> usize {
    let d = a.abs_diff(b);
    d.min(8 - d)
}
fn bounds(ps: &[Cell]) -> (i32, i32, i32, i32) {
    (
        ps.iter().map(|p| p.0).min().unwrap_or(0),
        ps.iter().map(|p| p.1).min().unwrap_or(0),
        ps.iter().map(|p| p.0).max().unwrap_or(0),
        ps.iter().map(|p| p.1).max().unwrap_or(0),
    )
}

pub(super) fn layout(project: &mut Value) -> anyhow::Result<String> {
    let stations: Vec<_> = project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["station"] == true)
        .cloned()
        .collect();
    let by_id: BTreeMap<_, _> = stations
        .iter()
        .enumerate()
        .map(|(i, n)| (n["id"].as_u64().unwrap(), i))
        .collect();
    let mut parent: Vec<_> = (0..stations.len()).collect();
    for cluster in project["interchanges"].as_array().unwrap() {
        if cluster["connectionType"] != 4 {
            continue;
        }
        let ids: Vec<_> = cluster["nodeIds"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|id| by_id.get(&id.as_u64()?))
            .copied()
            .collect();
        for pair in ids.windows(2) {
            let a = root(&parent, pair[0]);
            let b = root(&parent, pair[1]);
            parent[b] = a;
        }
    }
    let mut roots = BTreeMap::new();
    let mut hub = vec![];
    let mut members: Vec<Vec<usize>> = vec![];
    for i in 0..stations.len() {
        let r = root(&parent, i);
        let next = roots.len();
        let h = *roots.entry(r).or_insert(next);
        if h == members.len() {
            members.push(vec![]);
        }
        members[h].push(i);
        hub.push(h);
    }
    let n = members.len();
    ensure!(
        n <= 2000,
        "示意布局最多支持 2000 个车站／换乘站，请减少所选线路"
    );
    let mut geo = vec![[0.; 2]; n];
    for (h, ids) in members.iter().enumerate() {
        for &i in ids {
            for k in 0..2 {
                geo[h][k] += stations[i]["position"][k].as_f64().unwrap() / ids.len() as f64;
            }
        }
    }
    let source_nodes: BTreeMap<_, _> = project["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["id"].as_u64().unwrap(),
                [
                    n["position"][0].as_f64().unwrap(),
                    n["position"][1].as_f64().unwrap(),
                ],
            )
        })
        .collect();
    let mut spans = vec![];
    for (path, line) in project["paths"].as_array().unwrap().iter().enumerate() {
        let mut from = None;
        let mut guide = vec![];
        for id in line["nodeIds"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_u64)
        {
            guide.push(source_nodes[&id]);
            if by_id.contains_key(&id) {
                if let Some(start) = from {
                    spans.push(Span {
                        path,
                        from: start,
                        to: id,
                        a: hub[by_id[&start]],
                        b: hub[by_id[&id]],
                        guide: guide.clone(),
                    });
                }
                from = Some(id);
                guide = vec![source_nodes[&id]];
            }
        }
    }
    let cells = place(&geo)?;
    let (routing_cells, pieces, owners) = guide_pieces(&cells, &spans);
    let mut result = None;
    for reverse in [false, true] {
        if let Some(routes) = route_all(&routing_cells, &pieces, reverse) {
            let mut joined = vec![Vec::new(); spans.len()];
            for (route, &owner) in routes.into_iter().zip(&owners) {
                let start = usize::from(!joined[owner].is_empty());
                joined[owner].extend(route.into_iter().skip(start));
            }
            result = Some(joined);
            break;
        }
    }
    let routes = result.context("未能在原轨道附近找到局部规整路径；未移动整条线路或改画环线")?;
    let mut next = project["nextEntityId"].as_u64().unwrap();
    let mut nodes = stations;
    let mut path_ids = vec![vec![]; project["paths"].as_array().unwrap().len()];
    for (span, route) in spans.iter().zip(&routes) {
        let ids = &mut path_ids[span.path];
        if ids.is_empty() {
            ids.push(span.from);
        }
        let simplified: Vec<_> = compress(route)
            .iter()
            .map(|p| [p.0 as f64 * PITCH, p.1 as f64 * PITCH])
            .collect();
        let mut simplified = simplified;
        if let Some(p) = simplified.first_mut() {
            *p = source_nodes[&span.from];
        }
        if let Some(p) = simplified.last_mut() {
            *p = source_nodes[&span.to];
        }
        let simplified = align_endpoints(&simplified);
        for p in simplified
            .iter()
            .skip(1)
            .take(simplified.len().saturating_sub(2))
        {
            nodes.push(json!({"id":next,"position":p,"station":false}));
            ids.push(next);
            next += 1;
        }
        ids.push(span.to);
    }
    for (i, path) in project["paths"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        path["nodeIds"] = json!(path_ids[i]);
        path["geometry"] = json!({"kind":"polyline"});
    }
    project["settings"]["lineWidth"] = json!(7);
    project["settings"]["stationRadius"] = json!(6);
    project["settings"]["stationStrokeWidth"] = json!(2);
    project["settings"]["stationNameSize"] = json!(16);
    project["settings"]["stationNameLineHeight"] = json!(20);
    project["settings"]["stationSecondaryNameSize"] = json!(12);
    project["settings"]["stationSecondaryLineHeight"] = json!(16);
    let crossings = crossing_gaps(project, &mut nodes, &mut next)?;
    let label_boxes = labels(&mut nodes, &members, &cells, &routes)?;
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for node in &nodes {
        for k in 0..2 {
            let v = node["position"][k].as_f64().unwrap();
            min[k] = min[k].min(v - 10.);
            max[k] = max[k].max(v + 10.);
        }
    }
    for b in &label_boxes {
        min[0] = min[0].min(b[0]);
        min[1] = min[1].min(b[1]);
        max[0] = max[0].max(b[2]);
        max[1] = max[1].max(b[3]);
    }
    for node in &mut nodes {
        for k in 0..2 {
            node["position"][k] = json!(node["position"][k].as_f64().unwrap() - min[k] + 60.);
        }
    }
    let controls = nodes.len() - by_id.len();
    project["nodes"] = json!(nodes);
    project["nextEntityId"] = json!(next);
    let rounded = round_corners(project);
    project["canvas"] =
        json!({"width":(max[0]-min[0]+120.).ceil(),"height":(max[1]-min[1]+120.).ceil()});
    Ok(format!("已按真实位置生成地理约束示意图：车站坐标保持不动，沿原轨道走廊局部规整横／竖／45° 折角；{} 个路径控制点，{} 处交叉用断口区分，{} 处折角使用原生圆角曲线，站名独立避让。",controls,crossings,rounded))
}

fn place(geo: &[[f64; 2]]) -> anyhow::Result<Vec<Cell>> {
    let mut cells = Vec::new();
    for p in geo {
        let center = ((p[0] / PITCH).round() as i32, (p[1] / PITCH).round() as i32);
        let mut options = vec![];
        for dx in -2..=2 {
            for dy in -2..=2 {
                let q = (center.0 + dx, center.1 + dy);
                let d = (q.0 as f64 * PITCH - p[0]).hypot(q.1 as f64 * PITCH - p[1]);
                options.push((d, q));
            }
        }
        options.sort_by(|a, b| a.0.total_cmp(&b.0));
        let q = options
            .into_iter()
            .find(|(_, q)| !cells.contains(q))
            .context("邻近站点过密，无法在局部范围内布线")?
            .1;
        cells.push(q);
    }
    Ok(cells)
}
fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0., 1.);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}
#[derive(PartialEq)]
struct Entry(i32, usize);
impl Eq for Entry {}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.cmp(&self.0).then_with(|| other.1.cmp(&self.1))
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
fn route_all(cells: &[Cell], spans: &[Span], reverse: bool) -> Option<Vec<Vec<Cell>>> {
    let extent: Vec<_> = cells
        .iter()
        .copied()
        .chain(spans.iter().flat_map(|s| {
            s.guide
                .iter()
                .map(|p| ((p[0] / PITCH).round() as i32, (p[1] / PITCH).round() as i32))
        }))
        .collect();
    let b = bounds(&extent);
    let margin = 14;
    let origin = (b.0 - margin, b.1 - margin);
    let width = (b.2 - b.0 + 2 * margin + 1) as usize;
    let height = (b.3 - b.1 + 2 * margin + 1) as usize;
    if width * height > 500_000 {
        return None;
    }
    let index = |p: Cell| -> Option<usize> {
        let x = p.0 - origin.0;
        let y = p.1 - origin.1;
        (x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height)
            .then_some(y.max(0) as usize * width + x.max(0) as usize)
    };
    let mut occupied = BTreeMap::<Cell, BTreeSet<usize>>::new();
    let mut diagonals = BTreeSet::new();
    let mut routes = vec![vec![]; spans.len()];
    let mut order: Vec<_> = (0..spans.len()).collect();
    // Short, constrained intervals first reduces detours and reserves local ports.
    order.sort_by_key(|&i| (cheb(cells[spans[i].a], cells[spans[i].b]), spans[i].path, i));
    if reverse {
        order.reverse();
    }
    for i in order {
        let span = &spans[i];
        let a = cells[span.a];
        let z = cells[span.b];
        if a == z {
            routes[i] = vec![a, z];
            continue;
        }
        let mut corridor = vec![f64::INFINITY; width * height];
        let mut guide: Vec<_> = span
            .guide
            .iter()
            .map(|p| [p[0] / PITCH, p[1] / PITCH])
            .collect();
        guide.insert(0, [a.0 as f64, a.1 as f64]);
        guide.push([z.0 as f64, z.1 as f64]);
        for w in guide.windows(2) {
            for x in
                (w[0][0].min(w[1][0]).floor() as i32 - 4)..=(w[0][0].max(w[1][0]).ceil() as i32 + 4)
            {
                for y in (w[0][1].min(w[1][1]).floor() as i32 - 4)
                    ..=(w[0][1].max(w[1][1]).ceil() as i32 + 4)
                {
                    if let Some(i) = index((x, y)) {
                        corridor[i] =
                            corridor[i].min(segment_distance([x as f64, y as f64], w[0], w[1]));
                    }
                }
            }
        }
        let count = width * height * 8;
        let mut costs = vec![i32::MAX; count];
        let mut prev = vec![usize::MAX; count];
        let mut heap = BinaryHeap::new();
        let heuristic = |p: Cell| {
            let x = (p.0 - z.0).abs();
            let y = (p.1 - z.1).abs();
            10 * x.max(y) + 4 * x.min(y)
        };
        for d in 0..8 {
            let state = index(a)? * 8 + d;
            costs[state] = 0;
            heap.push(Entry(heuristic(a), state));
        }
        let mut finish = None;
        while let Some(Entry(score, state)) = heap.pop() {
            let pixel = state / 8;
            let dir = state % 8;
            let p = (
                origin.0 + (pixel % width) as i32,
                origin.1 + (pixel / width) as i32,
            );
            if score != costs[state] + heuristic(p) {
                continue;
            }
            if p == z {
                finish = Some(state);
                break;
            }
            for (d, &delta) in DIR.iter().enumerate() {
                let bending = turn(dir, d);
                if p != a && bending > 2 {
                    continue;
                }
                let q = (p.0 + delta.0, p.1 + delta.1);
                let Some(qi) = index(q) else { continue };
                if q == a {
                    continue;
                }
                if corridor[qi] > 3.5 {
                    continue;
                }
                if p != a && occupied.contains_key(&p) && bending != 0 {
                    continue;
                }
                let crossing = q != z && occupied.contains_key(&q);
                if crossing
                    && occupied[&q]
                        .iter()
                        .any(|&old| old == d || old == (d + 4) % 8)
                {
                    continue;
                }
                if cells
                    .iter()
                    .enumerate()
                    .any(|(h, &s)| h != span.a && h != span.b && cheb(q, s) == 0)
                {
                    continue;
                }
                let diagonal = delta.0 != 0 && delta.1 != 0;
                let square = (p.0.min(q.0), p.1.min(q.1), delta.0 == delta.1);
                let diagonal_crossing =
                    diagonal && diagonals.contains(&(square.0, square.1, !square.2));
                let nearby = cheb(q, a) > 2
                    && cheb(q, z) > 2
                    && DIR
                        .iter()
                        .any(|&(x, y)| occupied.contains_key(&(q.0 + x, q.1 + y)));
                let cost = costs[state]
                    + if diagonal { 14 } else { 10 }
                    + if p == a { 0 } else { bending as i32 * 36 }
                    + (corridor[qi] * corridor[qi] * 3.).round() as i32
                    + if crossing || diagonal_crossing {
                        240
                    } else if nearby {
                        8
                    } else {
                        0
                    };
                let next = qi * 8 + d;
                if cost < costs[next] {
                    costs[next] = cost;
                    prev[next] = state;
                    heap.push(Entry(cost + heuristic(q), next));
                }
            }
        }
        let mut state = finish?;
        let mut route = vec![];
        loop {
            let pixel = state / 8;
            let p = (
                origin.0 + (pixel % width) as i32,
                origin.1 + (pixel / width) as i32,
            );
            route.push(p);
            if p == a {
                break;
            }
            state = prev[state];
            if state == usize::MAX {
                return None;
            }
        }
        route.reverse();
        if route.iter().copied().collect::<BTreeSet<_>>().len() != route.len() {
            return None;
        }

        for w in route.windows(2) {
            let dx = w[1].0 - w[0].0;
            let dy = w[1].1 - w[0].1;
            let d = DIR.iter().position(|&p| p == (dx, dy)).unwrap();
            occupied.entry(w[0]).or_default().insert(d);
            occupied.entry(w[1]).or_default().insert((d + 4) % 8);
            if dx != 0 && dy != 0 {
                diagonals.insert((w[0].0.min(w[1].0), w[0].1.min(w[1].1), dx == dy));
            }
        }
        routes[i] = route;
    }
    Some(routes)
}
fn compress(route: &[Cell]) -> Vec<Cell> {
    let mut result = vec![];
    for (i, &p) in route.iter().enumerate() {
        if i == 0
            || i + 1 == route.len()
            || (p.0 - route[i - 1].0, p.1 - route[i - 1].1)
                != (route[i + 1].0 - p.0, route[i + 1].1 - p.1)
        {
            result.push(p);
        }
    }
    result
}
fn intersects(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}
fn labels(
    nodes: &mut [Value],
    members: &[Vec<usize>],
    cells: &[Cell],
    routes: &[Vec<Cell>],
) -> anyhow::Result<Vec<[f64; 4]>> {
    let mut placed = vec![];
    let mut order: Vec<_> = (0..members.len()).collect();
    order.sort_by_key(|&h| {
        std::cmp::Reverse(
            nodes[members[h][0]]["name"]
                .as_str()
                .unwrap_or("")
                .chars()
                .count(),
        )
    });
    let samples: BTreeSet<_> = routes.iter().flatten().copied().collect();
    for h in order {
        let first = members[h][0];
        let text = nodes[first]["name"].as_str().unwrap_or("");
        let width = crate::text_metrics::approx_text_width(text, 16.) + 6.;
        let height = 22.;
        let x = nodes[first]["position"][0].as_f64().unwrap();
        let y = nodes[first]["position"][1].as_f64().unwrap();
        let mut chosen = None;
        'candidate: for gap in [16., 26., 38., 54., 76., 104.] {
            for (ax, ay) in [
                (1., 0.),
                (-1., 0.),
                (0., -1.),
                (0., 1.),
                (1., -1.),
                (-1., -1.),
                (1., 1.),
                (-1., 1.),
            ] {
                let offset = [ax * gap, ay * gap];
                let left = x + offset[0]
                    - if ax < 0. {
                        width
                    } else if ax == 0. {
                        width / 2.
                    } else {
                        0.
                    };
                let top = y + offset[1]
                    - if ay < 0. {
                        height
                    } else if ay == 0. {
                        height / 2.
                    } else {
                        0.
                    };
                let rect = [left - 3., top - 3., left + width + 3., top + height + 3.];
                if placed.iter().any(|&b| intersects(rect, b)) {
                    continue;
                }
                if cells.iter().any(|p| {
                    intersects(
                        rect,
                        [
                            p.0 as f64 * PITCH - 9.,
                            p.1 as f64 * PITCH - 9.,
                            p.0 as f64 * PITCH + 9.,
                            p.1 as f64 * PITCH + 9.,
                        ],
                    )
                }) {
                    continue;
                }
                // Sample at half-grid intervals too, so diagonal line segments do
                // not slip through a label box between integer grid points.
                if samples.iter().any(|p| {
                    intersects(
                        rect,
                        [
                            p.0 as f64 * PITCH - 6.,
                            p.1 as f64 * PITCH - 6.,
                            p.0 as f64 * PITCH + 6.,
                            p.1 as f64 * PITCH + 6.,
                        ],
                    )
                }) {
                    continue;
                }
                if routes.iter().any(|r| {
                    r.windows(2).any(|w| {
                        let x = (w[0].0 + w[1].0) as f64 * PITCH / 2.;
                        let y = (w[0].1 + w[1].1) as f64 * PITCH / 2.;
                        intersects(rect, [x - 6., y - 6., x + 6., y + 6.])
                    })
                }) {
                    continue;
                }
                chosen = Some((rect, offset, [ax, ay]));
                break 'candidate;
            }
        }
        let (rect, offset, anchor) = chosen.context("示意图站名空间不足，未输出互相遮挡的站名")?;
        for &i in &members[h] {
            nodes[i]["labelOffset"] = json!(offset);
            nodes[i]["anchor"] = json!(anchor);
            nodes[i]["noLeader"] = json!(true);
        }
        placed.push(rect);
    }
    Ok(placed)
}

// Keep station endpoints exactly where they were. Only their short transitions
// into the auxiliary grid need an extra diagonal/axis elbow.
fn align_endpoints(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = vec![];
    for (i, w) in points.windows(2).enumerate() {
        let a = w[0];
        let b = w[1];
        if out.last() != Some(&a) {
            out.push(a);
        }
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        if dx.abs() > 1e-6 && dy.abs() > 1e-6 && (dx.abs() - dy.abs()).abs() > 1e-6 {
            let d = dx.abs().min(dy.abs());
            let choices = if dx.abs() >= dy.abs() {
                [
                    [b[0] - dx.signum() * d, a[1]],
                    [a[0] + dx.signum() * d, b[1]],
                ]
            } else {
                [
                    [a[0], b[1] - dy.signum() * d],
                    [b[0], a[1] + dy.signum() * d],
                ]
            };
            let angle = |a: [f64; 2], b: [f64; 2]| (b[1] - a[1]).atan2(b[0] - a[0]);
            let change = |a: f64, b: f64| {
                let d = (a - b).abs();
                d.min(std::f64::consts::TAU - d)
            };
            let cost = |c: [f64; 2]| {
                let mut score = 0.;
                if out.len() > 1 {
                    score += change(angle(out[out.len() - 2], a), angle(a, c));
                }
                if i + 2 < points.len() {
                    score += change(angle(c, b), angle(b, points[i + 2]));
                }
                score
            };
            out.push(if cost(choices[0]) <= cost(choices[1]) {
                choices[0]
            } else {
                choices[1]
            });
        }
    }
    if let Some(p) = points.last() {
        out.push(*p);
    }
    let mut clean: Vec<[f64; 2]> = vec![];
    for p in out {
        if clean
            .last()
            .is_some_and(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6)
        {
            continue;
        }
        while clean.len() >= 2 {
            let a = clean[clean.len() - 2];
            let b = clean[clean.len() - 1];
            let cross = (b[0] - a[0]) * (p[1] - b[1]) - (b[1] - a[1]) * (p[0] - b[0]);
            let dot = (b[0] - a[0]) * (p[0] - b[0]) + (b[1] - a[1]) * (p[1] - b[1]);
            if cross.abs() < 1e-6 && dot >= 0. {
                clean.pop();
            } else {
                break;
            }
        }
        clean.push(p);
    }
    clean
}

// Geographic crossings are not transfers. Preserve the connectivity of the
// underlying path while hiding a short interval under the overpassing line.
fn crossing_gaps(
    project: &mut Value,
    nodes: &mut Vec<Value>,
    next: &mut u64,
) -> anyhow::Result<usize> {
    let positions: BTreeMap<_, _> = nodes
        .iter()
        .map(|n| {
            (
                n["id"].as_u64().unwrap(),
                [
                    n["position"][0].as_f64().unwrap(),
                    n["position"][1].as_f64().unwrap(),
                ],
            )
        })
        .collect();
    let path_stations: Vec<BTreeSet<u64>> = project["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            line["nodeIds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
                .filter(|id| nodes.iter().any(|n| n["id"] == *id && n["station"] == true))
                .collect()
        })
        .collect();
    let mut transfer_groups: Vec<Vec<u64>> = project["interchanges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["connectionType"] == 4)
        .map(|c| {
            c["nodeIds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
                .collect()
        })
        .collect();
    transfer_groups.extend(
        nodes
            .iter()
            .filter(|n| n["station"] == true)
            .map(|n| vec![n["id"].as_u64().unwrap()]),
    );
    let mut segments = vec![];
    for (p, line) in project["paths"].as_array().unwrap().iter().enumerate() {
        let ids = line["nodeIds"].as_array().unwrap();
        for (i, w) in ids.windows(2).enumerate() {
            segments.push((
                p,
                i,
                positions[&w[0].as_u64().unwrap()],
                positions[&w[1].as_u64().unwrap()],
            ));
        }
    }
    let mut gaps = BTreeMap::<(usize, usize), Vec<(f64, f64)>>::new();
    let mut crossings = BTreeSet::new();
    for (index, &(p, i, a, b)) in segments.iter().enumerate() {
        for &(q, _, c, d) in &segments[index + 1..] {
            if p == q {
                continue;
            }
            let u = [b[0] - a[0], b[1] - a[1]];
            let v = [d[0] - c[0], d[1] - c[1]];
            let den = u[0] * v[1] - u[1] * v[0];
            if den.abs() < 1e-8 {
                continue;
            }
            let ac = [c[0] - a[0], c[1] - a[1]];
            let t = (ac[0] * v[1] - ac[1] * v[0]) / den;
            let s = (ac[0] * u[1] - ac[1] * u[0]) / den;
            if !(-1e-8..=1. + 1e-8).contains(&t) || !(-1e-8..=1. + 1e-8).contains(&s) {
                continue;
            }
            let cross = [a[0] + t * u[0], a[1] + t * u[1]];
            let transfer = transfer_groups.iter().any(|g| {
                if !g.iter().any(|id| path_stations[p].contains(id))
                    || !g.iter().any(|id| path_stations[q].contains(id))
                {
                    return false;
                }
                let pts: Vec<_> = g.iter().map(|id| positions[id]).collect();
                let minx = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - 12.;
                let maxx = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + 12.;
                let miny = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - 12.;
                let maxy = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + 12.;
                cross[0] >= minx && cross[0] <= maxx && cross[1] >= miny && cross[1] <= maxy
            });
            if transfer {
                continue;
            }
            let radius = 10. / (den.abs() / (u[0].hypot(u[1]) * v[0].hypot(v[1]))).max(0.3);
            let dt = radius / u[0].hypot(u[1]).max(1e-9);
            gaps.entry((p, i))
                .or_default()
                .push(((t - dt).max(0.), (t + dt).min(1.)));
            crossings.insert((
                (cross[0] * 100.).round() as i64,
                (cross[1] * 100.).round() as i64,
            ));
        }
    }
    for (p, line) in project["paths"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let old: Vec<_> = line["nodeIds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_u64().unwrap())
            .collect();
        let mut ids = vec![old[0]];
        for (i, w) in old.windows(2).enumerate() {
            let Some(mut intervals) = gaps.remove(&(p, i)) else {
                ids.push(w[1]);
                continue;
            };
            intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut merged: Vec<(f64, f64)> = vec![];
            for (a, b) in intervals {
                if let Some(last) = merged.last_mut() {
                    if a <= last.1 {
                        last.1 = last.1.max(b);
                        continue;
                    }
                }
                merged.push((a, b));
            }
            let a = positions[&w[0]];
            let b = positions[&w[1]];
            for (lo, hi) in merged {
                let mut pair = vec![];
                for t in [lo, hi] {
                    let id = if t < 1e-8 {
                        w[0]
                    } else if t > 1. - 1e-8 {
                        w[1]
                    } else {
                        let id = *next;
                        *next += 1;
                        nodes.push(json!({"id":id,"position":[a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1])],"station":false}));
                        id
                    };
                    if ids.last() != Some(&id) {
                        ids.push(id);
                    }
                    pair.push(id);
                }
                let id = *next;
                *next += 1;
                // Defer mutation of the other root collection until after paths.
                let path_id = line["id"].clone();
                line.as_object_mut().unwrap().entry("_crossingGaps").or_insert_with(||json!([])).as_array_mut().unwrap().push(json!({"id":id,"pathId":path_id,"startNodeId":pair[0],"endNodeId":pair[1],"opacity":0,"cap":"butt"}));
            }
            if ids.last() != Some(&w[1]) {
                ids.push(w[1]);
            }
        }
        line["nodeIds"] = json!(ids);
    }
    let mut overrides = vec![];
    for line in project["paths"].as_array_mut().unwrap() {
        if let Some(v) = line.as_object_mut().unwrap().remove("_crossingGaps") {
            overrides.extend(v.as_array().unwrap().iter().cloned());
        }
    }
    project["pathOverrides"]
        .as_array_mut()
        .unwrap()
        .extend(overrides);
    Ok(crossings.len())
}

// Mandatory geographic bend anchors prevent a short cut across a U-shaped
// interval when its two ends happen to be close together.
fn guide_pieces(cells: &[Cell], spans: &[Span]) -> (Vec<Cell>, Vec<Span>, Vec<usize>) {
    let mut cells = cells.to_vec();
    let mut out = vec![];
    let mut owners = vec![];
    for (owner, span) in spans.iter().enumerate() {
        let g = &span.guide;
        let mut keep = BTreeSet::from([0, g.len() - 1]);
        let mut work = vec![(0, g.len() - 1)];
        while let Some((a, b)) = work.pop() {
            let far = (a + 1..b)
                .map(|i| (i, segment_distance(g[i], g[a], g[b])))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, d)) = far {
                if d > 2.5 * PITCH {
                    keep.insert(i);
                    work.push((a, i));
                    work.push((i, b));
                }
            }
        }
        let mut a = span.a;
        let mut first = 0;
        for index in keep.into_iter().skip(1) {
            let b = if index + 1 == g.len() {
                span.b
            } else {
                let p = (
                    (g[index][0] / PITCH).round() as i32,
                    (g[index][1] / PITCH).round() as i32,
                );
                if cells.contains(&p) {
                    continue;
                }
                cells.push(p);
                cells.len() - 1
            };
            out.push(Span {
                path: span.path,
                from: span.from,
                to: span.to,
                a,
                b,
                guide: g[first..=index].to_vec(),
            });
            owners.push(owner);
            a = b;
            first = index;
        }
    }
    (cells, out, owners)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let mut p = crate::model::project::empty();
        p["nodes"] = json!([{"id":1,"position":[100.,100.],"station":true,"name":"A"},{"id":2,"position":[320.,400.],"station":true,"name":"B"},{"id":3,"position":[180.,900.],"station":true,"name":"C"},{"id":4,"position":[100.,320.],"station":false}]);
        p["paths"] = json!([{"id":10,"kind":"rail","nodeIds":[1,4,2,3]}]);
        p["nextEntityId"] = json!(11);
        p
    }
    #[test]
    fn station_coordinates_are_preserved_up_to_one_canvas_translation() {
        let mut p = fixture();
        let original = p.clone();
        layout(&mut p).unwrap();
        let offset = [
            p["nodes"][0]["position"][0].as_f64().unwrap() - 100.,
            p["nodes"][0]["position"][1].as_f64().unwrap() - 100.,
        ];
        for i in 0..3 {
            for k in 0..2 {
                let delta = p["nodes"][i]["position"][k].as_f64().unwrap()
                    - original["nodes"][i]["position"][k].as_f64().unwrap();
                assert!((delta - offset[k]).abs() < 1e-8);
            }
        }
    }
    #[test]
    fn u_shaped_track_retains_mandatory_bend_anchors() {
        let cells = vec![(0, 0), (2, 0)];
        let spans = vec![Span {
            path: 0,
            from: 1,
            to: 2,
            a: 0,
            b: 1,
            guide: vec![[0., 0.], [0., 200.], [200., 200.], [24., 0.]],
        }];
        let (c, p, owners) = guide_pieces(&cells, &spans);
        assert!(p.len() >= 3);
        assert_eq!(p.len(), owners.len());
        assert!(c.iter().any(|p| p.1 > 15));
    }
    #[test]
    fn crossings_get_native_gaps_without_removing_connectivity() {
        let mut p = crate::model::project::empty();
        let mut nodes = vec![
            json!({"id":1,"position":[0.,100.],"station":true}),
            json!({"id":2,"position":[200.,100.],"station":true}),
            json!({"id":3,"position":[100.,0.],"station":true}),
            json!({"id":4,"position":[100.,200.],"station":true}),
        ];
        p["paths"] = json!([{"id":5,"nodeIds":[1,2]},{"id":6,"nodeIds":[3,4]}]);
        let mut next = 7;
        assert_eq!(crossing_gaps(&mut p, &mut nodes, &mut next).unwrap(), 1);
        assert_eq!(p["pathOverrides"][0]["opacity"], 0);
        assert_eq!(p["pathOverrides"][0]["pathId"], 5);
        assert_eq!(p["paths"][0]["nodeIds"][0], 1);
        assert_eq!(
            *p["paths"][0]["nodeIds"].as_array().unwrap().last().unwrap(),
            json!(2)
        );
        assert!(p["interchanges"].as_array().unwrap().is_empty());
    }
}

/// Unchecked "simplify" means every physical track sample remains a path node.
/// Labels and interchange appearance are still prepared for the native editor.
pub(super) fn preserve(project: &mut Value) -> anyhow::Result<String> {
    let mut nodes = project["nodes"].as_array().unwrap().clone();
    let lookup: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n["station"] == true)
        .map(|(i, n)| (n["id"].as_u64().unwrap(), i))
        .collect();
    let mut parent: Vec<_> = (0..nodes.len()).collect();
    for cluster in project["interchanges"].as_array().unwrap() {
        if cluster["connectionType"] != 4 {
            continue;
        }
        let ids: Vec<_> = cluster["nodeIds"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|id| lookup.get(&id.as_u64()?))
            .copied()
            .collect();
        for w in ids.windows(2) {
            let a = root(&parent, w[0]);
            let b = root(&parent, w[1]);
            parent[b] = a;
        }
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for &i in lookup.values() {
        groups.entry(root(&parent, i)).or_default().push(i);
    }
    let members: Vec<_> = groups.into_values().collect();
    let cells: Vec<_> = members
        .iter()
        .map(|ids| {
            let n = &nodes[ids[0]];
            (
                (n["position"][0].as_f64().unwrap() / PITCH).round() as i32,
                (n["position"][1].as_f64().unwrap() / PITCH).round() as i32,
            )
        })
        .collect();
    let positions: BTreeMap<_, _> = nodes
        .iter()
        .map(|n| {
            (
                n["id"].as_u64().unwrap(),
                [
                    n["position"][0].as_f64().unwrap(),
                    n["position"][1].as_f64().unwrap(),
                ],
            )
        })
        .collect();
    let mut routes = vec![];
    for line in project["paths"].as_array().unwrap() {
        let mut route = vec![];
        for w in line["nodeIds"].as_array().unwrap().windows(2) {
            let a = positions[&w[0].as_u64().unwrap()];
            let b = positions[&w[1].as_u64().unwrap()];
            let count = ((a[0] - b[0]).hypot(a[1] - b[1]) / PITCH).ceil().max(1.) as usize;
            for i in 0..=count {
                let t = i as f64 / count as f64;
                route.push((
                    ((a[0] + (b[0] - a[0]) * t) / PITCH).round() as i32,
                    ((a[1] + (b[1] - a[1]) * t) / PITCH).round() as i32,
                ));
            }
        }
        routes.push(route);
    }
    for (key, value) in [
        ("lineWidth", 7),
        ("stationRadius", 6),
        ("stationStrokeWidth", 2),
        ("stationNameSize", 16),
        ("stationNameLineHeight", 20),
        ("stationSecondaryNameSize", 12),
        ("stationSecondaryLineHeight", 16),
    ] {
        project["settings"][key] = json!(value);
    }
    let mut next = project["nextEntityId"].as_u64().unwrap();
    let crossings = crossing_gaps(project, &mut nodes, &mut next)?;
    let boxes = labels(&mut nodes, &members, &cells, &routes)?;
    let mut min = [0f64; 2];
    let mut max = [
        project["canvas"]["width"].as_f64().unwrap(),
        project["canvas"]["height"].as_f64().unwrap(),
    ];
    for b in boxes {
        min[0] = min[0].min(b[0] - 30.);
        min[1] = min[1].min(b[1] - 30.);
        max[0] = max[0].max(b[2] + 30.);
        max[1] = max[1].max(b[3] + 30.);
    }
    for node in &mut nodes {
        for k in 0..2 {
            node["position"][k] = json!(node["position"][k].as_f64().unwrap() - min[k]);
        }
    }
    project["nodes"] = json!(nodes);
    project["nextEntityId"] = json!(next);
    project["canvas"] = json!({"width":max[0]-min[0],"height":max[1]-min[1]});
    Ok(format!(
        "未简化路径：保留全部实际轨道采样点与站位，仅安排站名及 {} 处交叉断口。",
        crossings
    ))
}
