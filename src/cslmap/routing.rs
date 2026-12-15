// SPDX-License-Identifier: GPL-3.0-only
//! Reconstruct services on the physical track graph, excluding virtual Line segments.
use super::{attr, child, distance, point};
use anyhow::{ensure, Context};
use roxmltree::Node;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BinaryHeap},
};
type Point = [f64; 2];
struct Edge {
    a: usize,
    b: usize,
}
pub(super) struct Track {
    points: Vec<Point>,
    edges: Vec<Edge>,
    adjacent: Vec<Vec<(usize, f64)>>,
    stops: BTreeMap<String, usize>,
}
#[derive(PartialEq)]
struct Queue(f64, usize);
impl Eq for Queue {}
impl Ord for Queue {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| self.1.cmp(&other.1))
    }
}
impl PartialOrd for Queue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
fn project(p: Point, a: Point, b: Point) -> (f64, Point) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0., 1.);
    (t, [a[0] + t * dx, a[1] + t * dy])
}
impl Track {
    pub(super) fn read(
        root: Node<'_, '_>,
        kind: &str,
        stops: &BTreeMap<String, Point>,
    ) -> anyhow::Result<Self> {
        let mut track = Self {
            points: vec![],
            edges: vec![],
            adjacent: vec![],
            stops: BTreeMap::new(),
        };
        let mut types = BTreeMap::new();
        for t in child(root, "SegmentTypes")
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|n| n.is_element())
        {
            let supports = child(t, "Lanes")
                .into_iter()
                .flat_map(|n| n.children())
                .any(|n| {
                    n.attribute("vType")
                        .unwrap_or("")
                        .split(',')
                        .any(|v| v.trim() == kind)
                });
            if let Some(name) = t.attribute("name") {
                types.insert(name, supports);
            }
        }
        let mut endpoints = BTreeMap::<String, usize>::new();
        for segment in child(root, "Segments")
            .context("CSL 缺少实际轨道 Segments，无法重建线路路径")?
            .children()
            .filter(|n| n.has_tag_name("Seg"))
        {
            let class = segment.attribute("icls").unwrap_or("").to_ascii_lowercase();
            let name = child(segment, "Name").and_then(|n| n.text()).unwrap_or("");
            // These two-point segments describe services, not physical tracks.
            if class.ends_with(" line") || name == "Train Line" || name == "Metro Line" {
                continue;
            }
            if !(class.contains(&kind.to_ascii_lowercase()) && class.contains("track"))
                && !types.get(name).copied().unwrap_or(false)
            {
                continue;
            }
            let ps: Vec<_> = child(segment, "Points")
                .into_iter()
                .flat_map(|n| n.children())
                .filter(|n| n.has_tag_name("P"))
                .map(point)
                .collect::<anyhow::Result<_>>()?;
            ensure!(ps.len() >= 2, "CSL 实际轨道区段缺少采样点");
            let start = attr(segment, "sn")?;
            let end = attr(segment, "en")?;
            let mut previous = None;
            for (i, p) in ps.iter().enumerate() {
                let endpoint = if i == 0 {
                    Some(start)
                } else if i + 1 == ps.len() {
                    Some(end)
                } else {
                    None
                };
                let id = if let Some(key) = endpoint {
                    *endpoints.entry(key.to_owned()).or_insert_with(|| {
                        track.points.push(*p);
                        track.points.len() - 1
                    })
                } else {
                    track.points.push(*p);
                    track.points.len() - 1
                };
                if let Some(a) = previous {
                    track.edges.push(Edge { a, b: id });
                }
                previous = Some(id);
            }
        }
        ensure!(
            !track.edges.is_empty(),
            "地图中没有 {kind} 实际轨道，无法重建路径"
        );
        // Insert all station projections together, retaining the order of multiple
        // stops on the same physical edge. Never connect crossing tracks by position.
        let mut splits = BTreeMap::<usize, Vec<(f64, usize)>>::new();
        for (key, p) in stops {
            let (edge, t, q, d) = track
                .edges
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let (t, q) = project(*p, track.points[e.a], track.points[e.b]);
                    (i, t, q, distance(*p, q))
                })
                .min_by(|a, b| a.3.total_cmp(&b.3))
                .unwrap();
            ensure!(
                d <= 160.,
                "{kind} 站点 {key} 距最近轨道 {d:.0} 米，无法可靠定位"
            );
            let e = &track.edges[edge];
            let id = if t <= 1e-8 {
                e.a
            } else if t >= 1. - 1e-8 {
                e.b
            } else {
                track.points.push(q);
                let id = track.points.len() - 1;
                splits.entry(edge).or_default().push((t, id));
                id
            };
            track.stops.insert(key.clone(), id);
        }
        track.adjacent = vec![vec![]; track.points.len()];
        for (i, e) in track.edges.iter().enumerate() {
            let mut split = splits.remove(&i).unwrap_or_default();
            split.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut a = e.a;
            for b in split.into_iter().map(|(_, id)| id).chain([e.b]) {
                let d = distance(track.points[a], track.points[b]);
                track.adjacent[a].push((b, d));
                track.adjacent[b].push((a, d));
                a = b;
            }
        }
        Ok(track)
    }
    pub(super) fn position(&self, stop: &str) -> Point {
        self.points[self.stops[stop]]
    }
    pub(super) fn route(&self, from: &str, to: &str) -> anyhow::Result<Vec<Point>> {
        let start = self.stops[from];
        let end = self.stops[to];
        let mut costs = vec![f64::INFINITY; self.points.len()];
        let mut prev = vec![usize::MAX; self.points.len()];
        let mut queue = BinaryHeap::new();
        costs[start] = 0.;
        queue.push(Queue(0., start));
        while let Some(Queue(cost, a)) = queue.pop() {
            if cost > costs[a] {
                continue;
            }
            if a == end {
                break;
            }
            for &(b, d) in &self.adjacent[a] {
                let next = cost + d;
                if next < costs[b] {
                    costs[b] = next;
                    prev[b] = a;
                    queue.push(Queue(next, b));
                }
            }
        }
        ensure!(
            costs[end].is_finite(),
            "站点 {from} → {to} 的实际轨道不连通，未用直线替代"
        );
        let mut result = vec![self.points[end]];
        let mut at = end;
        while at != start {
            at = prev[at];
            result.push(self.points[at]);
        }
        result.reverse();
        Ok(result)
    }
}
