// SPDX-License-Identifier: AGPL-3.0-only
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

const COLLECTIONS: &[&str] = &[
    "points",
    "lines",
    "textTags",
    "pointLinks",
    "lineStyles",
    "styleSlices",
    "lineGroups",
    "textTagIcons",
    "patterns",
];

/// AARC exports can use signed IDs. Normalize them before any native lookups.
pub(super) fn normalize(source: &Value) -> Result<Option<Value>> {
    let ids = || {
        COLLECTIONS
            .iter()
            .flat_map(|kind| super::items(source, kind))
            .map(|item| &item["id"])
    };
    let negative: BTreeSet<_> = ids()
        .filter_map(Value::as_i64)
        .filter(|id| *id < 0)
        .collect();
    if negative.is_empty() {
        return Ok(None);
    }

    let mut next = ids()
        .filter_map(Value::as_u64)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .context("native identifier space exhausted")?
        .max(source["idIncre"].as_u64().unwrap_or(1));
    let mut normalized = source.clone();
    let mut reserved = HashSet::new();
    visit_references(&mut normalized, |value| {
        if let Some(id) = value.as_u64() {
            reserved.insert(id);
        }
        None
    });
    // A dangling positive reference must not start pointing to a remapped entity.
    let mut remapped = HashMap::new();
    for id in negative {
        while next < super::MAX_ID && reserved.contains(&next) {
            next += 1;
        }
        ensure!(next < super::MAX_ID, "native identifier space exhausted");
        remapped.insert(id, next);
        next += 1;
    }
    let mut remap = |value: &Value| remapped.get(&value.as_i64()?).map(|id| json!(id));
    for kind in COLLECTIONS {
        for item in items_mut(&mut normalized, kind) {
            update(item, "id", &mut remap);
        }
    }
    visit_references(&mut normalized, remap);
    normalized["idIncre"] = json!(next);
    Ok(Some(normalized))
}

fn items_mut<'a>(value: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    value
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

fn update(item: &mut Value, key: &str, transform: &mut impl FnMut(&Value) -> Option<Value>) {
    if let Some(value) = item.get_mut(key) {
        if let Some(mapped) = transform(value) {
            *value = mapped;
        }
    }
}

fn update_keys(value: Option<&mut Value>, transform: &mut impl FnMut(&Value) -> Option<Value>) {
    if let Some(map) = value.and_then(Value::as_object_mut) {
        let changes: Vec<_> = map
            .keys()
            .filter_map(|key| {
                let id = key.parse::<i64>().ok()?;
                let mapped = transform(&json!(id))?;
                Some((key.clone(), mapped.to_string()))
            })
            .collect();
        for (old, new) in changes {
            let value = map.remove(&old).unwrap();
            map.insert(new, value);
        }
    }
}

fn visit_references(source: &mut Value, mut transform: impl FnMut(&Value) -> Option<Value>) {
    for (kind, fields) in [
        ("lines", &["parent", "group"][..]),
        ("textTags", &["forId", "icon"][..]),
        ("styleSlices", &["line", "fromPt", "toPt"][..]),
    ] {
        for item in items_mut(source, kind) {
            for field in fields {
                update(item, field, &mut transform);
            }
            if matches!(kind, "lines" | "styleSlices") && item["style"] != -1 {
                update(item, "style", &mut transform);
            }
        }
    }
    for (kind, fields) in [
        ("lines", &["pts"][..]),
        ("pointLinks", &["pts"][..]),
        ("selectionGroups", &["ptIds", "tagIds"][..]),
    ] {
        for item in items_mut(source, kind) {
            for field in fields {
                for value in items_mut(item, field) {
                    if let Some(mapped) = transform(value) {
                        *value = mapped;
                    }
                }
            }
        }
    }
    for point in items_mut(source, "points") {
        for field in [
            "turnRadiusPerLine",
            "staNumberPerLine",
            "staNumberSkipPerLine",
            "runningDirPerLine",
        ] {
            update_keys(point.get_mut(field), &mut transform);
        }
    }
    for line in items_mut(source, "lines") {
        if let Some(gradient) = line.get_mut("gradient") {
            update(gradient, "targetLine", &mut transform);
        }
        update_keys(line.pointer_mut("/geometry/corners"), &mut transform);
    }
    for style in items_mut(source, "lineStyles") {
        for layer in items_mut(style, "layers") {
            update(layer, "pattern", &mut transform);
        }
    }
}
