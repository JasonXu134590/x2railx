// SPDX-License-Identifier: GPL-3.0-only
//! CSLExportXML transit services reconstructed on physical track geometry.
mod rounding;
mod routing;
mod schematic;
use crate::{rmp::Imported, MAX_INPUT};
use anyhow::{ensure, Context};
use roxmltree::Node;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

#[derive(Clone, Copy, Debug, Default)]
pub enum TransitMode {
    Train,
    Metro,
    #[default]
    Both,
}
impl TransitMode {
    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "train" => Ok(Self::Train),
            "metro" => Ok(Self::Metro),
            "both" => Ok(Self::Both),
            _ => anyhow::bail!("线路类型必须是 train、metro 或 both"),
        }
    }
    fn accepts(self, kind: &str) -> bool {
        matches!(
            (self, kind),
            (Self::Train | Self::Both, "Train") | (Self::Metro | Self::Both, "Metro")
        )
    }
}
fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name(tag))
}
fn attr<'a>(node: Node<'a, '_>, key: &str) -> anyhow::Result<&'a str> {
    node.attribute(key)
        .with_context(|| format!("CSL {} 缺少 {key}", node.tag_name().name()))
}
fn point(node: Node<'_, '_>) -> anyhow::Result<[f64; 2]> {
    let x: f64 = attr(node, "x")?.parse()?;
    let z: f64 = attr(node, "z")?.parse()?;
    ensure!(
        x.is_finite() && z.is_finite() && x.abs().max(z.abs()) <= 1e7,
        "CSL 坐标无效或超出范围"
    );
    Ok([x, -z])
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn import(
    bytes: &[u8],
    filename: &str,
    mode: TransitMode,
    simplify_paths: bool,
) -> anyhow::Result<Imported> {
    ensure!(bytes.len() <= MAX_INPUT, "文件超过 128 MiB 限制");
    let mut unpacked = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(bytes)
            .take(MAX_INPUT as u64 + 1)
            .read_to_end(&mut unpacked)
            .context("无法解压 CSL gzip 文件")?;
        ensure!(unpacked.len() <= MAX_INPUT, "CSL 解压后超过 128 MiB 限制");
        unpacked.as_slice()
    } else {
        bytes
    };
    let text = std::str::from_utf8(bytes).context("CSL 地图必须使用 UTF-8 XML")?;
    let doc =
        roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).context("CSL XML 无效")?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("CSLExportXML"), "不是 CSLExportXML 地图");
    let transports = child(root, "Transports").context("CSL 缺少 Transports")?;
    let mut notes = vec![];
    let mut lines = vec![];
    let mut wanted = BTreeSet::new();
    for line in transports.children().filter(|n| n.has_tag_name("Trans")) {
        if !mode.accepts(line.attribute("type").unwrap_or("")) {
            continue;
        }
        let stops: Vec<String> = child(line, "Stops")
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("Stop"))
            .map(|n| attr(n, "node").map(str::to_owned))
            .collect::<anyhow::Result<_>>()?;
        if stops.iter().collect::<BTreeSet<_>>().len() < 2 {
            notes.push(format!(
                "跳过线路「{}」：有效站点不足两个",
                line.attribute("name").unwrap_or("未命名")
            ));
            continue;
        }
        wanted.extend(stops.iter().cloned());
        lines.push((line, stops));
    }
    ensure!(!lines.is_empty(), "地图中没有所选类型的有效火车／地铁线路");
    let mut positions = BTreeMap::new();
    for n in child(root, "Nodes")
        .context("CSL 缺少 Nodes")?
        .children()
        .filter(|n| n.has_tag_name("Node"))
    {
        let id = attr(n, "id")?;
        if wanted.contains(id) {
            let p = point(child(n, "Pos").context("CSL 站点缺少 Pos")?)?;
            ensure!(
                positions.insert(id.to_owned(), p).is_none(),
                "CSL 站点 ID 重复：{id}"
            );
        }
    }
    for id in &wanted {
        ensure!(
            positions.contains_key(id),
            "CSL 线路引用了不存在的站点：{id}"
        );
    }
    {
        let mut removed = BTreeSet::new();
        for i in 0..lines.len() {
            if removed.contains(&i) {
                continue;
            }
            for j in i + 1..lines.len() {
                if removed.contains(&j)
                    || lines[i].0.attribute("type") != lines[j].0.attribute("type")
                {
                    continue;
                }
                if matching_loops(&lines[i].1, &lines[j].1, &positions) {
                    notes.push(format!("自动合并环线：「{}」与「{}」逐站在 80 米内对应，保留前者名称、颜色与路径。", lines[i].0.attribute("name").unwrap_or("未命名"), lines[j].0.attribute("name").unwrap_or("未命名")));
                    removed.insert(j);
                    break;
                }
            }
        }
        lines = lines
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !removed.contains(i))
            .map(|(_, l)| l)
            .collect();
        wanted = lines.iter().flat_map(|(_, s)| s.iter().cloned()).collect();
        positions.retain(|id, _| wanted.contains(id));
    }
    // Collapse a cyclic A-B-C-B service to its single A-B-C trunk. This is
    // independent of merging separately recorded ring services.
    let mut open = Vec::new();
    for (line, stops) in &mut lines {
        if let Some(trunk) = return_trunk(stops, &positions) {
            notes.push(format!(
                "线路「{}」的去程与回程已归并为一条路径（{} 站）。",
                line.attribute("name").unwrap_or("未命名"),
                trunk.len()
            ));
            *stops = trunk;
            open.push(true);
        } else {
            open.push(false);
        }
    }
    let mut removed = BTreeSet::new();
    for i in 0..lines.len() {
        if removed.contains(&i) || !open[i] {
            continue;
        }
        for j in i + 1..lines.len() {
            if removed.contains(&j)
                || !open[j]
                || lines[i].0.attribute("type") != lines[j].0.attribute("type")
            {
                continue;
            }
            if lines[i].1.len() == lines[j].1.len()
                && lines[i]
                    .1
                    .iter()
                    .zip(lines[j].1.iter().rev())
                    .all(|(a, b)| distance(positions[a], positions[b]) <= 80.)
            {
                removed.insert(j);
                notes.push(format!(
                    "合并反向重复线路「{}」，保留「{}」。",
                    lines[j].0.attribute("name").unwrap_or("未命名"),
                    lines[i].0.attribute("name").unwrap_or("未命名")
                ));
            }
        }
    }
    let mut is_open = Vec::new();
    lines = lines
        .into_iter()
        .enumerate()
        .filter_map(|(i, l)| {
            if removed.contains(&i) {
                None
            } else {
                is_open.push(open[i]);
                Some(l)
            }
        })
        .collect();
    wanted = lines.iter().flat_map(|(_, s)| s.iter().cloned()).collect();
    positions.retain(|id, _| wanted.contains(id));
    let station_positions = positions.clone();
    let mut tracks = BTreeMap::new();
    for kind in ["Train", "Metro"] {
        let keys: BTreeSet<_> = lines
            .iter()
            .filter(|(l, _)| l.attribute("type") == Some(kind))
            .flat_map(|(_, s)| s.iter().cloned())
            .collect();
        if !keys.is_empty() {
            let stops = positions
                .iter()
                .filter(|(k, _)| keys.contains(*k))
                .map(|(k, p)| (k.clone(), *p))
                .collect();
            tracks.insert(kind, routing::Track::read(root, kind, &stops)?);
        }
    }
    let mut geometries = Vec::new();
    for ((line, stops), open) in lines.iter().zip(&is_open) {
        let track = &tracks[line.attribute("type").unwrap()];
        let mut sequence = stops.clone();
        if !open && sequence.first() != sequence.last() {
            sequence.push(sequence[0].clone());
        }
        let mut spans = Vec::new();
        for pair in sequence.windows(2) {
            spans.push(track.route(&pair[0], &pair[1]).with_context(|| {
                format!(
                    "重建线路「{}」失败",
                    line.attribute("name").unwrap_or("未命名")
                )
            })?);
        }
        for stop in stops {
            positions.insert(stop.clone(), track.position(stop));
        }
        geometries.push((sequence, spans));
    }
    // Station labels come only from nearby named transport buildings (or modded
    // transit entrances with custom names), never raw asset names.
    let mut buildings = vec![];
    for b in child(root, "Buildings")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("Buil"))
    {
        let Some(name) = b.attribute("myname").filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let is_pt = b.attribute("srv") == Some("PublicTransport");
        let is_transit_asset = if is_pt {
            true
        } else {
            let asset = b.attribute("name").unwrap_or("").to_ascii_lowercase();
            ["station", "metro", "rail", "train", "transit", "subway", "monorail", "tram"]
                .iter()
                .any(|kw| asset.contains(kw))
        };
        if !is_transit_asset {
            continue;
        }
        let ps: Vec<_> = child(b, "Points")
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("P"))
            .map(point)
            .collect::<anyhow::Result<_>>()?;
        if !ps.is_empty() {
            buildings.push((
                name,
                [
                    ps.iter().map(|p| p[0]).sum::<f64>() / ps.len() as f64,
                    ps.iter().map(|p| p[1]).sum::<f64>() / ps.len() as f64,
                ],
                is_pt,
            ));
        }
    }
    let bounds: Vec<_> = geometries
        .iter()
        .flat_map(|(_, spans)| spans.iter().flatten())
        .copied()
        .chain(positions.values().copied())
        .collect();
    let min = [
        bounds.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
        bounds.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
    ];
    let max = [
        bounds
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max),
        bounds
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    let scale = (2400. / (max[0] - min[0]).max(max[1] - min[1]).max(1.)).min(2.);
    let mut project = crate::model::project::empty();
    project["metadata"]["name"] = json!(child(root, "City")
        .and_then(|n| n.text())
        .unwrap_or(filename));
    project["settings"] = json!({"background":"#ffffff","lineWidth":5,"stationRadius":5,"stationNameSize":14,"automaticStationClusters":false});
    let mut nodes = vec![];
    let mut paths = vec![];
    let mut ids = BTreeMap::new();
    let mut next = 1u64;
    let mut station_buildings = BTreeMap::new();
    for (key, p) in &positions {
        let q = [
            100. + (p[0] - min[0]) * scale,
            100. + (p[1] - min[1]) * scale,
        ];
        let building = buildings
            .iter()
            .enumerate()
            .filter(|(_, (_, b, is_pt))| *is_pt && distance(station_positions[key], *b) <= 160.)
            .min_by(|(_, a), (_, b)| {
                distance(station_positions[key], a.1)
                    .total_cmp(&distance(station_positions[key], b.1))
            })
            .or_else(|| {
                buildings
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, b, is_pt))| {
                        !*is_pt && distance(station_positions[key], *b) <= 120.
                    })
                    .min_by(|(_, a), (_, b)| {
                        distance(station_positions[key], a.1)
                            .total_cmp(&distance(station_positions[key], b.1))
                    })
            })
            .map(|(i, _)| i);
        station_buildings.insert(key.clone(), building);
        let name = building
            .map(|i| buildings[i].0.to_owned())
            .unwrap_or_else(|| format!("站点 {key}"));
        ids.insert(key.clone(), next);
        nodes.push(json!({"id":next,"position":q,"station":true,"name":name}));
        next += 1;
    }
    let mut memberships = BTreeMap::<String, BTreeSet<usize>>::new();
    for (index, (_, stops)) in lines.iter().enumerate() {
        for stop in stops {
            memberships.entry(stop.clone()).or_default().insert(index);
        }
    }
    let clusters = station_clusters(&station_positions, &memberships, &station_buildings);
    for members in &clusters {
        project["interchanges"].as_array_mut().unwrap().push(json!({"id":next,"nodeIds":members.iter().map(|key|ids[key]).collect::<Vec<_>>(),"connectionType":4,"visible":true}));
        next += 1;
    }
    for ((line, _), (stops, spans)) in lines.into_iter().zip(geometries) {
        let mut route = vec![ids[&stops[0]]];
        for (pair, span) in stops.windows(2).zip(spans) {
            for p in span.iter().skip(1).take(span.len().saturating_sub(2)) {
                nodes.push(json!({"id":next,"position":[100.+(p[0]-min[0])*scale,100.+(p[1]-min[1])*scale],"station":false}));
                route.push(next);
                next += 1;
            }
            route.push(ids[&pair[1]]);
        }
        let rgb = if let Some(c) = child(line, "color") {
            [
                attr(c, "r")?.parse::<u8>()?,
                attr(c, "g")?.parse::<u8>()?,
                attr(c, "b")?.parse::<u8>()?,
            ]
        } else {
            [100, 116, 139]
        };
        paths.push(json!({"id":next,"name":line.attribute("name").unwrap_or("未命名线路"),"kind":"rail","nodeIds":route,"color":format!("#{:02x}{:02x}{:02x}",rgb[0],rgb[1],rgb[2]),"width":1,"removeBackdrop":true,"geometry":{"kind":"polyline"}}));
        next += 1;
    }
    notes.push(format!(
        "已提取 {} 条线路、{} 个停站节点；已核对实际轨道连接，往返运行只保留一条路径。",
        paths.len(),
        positions.len()
    ));
    notes.push(format!("已生成 {} 个原生换乘站簇。", clusters.len()));
    notes.push(
        "站名优先取 160 米内最近的自定义公共交通建筑名，否则使用节点编号；不同停站节点保持独立。"
            .into(),
    );
    project["nodes"] = json!(nodes);
    project["paths"] = json!(paths);
    project["canvas"] = json!({"width":((max[0]-min[0])*scale+200.).ceil().max(400.),"height":((max[1]-min[1])*scale+200.).ceil().max(400.)});
    project["nextEntityId"] = json!(next);
    if simplify_paths {
        notes.push(schematic::layout(&mut project)?);
    } else {
        notes.push(schematic::preserve(&mut project)?);
    }
    Ok(Imported { project, notes })
}

// CSL has no explicit interchange or ring flag. Infer a ring only when its
// cyclic stops are spatially distinct (reject the usual paired return platforms).
// Match a cyclic one-to-one correspondence in either direction, not just names.
fn matching_loops(a: &[String], b: &[String], positions: &BTreeMap<String, [f64; 2]>) -> bool {
    fn ring<'a>(
        stops: &'a [String],
        positions: &BTreeMap<String, [f64; 2]>,
    ) -> Option<&'a [String]> {
        let stops = if stops.len() > 1 && stops.first() == stops.last() {
            &stops[..stops.len() - 1]
        } else {
            stops
        };
        if stops.len() < 3 {
            return None;
        }
        for i in 0..stops.len() {
            for j in i + 1..stops.len() {
                if distance(positions[&stops[i]], positions[&stops[j]]) <= 80. {
                    return None;
                }
            }
        }
        let mut area = 0.;
        let mut perimeter = 0.;
        for i in 0..stops.len() {
            let a = positions[&stops[i]];
            let b = positions[&stops[(i + 1) % stops.len()]];
            area += a[0] * b[1] - b[0] * a[1];
            perimeter += distance(a, b);
        }
        if area.abs() < 0.01 * perimeter * perimeter {
            return None;
        }
        Some(stops)
    }
    let (Some(a), Some(b)) = (ring(a, positions), ring(b, positions)) else {
        return false;
    };
    if a.len() != b.len() {
        return false;
    }
    (0..b.len()).any(|offset| {
        [false, true].into_iter().any(|reverse| {
            (0..a.len()).all(|i| {
                let j = if reverse {
                    (offset + b.len() - i) % b.len()
                } else {
                    (offset + i) % b.len()
                };
                distance(positions[&a[i]], positions[&b[j]]) <= 80.
            })
        })
    })
}

// Cluster only spatially corresponding platforms, then require the entire
// cyclic service to traverse every edge of a simple chain exactly twice.
// Partial overlaps, branches and actual rings must not be truncated.
fn return_trunk(stops: &[String], positions: &BTreeMap<String, [f64; 2]>) -> Option<Vec<String>> {
    let mut representatives: Vec<String> = Vec::new();
    let mut sequence = Vec::new();
    for stop in stops {
        let id = representatives
            .iter()
            .position(|other| distance(positions[stop], positions[other]) <= 80.)
            .unwrap_or_else(|| {
                representatives.push(stop.clone());
                representatives.len() - 1
            });
        if sequence.last() != Some(&id) {
            sequence.push(id);
        }
    }
    if sequence.len() > 1 && sequence.first() == sequence.last() {
        sequence.pop();
    }
    if representatives.len() < 2 {
        return None;
    }
    let mut edges = BTreeMap::<(usize, usize), usize>::new();
    let mut adjacent = vec![BTreeSet::new(); representatives.len()];
    for i in 0..sequence.len() {
        let a = sequence[i];
        let b = sequence[(i + 1) % sequence.len()];
        if a == b {
            continue;
        }
        *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        adjacent[a].insert(b);
        adjacent[b].insert(a);
    }
    if edges.len() + 1 == representatives.len()
        && edges.values().all(|&n| n == 2)
        && adjacent.iter().all(|n| n.len() <= 2)
    {
        let ends: Vec<_> = adjacent
            .iter()
            .enumerate()
            .filter(|(_, n)| n.len() == 1)
            .map(|(i, _)| i)
            .collect();
        if ends.len() == 2 {
            let mut out = Vec::new();
            let mut prev = usize::MAX;
            let mut at = ends[0];
            loop {
                out.push(representatives[at].clone());
                let next = adjacent[at].iter().find(|&&n| n != prev).copied();
                if let Some(next) = next {
                    prev = at;
                    at = next;
                } else {
                    break;
                }
            }
            if out.len() == representatives.len() {
                return Some(out);
            }
        }
    }
    // Also detect linear back-and-forth services where one direction skips one or
    // more intermediate stops (e.g. one-way stop or express return): split the
    // cyclic stop sequence at two turnaround termini (i, j) such that both arcs
    // are simple paths, together cover all stops, and the shorter arc is a
    // subsequence of the longer arc with at least one shared intermediate stop.
    let len = sequence.len();
    if len < 4 || representatives.len() < 3 {
        return None;
    }
    fn is_simple(arc: &[usize]) -> bool {
        let mut seen = BTreeSet::new();
        arc.iter().all(|&x| seen.insert(x))
    }
    fn is_subsequence(short: &[usize], long: &[usize]) -> bool {
        let mut it = long.iter();
        short.iter().all(|x| it.any(|y| y == x))
    }
    let mut best: Option<Vec<usize>> = None;
    for i in 0..len {
        for j in (i + 1)..len {
            let arc1: Vec<usize> = sequence[i..=j].to_vec();
            let mut arc2: Vec<usize> = sequence[j..len]
                .iter()
                .chain(sequence[0..=i].iter())
                .copied()
                .collect();
            arc2.reverse();
            let (long, short) = if arc1.len() >= arc2.len() {
                (&arc1, &arc2)
            } else {
                (&arc2, &arc1)
            };
            if short.len() < 3 || long.len() != representatives.len() {
                continue;
            }
            if !is_simple(long) || !is_simple(short) {
                continue;
            }
            if is_subsequence(short, long) {
                if best.as_ref().is_none_or(|b| long.len() > b.len()) {
                    best = Some(long.clone());
                }
            }
        }
    }
    best.map(|seq| seq.into_iter().map(|i| representatives[i].clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn return_detection_handles_rotated_starts_and_rejects_partial_overlaps() {
        let positions = BTreeMap::from([
            ("a".into(), [0., 0.]),
            ("b".into(), [1000., 0.]),
            ("c".into(), [2000., 0.]),
            ("bb".into(), [1000., 4.]),
            ("d".into(), [1000., 1000.]),
        ]);
        let stops = |s: &str| s.split(',').map(str::to_owned).collect::<Vec<_>>();
        for source in ["a,b,c,bb", "b,c,bb,a", "a,b,c,bb,a"] {
            assert_eq!(return_trunk(&stops(source), &positions).unwrap().len(), 3);
        }
        for source in ["a,b,c,d", "a,b,c,b,d,b", "a,b,c,b,c,b"] {
            assert!(return_trunk(&stops(source), &positions).is_none());
        }
    }
}

// Use geographic distances, independent of output scale. A common nearby
// building is stronger interchange evidence than a matching name alone.
fn station_clusters(
    positions: &BTreeMap<String, [f64; 2]>,
    memberships: &BTreeMap<String, BTreeSet<usize>>,
    buildings: &BTreeMap<String, Option<usize>>,
) -> Vec<Vec<String>> {
    let keys: Vec<_> = positions.keys().cloned().collect();
    let mut groups: Vec<Vec<String>> = keys.iter().map(|k| vec![k.clone()]).collect();
    let mut routes: Vec<_> = keys.iter().map(|k| memberships[k].clone()).collect();
    let mut parent: Vec<_> = (0..keys.len()).collect();
    fn root(parent: &[usize], mut i: usize) -> usize {
        while parent[i] != i {
            i = parent[i];
        }
        i
    }
    let mut candidates = Vec::new();
    for i in 0..keys.len() {
        for j in i + 1..keys.len() {
            let a = &keys[i];
            let b = &keys[j];
            let d = distance(positions[a], positions[b]);
            let same_building = buildings[a].is_some() && buildings[a] == buildings[b];
            if d <= 80. || (same_building && d <= 320.) {
                candidates.push((d, i, j));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, j) in candidates {
        let a = root(&parent, i);
        let b = root(&parent, j);
        if a == b || !routes[a].is_disjoint(&routes[b]) {
            continue;
        }
        parent[b] = a;
        let members = std::mem::take(&mut groups[b]);
        groups[a].extend(members);
        let lines = std::mem::take(&mut routes[b]);
        routes[a].extend(lines);
    }
    groups.into_iter().filter(|g| g.len() > 1).collect()
}

#[cfg(test)]
mod cluster_tests {
    use super::*;
    #[test]
    fn transfers_require_distinct_lines_and_geographic_evidence() {
        let positions = BTreeMap::from([
            ("a".into(), [0., 0.]),
            ("b".into(), [150., 0.]),
            ("c".into(), [170., 0.]),
            ("d".into(), [1000., 0.]),
        ]);
        let memberships = BTreeMap::from([
            ("a".into(), BTreeSet::from([0])),
            ("b".into(), BTreeSet::from([1])),
            ("c".into(), BTreeSet::from([1])),
            ("d".into(), BTreeSet::from([2])),
        ]);
        let buildings = BTreeMap::from([
            ("a".into(), Some(1)),
            ("b".into(), Some(1)),
            ("c".into(), Some(2)),
            ("d".into(), Some(1)),
        ]);
        let groups = station_clusters(&positions, &memberships, &buildings);
        assert_eq!(groups, vec![vec!["a".to_owned(), "b".to_owned()]]);
    }
}
