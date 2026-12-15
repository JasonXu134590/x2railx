// SPDX-License-Identifier: GPL-3.0-only
use serde_json::{json, Value};
use x2railx::{rmp, storage::railx};
fn station(key: &str, kind: &str, x: i32, attrs: Value) -> Value {
    json!({"key":format!("stn_{key}"),"attributes":{"x":x,"y":0,"type":kind,(kind):attrs}})
}
fn edge(from: &str, to: &str, style: &str, code: &str) -> Value {
    json!({"key":format!("{from}-{to}"),"source":format!("stn_{from}"),"target":format!("stn_{to}"),"attributes":{"type":"simple","style":style,(style):{"color":["guangzhou",code,"#112233","#fff"]}}})
}
fn load_store(source: &Value) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../Railability-Website/docs/public/store/packages");
    for city in rmp::store::detect_required_packages(source) {
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{city}.rails"))) {
            rmp::store::register_package(city, &text).unwrap();
        }
    }
}
fn import(nodes: Vec<Value>, edges: Vec<Value>) -> Value {
    let source = json!({"graph":{"nodes":nodes,"edges":edges}});
    load_store(&source);
    let p = rmp::import_rmp(&source, "not-a-city.json").unwrap().project;
    assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
    p
}

#[test]
fn mixed_map_binds_one_style_per_package_without_importing_unused_resources() {
    let cases = [
        ("bjsubway-int", "beijing"),
        ("chengdurt-basic", "chengdu"),
        ("mtr", "mtr"),
        ("mrt-basic", "singapore-mrt"),
        ("tokyo-metro-int", "tokyo"),
        ("hzmetro-int", "hangzhou"),
        ("shmetro-basic-2020", "shanghai"),
        ("njmetro-int", "nanjing"),
        ("london-tube-basic", "london-underground"),
        ("gzmtr-int-2024", "guangzhou"),
        ("jr-east-imp", "jr-east"),
        ("bjsubway-basic", "beijing"),
    ];
    let p = import(
        cases
            .iter()
            .enumerate()
            .map(|(i, (k, _))| {
                station(&i.to_string(), k, i as i32 * 80, json!({"names":["A","B"]}))
            })
            .collect(),
        vec![],
    );
    let styles = p["stationStyles"].as_array().unwrap();
    assert_eq!(styles.len(), 11);
    for (i, (_, city)) in cases.iter().enumerate() {
        let n = &p["nodes"][i];
        let st = styles
            .iter()
            .find(|x| x["id"] == n["stationStyleId"])
            .unwrap();
        assert_eq!(
            st["stylePackage"]["packageName"],
            format!("railability.{city}")
        );
        assert_eq!(st["schema"], 2);
        assert!(st["resourceKey"].is_string());
        assert!(st["stylePackage"]["version"].is_string());
    }
    assert_eq!(p["icons"], json!([]));
    assert_eq!(p["pathStyles"], json!([]));
}

#[test]
fn detached_guangzhou_plate_prefers_route_id_over_equal_color() {
    let base = |name| json!({"names":[name,""],"color":["other","other","#ffffff","#fff"]});
    let p = import(
        vec![
            station("a", "gzmtr-basic", 0, base("A")),
            station("hub", "gzmtr-basic", 50, base("Hub")),
            station("b", "gzmtr-basic", 100, base("B")),
            station(
                "overlay",
                "gzmtr-int-2024",
                54,
                json!({"names":["",""],"transfer":[[["guangzhou","gz2","#112233","#fff","2","08"],["guangzhou","gz1","#112233","#fff",1,"03"]]]}),
            ),
        ],
        vec![
            edge("a", "hub", "single-color", "gz1"),
            edge("hub", "b", "single-color", "gz2"),
        ],
    );
    assert_eq!(p["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(p["nodes"][1]["name"], "Hub");
    for l in p["paths"].as_array().unwrap() {
        let num = &l["numbering"];
        let first = l["nodeIds"].as_array().unwrap().contains(&json!(1));
        assert_eq!(num["prefix"], if first { "1" } else { "2" });
        assert_eq!(num["numbers"]["2"], if first { "03" } else { "08" });
    }
}

#[test]
fn mtr_icons_are_deduplicated_and_tube_walk_keeps_its_topology() {
    let mut nodes = vec![
        station("a", "london-tube-basic", 0, json!({"names":["A"]})),
        station("b", "london-tube-int", 55, json!({"names":["B"]})),
        station("c", "london-tube-int", 120, json!({"names":["C"]})),
    ];
    for i in 0..2 {
        nodes.push(json!({"key":format!("misc_node_{i}"),"attributes":{"type":"facilities","x":10,"y":20,"facilities":{"type":"disney_hk"}}}));
    }
    let p = import(
        nodes,
        vec![
            edge("a", "b", "london-tube-internal-int", ""),
            edge("b", "c", "london-tube-10-min-walk", ""),
        ],
    );
    assert_eq!(p["interchanges"][0]["connectionType"], 0);
    assert_eq!(p["interchanges"][1]["connectionType"], 1);
    assert_eq!(p["icons"].as_array().unwrap().len(), 1);
    assert_eq!(p["icons"][0]["resourceKey"], "mtr.icon.disney");
    assert_eq!(p["annotations"][0]["iconId"], p["annotations"][1]["iconId"]);
}

#[test]
#[ignore = "requires the sibling Examples/rmp_projects worktree"]
fn reference_projects_keep_editable_store_resources() {
    let cases = [
        ("shanghai", "shanghai", "shanghai.line.4"),
        ("beijing", "beijing", "beijing.line.1"),
        ("chengdu", "chengdu", "chengdu.line.tram"),
        ("guangzhou", "guangzhou", "guangzhou.line.3"),
        ("hangzhou", "hangzhou", "hangzhou.line.2"),
        ("hiroshimaelectricrailway", "jr-east", "jr-east.line.1"),
        ("hongkong", "mtr", "mtr.line.3"),
        ("jreasttokyosuburbs", "jr-east", "jr-east.line.2"),
        ("london", "london-underground", "lu.line.dlr"),
    ];
    for (file, city, line) in cases {
        let data = std::fs::read(format!("../Examples/rmp_projects/{file}.json")).unwrap();
        let p = x2railx::import(&data, "renamed.json").unwrap().project;
        assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
        let ss = p["stationStyles"].as_array().unwrap();
        let st = ss
            .iter()
            .find(|s| s["stylePackage"]["packageName"] == format!("railability.{city}"))
            .unwrap();
        let nodes = p["nodes"].as_array().unwrap();
        assert!(
            nodes
                .iter()
                .filter(|n| n["stationStyleId"] == st["id"])
                .count()
                > 75,
            "{file}"
        );
        let paths = p["paths"].as_array().unwrap();
        let ls = p["pathStyles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["resourceKey"] == line)
            .unwrap();
        assert!(paths
            .iter()
            .chain(p["pathOverrides"].as_array().unwrap())
            .any(|path| path["styleId"] == ls["id"]));
        if file == "shanghai" {
            assert_eq!(st["label"]["haloOpacity"], 0);
            assert!(nodes
                .iter()
                .filter(|n| n["stationStyleId"] == st["id"])
                .all(|n| n["labelHaloOpacity"] == 1.0));
            for key in ["shanghai.line.1", "shanghai.line.2", "shanghai.line.4"] {
                assert!(p["pathStyles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["resourceKey"] == key));
            }
            assert!(p["pathStyles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["name"] != "中国铁路" && v["resourceKey"] != "shanghai.line.3"));
            for key in ["shanghai.icon.air", "shanghai.icon.rail"] {
                assert!(p["icons"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["resourceKey"] == key));
            }
            assert_eq!(
                nodes
                    .iter()
                    .filter(|n| n["stationStyleId"] == st["id"])
                    .count(),
                458
            );
        }
        if file == "guangzhou" {
            let top = paths
                .iter()
                .filter(|l| l["kind"] == "rail")
                .map(|l| l["layer"].as_f64().unwrap_or_default())
                .fold(0_f64, f64::max);
            let mut occupied = std::collections::HashSet::new();
            for node in nodes.iter().filter(|n| n["stationStyleId"] == st["id"]) {
                assert!(node["layer"].as_f64().unwrap_or_default() > top);
                assert!(
                    occupied.insert(node["position"].to_string()),
                    "duplicate {:?}",
                    node["name"]
                );
            }
            for name in ["沙涌", "磨碟沙", "江泰路", "大塘", "东莞西"] {
                let items = nodes
                    .iter()
                    .filter(|n| n["name"] == name)
                    .collect::<Vec<_>>();
                assert_eq!(items.len(), 1);
                assert!(paths
                    .iter()
                    .any(|l| l["nodeIds"].as_array().unwrap().contains(&items[0]["id"])));
            }
            let chebei = nodes.iter().find(|n| n["name"] == "车陂").unwrap()["id"].to_string();
            let mut numbers = paths
                .iter()
                .filter_map(|line| {
                    let num = &line["numbering"];
                    Some((num["prefix"].as_str()?, num["numbers"][&chebei].as_str()?))
                })
                .collect::<Vec<_>>();
            numbers.sort();
            assert_eq!(numbers, [("13", "22"), ("4", "23")]);
            assert!(nodes
                .iter()
                .any(|n| n["name"] == "体育西路" && n["styleParams"]["sharedCode"] == "3"));
        }
        if file == "hongkong" {
            assert!(p["icons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|ic| ic["resourceKey"] == "mtr.icon.disney"));
        }
    }
}

#[test]
fn same_palette_in_disconnected_networks_uses_local_components() {
    let mut links = vec![];
    for (from, to) in [("one", "two"), ("three", "four")] {
        let mut e = edge(from, to, "single-color", "jy");
        e["attributes"]["single-color"]["color"][0] = json!("tokyo");
        links.push(e);
    }
    let p = import(
        vec![
            station(
                "one",
                "tokyo-metro-int",
                0,
                json!({"names":["X"],"align":"vertical"}),
            ),
            station("two", "tokyo-metro-basic", 60, json!({"names":["Y"]})),
            station("three", "jr-east-basic", 120, json!({"names":["Z"]})),
            station("four", "jr-east-basic", 180, json!({"names":["W"]})),
        ],
        links,
    );
    assert_eq!(p["nodes"][0]["styleParams"]["arrange"], "stack");
    for line in p["paths"].as_array().unwrap() {
        if line["nodeIds"].as_array().unwrap().contains(&json!(1)) {
            assert_eq!(line["styleId"], p["pathStyles"][0]["id"]);
            assert_eq!(p["pathStyles"][0]["resourceKey"], "tokyo.line.1");
        } else {
            assert!(line["styleId"].is_null());
        }
    }
}

#[test]
fn station_properties_drive_layout_without_a_route_or_filename() {
    let cases = [
        ("mrt-basic", json!({"isTram":true}), "kind", json!("lrt")),
        (
            "shmetro-int",
            json!({"rotate":270,"width":37}),
            "turn",
            json!(-90.),
        ),
        ("shmetro-basic", json!({}), "kind", json!("circle")),
        (
            "shmetro-basic-2020",
            json!({"rotate":45}),
            "turn",
            json!(45.),
        ),
        ("mtr", json!({"rotate":90}), "axis", json!("v")),
        ("mtr", json!({"rotate":0}), "axis", json!("h")),
        (
            "chengdurt-basic",
            json!({"direction":"vertical","stationType":"joint","rotation":"45"}),
            "jointTurn",
            json!(135.),
        ),
    ];
    for (kind, mut attrs, key, expected) in cases {
        attrs["names"] = json!(["Unrelated"]);
        let p = import(vec![station("test", kind, 1234, attrs)], vec![]);
        assert_eq!(p["nodes"][0]["styleParams"][key], expected, "{kind}");
    }
}

#[test]
fn explicit_component_or_service_selects_store_style_on_unrelated_projects() {
    for (component, region, service, resource) in [
        ("single-color", "nanjing", "S8", "nanjing.line.6"),
        ("single-color", "singapore", "lrt", "sg.line.lrt"),
        ("single-color", "shanghai", "maglev", "shanghai.line.3"),
        ("single-color", "hongkong", "sz", "mtr.line.2"),
        ("single-color", "chengdu", "cds3", "chengdu.line.s3"),
        ("london-sandwich", "other", "loMil", "lu.line.mildmay"),
        (
            "jr-east-single-color-pattern",
            "custom",
            "custom",
            "jr-east.line.2",
        ),
        ("mrt-under-constr", "custom", "custom", "sg.line.work"),
    ] {
        let mut e = edge("a", "b", component, service);
        e["attributes"][component]["color"][0] = json!(region);
        let p = import(
            vec![
                station("a", "unknown-stop", 0, json!({"names":["X"]})),
                station("b", "unknown-stop", 80, json!({"names":["Y"]})),
            ],
            vec![e],
        );
        assert_eq!(p["pathStyles"][0]["resourceKey"], resource);
        assert_eq!(p["paths"][0]["styleId"], p["pathStyles"][0]["id"]);
        assert!(p["nodes"][0]["stationStyleId"].is_null());
    }
}

#[test]
fn guangzhou_helpers_are_resolved_before_collinear_recovery() {
    let make = |key, x, name, number: &str, layer| {
        let mut v = station(
            key,
            "gzmtr-basic",
            x,
            json!({"names":[name,""],"lineCode":if number.is_empty(){""}else{"7"},"stationCode":number,"nameOffsetX":"left","nameOffsetY":"middle","color":if number.is_empty(){json!(["other","other","#fff","#000"])}else{json!(["guangzhou","gz7","#112233","#fff"])}}),
        );
        v["attributes"]["zIndex"] = json!(layer);
        v
    };
    let mut line = edge("one", "two", "single-color", "gz7");
    line["attributes"]["zIndex"] = json!(8);
    let label = make("label", 20, "Example", "", -9);
    let alone = import(vec![label.clone()], vec![]);
    let p = import(
        vec![
            make("one", 0, "", "01", -4),
            make("two", 150, "Second", "02", 14),
            label,
            make("mask", 45, "", "", -3),
            make("real", 100, "Third", "03", -1),
        ],
        vec![line],
    );
    let nodes = p["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0]["name"], "Example");
    assert_eq!(
        nodes[0]["labelOffset"][0].as_f64().unwrap(),
        20. + alone["nodes"][0]["labelOffset"][0].as_f64().unwrap()
    );
    assert_eq!(nodes[1]["layer"], 14.);
    assert!(nodes.iter().all(|n| n["layer"].as_f64().unwrap() > 8.));
    assert_eq!(p["paths"][0]["nodeIds"].as_array().unwrap().len(), 3);
    assert_eq!(p["paths"][0]["numbering"]["numbers"]["5"], "03");
}
#[test]
fn ambiguous_or_connected_placeholders_are_not_silently_removed() {
    let make = |key, x, name, number: &str| {
        let mut n = station(
            key,
            "gzmtr-basic",
            x,
            json!({"names":[name,""],"color":["other","other","#ffffff","#fff"],"lineCode":"","stationCode":number}),
        );
        n["attributes"]["zIndex"] = json!(if number.is_empty() { -6 } else { 4 });
        n
    };
    let p = import(
        vec![
            make("a", 0, "", "01"),
            make("b", 80, "", "02"),
            make("c", 40, "Ambiguous", ""),
            make("d", 140, "", ""),
        ],
        vec![
            edge("a", "b", "single-color", "custom"),
            edge("b", "d", "single-color", "custom"),
        ],
    );
    assert_eq!(p["nodes"].as_array().unwrap().len(), 4);
    assert_eq!(p["nodes"][2]["name"], "Ambiguous");
}

#[test]
fn borrowed_jinshan_palette_keeps_other_networks_independent() {
    let nodes = [
        "shmetro-basic-2020",
        "shmetro-int",
        "hzmetro-basic",
        "hzmetro-basic",
    ]
    .iter()
    .enumerate()
    .map(|(i, kind)| {
        station(
            &i.to_string(),
            kind,
            50 * i as i32,
            json!({"names":["test"]}),
        )
    })
    .collect();
    let mut edges = vec![
        edge("0", "1", "china-railway", "jsr"),
        edge("2", "3", "china-railway", "jsr"),
    ];
    for e in &mut edges {
        e["attributes"]["china-railway"]["color"][0] = json!("shanghai");
    }
    let p = import(nodes, edges);
    let styles = p["pathStyles"].as_array().unwrap();
    let shanghai = styles
        .iter()
        .find(|s| s["resourceKey"] == "shanghai.line.4")
        .unwrap();
    for path in p["paths"].as_array().unwrap() {
        assert_eq!(
            path["styleId"] == shanghai["id"],
            path["nodeIds"].as_array().unwrap().contains(&json!(1))
        );
    }
    assert_eq!(styles.len(), 2);
}

#[test]
fn store_offset_uses_native_layers_without_modifying_shared_style() {
    let mut a = edge("a", "b", "bjsubway-tram", "tram");
    a["attributes"]["simple"]["offset"] = json!(2.);
    let p = import(
        ["a", "b", "c"]
            .iter()
            .enumerate()
            .map(|(i, k)| station(k, "bjsubway-basic", 50 * i as i32, json!({"names":[k]})))
            .collect(),
        vec![a, edge("b", "c", "bjsubway-tram", "tram")],
    );
    let styles = p["pathStyles"].as_array().unwrap();
    assert_eq!(styles.len(), 2);
    for style in styles {
        assert_eq!(style["layers"][0]["width"], 0.333);
        let offset = style["layers"][0]["offset"].as_f64().unwrap().abs();
        assert_eq!(
            offset,
            if style["resourceKey"] == "beijing.line.1" {
                0.
            } else {
                2.
            }
        );
    }
}
