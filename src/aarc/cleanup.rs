// SPDX-License-Identifier: AGPL-3.0-only
//! Import allowlists and removal of known, unused exchange fields.
//! Unknown native properties are not treated as disposable external data.
use serde_json::Value;
fn remove(value: &mut Value, keys: &[&str]) {
    if let Some(map) = value.as_object_mut() {
        for key in keys {
            map.remove(*key);
        }
    }
}
fn each(value: &mut Value, key: &str, mut f: impl FnMut(&mut Value)) {
    if let Some(items) = value.get_mut(key).and_then(Value::as_array_mut) {
        for item in items {
            f(item);
        }
    }
}
pub fn imported(value: &mut Value) {
    migrate_symbols(value);
    for (collection, keys) in [
        ("groups", &["id", "name"][..]),
        (
            "interchanges",
            &["id", "name", "pts", "type", "visible"][..],
        ),
        (
            "pathOverrides",
            &["id", "name", "line", "fromPt", "toPt", "style"][..],
        ),
        ("pathStyles", &["id", "name", "noBase", "layers"][..]),
        (
            "icons",
            &["id", "name", "width", "symbol", "builtin", "svg"][..],
        ),
    ] {
        each(value, collection, |v| retain(v, keys));
    }
    each(value, "pathStyles", |style| {
        each(style, "layers", |layer| {
            retain(
                layer,
                &[
                    "color",
                    "colorMode",
                    "width",
                    "opacity",
                    "dash",
                    "cap",
                    "offset",
                ],
            )
        })
    });
    each(value, "annotations", |label| {
        for key in ["style", "secondaryStyle"] {
            if let Some(style) = label.get_mut(key) {
                retain(style, &["size", "color", "font", "weight", "style"]);
            }
        }
    });
    strip_unhandled_imports(value);
}
fn retain(value: &mut Value, keys: &[&str]) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|key, _| keys.contains(&key.as_str()));
    }
}
fn strip_unhandled_imports(value: &mut Value) {
    migrate_symbols(value);
    remove(value, &["timeSegments"]);
    each(value, "groups", |group| remove(group, &["lineType"]));
    each(value, "icons", |icon| remove(icon, &["url"]));
    each(value, "pathStyles", |style| {
        each(style, "layers", |layer| remove(layer, &["pattern"]))
    });
    if let Some(meta) = value.get_mut("metadata") {
        remove(
            meta,
            &[
                "lineStylesVersion",
                "textTagIconsVersion",
                "patternsVersion",
                "dataSourcesVersion",
                "chatEnabled",
                "autoUpdateCloudSvg",
            ],
        );
    }
    for key in ["sources", "patterns"] {
        if let Some(items) = value.get_mut(key).and_then(Value::as_array_mut) {
            items.retain(|item| {
                if key == "sources" {
                    !(item["url"].is_string()
                        && matches!(
                            item["type"].as_str(),
                            Some("colorSets" | "lineStyles" | "textTagIcons" | "patterns")
                        ))
                } else {
                    !(item["width"].is_number() && item["height"].is_number())
                }
            });
            if items.is_empty() {
                value.as_object_mut().unwrap().remove(key);
            }
        }
    }
}

fn migrate_symbols(value: &mut Value) {
    each(value, "icons", |icon| {
        if icon.get("svg").is_some() {
            return;
        }
        if let Some(map) = icon.as_object_mut() {
            map.insert("builtin".into(), serde_json::json!(true));
        }
        if icon.get("symbol").is_some() {
            return;
        }
        let hint = format!(
            "{} {}",
            icon["name"].as_str().unwrap_or(""),
            icon["url"].as_str().unwrap_or("")
        )
        .to_lowercase();
        let symbol = if hint.contains("机场") || hint.contains("airport") || hint.contains("飞机")
        {
            "airport"
        } else if hint.contains("火车") || hint.contains("train") || hint.contains("railway") {
            "train"
        } else if hint.contains("地铁") || hint.contains("metro") {
            "metro"
        } else if hint.contains("公交") || hint.contains("bus") {
            "bus"
        } else if hint.contains("轮渡") || hint.contains("ferry") {
            "ferry"
        } else {
            "marker"
        };
        if let Some(map) = icon.as_object_mut() {
            map.insert("symbol".into(), serde_json::json!(symbol));
        }
    });
}
