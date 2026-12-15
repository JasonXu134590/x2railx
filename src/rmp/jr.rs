// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
//! One shared JR East style per map. Source geometry is stored on each station.
use super::{n, s};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Stations<'a> {
    sources: HashMap<u64, (&'a str, &'a Value)>,
    id: Option<u64>,
    platforms: Vec<Value>,
    label_only: bool,
    minimum: bool,
    inline: bool,
}

impl<'a> Stations<'a> {
    pub(super) fn register(
        &mut self,
        node_id: u64,
        kind: &'a str,
        attrs: &'a Value,
        next: &mut u64,
    ) -> bool {
        if !matches!(kind, "jr-east-basic" | "jr-east-imp") {
            return false;
        }
        self.id.get_or_insert_with(|| super::take_id(next));
        self.sources.insert(node_id, (kind, attrs));
        true
    }

    fn bind(&mut self, node: &mut Value, kind: &str, a: &Value, next: &mut u64, connected: bool) {
        let id = self.id.unwrap();
        let original = [
            node["position"][0].as_f64().unwrap(),
            node["position"][1].as_f64().unwrap(),
        ];
        let hub = a["mostImportant"] == true;
        let local = kind == "jr-east-basic" && a["important"] != true && !hub;
        let side = match (s(a, "nameOffsetY"), s(a, "nameOffsetX")) {
            ("top", _) => "up",
            ("bottom", _) => "down",
            (_, "left") => "left",
            (_, "right") => "right",
            (_, "middle") => "down",
            _ if local => "right",
            _ => "left",
        };
        // RMP has 5-unit lines and roughly 10/15-unit labels.
        let zoom = if hub { 82. } else { 75. };
        let mut params = json!({"kind":if hub{"hub"}else if local{"local"}else{"transfer"},
            "direction":if a["textVertical"]==true{"v"}else{"h"},"side":side,
            "zoom":zoom,"pitch":100,"subSize":500./zoom});
        if local {
            if a["textOneLine"] == true {
                self.inline = true;
                params["sameRow"] = json!(true);
                // nameW excludes surrounding whitespace, even when the renderer preserves it.
                let name = s(node, "name");
                let padding: f64 = name
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .chain(
                        name.trim_start()
                            .chars()
                            .rev()
                            .take_while(|c| c.is_whitespace()),
                    )
                    .map(|c| match c {
                        '　' => 1.,
                        ' ' => 0.28,
                        _ => 0.,
                    })
                    .sum();
                if padding > 0. {
                    params["pad"] = json!(padding.min(50.));
                }
            }
            params["diameter"] = json!(4);
            params["edge"] = json!(0.35);
            let mut tracks: Vec<_> = a["lines"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .filter_map(Value::as_f64)
                        .take(16)
                        .map(|v| v.clamp(-200., 200.))
                        .collect()
                })
                .unwrap_or_else(|| vec![-1., 0., 1.]);
            let angle = n(a, "rotate", 0.).rem_euclid(360.);
            let (sin, cos) = match angle {
                0. => (0., 1.),
                90. => (1., 0.),
                180. => (0., -1.),
                270. => (-1., 0.),
                _ => angle.to_radians().sin_cos(),
            };
            let axis = match side {
                "left" => -cos,
                "right" => cos,
                "up" => -sin,
                _ => sin,
            };
            let extent = tracks.iter().map(|v| 5. * v * axis).fold(0., f64::max);
            let vertical = a["textVertical"] == true;
            let mut gap = 2. + extent + if vertical { 0.5 } else { 0. };
            // RMP staggers successive lines by one em on diagonal tracks.
            if matches!(angle % 180., 45. | 135.) {
                params["slope"] = json!(if angle % 180. == 45. { -1 } else { 1 });
                gap += match side {
                    "up" | "down" if vertical => 5.,
                    "up" | "down" => 2.5,
                    _ => (3.5 + extent) * std::f64::consts::SQRT_2,
                };
            }
            params["gap"] = json!((gap * 100. / zoom).min(50.));
            // Keep the source ID at the centre whenever possible. Some RMP
            // stations have a label between tracks and no dot at the origin.
            let point = |v: f64| json!([original[0] + 5. * v * cos, original[1] + 5. * v * sin]);
            let primary = tracks.iter().position(|&v| v == 0.).or_else(|| {
                if connected {
                    return None;
                }
                tracks
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                    .map(|(i, _)| i)
            });
            if !tracks.is_empty() && (tracks.len() > 1 || primary.is_none()) {
                node["separateCluster"] = json!(true);
            }
            if let Some(i) = primary {
                let v = tracks.remove(i);
                if v != 0. {
                    node["position"] = point(v);
                    params["shiftX"] = json!(-5. * v * cos * 100. / zoom);
                    params["shiftY"] = json!(-5. * v * sin * 100. / zoom);
                }
            } else {
                // A connected label-only anchor must not bend its source line.
                self.label_only = true;
                params["showDot"] = json!(false);
            }
            for v in tracks {
                let mut platform = json!({
                    "id":super::take_id(next), "position":point(v), "station":true,
                    "name":"", "secondaryName":"", "visible":node["visible"],
                    "stationStyleId":id, "separateCluster":true, "noLeader":true,
                    "styleParams":{"kind":"local","diameter":4,"edge":0.35,"zoom":zoom}
                });
                if let Some(layer) = node.get("layer") {
                    platform["layer"] = layer.clone();
                }
                self.platforms.push(platform);
            }
        } else {
            let corner = match (side, s(a, "nameOffsetX")) {
                ("up" | "down", "left") => -1,
                ("up" | "down", "right") => 1,
                _ => 0,
            };
            if corner != 0 {
                params["corner"] = json!(corner);
            }
            params["gap"] = json!(if corner != 0 {
                0.35
            } else if hub {
                150. / zoom
            } else {
                100. / zoom
            });
            let min = n(a, "minLength", 0.).clamp(0., 300.);
            if min > 0. {
                self.minimum = true;
                params["minLength"] = json!(min * if hub { 1.5 } else { 1. });
            }
        }
        // Precise placement applies to the external text, never to the centered white name.
        if let Some(p) = a.get("preciseNameOffsets").filter(|v| v.is_object()) {
            let part = if local { "main" } else { "secondary" };
            for (i, key) in ["x", "y"].iter().enumerate() {
                if let Some(v) = p[*key].as_f64() {
                    let delta = node["position"][i].as_f64().unwrap() - original[i];
                    node["stationLabelOverrides"][format!("{part}/offset/{i}")] =
                        json!((v - delta).clamp(-10000., 10000.));
                }
            }
            if let Some(anchor) = p["anchor"].as_str() {
                node["stationLabelOverrides"][format!("{part}/anchor/0")] = json!(match anchor {
                    "start" | "right" => 1,
                    "end" | "left" => -1,
                    _ => 0,
                });
            }
        }
        node["stationStyleId"] = json!(id);
        node["styleParams"] = params;
        // A manual zero offset overrides the adaptive anchor on local stations.
        if !local {
            node["labelOffset"] = json!([0, 0]);
        }
        node["noLeader"] = json!(true);
    }

    pub(super) fn finish(
        mut self,
        project: &mut Value,
        positions: &mut HashMap<u64, (f64, f64)>,
        next: &mut u64,
    ) {
        let Some(id) = self.id else { return };
        // Include stops recovered from straight spans, not only explicit RMP edges.
        let connected: HashSet<_> = ["paths", "interchanges"]
            .into_iter()
            .flat_map(|key| project[key].as_array().into_iter().flatten())
            .flat_map(|item| item["nodeIds"].as_array().into_iter().flatten())
            .filter_map(Value::as_u64)
            .collect();
        let sources = std::mem::take(&mut self.sources);
        for node in project["nodes"].as_array_mut().unwrap() {
            let node_id = node["id"].as_u64().unwrap();
            if let Some(&(kind, attrs)) = sources.get(&node_id) {
                self.bind(node, kind, attrs, next, connected.contains(&node_id));
                positions.insert(
                    node_id,
                    (
                        node["position"][0].as_f64().unwrap(),
                        node["position"][1].as_f64().unwrap(),
                    ),
                );
            }
        }
        let Some(mut style) = super::store::jr(id) else {
            return;
        };
        // Additional dots are editable stations, not inferred stops on any
        // line that happens to cross them. Add after source route reconstruction.
        for station in self.platforms {
            let p = &station["position"];
            positions.insert(
                station["id"].as_u64().unwrap(),
                (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()),
            );
            project["nodes"].as_array_mut().unwrap().push(station);
        }
        if self.label_only {
            style["params"].as_array_mut().unwrap().push(json!({
                "key":"showDot","i18n":{"en":{"label":"Show circle"},"ja":{"label":"白丸を表示"},"zh-TW":{"label":"顯示白圈"}},"label":"显示白圈","type":"bool","default":true,"visibleWhen":"!plate"
            }));
            let dot = style["layers"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|l| l["id"] == "dot")
                .unwrap();
            dot["opacity"] = json!("=showDot ? 1 : 0");
        }
        let params = style["params"].as_array_mut().unwrap();
        params.extend([
            json!({"key":"slope","i18n":{"en":{"label":"Diagonal stagger"},"ja":{"label":"斜線上のずらし量"},"zh-TW":{"label":"斜線錯位"}},"label":"斜线错位","type":"number","default":0,"min":-1,"max":1,"advanced":true,"visibleWhen":"!plate"}),
            json!({"key":"corner","i18n":{"en":{"label":"Secondary name horizontal position"},"ja":{"label":"副駅名の水平位置"},"zh-TW":{"label":"副站名水平位置"}},"label":"副站名水平位置","type":"number","default":0,"min":-1,"max":1,"step":1,"advanced":true,"visibleWhen":"plate && dy != 0"}),
        ]);
        if self.inline {
            params.extend([
                json!({"key":"sameRow","i18n":{"en":{"label":"Names on one line"},"ja":{"label":"主駅名と副駅名を同じ行に表示"},"zh-TW":{"label":"主副站名同行"}},"label":"主副站名同行","type":"bool","default":false,"visibleWhen":"!plate && !vert && dx != 0"}),
                json!({"key":"pad","i18n":{"en":{"label":"Name padding (characters)"},"ja":{"label":"駅名の余白（文字数）"},"zh-TW":{"label":"站名留白（字）"}},"label":"站名留白（字）","type":"number","default":0,"min":0,"max":50,"advanced":true,"visibleWhen":"inlineSub"}),
            ]);
        }
        if self.minimum {
            params.push(json!({"key":"minLength","i18n":{"en":{"label":"Minimum plate length"},"ja":{"label":"背景の最小長"},"zh-TW":{"label":"底板最小長度"}},"label":"底板最小长度","type":"number","default":0,"min":0,"max":450,"advanced":true,"visibleWhen":"plate"}));
        }
        // Keep direction, pitch and station names live in the shared recipe.
        let vars = style["let"].as_array_mut().unwrap();
        for var in vars.iter_mut() {
            var["expr"]=json!(match s(var,"name"){
                "sz"=>"(hub ? 18.3 : 13.33333333333333) * u",
                "shortAxis"=>"sz * (rows + 0.1)",
                // RMP measures the vertical minimum before subtracting half an em.
                "length" if self.minimum=>"max(minLength - (vert ? sz / 2 : 0), longAxis + (vert ? 0.1 : 0.7) * sz + extra * u)",
                "length"=>"longAxis + (vert ? 0.1 : 0.7) * sz + extra * u",
                "textH"=>"nameLines > 0 ? (vert ? longAxis : rows * sz) : 0",
                "sy"=>"plate ? dy * (h / 2 + gap * u) + shiftY * u : my + below * ((dx == 0 ? 1 : 0.5) * textH + 1.25 * u)",
                _=>continue,
            });
        }
        vars.extend([
            json!({"name":"slant","expr":"plate ? 0 : slope * sz"}),
            json!({"name":"inlineSub","expr":if self.inline {"sameRow && !plate && !vert && dx != 0"} else {"false"}}),
        ]);
        for part in ["main", "secondary"] {
            let label = &mut style["label"][part];
            label["weight"] = json!("400");
            label["font"] = json!("Arial");
            label["trimLines"] = json!(false);
        }
        let main = &mut style["label"]["main"];
        main["lineHeight"] = json!("=sz");
        main["lineShift"] = json!("=vert ? -slant : slant");
        main["offset"][1] = json!("=plate ? sz * 0.1 : my");
        let sub = &mut style["label"]["secondary"];
        sub["lineHeight"] = json!("=sub");
        sub["lineShift"] = json!("=slant * 0.353553 * (rotSub ? dy : 1)");
        sub["anchor"] = json!([
            "=rotSub ? -dy : (plate && dy != 0 ? corner : dx)",
            "=rotSub ? subX : (inlineSub ? 0 : (plate ? dy : below))"
        ]);
        let horizontal = if self.inline {
            "(inlineSub ? mx + dx * (longAxis + sz * pad + 2 * u) : sx)"
        } else {
            "sx"
        };
        sub["offset"]=json!([
            format!("=rotSub ? mx + subX * (rows * sz / 2 + 2 * u) : (plate && dy != 0 ? corner * (w / 2 + gap * u) + shiftX * u : {horizontal})"),
            "=rotSub ? my - rows * subX * slant / 2 : (inlineSub ? my : sy)"
        ]);
        project["stationStyles"].as_array_mut().unwrap().push(style);
    }
}
