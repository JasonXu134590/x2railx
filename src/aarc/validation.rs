// SPDX-License-Identifier: AGPL-3.0-only
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) fn validate(project: &Value) -> Result<()> {
    ensure!(
        project["nextEntityId"]
            .as_u64()
            .is_some_and(|id| id <= super::MAX_ID),
        "entity identity space exhausted"
    );
    validate_appearance(&project["settings"])?;
    let mut ids = HashMap::new();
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
        let mut seen = HashSet::new();
        for (index, item) in super::items(project, kind).iter().enumerate() {
            let id = item["id"]
                .as_u64()
                .filter(|id| *id <= super::MAX_ID)
                .with_context(|| format!("{kind}[{index}].id: invalid entity ID"))?;
            ensure!(seen.insert(id), "{kind}: duplicate ID {id}");
            validate_appearance(item)?;
            geometry(item.get("geometry"), kind)?;
            for key in ["position", "labelOffset"] {
                if let Some(value) = item.get(key) {
                    ensure!(
                        value.as_array().is_some_and(|xy| xy.len() == 2
                            && xy
                                .iter()
                                .all(|n| n.as_f64().is_some_and(|n| n.abs() <= 1e9))),
                        "{kind}/{key}: invalid coordinates"
                    );
                }
            }
        }
        ids.insert(kind, seen);
    }
    for (kind, key, target) in [
        ("paths", "parentId", "paths"),
        ("paths", "styleId", "pathStyles"),
        ("paths", "groupId", "groups"),
        ("annotations", "targetId", "paths"),
        ("annotations", "iconId", "icons"),
        ("pathOverrides", "styleId", "pathStyles"),
    ] {
        for item in super::items(project, kind) {
            let value = &item[key];
            if !(value.is_null() || *value == 0 || (key == "styleId" && *value == "inherit")) {
                ensure!(
                    value.as_u64().is_some_and(|id| ids[target].contains(&id)),
                    "{kind}/{key}: invalid reference"
                );
            }
        }
    }
    let parents: HashMap<_, _> = super::items(project, "paths")
        .iter()
        .filter_map(|path| {
            Some((
                path["id"].as_u64()?,
                path["parentId"].as_u64().filter(|id| *id != 0)?,
            ))
        })
        .collect();
    let mut visited = HashSet::new();
    for &id in parents.keys() {
        let mut chain = HashSet::new();
        let mut next = id;
        while !visited.contains(&next) {
            ensure!(chain.insert(next), "path parent cycle at {next}");
            let Some(&parent) = parents.get(&next) else {
                break;
            };
            next = parent;
        }
        visited.extend(chain);
    }
    for style in super::items(project, "pathStyles") {
        let layers = style["layers"]
            .as_array()
            .context("path style layers must be an array")?;
        ensure!(layers.len() <= 256, "too many path style layers");
        for layer in layers {
            ensure!(layer.is_object(), "invalid path style layer");
            for key in ["width", "offset", "opacity"] {
                if let Some(value) = layer.get(key) {
                    ensure!(
                        value.as_f64().is_some_and(f64::is_finite),
                        "invalid style layer {key}"
                    );
                }
            }
            if let Some(hatch) = layer.get("hatch") {
                validate_hatch(hatch)?;
            }
        }
    }
    Ok(())
}

fn validate_appearance(item: &Value) -> Result<()> {
    for (key, min, max) in [
        ("labelHaloWidth", 0., 100.),
        ("backdropPadding", 0., 1000.),
        ("backdropOpacity", 0., 1.),
        ("stationNameHaloWidth", 0., 100.),
        ("lineBackdropOpacity", 0., 1.),
    ] {
        if let Some(v) = item.get(key) {
            ensure!(
                v.as_f64()
                    .is_some_and(|n| n.is_finite() && (min..=max).contains(&n)),
                "invalid {key}"
            );
        }
    }
    if let Some(v) = item.get("separateCluster") {
        ensure!(v.is_boolean(), "invalid cluster membership");
    }
    if let Some(paint) = item.get("paint") {
        ensure!(
            paint.is_object() && matches!(paint["kind"].as_str(), Some("solid" | "linear")),
            "invalid paint"
        );
        if paint["kind"] == "linear" {
            ensure!(
                paint["color"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s.len() <= 128),
                "invalid gradient color"
            );
            for key in ["angle", "start", "end"] {
                ensure!(
                    paint[key]
                        .as_f64()
                        .is_some_and(|v| v.is_finite() && v.abs() <= 360.),
                    "invalid gradient {key}"
                );
            }
            let (a, b) = (
                paint["start"].as_f64().unwrap(),
                paint["end"].as_f64().unwrap(),
            );
            ensure!(
                (0. ..=1.).contains(&a) && (0. ..=1.).contains(&b) && a <= b,
                "gradient start must not exceed end"
            );
        }
    }
    if let Some(directions) = item.get("stationDirections") {
        for (id, dir) in directions
            .as_object()
            .context("invalid station directions")?
        {
            ensure!(
                id.parse::<u64>().is_ok()
                    && matches!(dir.as_str(), Some("forward" | "reverse" | "both")),
                "invalid station direction"
            );
        }
    }
    if let Some(value) = item["labelLayout"].get("alignToStation") {
        ensure!(value.is_boolean(), "invalid station name block alignment");
    }
    for part in ["main", "secondary"] {
        for key in ["scaleX", "scaleY"] {
            if let Some(v) = item["labelLayout"][part].get(key) {
                ensure!(
                    v.as_f64()
                        .is_some_and(|n| n.is_finite() && (0.01..=100.).contains(&n)),
                    "invalid label scale"
                );
            }
        }
    }
    Ok(())
}
fn validate_hatch(hatch: &Value) -> Result<()> {
    ensure!(hatch.is_object(), "invalid hatch");
    for (key, min, max) in [
        ("width", 1., 512.),
        ("height", 1., 512.),
        ("strokeWidth", 0.01, 100.),
        ("opacity", 0., 1.),
    ] {
        ensure!(
            hatch[key]
                .as_f64()
                .is_some_and(|n| n.is_finite() && (min..=max).contains(&n)),
            "invalid hatch {key}"
        );
    }
    ensure!(
        hatch["color"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 128),
        "invalid hatch color"
    );
    ensure!(
        hatch["angles"].as_array().is_some_and(|a| a.len() <= 8
            && a.iter()
                .all(|v| v.as_f64().is_some_and(|v| v.is_finite() && v.abs() <= 180.))),
        "invalid hatch angles"
    );
    Ok(())
}
fn geometry(value: Option<&Value>, owner: &str) -> Result<()> {
    let Some(v) = value else { return Ok(()) };
    ensure!(v.is_object(), "{owner}/geometry: expected object");
    if let Some(corners) = v.get("corners") {
        for (id, corner) in corners.as_object().context("invalid corner overrides")? {
            ensure!(
                id.parse::<u64>().is_ok() && corner.is_object(),
                "invalid corner reference"
            );
            for key in ["radius", "outgoingRadius", "incomingRadius"] {
                if let Some(n) = corner.get(key) {
                    ensure!(
                        n.as_f64()
                            .is_some_and(|n| n.is_finite() && (0. ..=100000.).contains(&n)),
                        "invalid corner radius"
                    );
                }
            }
        }
    }
    if let Some(ratios) = v.get("angleRadii") {
        ensure!(
            ratios.as_array().is_some_and(|a| a.len() == 2
                && a.iter().all(|v| v
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n > 0. && n <= 100.))),
            "invalid corner angle ratios"
        );
    }
    if let Some(independent) = v.get("independent") {
        ensure!(
            independent.is_boolean(),
            "{owner}/geometry/independent: expected boolean"
        );
    }
    if let Some(k) = v.get("kind") {
        ensure!(
            matches!(
                k.as_str(),
                Some(
                    "auto"
                        | "polyline"
                        | "diagonal"
                        | "orthogonal"
                        | "rotatedOrthogonal"
                        | "intersectingRays"
                        | "quadratic"
                        | "cubic"
                        | "circle"
                        | "ellipse"
                )
            ),
            "{owner}/geometry: unsupported kind"
        );
    }
    for key in [
        "corner",
        "radius",
        "radiusX",
        "radiusY",
        "rotation",
        "along",
        "normal",
        "startLength",
        "endLength",
        "offsetStart",
        "offsetEnd",
        "startAngle",
        "endAngle",
    ] {
        if let Some(n) = v.get(key) {
            ensure!(
                n.as_f64().is_some_and(|n| n.is_finite() && n.abs() <= 1e9),
                "{owner}/geometry/{key}: invalid number"
            );
        }
    }
    if let Some(value) = v.get("followDirections") {
        ensure!(
            value.is_boolean(),
            "{owner}/geometry/followDirections: expected boolean"
        );
    }
    for key in ["startLength", "endLength"] {
        if let Some(value) = v.get(key) {
            ensure!(
                value.as_f64().is_some_and(|n| (0.0..=2.0).contains(&n)),
                "{owner}/geometry/{key}: expected 0..2"
            );
        }
    }
    if let Some(n) = v.get("corner") {
        ensure!(
            n.as_f64().unwrap() >= 0.,
            "{owner}/geometry/corner: cannot be negative"
        );
    }
    Ok(())
}
