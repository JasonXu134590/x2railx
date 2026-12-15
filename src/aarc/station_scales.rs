// SPDX-License-Identifier: AGPL-3.0-only

use super::{items, number};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub(super) struct EffectiveScales {
    pub station: f64,
    pub name: f64,
    pub secondary_name: f64,
}

impl Default for EffectiveScales {
    fn default() -> Self {
        Self {
            station: 1.,
            name: 1.,
            secondary_name: 0.,
        }
    }
}

fn positive(value: &Value) -> Option<f64> {
    number(value).filter(|n| *n > 0.)
}

fn line_width_preset<'a>(config: &'a Value, width: f64) -> Option<&'a Value> {
    let map = config["lineWidthMapped"].as_object()?;
    if let Some(v) = map.get(&width.to_string()) {
        return Some(v);
    }
    map.iter()
        .find(|(k, _)| {
            k.trim()
                .parse::<f64>()
                .ok()
                .is_some_and(|n| (n - width).abs() < 1e-9)
        })
        .map(|(_, v)| v)
}

/// Resolve AARC inherited station, name, secondary-name and cluster scales
/// without clamping sub-1.0 line scales up to 1.0.
pub(super) fn resolve_scales(
    source: &Value,
    project: &Value,
) -> (HashMap<u64, EffectiveScales>, Vec<Vec<u64>>) {
    let config = &source["config"];
    let mut pt_size = HashMap::<u64, f64>::new();
    let mut pt_name = HashMap::<u64, f64>::new();
    let mut pt_sub_name = HashMap::<u64, f64>::new();
    let mut pt_snap = HashMap::<u64, f64>::new();

    for line in items(source, "lines") {
        let terrain = line["type"].as_i64() == Some(1);
        let width = positive(&line["width"]).unwrap_or(1.);
        let preset = line_width_preset(config, width);
        let preset_val = |key: &str| preset.and_then(|p| positive(&p[key]));

        let sta_size = if terrain {
            width.min(1.)
        } else {
            positive(&line["ptSize"])
                .or_else(|| preset_val("staSize"))
                .unwrap_or(width)
        };
        let snap_size = if terrain {
            width.min(1.)
        } else {
            positive(&line["ptSnapSize"])
                .or_else(|| preset_val("staSnapSize"))
                .or_else(|| positive(&line["ptSize"]))
                .or_else(|| preset_val("staSize"))
                .unwrap_or(width)
        };
        let name_size = if terrain {
            None
        } else {
            Some(
                positive(&line["ptNameSize"])
                    .or_else(|| preset_val("staNameSize"))
                    .unwrap_or(width),
            )
        };
        let sub_name_size = if terrain {
            0.
        } else {
            positive(&line["ptNameSSize"])
                .or_else(|| preset_val("staNameSSize"))
                .unwrap_or(0.)
        };

        for id in items(line, "pts").iter().filter_map(Value::as_u64) {
            pt_size
                .entry(id)
                .and_modify(|v| *v = v.max(sta_size))
                .or_insert(sta_size);
            pt_snap
                .entry(id)
                .and_modify(|v| *v = v.max(snap_size))
                .or_insert(snap_size);
            if let Some(n) = name_size {
                pt_name.entry(id).and_modify(|v| *v = v.max(n)).or_insert(n);
            }
            if sub_name_size > 0. {
                pt_sub_name
                    .entry(id)
                    .and_modify(|v| *v = v.max(sub_name_size))
                    .or_insert(sub_name_size);
            }
        }
    }

    let links = items(project, "interchanges")
        .iter()
        .filter(|link| link["visible"] != false);
    let separate: HashSet<_> = links
        .clone()
        .filter(|link| matches!(link["connectionType"].as_u64(), Some(0 | 1 | 3)))
        .flat_map(|link| items(link, "nodeIds").iter().filter_map(Value::as_u64))
        .collect();
    let stations: HashMap<_, _> = items(project, "nodes")
        .iter()
        .enumerate()
        .filter(|(_, node)| node["station"] == true && node["separateCluster"] != true)
        .filter_map(|(index, node)| {
            let id = node["id"].as_u64()?;
            let x = node["position"][0].as_f64().filter(|n| n.abs() <= 1e9)?;
            let y = node["position"][1].as_f64().filter(|n| n.abs() <= 1e9)?;
            Some((id, (index, x, y)))
        })
        .collect();

    let mut groups = Vec::new();
    if project["settings"]["automaticStationClusters"] != false {
        let mut candidates: Vec<_> = stations
            .iter()
            .filter(|(id, _)| !separate.contains(id))
            .map(|(&id, &(index, x, y))| (index, id, x, y, pt_snap.get(&id).copied().unwrap_or(1.)))
            .collect();
        candidates.sort_unstable_by_key(|candidate| candidate.0);
        let spacing = number(&project["settings"]["interchangeSpacing"]).unwrap_or(25.);
        let max_snap = candidates
            .iter()
            .map(|candidate| candidate.4)
            .fold(1., f64::max);
        let cell_size = (spacing * max_snap + 0.001).max(1.);
        let mut cells = HashMap::<(i64, i64), Vec<usize>>::new();
        let mut parents: Vec<_> = (0..candidates.len()).collect();
        for (index, &(_, _, x, y, snap)) in candidates.iter().enumerate() {
            let cell = (
                (x / cell_size).floor() as i64,
                (y / cell_size).floor() as i64,
            );
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &other in cells.get(&(cell.0 + dx, cell.1 + dy)).into_iter().flatten() {
                        let (_, _, ox, oy, other_snap) = candidates[other];
                        if (x - ox).hypot(y - oy) <= spacing * (snap + other_snap) / 2. + 0.001 {
                            let a = root(&mut parents, index);
                            let b = root(&mut parents, other);
                            parents[b] = a;
                        }
                    }
                }
            }
            cells.entry(cell).or_default().push(index);
        }
        let mut by_root = HashMap::<usize, Vec<u64>>::new();
        for (index, &(_, id, _, _, _)) in candidates.iter().enumerate() {
            by_root
                .entry(root(&mut parents, index))
                .or_default()
                .push(id);
        }
        groups.extend(by_root.into_values().filter(|group| group.len() > 1));
    }
    groups.extend(
        links
            .filter(|link| link["connectionType"] == 4)
            .filter_map(|link| {
                let ids: Vec<_> = items(link, "nodeIds")
                    .iter()
                    .filter_map(Value::as_u64)
                    .filter(|id| stations.contains_key(id))
                    .collect();
                (ids.len() > 1).then_some(ids)
            }),
    );
    groups.sort_by_key(|group| group.iter().map(|id| stations[id].0).min());

    let own = |id: u64| EffectiveScales {
        station: pt_size.get(&id).copied().unwrap_or(1.),
        name: pt_name.get(&id).copied().unwrap_or(1.),
        secondary_name: pt_sub_name.get(&id).copied().unwrap_or(0.),
    };

    let mut effective = HashMap::new();
    for group in &groups {
        let mut sta = 0_f64;
        let mut name = 0_f64;
        let mut sub = 0_f64;
        for &id in group {
            let s = own(id);
            sta = sta.max(s.station);
            name = name.max(s.name);
            sub = sub.max(s.secondary_name);
        }
        let merged = EffectiveScales {
            station: if sta > 0. { sta } else { 1. },
            name: if name > 0. { name } else { 1. },
            secondary_name: sub,
        };
        for &id in group {
            effective.entry(id).or_insert(merged);
        }
    }
    for node in items(project, "nodes") {
        if let Some(id) = node["id"].as_u64() {
            effective.entry(id).or_insert_with(|| own(id));
        }
    }
    (effective, groups)
}

fn root(parents: &mut [usize], mut index: usize) -> usize {
    while parents[index] != index {
        parents[index] = parents[parents[index]];
        index = parents[index];
    }
    index
}
