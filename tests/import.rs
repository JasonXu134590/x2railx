// SPDX-License-Identifier: GPL-3.0-only
use x2railx::{rmp, storage::railx};
use serde_json::{json, Value};

fn node(key: &str, x: f64, y: f64) -> Value {
    json!({"key":key,"attributes":{"x":x,"y":y,"type":"shmetro-basic","visible":true,"shmetro-basic":{"names":[key,"English"]}}})
}
fn edge(key: &str, from: &str, to: &str, line: &str) -> Value {
    json!({"key":key,"source":from,"target":to,"attributes":{"type":"simple","style":"single-color","single-color":{"color":["city",line,"#123456","#fff"]}}})
}
fn source(nodes: Vec<Value>, edges: Vec<Value>) -> Value {
    json!({"version":78,"graph":{"options":{"type":"directed","multi":true},"nodes":nodes,"edges":edges}})
}
fn load_store(v: &Value) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../Railability-Website/docs/public/store/packages");
    for city in rmp::store::detect_required_packages(v) {
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{city}.rails"))) {
            rmp::store::register_package(city, &text).unwrap();
        }
    }
}
fn import(v: &Value) -> Value {
    load_store(v);
    rmp::import_rmp(v, "test.json").unwrap().project
}
fn array<'a>(p: &'a Value, k: &str) -> &'a Vec<Value> {
    p[k].as_array().unwrap()
}

#[test]
fn theme_identity_components_branches_cycles_and_parallel_edges() {
    let nodes = (0..11)
        .map(|i| node(&format!("stn_{i}"), i as f64 * 30., 50.))
        .collect();
    let edges = vec![
        edge("a", "stn_1", "stn_0", "one"),
        edge("b", "stn_1", "stn_2", "one"),
        edge("c", "stn_3", "stn_1", "one"),
        edge("d", "stn_4", "stn_5", "one"), // disconnected same theme
        edge("e", "stn_0", "stn_2", "two"), // same paint, distinct line identity
        edge("f", "stn_6", "stn_7", "loop"),
        edge("g", "stn_8", "stn_7", "loop"),
        edge("h", "stn_8", "stn_6", "loop"),
        edge("i", "stn_9", "stn_10", "parallel"),
        edge("j", "stn_10", "stn_9", "parallel"),
    ];
    let p = import(&source(nodes, edges));
    assert_eq!(array(&p, "groups").len(), 5);
    assert_eq!(
        array(&p, "nodes").len(),
        11,
        "shared station IDs must not be duplicated"
    );
    assert_eq!(
        array(&p, "paths")
            .iter()
            .map(|p| array(p, "nodeIds").len() - 1)
            .sum::<usize>(),
        10,
        "each original edge appears exactly once"
    );
    assert_eq!(
        array(&p, "paths")
            .iter()
            .filter(|p| p["nodeIds"][0] == *array(p, "nodeIds").last().unwrap())
            .count(),
        2
    );
    assert_eq!(
        array(&p, "paths")
            .iter()
            .filter(|p| p.get("parentId").is_some())
            .count(),
        1,
        "straight trunk continues through junction while branch shares service family"
    );
}

#[test]
fn unsupported_elements_are_reported_without_inventing_stations() {
    let mut unsupported = node("misc_node_icon", 100., 100.);
    unsupported["attributes"]["type"] = json!("master");
    let v = source(
        vec![node("stn_a", 0., 0.), unsupported],
        vec![edge("e", "stn_a", "misc_node_icon", "line")],
    );
    let result = rmp::import_rmp(&v, "test.json").unwrap();
    assert_eq!(array(&result.project, "nodes").len(), 1);
    assert!(array(&result.project, "paths").is_empty());
    assert!(result.notes.iter().any(|n| n.contains("master")));
    assert!(result.notes.iter().any(|n| n.contains("连接至未支持对象")));
}

#[test]
fn long_chain_uses_iterative_walk() {
    let count = 10_000;
    let nodes = (0..count)
        .map(|i| node(&format!("stn_{i}"), i as f64, 0.))
        .collect();
    let edges = (1..count)
        .map(|i| {
            edge(
                &format!("e{i}"),
                &format!("stn_{i}"),
                &format!("stn_{}", i - 1),
                "line",
            )
        })
        .collect();
    let p = import(&source(nodes, edges));
    assert_eq!(array(&p, "paths").len(), 1);
    assert_eq!(array(&p["paths"][0], "nodeIds").len(), count);
}

#[test]
fn text_badges_and_transfer_connections_use_existing_native_objects() {
    let text = json!({"key":"misc_node_text","attributes":{"x":0,"y":40,"type":"text","text":{"content":"说明","fontSize":15,"bold":true,"color":["x","x","#111111","#fff"]}}});
    let badge = json!({"key":"misc_node_badge","attributes":{"x":0,"y":80,"type":"shmetro-text-line-badge","shmetro-text-line-badge":{"names":["浦江线","Pujiang Line"],"color":["shanghai","pjl","#B5B5B6","#fff"]}}});
    let mut connection = edge("transfer", "stn_a", "stn_b", "line");
    connection["attributes"]["style"] = json!("shmetro-virtual-int");
    let p = import(&source(
        vec![node("stn_a", 0., 0.), node("stn_b", 100., 0.), text, badge],
        vec![connection],
    ));
    assert_eq!(array(&p, "paths").len(), 0);
    assert_eq!(array(&p, "interchanges").len(), 1);
    assert_eq!(p["annotations"][0]["text"], "说明");
    assert_eq!(p["annotations"][0]["style"]["size"], 0.5);
    assert_eq!(p["annotations"][1]["text"], "浦江线");
    assert_eq!(p["annotations"][1]["secondaryText"], "Pujiang Line");
    assert_eq!(p["annotations"][1]["background"], "#B5B5B6");
}

#[test]
fn generic_layers_and_legacy_railway_keep_native_styles() {
    let mut e = edge("a", "stn_a", "stn_b", "line");
    e["attributes"]["style"] = json!("generic");
    e["attributes"]["generic"] = json!({"layers":[{"color":["x","one","#112233","#fff"],"width":10,"opacity":0.5,"linecap":"round"},{"color":["x","one","#ffffff","#fff"],"width":2,"dash":10,"gap":5}]});
    let mut r = edge("b", "stn_b", "stn_c", "railway");
    r["attributes"]["style"] = json!("china-railway");
    r["attributes"]["china-railway"] = json!({});
    let p = import(&source(
        vec![
            node("stn_a", 0., 0.),
            node("stn_b", 100., 0.),
            node("stn_c", 200., 0.),
        ],
        vec![e, r],
    ));
    assert_eq!(array(&p, "paths").len(), 2);
    assert_eq!(array(&p, "pathStyles").len(), 2);
    let generic = array(&p, "pathStyles")
        .iter()
        .find(|s| s["layers"][1]["color"] == "#112233")
        .unwrap();
    assert_eq!(generic["layers"][1]["width"], 2.);
    assert_eq!(generic["layers"][1]["opacity"], 0.5);
    assert_eq!(generic["layers"][0]["dash"], "2 1");
    assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
}

#[test]
fn straight_diagonal_edges_add_no_sampling_nodes() {
    for (x, y) in [(100., 0.), (0., 100.), (100., 100.)] {
        let mut e = edge("edge", "stn_a", "stn_b", "one");
        e["attributes"]["type"] = json!("diagonal");
        e["attributes"]["diagonal"] = json!({"roundCornerFactor":10});
        let p = import(&source(
            vec![node("stn_a", 0., 0.), node("stn_b", x, y)],
            vec![e],
        ));
        assert_eq!(
            array(&p, "nodes").len(),
            2,
            "straight source edges must not create controls"
        );
    }
}

#[test]
fn imported_paths_disable_default_backdrop() {
    let p = import(&source(
        vec![node("a", 0., 0.), node("b", 100., 0.)],
        vec![edge("ab", "a", "b", "one")],
    ));
    assert!(array(&p, "paths")
        .iter()
        .all(|p| p["removeBackdrop"] == true));
}

#[test]
fn text_anchors_row_gaps_baselines_and_rotation_follow_source() {
    let text = |key: &str, attrs: Value| json!({"key":key,"attributes":{"x":100.,"y":200.,"type":"text","text":attrs}});
    let p = import(&source(
        vec![
            text(
                "legend",
                json!({"content":"图例\n\nLegend","fontSize":19,"lineHeight":15,"textAnchor":"start","dominantBaseline":"middle","bold":"bold","italic":"italic"}),
            ),
            text(
                "rotated",
                json!({"content":"A\nB","fontSize":20,"lineHeight":8,"textAnchor":"end","dominantBaseline":"alphabetic","rotate":90}),
            ),
        ],
        vec![],
    ));
    let annotations = array(&p, "annotations");
    assert_eq!(annotations.len(), 4);
    assert_eq!(annotations[0]["anchor"], json!([1, 0]));
    assert_eq!(annotations[0]["position"], json!([100., 202.]));
    assert_eq!(annotations[1]["position"], json!([100., 232.]));
    assert_eq!(annotations[0]["style"]["weight"], "bold");
    assert_eq!(annotations[0]["style"]["style"], "italic");
    assert_eq!(annotations[2]["anchor"], json!([-1, 0]));
    assert_eq!(annotations[2]["position"], json!([105., 200.]));
    assert_eq!(annotations[3]["position"], json!([97., 200.]));
    let mut ids: Vec<_> = annotations
        .iter()
        .map(|a| a["id"].as_u64().unwrap())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    assert!(array(&p, "nodes").is_empty());
    let reopened = railx::decode(&railx::encode(&p).unwrap()).unwrap();
    assert_eq!(reopened["annotations"], p["annotations"]);
}

#[test]
fn mixed_component_layouts_do_not_depend_on_filename_palette_or_neighbours() {
    let station = |key: &str, kind: &str, attrs: Value| {
        let mut a = json!({"x":100,"y":100,"type":kind});
        a[kind] = attrs;
        json!({"key":key,"attributes":a})
    };
    let nodes = vec![
        station(
            "stn_a",
            "bjsubway-basic",
            json!({"names":["站点A","A"],"nameOffsetX":"left","nameOffsetY":"middle","scale":0.8}),
        ),
        station(
            "stn_b",
            "shmetro-basic-2020",
            json!({"names":["站点B","B"],"rotate":90}),
        ),
        station(
            "stn_c",
            "hzmetro-basic",
            json!({"names":["站点C","C"],"nameOffsetX":"right","nameOffsetY":"top"}),
        ),
        station(
            "stn_d",
            "suzhourt-basic",
            json!({"names":["站点D","D"],"nameOffsetX":"left","nameOffsetY":"bottom"}),
        ),
    ];
    let mut src = source(nodes.clone(), vec![edge("e", "stn_a", "stn_b", "one")]);
    let p = import(&src);
    for (i, size) in [7.2, 12.67, 18., 10.].into_iter().enumerate() {
        let n = &p["nodes"][i];
        assert!((n["labelScale"].as_f64().unwrap() * 12.67 - size).abs() < 1e-8);
        let alone = import(&source(vec![nodes[i].clone()], vec![]));
        for field in ["labelOffset", "anchor", "labelScale"] {
            assert_eq!(
                n[field], alone["nodes"][0][field],
                "neighbours changed {field}"
            );
        }
    }
    src["graph"]["edges"][0]["attributes"]["single-color"]["color"] =
        json!(["other-city", "other-line", "#abcdef", "#000000"]);
    let renamed = rmp::import_rmp(&src, "arbitrary-city-name.json")
        .unwrap()
        .project;
    assert_eq!(p["nodes"], renamed["nodes"]);
    assert_eq!(p["settings"], renamed["settings"]);
    assert_eq!(p["nodes"][0]["labelOffset"][0], -5.);
    assert_eq!(p["nodes"][1]["labelOffset"][0], 12.);
    assert_eq!(p["nodes"][2]["labelOffset"][0], 4.);
}

#[test]
fn component_marker_badge_and_multilayer_paint_survive_roundtrip() {
    let mut n = node("stn_a", 0., 0.);
    n["attributes"]["type"] = json!("bjsubway-int");
    n["attributes"]["bjsubway-int"] = json!({"names":["换乘","Transfer"]});
    let badge = json!({"key":"misc_node_badge","attributes":{"type":"bjsubway-num-line-badge","x":20,"y":30,"bjsubway-num-line-badge":{"num":11,"color":["any","any","#123456","#fff"]}}});
    for (style, widths) in [
        ("bjsubway-tram", Some(vec![0.333, 1.])),
        ("bjsubway-single-color", Some(vec![1., 1.32])),
        ("mtr-light-rail", None),
    ] {
        let mut e = edge("e", "stn_a", "stn_b", "one");
        e["attributes"]["style"] = json!(style);
        e["attributes"][style] = e["attributes"]["single-color"].clone();
        let p = import(&source(
            vec![n.clone(), node("stn_b", 100., 0.), badge.clone()],
            vec![e],
        ));
        assert_eq!(p["stationStyles"][0]["resourceKey"], "beijing.station.1");
        assert_eq!(p["nodes"][0]["styleParams"]["kind"], "transfer");
        if let Some(widths) = widths {
            let actual: Vec<_> = array(&p["pathStyles"][0], "layers")
                .iter()
                .map(|v| v["width"].as_f64().unwrap())
                .collect();
            assert_eq!(actual, widths);
            assert!(array(&p["pathStyles"][0], "layers")
                .iter()
                .any(|v| v["colorMode"] == "line"));
        } else {
            assert!(array(&p, "pathStyles").is_empty());
            assert_eq!(p["paths"][0]["width"], 0.417);
        }
        assert_eq!(p["annotations"][0]["text"], "11号线");
        assert_eq!(p["annotations"][0]["secondaryText"], "Line 11");
        assert_eq!(p["annotations"][0]["anchor"], json!([1, 1]));
        assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
    }
}

#[test]
fn image_resource_transform_and_missing_resource_report() {
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLbtAAAAABJRU5ErkJggg==";
    let mut src = source(
        vec![
            json!({"key":"misc_image","attributes":{"type":"image","x":10,"y":20,"image":{"href":"img_1","scale":2,"rotate":90,"opacity":0.4}}}),
        ],
        vec![],
    );
    src["images"] = json!([{"id":"img_1","base64":png}]);
    let p = import(&src);
    let annotation = &p["annotations"][0];
    assert_eq!(annotation["position"], json!([9., 21.]));
    assert_eq!(annotation["image"]["width"], 2.);
    assert_eq!(annotation["opacity"], 0.4);
    assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
    src["images"] = json!([{"id":"img_1","base64":png.replace("image/png", "image/jpeg")}]);
    let mismatched = import(&src);
    assert!(mismatched["annotations"][0]["image"]["source"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    src["images"] = json!([]);
    let missing = rmp::import_rmp(&src, "missing.json").unwrap();
    assert!(array(&missing.project, "annotations").is_empty());
    assert!(missing.notes.iter().any(|s| s.contains("缺少嵌入资源")));
}

#[test]
fn implicit_paint_defaults_and_attribute_variants_are_component_local() {
    let mut e = edge("e", "stn_a", "stn_b", "irrelevant");
    e["attributes"]["style"] = json!("gd-intercity-rwy");
    e["attributes"]["gd-intercity-rwy"] = json!({});
    let a = json!({"key":"stn_a","attributes":{"type":"gzmtr-basic","x":0,"y":0,"gzmtr-basic":{"names":["A","A"],"tram":true}}});
    let b = json!({"key":"stn_b","attributes":{"type":"gzmtr-basic","x":100,"y":100,"gzmtr-basic":{"names":["B","B"],"tram":false}}});
    let p = import(&source(vec![a, b], vec![e]));
    assert_eq!(p["paths"][0]["color"], "#2559a8");
    assert_eq!(p["pathStyles"][0]["resourceKey"],"guangzhou.line.1");
    assert_eq!(p["pathStyles"][0]["layers"][0]["dash"], "1.1 1.7");
    assert!((p["nodes"][0]["labelScale"].as_f64().unwrap() * 12.67 - 7.29).abs() < 1e-8);
    assert!((p["nodes"][1]["labelScale"].as_f64().unwrap() * 12.67 - 13.13).abs() < 1e-8);
}

#[test]
fn transfer_paint_on_virtual_nodes_preserves_border_geometry() {
    let virtual_node = |key, x, y| json!({"key":key,"attributes":{"type":"virtual","x":x,"y":y}});
    let mut e = edge("border", "misc_a", "misc_b", "border");
    e["attributes"]["style"] = json!("mtr-paid-area");
    e["attributes"]["type"] = json!("perpendicular");
    e["attributes"]["perpendicular"] = json!({"roundCornerFactor":5});
    let p = import(&source(
        vec![
            virtual_node("misc_a", 0, 0),
            virtual_node("misc_b", 100, 50),
        ],
        vec![e],
    ));
    assert!(array(&p, "interchanges").is_empty());
    assert_eq!(p["paths"][0]["geometry"]["kind"], "orthogonal");
    assert_eq!(p["paths"][0]["kind"], "terrain");
    assert_eq!(p["pathStyles"][0]["resourceKey"],"mtr.line.4");
    assert_eq!(p["pathStyles"][0]["layers"][0]["width"], 0.211);
}

#[test]
fn dense_independent_markers_do_not_become_automatic_clusters() {
    // Same component at arbitrarily close coordinates; no implicit source connection.
    let p = import(&source(
        vec![node("stn_a", 0., 0.), node("stn_b", 2., 0.)],
        vec![],
    ));
    assert_eq!(p["settings"]["automaticStationClusters"], false);
    assert!(array(&p, "interchanges").is_empty());
}

#[test]
fn component_important_markers_and_badges_keep_names_and_sizes() {
    let v = source(
        vec![
            json!({"key":"stn_imp","attributes":{"x":0,"y":0,"type":"jr-east-imp","jr-east-imp":{"names":["中央","Central"],"textVertical":true,"mostImportant":true,"minLength":30}}}),
            json!({"key":"stn_imp2","attributes":{"x":20,"y":0,"type":"jr-east-imp","jr-east-imp":{"names":["東京国際フォーラム前","Tokyo International Forum"],"textVertical":false}}}),
            json!({"key":"misc_node_badge","attributes":{"x":50,"y":60,"type":"jr-east-line-badge","jr-east-line-badge":{"names":["本線","Main Line"],"num":7,"color":["arbitrary","arbitrary","#ff8800","#000"]}}}),
        ],
        vec![],
    );
    let p = import(&v);
    let style = &p["stationStyles"][0];
    assert_eq!(array(&p, "stationStyles").len(), 1);
    assert_eq!(style["schema"], 2);
    assert_eq!(style["name"], "JR 东日本");
    for node in array(&p, "nodes") {
        assert_eq!(node["stationStyleId"], style["id"]);
        assert!(node.get("styleState").is_none());
    }
    let hub = &p["nodes"][0]["styleParams"];
    assert_eq!(hub["direction"], "v");
    assert_eq!(hub["kind"], "hub");
    assert_eq!(hub["minLength"], 45.);
    assert_eq!(p["nodes"][1]["styleParams"]["direction"], "h");
    assert_eq!(p["nodes"][1]["styleParams"]["kind"], "transfer");
    assert!(p["annotations"][0]["text"]
        .as_str()
        .unwrap()
        .contains("本線"));
    assert_eq!(p["annotations"][0]["secondaryText"], "Main Line");
}

#[test]
fn fill_london_arrow_styles_vertical_labels_and_layers_convert_editably() {
    let nodes = vec![
        json!({"key":"misc_node_fill","attributes":{"x":0,"y":0,"zIndex":-5,"type":"fill","fill":{"color":["other","f","#b9e3f9","#fff"],"opacity":0.8}}}),
        json!({"key":"misc_node_v1","attributes":{"x":100,"y":0,"zIndex":0,"type":"virtual","virtual":{}}}),
        json!({"key":"misc_node_v2","attributes":{"x":100,"y":100,"zIndex":0,"type":"virtual","virtual":{}}}),
        json!({"key":"misc_node_v3","attributes":{"x":0,"y":100,"zIndex":0,"type":"virtual","virtual":{}}}),
        json!({"key":"misc_node_arrow","attributes":{"x":200,"y":0,"zIndex":0,"type":"london-arrow","london-arrow":{"color":["london","trams","#00BD19","#fff"],"rotate":90,"type":"sandwich"}}}),
        json!({"key":"stn_tokyo","attributes":{"x":200,"y":50,"zIndex":5,"type":"tokyo-metro-basic","tokyo-metro-basic":{"names":["姪浜"],"nameOffsetX":"middle","nameOffsetY":"top","textVertical":true,"color":["fukuoka","fuk1","#ee5511","#fff"]}}}),
        json!({"key":"stn_london","attributes":{"x":300,"y":50,"zIndex":0,"type":"london-tube-basic","london-tube-basic":{"names":["Chancery　　\nLane　"],"transfer":[[["london","central","#DC241F","#fff",0]]],"rotate":180,"terminal":false,"terminalNameRotate":0,"stepFreeAccess":"none"}}}),
        json!({"key":"misc_node_coach","attributes":{"x":300,"y":100,"zIndex":0,"type":"facilities","facilities":{"type":"coach_station_london"}}}),
        json!({"key":"misc_node_ml","attributes":{"x":0,"y":200,"zIndex":2,"type":"text","text":{"content":"Line 1\nLine 2","fontSize":12,"lineHeight":14,"color":["x","x","#111111","#fff"]}}}),
    ];
    let edges = vec![
        edge("e1", "misc_node_fill", "misc_node_v1", "border"),
        edge("e2", "misc_node_v1", "misc_node_v2", "border"),
        edge("e3", "misc_node_v2", "misc_node_v3", "border"),
        edge("e4", "misc_node_v3", "misc_node_fill", "border"),
        json!({"key":"e5","source":"stn_london","target":"misc_node_arrow","attributes":{"type":"simple","style":"london-sandwich","london-sandwich":{"color":["london","trams","#00BD19","#fff"]}}}),
        json!({"key":"e6","source":"stn_tokyo","target":"stn_london","attributes":{"type":"simple","style":"london-rail","london-rail":{"colorBackground":["london","thameslink","#d28db0","#fff"],"colorForeground":["london","white","#ffffff","#000"],"limitedService":false}}}),
        json!({"key":"e7","source":"misc_node_v1","target":"stn_tokyo","attributes":{"type":"simple","style":"jr-east-single-color-pattern","jr-east-single-color-pattern":{"color":["tokyo","jb","#fed304","#000"]}}}),
    ];
    let p = import(&source(nodes, edges));
    // Fill became an editable filled terrain polygon.
    let fill_path = array(&p, "paths")
        .iter()
        .find(|p| p["filled"] == true && p["kind"] == "terrain")
        .expect("fill polygon should be generated");
    assert_eq!(fill_path["color"], "#b9e3f9");
    assert_eq!(fill_path["layer"], -5.);
    assert_eq!(fill_path["mapLayerId"], 0);
    // london-arrow kept its edge and generated an SVG icon annotation.
    assert!(array(&p, "paths").iter().any(|p| p["color"] == "#00BD19"));
    assert!(array(&p, "icons").iter().any(|i| i["svg"].is_string()));
    assert!(array(&p, "icons").iter().any(|i| i["symbol"] == "bus"));
    // london-rail got real color (not gray) and shared colorMode: "line" style.
    assert!(array(&p, "paths").iter().any(|p| p["color"] == "#d28db0"));
    // jr-east-single-color-pattern got native hatch.
    assert!(array(&p, "pathStyles")
        .iter()
        .any(|s| array(s, "layers").iter().any(|l| l["hatch"].is_object())));
    // Plain single-color lines do not create unnecessary pathStyles.
    let border_path = array(&p, "paths")
        .iter()
        .find(|p| p["color"] == "#123456")
        .unwrap();
    assert!(border_path.get("styleId").is_none());
    // tokyo-metro-basic got vertical label orientation and native layer.
    let tokyo = array(&p, "nodes")
        .iter()
        .find(|n| n["name"] == "姪浜")
        .unwrap();
    assert_eq!(tokyo["labelOrientation"], "vertical");
    assert_eq!(tokyo["layer"], 5.);
    // london-tube-basic cleaned trailing fullwidth spaces while keeping station color.
    let london = array(&p, "nodes")
        .iter()
        .find(|n| n["name"] == "Chancery\nLane")
        .unwrap();
    assert_eq!(london["stationNameColor"], "#003888");
    // Standard multiline text stays a single editable annotation in text map layer.
    let ml = array(&p, "annotations")
        .iter()
        .find(|a| a["text"] == "Line 1\nLine 2")
        .unwrap();
    assert_eq!(ml["mapLayerId"], 2);
    assert_eq!(ml["layer"], 2.);
    assert_eq!(array(&p, "mapLayers").len(), 4);
}

#[test]
fn transfer_connections_use_thin_dashed_and_parallel_offset_diagonals_stay_straight() {
    let nodes = vec![
        node("stn_ux", -1190., -520.),
        node("stn_hil", -1130., -520.),
        node("stn_rm", -975., -520.),
        node("stn_ec", -945., -505.),
        node("stn_rl", -915., -475.),
    ];
    let diag = |key, from, to, line, color, o1, o2| {
        json!({
            "key": key, "source": from, "target": to,
            "attributes": {
                "type": "diagonal",
                "diagonal": {"startFrom": "from", "offsetFrom": o1, "offsetTo": o2, "roundCornerFactor": 10},
                "style": "single-color",
                "single-color": {"color": ["london", line, color, "#fff"]}
            }
        })
    };
    let mut ich = edge("t1", "stn_ux", "stn_hil", "int");
    ich["attributes"]["style"] = json!("london-tube-internal-int");
    let edges = vec![
        ich,
        // Horizontal equal offsets (Uxbridge -> Hillingdon)
        diag("p1", "stn_ux", "stn_hil", "pic", "#003688", 5., 5.),
        diag("m1", "stn_ux", "stn_hil", "met", "#9B0058", -5., -5.),
        // Horizontal opposite offsets (Ruislip -> Ruislip Manor style)
        diag("p2", "stn_hil", "stn_rm", "pic", "#003688", 5., -5.),
        // 45-degree equal offsets (Eastcote -> Rayners Lane)
        diag("p3", "stn_ec", "stn_rl", "pic", "#003688", -5., -5.),
        diag("m3", "stn_ec", "stn_rl", "met", "#9B0058", 5., 5.),
    ];
    let p = import(&source(nodes, edges));
    assert_eq!(p["interchanges"][0]["connectionType"], 1);
    let pic = array(&p, "paths")
        .iter()
        .find(|x| x["color"] == "#003688" && x["nodeIds"].as_array().unwrap().len() == 3)
        .unwrap();
    let pts = x2railx::geometry::native_geometry::resolve(
        pic,
        &[(-1190., -520.), (-1130., -520.), (-975., -520.)],
    )
    .unwrap();
    // Every resolved point on the horizontal parallel segment must sit cleanly at y = -515.
    assert!(pts.iter().all(|&(_, y)| (y - (-515.)).abs() < 1e-6), "{pts:?}");
    let pic_diag = array(&p, "paths")
        .iter()
        .find(|x| x["color"] == "#003688" && x["nodeIds"].as_array().unwrap().len() == 2)
        .unwrap();
    let dpts = x2railx::geometry::native_geometry::resolve(
        pic_diag,
        &[(-945., -505.), (-915., -475.)],
    )
    .unwrap();
    assert_eq!(dpts.len(), 2);
    let shift = 5. * std::f64::consts::FRAC_1_SQRT_2;
    assert!((dpts[0].0 - (-945. - shift)).abs() < 1e-6);
    assert!((dpts[0].1 - (-505. + shift)).abs() < 1e-6);
    assert!((dpts[1].0 - (-915. - shift)).abs() < 1e-6);
    assert!((dpts[1].1 - (-475. + shift)).abs() < 1e-6);
}

#[test]
fn white_halo_underlay_composites_without_uturn_and_lassos_split_cleanly() {
    // 1. Terminus with coincident bjsubway-single-color underlay + london-sandwich overlay
    //    (mirrors London Overground Weaver line Bethnal Green <-> Liverpool Street).
    let nodes = vec![
        node("stn_north", 430., -220.),
        node("stn_bethnal", 430., -150.),
        node("stn_liverpool", 205., -110.),
        // 2. Parallel dead-end with distinct offsets (must not U-turn at degree-2 terminus).
        node("stn_p0", 0., 0.),
        node("stn_p1", 100., 0.),
        node("stn_p2", 200., 0.),
        // 3. P-shaped lasso (trunk + loop at stn_j): must split into trunk + pure cycle.
        node("stn_t0", 0., 200.),
        node("stn_j", 100., 200.),
        node("stn_l1", 200., 200.),
        node("stn_l2", 150., 280.),
    ];
    let diag = |key, from, to, line, style: &str, z: i32, start_from, o1: f64, o2: f64| {
        let mut attrs = json!({
            "visible": true, "zIndex": z, "type": "diagonal",
            "diagonal": {"startFrom": start_from, "offsetFrom": o1, "offsetTo": o2, "roundCornerFactor": 10},
            "style": style
        });
        attrs[style] = json!({"color": ["london", line, "#972861", "#fff"]});
        json!({"key": key, "source": from, "target": to, "attributes": attrs})
    };
    let edges = vec![
        // lowea-like trunk + haloed terminus segment
        diag("w1", "stn_north", "stn_bethnal", "lowea", "london-sandwich", 0, "to", 0., 0.),
        diag("w2_halo", "stn_bethnal", "stn_liverpool", "lowea", "bjsubway-single-color", -1, "from", 0., 0.),
        diag("w2_top", "stn_bethnal", "stn_liverpool", "lowea", "london-sandwich", 0, "from", 0., 0.),
        // distinct parallel tracks at dead-end terminus
        diag("p1", "stn_p0", "stn_p1", "par", "single-color", 0, "from", 0., 0.),
        diag("p2a", "stn_p1", "stn_p2", "par", "single-color", 0, "from", -5., -5.),
        diag("p2b", "stn_p1", "stn_p2", "par", "single-color", 0, "from", 5., 5.),
        // P-shaped lasso
        diag("l0", "stn_t0", "stn_j", "lasso", "single-color", 0, "from", 0., 0.),
        diag("l1", "stn_j", "stn_l1", "lasso", "single-color", 0, "from", 0., 0.),
        diag("l2", "stn_l1", "stn_l2", "lasso", "single-color", 0, "from", 0., 0.),
        diag("l3", "stn_l2", "stn_j", "lasso", "single-color", 0, "to", 0., 0.),
    ];
    let p = import(&source(nodes, edges));

    // Every emitted path must be either a simple path or a pure cycle (no interior repeated nodes).
    for path in array(&p, "paths") {
        let nids: Vec<u64> = array(path, "nodeIds")
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        let unique: std::collections::HashSet<u64> = nids.iter().copied().collect();
        let pure_cycle = nids.first() == nids.last() && unique.len() + 1 == nids.len();
        assert!(
            unique.len() == nids.len() || pure_cycle,
            "path {} has non-cycle repeated nodes: {nids:?}",
            path["name"]
        );
    }

    // lowea should be a single 3-node path with a 3-layer haloed sandwich style on the terminus span.
    let lowea_paths: Vec<_> = array(&p, "paths")
        .iter()
        .filter(|path| path["name"].as_str().unwrap_or("").starts_with("lowea"))
        .collect();
    assert_eq!(lowea_paths.len(), 1);
    assert_eq!(array(lowea_paths[0], "nodeIds").len(), 3);
    let halo_sandwich = array(&p, "pathStyles")
        .iter()
        .find(|s| array(s, "layers").len() == 3)
        .expect("expected composited 3-layer haloed sandwich style");
    assert_eq!(halo_sandwich["layers"][2]["color"], "#FFFFFF");
    assert_eq!(halo_sandwich["layers"][2]["width"], 1.32);

    // P-shaped lasso splits into 2 paths: a 2-node trunk and a 4-node pure cycle.
    let lasso_paths: Vec<_> = array(&p, "paths")
        .iter()
        .filter(|path| path["name"].as_str().unwrap_or("").starts_with("lasso"))
        .collect();
    assert_eq!(lasso_paths.len(), 2);
    assert!(lasso_paths.iter().any(|lp| {
        let nids = array(lp, "nodeIds");
        nids.len() == 4 && nids.first() == nids.last()
    }));
}

#[test]
fn london_int_step_free_text_outline_offset_collinear_attach_and_dup_edge() {
    let nodes = vec![
        json!({"key":"stn_int_train","attributes":{"x":0,"y":0,"type":"london-tube-int","london-tube-int":{"names":["Train"],"stepFreeAccess":"train"}}}),
        json!({"key":"stn_int_plat","attributes":{"x":100,"y":0,"type":"london-tube-int","london-tube-int":{"names":["Plat"],"stepFreeAccess":"platform"}}}),
        json!({"key":"stn_a","attributes":{"x":-200,"y":10,"type":"tokyo-metro-basic","tokyo-metro-basic":{"names":["A"],"color":["f","l","#f08300","#fff"]}}}),
        json!({"key":"stn_mid","attributes":{"x":-100,"y":10,"type":"tokyo-metro-basic","tokyo-metro-basic":{"names":["Mid"],"color":["f","l","#f08300","#fff"]}}}),
        json!({"key":"stn_b","attributes":{"x":0,"y":0,"type":"tokyo-metro-int","tokyo-metro-int":{"names":["B"]}}}),
        json!({"key":"misc_text","attributes":{"x":0,"y":40,"type":"text","text":{"content":"Title","fontSize":24,"lineHeight":16,"outline":3,"color":["x","x","#004ea1","#fff"]}}}),
    ];
    let diag = |key, from, to, line, o1: f64, o2: f64| {
        json!({
            "key": key, "source": from, "target": to,
            "attributes": {
                "visible": true, "zIndex": 0, "type": "diagonal",
                "diagonal": {"startFrom": "from", "offsetFrom": o1, "offsetTo": o2, "roundCornerFactor": 10},
                "style": "single-color",
                "single-color": {"color": ["f", line, "#f08300", "#fff"]}
            }
        })
    };
    let edges = vec![
        // Offset straight segment (-200, 10) -> (0, 0) with offsetEnd=10 resolves to (-200,10)->(0,10)
        // passing right through floating stn_mid at (-100, 10).
        diag("e1", "stn_a", "stn_b", "fuk1", 0., 10.),
        // Non-isolated pair with exact duplicate edge:
        diag("d0", "stn_int_train", "stn_int_plat", "dup", 0., 0.),
        diag("d1", "stn_int_train", "stn_int_plat", "dup", 0., 0.),
        diag("d2", "stn_int_plat", "stn_b", "dup", 0., 0.),
    ];
    let p = import(&source(nodes, edges));

    // 1. london-tube-int stepFreeAccess renders blue/white accessible circle markers.
    let sstyles: std::collections::HashMap<u64, &Value> = array(&p, "stationStyles")
        .iter()
        .map(|s| (s["id"].as_u64().unwrap(), s))
        .collect();
    let train_style = sstyles[&p["nodes"][0]["stationStyleId"].as_u64().unwrap()];
    let plat_style = sstyles[&p["nodes"][1]["stationStyleId"].as_u64().unwrap()];
    assert_eq!(train_style["resourceKey"], "lu.station");
    assert_eq!(train_style["id"], plat_style["id"]);
    for (i, marker) in ["train", "platform"].iter().enumerate() {
        assert_eq!(p["nodes"][i]["styleParams"]["kind"], *marker);
        assert!(array(train_style,"layers").iter().any(|l|l["id"]==*marker && l["shape"]=="svg"));
    }

    // 2. Outlined text maps to native annotation halo.
    let ann = &array(&p, "annotations")[0];
    assert_eq!(ann["labelHaloOpacity"], 1.0);
    assert!((ann["labelHaloWidth"].as_f64().unwrap() - 0.5).abs() < 1e-6);
    assert_eq!(ann["labelHaloColor"], "#ffffff");

    // 3. Floating stn_mid attached onto the offset straight fuk1 path with split geometry override.
    let fuk1 = array(&p, "paths")
        .iter()
        .find(|x| x["name"] == "fuk1")
        .unwrap();
    assert_eq!(array(fuk1, "nodeIds").len(), 3);
    assert_eq!(fuk1["nodeIds"][1], 4); // stn_mid

    // 4. Exact duplicate edge d1 dropped so dup is a single 3-node path.
    let dup_paths: Vec<_> = array(&p, "paths")
        .iter()
        .filter(|x| x["name"].as_str().unwrap_or("").starts_with("dup"))
        .collect();
    assert_eq!(dup_paths.len(), 1);
    assert_eq!(array(dup_paths[0], "nodeIds").len(), 3);
}

#[test]
fn jr_stations_share_one_recipe_with_independent_platforms_and_editable_direction() {
    let p = import(&source(vec![
        json!({"key":"stn_a","attributes":{"x":0,"y":0,"type":"jr-east-basic","jr-east-basic":{
            "names":["静林","Quiet Grove"],"lines":[-2,0,1],"rotate":225,"textVertical":true,
            "preciseNameOffsets":{"x":13,"y":-17,"anchor":"middle"}}}}),
        json!({"key":"stn_b","attributes":{"x":40,"y":0,"type":"jr-east-basic","jr-east-basic":{
            "names":["新橋　","Shimbashi"],"lines":[0],"textOneLine":true}}}),
        json!({"key":"stn_c","attributes":{"x":80,"y":0,"type":"jr-east-imp","jr-east-imp":{"names":["神田"]}}}),
    ],vec![]));
    assert_eq!(array(&p, "stationStyles").len(), 1);
    let style = &p["stationStyles"][0];
    for node in array(&p, "nodes") {
        assert_eq!(node["stationStyleId"], style["id"]);
    }
    let a = &p["nodes"][0];
    assert_eq!(a["styleParams"]["kind"], "local");
    assert_eq!(a["styleParams"]["direction"], "v");
    assert_eq!(array(&p, "nodes").len(), 5);
    assert!(style["layers"][0].get("repeat").is_none());
    assert!(!style.to_string().contains("trackCount"));
    assert_eq!(a["position"], json!([0., 0.]));
    for (platform, offset) in array(&p, "nodes")[3..].iter().zip([-2., 1.]) {
        let expected = -5. * offset * std::f64::consts::FRAC_1_SQRT_2;
        for component in array(platform, "position") {
            assert!((component.as_f64().unwrap() - expected).abs() < 1e-8);
        }
        assert_eq!(platform["station"], true);
        assert_eq!(platform["name"], "");
        assert_eq!(platform["secondaryName"], "");
        assert_eq!(platform["separateCluster"], true);
        assert!(platform.get("stationLabelOverrides").is_none());
    }
    assert_eq!(a["stationLabelOverrides"]["main/offset/1"], -17.);
    assert_eq!(p["nodes"][1]["styleParams"]["sameRow"], true);
    assert_eq!(p["nodes"][1]["styleParams"]["pad"], 1.);
    assert_eq!(a["styleParams"]["slope"], -1);
    let labels = &style["label"];
    assert_eq!(labels["main"]["trimLines"], false);
    assert_eq!(labels["secondary"]["trimLines"], false);
    assert_eq!(labels["secondary"]["rotation"], "=rotSub ? 270 : 0");
    assert!(array(style, "let").iter().any(|v| {
        v["name"] == "rotSub" && v["expr"] == "vert && !plate && dy != 0"
    }));
    assert_eq!(p["nodes"][2]["styleParams"]["kind"], "transfer");
}

#[test]
fn jr_offset_platforms_keep_labels_and_do_not_bend_source_paths() {
    let station = |key: &str, x: i32| json!({"key":key,"attributes":{"x":x,"y":10,"type":"jr-east-basic",
        "jr-east-basic":{"names":["駅","Station"],"lines":[2,-1],"rotate":90,
        "preciseNameOffsets":{"x":3,"y":-12}}}});
    let p = import(&source(vec![station("stn_a", 0), station("stn_b", 100), node("stn_c", 50., 10.)],
        vec![edge("e", "stn_a","stn_c","line")]));
    let nodes = array(&p, "nodes");
    assert_eq!(nodes.len(), 6);
    assert_eq!(nodes[0]["position"], json!([0.,10.]));
    assert_eq!(nodes[0]["styleParams"]["showDot"], false);
    assert_eq!(nodes[1]["position"], json!([100.,5.]));
    assert_eq!(nodes[1]["stationLabelOverrides"]["main/offset/1"], -7.);
    assert_eq!(array(&p["paths"][0], "nodeIds").len(), 2);
    assert!(array(&p["paths"][0], "nodeIds").contains(&json!(1)));
    assert!(array(&p, "interchanges").is_empty());
    let ids: std::collections::HashSet<_> = nodes.iter().map(|n| n["id"].as_u64().unwrap()).collect();
    assert_eq!(ids.len(), nodes.len());
    assert!(*ids.iter().max().unwrap() < p["nextEntityId"].as_u64().unwrap());
}
