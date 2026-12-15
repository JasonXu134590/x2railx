// SPDX-License-Identifier: GPL-3.0-only
//! RMP component -> Website Store resources. No network or filename heuristics.
use super::{n, s, take_id};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

type City = &'static str;

fn slot_keys(city: &str) -> &'static [&'static str] {
    match city {
        "beijing" => &["beijing.line.1", "beijing.line.2"],
        "chengdu" => &[
            "chengdu.line.s3",
            "chengdu.line.tram",
            "chengdu.line.walkGate",
            "chengdu.line.walkOutside",
        ],
        "guangzhou" => &["guangzhou.line.1", "guangzhou.line.2", "guangzhou.line.3"],
        "hangzhou" => &["hangzhou.line.1", "hangzhou.line.2"],
        "jr-east" => &[
            "jr-east.line.1",
            "jr-east.line.2",
            "jr-east.line.3",
            "jr-east.line.4",
            "jr-east.line.5",
        ],
        "london-underground" => &[
            "lu.line.dlr",
            "lu.line.elizabeth",
            "lu.line.tram",
            "lu.line.liberty",
            "lu.line.lioness",
            "lu.line.mildmay",
            "lu.line.suffragette",
            "lu.line.weaver",
            "lu.line.windrush",
            "lu.line.cable",
            "lu.line.thames",
            "lu.line.district",
            "lu.line.walk",
            "lu.line.inside",
        ],
        "mtr" => &[
            "mtr.line.1",
            "mtr.line.2",
            "mtr.line.3",
            "mtr.line.4",
            "mtr.line.5",
        ],
        "nanjing" => &[
            "nanjing.line.1",
            "nanjing.line.2",
            "nanjing.line.3",
            "nanjing.line.4",
            "nanjing.line.5",
            "nanjing.line.6",
            "nanjing.line.7",
        ],
        "shanghai" => &[
            "shanghai.line.1",
            "shanghai.line.2",
            "shanghai.line.3",
            "shanghai.line.4",
        ],
        "singapore-mrt" => &[
            "sg.line.lrt",
            "sg.line.cg",
            "sg.line.sentosa",
            "sg.line.cable",
            "sg.line.work",
        ],
        "tokyo" => &[
            "tokyo.line.1",
            "tokyo.line.2",
            "tokyo.line.3",
            "tokyo.line.4",
            "tokyo.line.5",
        ],
        _ => &[],
    }
}

thread_local! {
    static RUNTIME_PACKAGES: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
}

/// Register a style package at runtime (accepts either raw Website Store `.rails`
/// files or pre-normalized `assets/store/*.json` snapshots).
pub fn register_package(city: &str, json_text: &str) -> anyhow::Result<()> {
    let raw: Value = serde_json::from_str(json_text)?;
    let mut normalized = Map::new();
    for key in ["name", "i18n", "meta", "stationStyles"] {
        if let Some(v) = raw.get(key) {
            normalized.insert(key.to_owned(), v.clone());
        }
    }
    let keys = slot_keys(city);
    let raw_paths = raw
        .get("pathStyles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ordered_paths = if !keys.is_empty() && raw_paths.iter().any(|v| v.get("resourceKey").is_some())
    {
        let mut by_key: HashMap<&str, &Value> = HashMap::new();
        for item in &raw_paths {
            if let Some(rk) = item.get("resourceKey").and_then(Value::as_str) {
                by_key.insert(rk, item);
            }
        }
        keys.iter()
            .filter_map(|k| by_key.get(k).map(|v| (*v).clone()))
            .collect::<Vec<_>>()
    } else {
        raw_paths
    };
    normalized.insert("pathStyles".to_owned(), Value::Array(ordered_paths));
    if let Some(icons) = raw.get("icons") {
        if let Some(arr) = icons.as_array() {
            let mut map = Map::new();
            for item in arr {
                if let Some(rk) = item.get("resourceKey").and_then(Value::as_str) {
                    map.insert(rk.to_owned(), item.clone());
                }
            }
            normalized.insert("icons".to_owned(), Value::Object(map));
        } else if icons.is_object() {
            normalized.insert("icons".to_owned(), icons.clone());
        }
    }
    RUNTIME_PACKAGES.with(|cell| {
        cell.borrow_mut()
            .insert(city.to_owned(), Value::Object(normalized));
    });
    Ok(())
}

fn package(city: &str) -> Option<Value> {
    RUNTIME_PACKAGES.with(|cell| cell.borrow().get(city).cloned())
}

/// Fast pre-scan of an RMP JSON document to determine which Website Store city
/// packages are needed before running conversion in WASM.
pub fn detect_required_packages(value: &Value) -> Vec<&'static str> {
    let mut needed: BTreeSet<&'static str> = BTreeSet::new();
    let Some(graph) = value.get("graph") else {
        return Vec::new();
    };
    let nodes = graph.get("nodes").and_then(Value::as_array);
    let edges = graph.get("edges").and_then(Value::as_array);
    if let Some(nodes) = nodes {
        let mut has_sh = false;
        let mut has_hk = false;
        for node in nodes {
            let kind = s(&node["attributes"], "type");
            if kind.starts_with("shmetro-") {
                has_sh = true;
            }
            if kind == "mtr" {
                has_hk = true;
            }
            let city = match kind {
                "bjsubway-basic" | "bjsubway-int" => Some("beijing"),
                "chengdurt-basic" | "chengdurt-int" => Some("chengdu"),
                "hzmetro-basic" | "hzmetro-int" => Some("hangzhou"),
                "gzmtr-basic"
                | "foshan-metro-basic"
                | "gzmtr-int"
                | "gzmtr-int-2024"
                | "guangdong-intercity-rwy" => Some("guangzhou"),
                "mtr" => Some("mtr"),
                "london-tube-basic" | "london-tube-int" => Some("london-underground"),
                "shmetro-basic"
                | "shmetro-osysi"
                | "shmetro-basic-2020"
                | "shmetro-int"
                | "shanghai-sub-rwy"
                | "sh-sub-rwy" => Some("shanghai"),
                "mrt-basic" | "mrt-int" => Some("singapore-mrt"),
                "tokyo-metro-basic" | "tokyo-metro-int" => Some("tokyo"),
                "njmetro-basic"
                | "njmetro-int"
                | "nanjing-metro-basic"
                | "nanjing-metro-int" => Some("nanjing"),
                "jr-east-basic" | "jr-east-imp" => Some("jr-east"),
                _ => None,
            };
            if let Some(c) = city {
                needed.insert(c);
            }
            if kind == "facilities" {
                let fac = s(&node["attributes"][kind], "type");
                match fac {
                    "hsr_hk" | "airport_hk" | "ngong_ping_360" | "disney_hk" => {
                        needed.insert("mtr");
                    }
                    "airport_shanghai" | "airport_sh" | "railway_shanghai" | "railway_sh"
                    | "maglev" => {
                        needed.insert("shanghai");
                    }
                    _ => {}
                }
            }
        }
        if has_hk {
            needed.insert("mtr");
        }
        if has_sh {
            needed.insert("shanghai");
        }
    }
    if let Some(edges) = edges {
        for edge in edges {
            let a = &edge["attributes"];
            let style = s(a, "style");
            let theme = a[style].get("color").unwrap_or(&Value::Null);
            let fallback_theme = default_theme(style);
            let effective_theme = if theme.is_array() {
                theme
            } else {
                fallback_theme.as_ref().unwrap_or(&Value::Null)
            };
            if let Some((city, _)) = path_key(style, effective_theme) {
                needed.insert(city);
            }
            if style == "mtr-light-rail" {
                needed.insert("mtr");
            } else if style == "london-sandwich" {
                needed.insert("london-underground");
            }
            match effective_theme[0].as_str().unwrap_or("") {
                "tokyo" => {
                    needed.insert("tokyo");
                }
                "singapore" => {
                    needed.insert("singapore-mrt");
                }
                "shanghai" => {
                    needed.insert("shanghai");
                }
                _ => {}
            }
        }
    }
    needed.into_iter().collect()
}

#[derive(Default)]
pub(super) struct Store {
    pub(super) hk_facilities: bool,
    pub(super) sh_facilities: bool,
    packages: HashMap<City, Option<Value>>,
    icons: HashMap<&'static str, u64>,
    ids: HashMap<(City, usize), u64>,
}
impl Store {
    fn load(&mut self, city: City) -> Option<&Value> {
        self.packages
            .entry(city)
            .or_insert_with(|| package(city))
            .as_ref()
    }
    // Slot zero is the station style. Path slots follow the package's explicit resource keys.
    fn get(&mut self, city: City, slot: usize, project: &mut Value, next: &mut u64) -> Option<u64> {
        if let Some(&id) = self.ids.get(&(city, slot)) {
            return Some(id);
        }
        let pack = self.load(city)?.clone();
        let (field, index) = if slot == 0 {
            ("stationStyles", 0)
        } else {
            ("pathStyles", slot - 1)
        };
        let mut style = pack[field].get(index)?.clone();
        if slot == 0 {
            adapt_geometry(city, &mut style);
        }
        let id = take_id(next);
        identify(&mut style, &pack, id);
        project[field].as_array_mut().unwrap().push(style);
        self.ids.insert((city, slot), id);
        Some(id)
    }
    pub(super) fn recipe(&mut self, (city, slot): (City, usize)) -> Option<&Value> {
        self.load(city)?.get("pathStyles")?.get(slot - 1)
    }
    pub(super) fn path(&mut self, key: (City, usize), project: &mut Value, next: &mut u64) -> Option<u64> {
        self.get(key.0, key.1, project, next)
    }
    pub(super) fn bind(
        &mut self,
        node: &mut Value,
        kind: &str,
        a: &Value,
        project: &mut Value,
        next: &mut u64,
    ) -> bool {
        let (city, zoom, marker) = match kind {
            "bjsubway-basic" => (
                "beijing",
                56.,
                if a["open"] == false || a["construction"] == true {
                    "suspended"
                } else {
                    "local"
                },
            ),
            "bjsubway-int" => (
                "beijing",
                58.,
                if a["outOfStation"] == true {
                    "dashed"
                } else {
                    "transfer"
                },
            ),
            "chengdurt-basic" => (
                "chengdu",
                55.,
                match s(a, "stationType") {
                    "tram" => "tram",
                    "joint" => "joint",
                    _ => "stop",
                },
            ),
            "chengdurt-int" => ("chengdu", 50., "transfer"),
            "hzmetro-basic" => (
                "hangzhou",
                50.,
                match a["color"][1].as_str() {
                    Some("sx1") => "sx",
                    Some("hangzhouhainingintercityrail") => "hh",
                    _ => "normal",
                },
            ),
            "hzmetro-int" => ("hangzhou", 50., "hub"),
            "gzmtr-basic" | "foshan-metro-basic" | "gzmtr-int" | "gzmtr-int-2024" => (
                "guangzhou",
                55.,
                if a["tram"] == true {
                    "tram"
                } else if a["transfer"].is_null()
                    && super::numbering::code(&a["stationCode"]).is_empty()
                {
                    "plain"
                } else {
                    "auto"
                },
            ),
            "guangdong-intercity-rwy" => ("guangzhou", 55., "rail"),
            "mtr" => ("mtr", 50., ""),
            "london-tube-basic" | "london-tube-int" => (
                "london-underground",
                45.,
                match s(a, "stepFreeAccess") {
                    "platform" => "platform",
                    "train" => "train",
                    _ if kind.ends_with("-int") => "transfer",
                    _ => "stop",
                },
            ),
            "shmetro-basic" | "shmetro-osysi" => ("shanghai", 100., "circle"),
            "shmetro-basic-2020" => ("shanghai", 100., "tick"),
            "shmetro-int" => ("shanghai", 100., "transfer"),
            "shanghai-sub-rwy" | "sh-sub-rwy" => ("shanghai", 100., "city"),
            "mrt-basic" | "mrt-int" => (
                "singapore-mrt",
                51.,
                if a["isTram"] == true {
                    "lrt"
                } else if kind == "mrt-int" {
                    "transfer"
                } else {
                    "auto"
                },
            ),
            "tokyo-metro-basic" | "tokyo-metro-int" => (
                "tokyo",
                55.,
                if kind.ends_with("-int") {
                    "hub"
                } else {
                    "auto"
                },
            ),
            "njmetro-basic" | "njmetro-int" | "nanjing-metro-basic" | "nanjing-metro-int" => (
                "nanjing",
                50.,
                if kind.ends_with("-int") {
                    "transfer"
                } else {
                    "stop"
                },
            ),
            _ => return false,
        };
        let Some(id) = self.get(city, 0, project, next) else {
            return false;
        };
        let zoom = (zoom * n(a, "scale", 1.)).clamp(40., 180.);
        let angle = (n(a, "rotate", 0.) + 180.).rem_euclid(360.) - 180.;
        let mut side = match (s(a, "nameOffsetX"), s(a, "nameOffsetY")) {
            ("left", "top") => "ul",
            ("right", "top") => "ur",
            ("left", "bottom") => "dl",
            ("right", "bottom") => "dr",
            ("left", _) => "left",
            ("right", _) => "right",
            (_, "top") => "up",
            (_, "bottom") => "down",
            _ => "auto",
        };
        if kind == "london-tube-basic" {
            side = ["up", "ur", "right", "dr", "down", "dl", "left", "ul"]
                [(angle.rem_euclid(360.) / 45.).round() as usize % 8];
        }
        if matches!(city, "mtr" | "shanghai") {
            side = match side {
                "ul" | "dl" => "left",
                "ur" | "dr" => "right",
                v => v,
            };
        }
        let mut params = json!({"side":side});
        if !marker.is_empty() {
            params["kind"] = json!(marker)
        }
        // labelScale carries the RMP text scale. Cancel the independent marker
        // zoom here so that the renderer does not apply the scale twice.
        let size = super::labels::MAIN_SIZE;
        if city != "shanghai" {
            params["subSz"] = json!((super::labels::SECONDARY_SIZE * 100. / zoom).clamp(4., 100.));
            params["zoom"] = json!(zoom);
            params["mainSz"] = json!((size * 100.
                / zoom
                / if city == "guangzhou" && marker == "tram" {
                    0.74
                } else {
                    1.
                })
            .clamp(6., 100.));
        } else {
            params["sizeMain"] = json!(size);
            params["sizeSub"] = json!(6.67);
        }
        match city {
            "chengdu" => {
                params["direction"] = json!(if s(a, "direction") == "vertical" {
                    "vert"
                } else {
                    "flat"
                });
                params["dot"] = json!(6.0);
                if marker == "joint" {
                    let rotation = s(a, "rotation")
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .unwrap_or_else(|| n(a, "rotation", 0.));
                    params["jointTurn"] = json!(
                        (rotation
                            + if a["direction"] == "vertical" {
                                270.
                            } else {
                                180.
                            })
                        .rem_euclid(360.)
                            - 180.
                    );
                }
                if marker == "transfer" {
                    params["length"] = json!(64);
                    params["thick"] = json!(32);
                    params["boldSz"] = json!(21);
                    params["gap"] = json!(4);
                }
            }
            "shanghai" => {
                // RMP paints a 2.5-unit white stroke behind Shanghai names.
                // Keep this resettable on imported nodes, outside the package.
                node["labelHaloOpacity"] = json!(1.);
                node["labelHaloWidth"] = json!(4. * 2.5 / 12.67);
                node["labelHaloColor"] = json!("#ffffff");
                if kind == "shmetro-int" {
                    params["pillWidth"] = json!(n(a, "width", 13.).clamp(1., 500.));
                    params["pillHeight"] = json!(n(a, "height", 10.).clamp(1., 500.));
                }
                if marker != "circle" {
                    params["absoluteTurn"] = json!(true);
                    params["turn"] = json!(angle);
                }
            }
            "tokyo" if kind == "tokyo-metro-int" => {
                params["arrange"] = json!(if a["align"] == "vertical" {
                    "stack"
                } else {
                    "row"
                });
            }
            "nanjing" if a["rotate"].is_number() => {
                params["turn"] = json!(angle);
                params["bearing"] = json!("flat");
            }
            "hangzhou" if marker == "hub" => {
                params["turn"] = json!(angle);
                params["size"] = json!(80);
            }
            "guangzhou" if kind.starts_with("gzmtr-int") => {
                params["arrange"] = json!(if n(a, "columns", 1.) > 1. {
                    "pair"
                } else {
                    "stack"
                });
            }
            "mtr" => {
                params["axis"] = json!(match (angle.rem_euclid(180.) / 45.).round() as i32 % 4 {
                    0 => "h",
                    1 => "fall",
                    2 => "v",
                    _ => "rise",
                })
            }
            _ => {}
        }
        node["stationStyleId"] = json!(id);
        node["clusterStyleId"] = json!(id);
        node["styleParams"] = params;
        node["noLeader"] = json!(true);
        true
    }
}

fn identify(style: &mut Value, pack: &Value, id: u64) {
    let name = &pack["meta"]["packageName"];
    style["id"] = json!(id);
    style["stylePackage"] = json!({"id":format!("rails:{}",name.as_str().unwrap()),"name":pack["name"],"i18n":pack["i18n"],"description":pack["meta"]["description"],"packageName":name,"version":pack["meta"]["version"]});
}
pub(super) fn jr(id: u64) -> Option<Value> {
    let pack = package("jr-east")?;
    let mut style = pack["stationStyles"].get(0)?.clone();
    identify(&mut style, &pack, id);
    Some(style)
}

// Some RMP components omit the route palette entirely.
pub(super) fn default_theme(style: &str) -> Option<Value> {
    Some(match style {
        "mrt-sentosa-express" => json!(["singapore", "sentosa", "#000000", "#ffffff"]),
        "gd-intercity-rwy" => json!(["guangzhou", "ir", "#2559a8", "#ffffff"]),
        "london-tube-10-min-walk" => json!(["rmp", "walk", "#000000", "#ffffff"]),
        "chengdurt-outside-fare-gates" => {
            json!(["rmp", "outside-fare-gates", "#b4b4b5", "#ffffff"])
        }
        "mtr-paid-area" => json!(["rmp", "mtr-paid-area", "#000000", "#ffffff"]),
        "mtr-unpaid-area" => json!(["rmp", "mtr-unpaid-area", "#000000", "#ffffff"]),
        "london-tube-internal-int" => {
            json!(["rmp", "london-tube-internal-int", "#000000", "#ffffff"])
        }
        "jr-east-single-color" => json!(["tokyo", "jy", "#9ACD32", "#000000"]),
        "jr-east-single-color-pattern" => json!(["tokyo", "jy", "#9ACD32", "#000000"]),
        _ => return None,
    })
}

pub(super) fn path_key(style: &str, theme: &Value) -> Option<(City, usize)> {
    let palette = theme[0].as_str().unwrap_or("").to_ascii_lowercase();
    let palette = palette.as_str();
    let line = theme[1].as_str().unwrap_or("").to_ascii_lowercase();
    let line = line.as_str();
    Some(match style {
        "bjsubway-tram" => ("beijing", 1),
        "bjsubway-single-color" => ("beijing", 2),
        "gd-intercity-rwy" => ("guangzhou", 1),
        "chongqingrt-line-badge"
            if matches!(palette, "guangzhou" | "foshan") && line.starts_with('t') =>
        {
            ("guangzhou", 2)
        }
        "gzmtr-loop" => ("guangzhou", 3),
        "chengdurt-outside-fare-gates" => ("chengdu", 3),
        "mtr-light-rail" if palette == "hongkong" => ("mtr", 1),
        "mtr-race-days" | "mtr-race-day" => ("mtr", 3),
        "mtr-paid-area" => ("mtr", 4),
        "mtr-unpaid-area" => ("mtr", 5),
        "jr-east-single-color" => ("jr-east", 1),
        "jr-east-single-color-pattern" => ("jr-east", 2),
        "sh-sub-rwy" => ("shanghai", 2),
        "mrt-sentosa-express" => ("singapore-mrt", 3),
        "mrt-under-constr" | "mrt-under-construction" => ("singapore-mrt", 5),
        "london-sandwich" => (
            "london-underground",
            match line {
                "dlr" => 1,
                "elizabeth" => 2,
                "trams" => 3,
                "lolib" => 4,
                "lolio" => 5,
                "lomil" => 6,
                "losuf" => 7,
                "lowea" => 8,
                "lowin" => 9,
                _ => return None,
            },
        ),
        "london-dangleway" | "london-ifs-cloud-cable-car" => ("london-underground", 10),
        "london-rail" => (
            "london-underground",
            match line {
                "thameslink" => 11,
                "district" => 12,
                _ => return None,
            },
        ),
        "london-tube-10-min-walk" => ("london-underground", 13),
        "london-tube-internal-int" => ("london-underground", 14),
        "single-color" => match (palette, line) {
            (
                "london",
                "dlr" | "elizabeth" | "trams" | "lolib" | "lolio" | "lomil" | "losuf" | "lowea"
                | "lowin",
            ) => return path_key("london-sandwich", theme),
            ("london", "emirates" | "ifs") => ("london-underground", 10),
            ("london", "thameslink") => ("london-underground", 11),
            ("hongkong", "sz") => ("mtr", 2),
            ("hongkong", id) if id.starts_with("lr") => ("mtr", 1),
            ("guangzhou", "gdcj" | "ir") => ("guangzhou", 1),
            ("guangzhou" | "foshan", "thz1" | "thp1" | "thp2" | "tnh1" | "tgm1") => {
                ("guangzhou", 2)
            }
            ("guangzhou", "gz11") => ("guangzhou", 3),
            ("shanghai", "airport" | "jiamin" | "nanhui" | "shifanqu" | "nanfeng") => {
                ("shanghai", 2)
            }
            ("chengdu", "cds3" | "zyl") => ("chengdu", 1),
            ("chengdu", "t2") => ("chengdu", 2),
            (_, "hangzhouhainingintercityrail") => ("hangzhou", 1),
            ("shaoxing" | "hangzhou", "sx1") => ("hangzhou", 2),
            ("shanghai", id)
                if id == "pjl"
                    || id
                        .strip_prefix("sh")
                        .is_some_and(|n| n.parse::<u16>().is_ok()) =>
            {
                ("shanghai", 1)
            }
            ("shanghai", "maglev" | "smt") => ("shanghai", 3),
            ("shanghai", "jsr") => ("shanghai", 4),
            ("singapore", "bp" | "sk" | "pg" | "lrt") => ("singapore-mrt", 1),
            ("singapore", "cg") => ("singapore-mrt", 2),
            ("singapore", "sentosa") => ("singapore-mrt", 3),
            ("singapore", "cable") => ("singapore-mrt", 4),
            ("nanjing", v) => (
                "nanjing",
                match v.trim_start_matches("nj") {
                    "s1" => 1,
                    "s2" => 2,
                    "s3" => 3,
                    "s6" => 4,
                    "s7" => 5,
                    "s8" => 6,
                    "s9" => 7,
                    _ => return None,
                },
            ),
            _ => return None,
        },
        _ => return None,
    })
}

impl Store {
    pub(super) fn facility(&mut self, kind: &str, p: &mut Value, next: &mut u64) -> Option<u64> {
        let (city, key) = match kind {
            "hsr" if self.hk_facilities => ("mtr", "mtr.icon.fast"),
            "hsr_hk" => ("mtr", "mtr.icon.fast"),
            "airport_hk" => ("mtr", "mtr.icon.air"),
            "ngong_ping_360" => ("mtr", "mtr.icon.cable"),
            "disney_hk" => ("mtr", "mtr.icon.disney"),
            "airport_2024" if self.sh_facilities => ("shanghai", "shanghai.icon.air"),
            "railway_2024" if self.sh_facilities => ("shanghai", "shanghai.icon.rail"),
            "airport_shanghai" | "airport_sh" => ("shanghai", "shanghai.icon.air"),
            "railway_shanghai" | "railway_sh" => ("shanghai", "shanghai.icon.rail"),
            "maglev" => ("shanghai", "shanghai.icon.maglev"),
            _ => return None,
        };
        if let Some(&id) = self.icons.get(key) {
            return Some(id);
        }
        let pack = self.load(city)?.clone();
        let mut icon = pack["icons"].get(key)?.clone();
        let id = take_id(next);
        identify(&mut icon, &pack, id);
        icon["width"] = json!(17);
        p["icons"].as_array_mut().unwrap().push(icon);
        self.icons.insert(key, id);
        Some(id)
    }
}

// The Shanghai pack uses a ten-unit grid and angles relative to the line.
// RMP stores absolute rotations and explicit interchange dimensions.
fn adapt_geometry(city: City, style: &mut Value) {
    match city {
        "shanghai" => {
            style["params"].as_array_mut().unwrap().extend([
                json!({"key":"absoluteTurn","type":"bool","default":false,"label":"绝对角度","i18n":{"en":{"label":"Absolute rotation"},"zh-TW":{"label":"絕對角度"},"ja":{"label":"絶対角度"}}}),
                json!({"key":"pillWidth","type":"number","min":1,"max":500,"default":13,"label":"换乘站宽度","i18n":{"en":{"label":"Interchange width"},"zh-TW":{"label":"轉乘站寬度"},"ja":{"label":"乗換駅の幅"}}}),
                json!({"key":"pillHeight","type":"number","min":1,"max":500,"default":10,"label":"换乘站高度","i18n":{"en":{"label":"Interchange height"},"zh-TW":{"label":"轉乘站高度"},"ja":{"label":"乗換駅の高さ"}}}),
            ]);
            for var in style["let"].as_array_mut().unwrap() {
                var["expr"]=json!(match s(var,"name"){
                    "ang"=>"absoluteTurn ? turn : baseAngle + turn",
                    "sg"=>"!absoluteTurn && dot < -0.001 ? -1 : 1",
                    "spanPill"=>"stretch ? min(1000,cluster.span + 10 + extra) : ring ? 10 : pillWidth + extra",
                    "breadth"=>"stretch ? min(1000,10 + cluster.thickness) : ring ? 10 : pillHeight",
                    "tip"=>"cityStop ? 9.5 : 7.83",
                    _=>continue,
                });
            }
            for layer in style["layers"].as_array_mut().unwrap() {
                if layer["id"] == "transfer" {
                    layer["strokeWidth"] = json!(1.);
                    continue;
                }
                for key in ["width", "height"] {
                    if let Some(v) = layer[key].as_f64() {
                        layer[key] = json!(v / 2.);
                    }
                }
                for key in ["x", "y"] {
                    if let Some(expr) = layer[key].as_str() {
                        layer[key] = json!(format!("{expr} / 2"));
                    }
                }
            }
        }
        "chengdu" => {
            style["params"].as_array_mut().unwrap().push(json!({"key":"jointTurn","type":"number","min":-180,"max":180,"default":0,"label":"双圆方向","i18n":{"en":{"label":"Paired circle angle"},"zh-TW":{"label":"雙圓方向"},"ja":{"label":"二連駅の角度"}}}));
            for var in style["let"].as_array_mut().unwrap() {
                if var["name"] == "jointAxis" {
                    var["expr"] = json!("grouped && cluster.span > 1 ? cluster.axis : jointTurn");
                }
            }
        }
        _ => {}
    }
}

// Palette IDs alone do not distinguish a JR map from a subway map showing JR
// as a secondary service. Inspect only this connected component's stations.
pub(super) fn component_key(
    theme: &Value,
    component: &[u64],
    nodes: &[Value],
) -> Option<(City, usize)> {
    let city = theme[0].as_str()?;
    let line = theme[1].as_str()?;
    if city == "shanghai" && line == "jsr" {
        return component
            .iter()
            .any(|&id| {
                let kind = s(&nodes[id as usize - 1]["attributes"], "type");
                kind.starts_with("shmetro-") || matches!(kind, "shanghai-sub-rwy" | "sh-sub-rwy")
            })
            .then_some(("shanghai", 4));
    }
    if !matches!(city, "tokyo" | "singapore") {
        return None;
    }
    let mut metro = false;
    let mut branch = false;
    for &id in component {
        let a = &nodes[id as usize - 1]["attributes"];
        let kind = s(a, "type");
        match kind {
            "tokyo-metro-basic" | "tokyo-metro-int" => metro = true,
            "jr-east-basic" | "jr-east-imp" => return None,
            "mrt-basic" if city == "singapore" => {
                if a[kind]["isTram"] == true {
                    return Some(("singapore-mrt", 1));
                }
                match s(&a[kind], "lineCode") {
                    "CG" => branch = true,
                    "EW" => return None,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if city == "singapore" {
        return branch.then_some(("singapore-mrt", 2));
    }
    if !metro {
        return None;
    }
    Some((
        "tokyo",
        match line {
            "jy" => 1,
            "jk" | "jb" | "jc" | "jo" | "ju" | "jt" | "ja" | "js" | "jj" | "jl" | "je" | "jh"
            | "jm" | "jn" | "ji" | "uen-tyo" => 2,
            "ty" | "mg" | "dt" | "om" | "ik" | "tm" | "kd" | "sg" | "si" | "ss" | "sk" | "sw"
            | "st" | "sy" | "ts" | "ti" | "tn" | "td" | "tj" | "ks" | "ksnrt" | "oh" | "ko"
            | "in" | "kk" | "so" => 3,
            "sa" => 4,
            "nt" => 5,
            _ => return None,
        },
    ))
}
