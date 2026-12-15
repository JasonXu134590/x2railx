// SPDX-License-Identifier: GPL-3.0-only
// Optional file-boundary verification, never a production dependency.
use x2railx::rmp;
use railability::storage::{railx, snapshot};
mod document_io {
 pub fn load(bytes: &[u8], name: &str) -> anyhow::Result<railability::storage::document_io::LoadedDocument> {
  if !bytes.starts_with(b"RAILX") {
   let v = x2railx::model::project::parse_json_text(std::str::from_utf8(bytes)?)?;
   if v.get("schema").is_none() && v.get("graph").is_some() {
    let result=x2railx::import(bytes,name)?;
    let mut loaded=railability::storage::document_io::load(&x2railx::storage::railx4::encode(&result.project)?,name)?;
    loaded.external=true; loaded.notes=result.notes; return Ok(loaded);
   }
  }
  railability::storage::document_io::load(bytes,name)
 }
}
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
fn import(v: &Value) -> Value {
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
        2,
        "three branches share a service family"
    );
}

#[test]
fn virtual_nodes_geometry_visibility_and_roundtrip() {
    let mut v = node("misc_node_v", 150., 80.);
    v["attributes"]["type"] = json!("virtual");
    let mut a = edge("a", "stn_a", "misc_node_v", "line");
    a["attributes"]["type"] = json!("diagonal");
    a["attributes"]["diagonal"] = json!({"startFrom":"to","roundCornerFactor":10});
    let mut b = edge("b", "stn_b", "misc_node_v", "line");
    b["attributes"]["visible"] = json!(false);
    let src = source(
        vec![node("stn_a", -100., 0.), v, node("stn_b", 300., 100.)],
        vec![a, b],
    );
    let loaded = document_io::load(&serde_json::to_vec(&src).unwrap(), "map.rmp.json").unwrap();
    assert!(loaded.external);
    assert!(!loaded.notes.is_empty());
    let p = loaded.project;
    assert_eq!(
        array(&p, "nodes")
            .iter()
            .filter(|n| n["station"] == true)
            .count(),
        2
    );
    assert!(
        array(&p, "nodes").len() == 3,
        "turns use native geometry without sampling nodes"
    );
    assert_eq!(
        array(&p, "paths").len(),
        2,
        "hidden segment must not hide the visible segment"
    );
    assert_eq!(
        array(&p, "paths")
            .iter()
            .filter(|p| p["visible"] == false)
            .count(),
        1
    );
    let bytes = railx::encode(&p).unwrap();
    assert!(bytes.starts_with(b"RAILX\x03\0\0"));
    let reopened = document_io::load(&bytes, "map.railx").unwrap();
    assert!(!reopened.external);
    assert!(reopened.notes.is_empty());
    assert_eq!(reopened.project, p);
    assert_eq!(
        snapshot::restore(&snapshot::capture(&p).unwrap()).unwrap(),
        p
    );
    assert!(p.get("graph").is_none());
    assert!(p.get("rmp").is_none());
    assert!(railability::compat::aarc::export_aarc(&p).is_ok());
}

#[test]
fn malformed_graphs_fail_and_native_schema_keeps_priority() {
    let valid = source(
        vec![node("stn_a", 0., 0.), node("stn_b", 20., 20.)],
        vec![edge("e", "stn_a", "stn_b", "one")],
    );
    let mut cases = vec![json!({"graph":{}})];
    let mut v = valid.clone();
    v["graph"]["nodes"][1]["key"] = json!("stn_a");
    cases.push(v);
    let mut v = valid.clone();
    v["graph"]["nodes"][0]["attributes"]["x"] = json!("bad");
    cases.push(v);
    let mut v = valid.clone();
    v["graph"]["edges"][0]["target"] = json!("missing");
    cases.push(v);
    let mut v = valid.clone();
    let duplicate = v["graph"]["edges"][0].clone();
    v["graph"]["edges"].as_array_mut().unwrap().push(duplicate);
    cases.push(v);
    for v in cases {
        assert!(document_io::load(&serde_json::to_vec(&v).unwrap(), "bad.json").is_err());
    }
    let mut native = railability::model::project::empty();
    native["graph"] = json!({"future":"native extension"});
    let loaded = document_io::load(&serde_json::to_vec(&native).unwrap(), "native.json").unwrap();
    assert!(!loaded.external);
    assert_eq!(loaded.project, native);
    let quoted = serde_json::to_vec(&serde_json::to_string(&valid).unwrap()).unwrap();
    assert!(document_io::load(&quoted, "quoted.json").unwrap().external);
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
fn shanghai_labels_follow_eight_directions_and_precise_anchor() {
    use railability::canvas::render::RenderCache;
    let mut nodes = Vec::new();
    for i in 0..8 {
        nodes.push(json!({"key":format!("stn_{i}"),"attributes":{"x":i*200,"y":200,"type":"shmetro-basic-2020","shmetro-basic-2020":{"rotate":i*45,"names":["主站名","English"]}}}));
    }
    nodes.push(json!({"key":"stn_precise","attributes":{"x":2000,"y":200,"type":"shmetro-basic-2020","shmetro-basic-2020":{"rotate":0,"names":["精确位置","Precise"],"preciseNameOffsets":{"x":80,"y":35,"anchor":"end"}}}}));
    let p = import(&source(nodes, vec![]));
    let cache = RenderCache::build(&p);
    for (i, n) in array(&p, "nodes").iter().enumerate().take(8) {
        let b = cache.node_label_bounds(n["id"].as_u64().unwrap()).unwrap();
        let x = n["position"][0].as_f64().unwrap();
        assert!(
            b.3 - b.1 < 25.,
            "small source bilingual names must not inherit native 50-unit leading"
        );
        match i {
            1..=3 => assert!(b.0 > x),
            5..=7 => assert!(b.2 < x),
            _ => assert!(b.0 < x && b.2 > x),
        }
        match i {
            0 | 1 | 7 => assert!(b.3 < 200.),
            3..=5 => assert!(b.1 > 200.),
            _ => {}
        }
        assert_eq!(n["noLeader"], true);
    }
    let precise = &p["nodes"][8];
    assert_eq!(precise["labelOffset"][0], 80.);
    assert_eq!(precise["anchor"], json!([-1., 0]));
    let b = cache
        .node_label_bounds(precise["id"].as_u64().unwrap())
        .unwrap();
    assert!((b.2 - 2080.).abs() < 1e-6);
    assert_eq!(
        document_io::load(&railx::encode(&p).unwrap(), "labels.railx")
            .unwrap()
            .project,
        p
    );
}

#[test]
fn interchange_label_clearance_accounts_for_rotated_marker_and_multiline_text() {
    use railability::canvas::render::RenderCache;
    let nodes = vec![
        json!({"key":"stn_int","attributes":{"x":100,"y":100,"type":"shmetro-int","shmetro-int":{"names":["换乘站","Long\nEnglish"],"width":30,"height":10,"rotate":90,"nameOffsetX":"left","nameOffsetY":"top"}}}),
    ];
    let p = import(&source(nodes, vec![]));
    let b = RenderCache::build(&p).node_label_bounds(1).unwrap();
    assert!(
        b.2 < 95. && b.3 < 85.,
        "name must clear the rotated station body"
    );
}

#[test]
fn shifted_shared_tracks_keep_stations_but_separate_rendered_endpoints() {
    use railability::canvas::render::RenderCache;
    let mut edges = Vec::new();
    for (i, offset) in [(3, -5.), (4, 5.)] {
        let mut e = edge(&format!("e{i}"), "stn_a", "stn_b", &format!("line{i}"));
        e["attributes"]["type"] = json!("perpendicular");
        e["attributes"]["perpendicular"] = json!({"startFrom":"to","offsetFrom":offset,"offsetTo":offset*2.,"roundCornerFactor":10});
        edges.push(e);
    }
    let p = import(&source(
        vec![node("stn_a", 100., 100.), node("stn_b", 200., 200.)],
        edges,
    ));
    assert_eq!(array(&p, "nodes").len(), 2);
    let cache = RenderCache::build(&p);
    let a = &cache.paths[&p["paths"][0]["id"].as_u64().unwrap()].points;
    let b = &cache.paths[&p["paths"][1]["id"].as_u64().unwrap()].points;
    assert_eq!(a[0], (90., 100.));
    assert_eq!(b[0], (110., 100.));
    assert_eq!(*a.last().unwrap(), (200., 195.));
    assert_eq!(*b.last().unwrap(), (200., 205.));
    assert_eq!(p["nodes"][0]["position"], json!([100., 100.]));
    assert_eq!(p["paths"][0]["nodeIds"], p["paths"][1]["nodeIds"]);
}

#[test]
fn maglev_suburban_facilities_and_station_markers_are_native_resources() {
    let mut maglev = edge("m", "stn_a", "stn_b", "unused");
    maglev["attributes"]["style"] = json!("dual-color");
    maglev["attributes"]["dual-color"] =
        json!({"colorA":["x","maglev","#f5a74e","#fff"],"colorB":["x","maglev","#008b9a","#fff"]});
    let mut suburban = edge("s", "stn_b", "stn_c", "unused");
    suburban["attributes"]["style"] = json!("sh-sub-rwy");
    let mut station = node("stn_b", 100., 0.);
    station["attributes"]["type"] = json!("shmetro-int");
    station["attributes"]["shmetro-int"] =
        json!({"names":["换乘","Transfer"],"width":13,"height":10,"rotate":90});
    let airport = json!({"key":"misc_airport","attributes":{"x":100,"y":50,"type":"facilities","facilities":{"type":"airport_2024"}}});
    let p = import(&source(
        vec![
            node("stn_a", 0., 0.),
            station,
            node("stn_c", 200., 0.),
            airport,
        ],
        vec![maglev, suburban],
    ));
    assert_eq!(array(&p, "nodes").len(), 3);
    assert_eq!(array(&p, "paths").len(), 2);
    assert_eq!(array(&p, "pathStyles").len(), 2);
    assert_eq!(p["icons"][0]["symbol"], "airport");
    assert!(p["annotations"][0]["iconId"].is_number());
    assert!(p["nodes"][1]["stationStyleId"].is_number());
    railability::editor::station_styles::validate(&p["stationStyles"][0]).unwrap();
    assert_eq!(p["settings"]["stationNameHaloOpacity"], 0);
    assert_eq!(p["settings"]["labelHaloOpacity"], 0);
    assert_eq!(p["settings"]["lineBadgeHaloOpacity"], 0);
    assert_eq!(railx::decode(&railx::encode(&p).unwrap()).unwrap(), p);
}

#[test]
fn global_text_and_badge_halos_are_independent_and_default_to_previous_behavior() {
    use railability::model::project;
    let mut p = project::empty();
    let text = json!({"text":"文字"});
    let badge = json!({"targetId":42});
    assert_eq!(project::annotation_halo(&p, &text), 0.8);
    assert_eq!(project::annotation_halo(&p, &badge), 0.8);
    p["settings"]["labelHaloOpacity"] = json!(0.25);
    p["settings"]["lineBadgeHaloOpacity"] = json!(0.6);
    assert_eq!(project::annotation_halo(&p, &text), 0.25);
    assert_eq!(project::annotation_halo(&p, &badge), 0.6);
    let restored = document_io::load(&railx::encode(&p).unwrap(), "halos.railx")
        .unwrap()
        .project;
    assert_eq!(project::annotation_halo(&restored, &badge), 0.6);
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
        ("bjsubway-tram", vec![1. / 3., 1.]),
        ("bjsubway-single-color", vec![1., 1.2]),
        ("mtr-light-rail", vec![0.5]),
    ] {
        let mut e = edge("e", "stn_a", "stn_b", "one");
        e["attributes"]["style"] = json!(style);
        e["attributes"][style] = e["attributes"]["single-color"].clone();
        let p = import(&source(
            vec![n.clone(), node("stn_b", 100., 0.), badge.clone()],
            vec![e],
        ));
        assert_eq!(p["stationStyles"][0]["layers"][0]["width"], 12.);
        let actual: Vec<_> = array(&p["pathStyles"][0], "layers")
            .iter()
            .map(|v| v["width"].as_f64().unwrap())
            .collect();
        assert_eq!(actual, widths);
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
    assert_eq!(p["pathStyles"][0]["layers"][0]["dash"], "1.5 1.5");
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
    assert_eq!(p["pathStyles"][0]["layers"][0]["width"], 0.3);
}

#[test]
fn geometry_and_paint_changes_stay_in_one_native_line() {
    let mut a = edge("a", "stn_a", "stn_b", "one");
    a["attributes"]["type"] = json!("diagonal");
    a["attributes"]["diagonal"] = json!({"roundCornerFactor":12,"offset":8});
    let mut b = edge("b", "stn_c", "stn_b", "one");
    b["attributes"]["type"] = json!("bezier");
    b["attributes"]["bezier"] = json!({"along":0.3,"normal":-0.25});
    let mut c = edge("c", "stn_c", "stn_d", "one");
    c["attributes"]["simple"] = json!({"offset":14});
    let ns = vec![
        node("stn_a", 0., 0.),
        node("stn_b", 120., 80.),
        node("stn_c", 230., 20.),
        node("stn_d", 350., 80.),
    ];
    let p = import(&source(ns.clone(), vec![a.clone(), b.clone(), c.clone()]));
    assert_eq!(
        array(&p, "paths").len(),
        1,
        "geometry and paint are intervals, not separate paths"
    );
    assert_eq!(array(&p["paths"][0], "nodeIds").len(), 4);
    assert_eq!(array(&p, "nodes").len(), 4);
    assert!(!array(&p, "pathOverrides").is_empty());
    let cache = railability::canvas::render::RenderCache::build(&p);
    let controls: Vec<_> = array(&p["paths"][0], "nodeIds")
        .iter()
        .filter_map(|id| cache.nodes.get(&id.as_u64().unwrap()))
        .filter_map(railability::canvas::render::control_point)
        .collect();
    let merged = railability::canvas::render::insertion_edges(
        &cache.lines[&p["paths"][0]["id"].as_u64().unwrap()],
        &controls,
    );
    for edge in [a, b, c] {
        let isolated = import(&source(ns.clone(), vec![edge]));
        let alone = railability::canvas::render::RenderCache::build(&isolated);
        let path = &isolated["paths"][0];
        let solo = &alone.paths[&path["id"].as_u64().unwrap()].points;
        for point in solo {
            assert!(
                merged.iter().any(|(_, a, b)| [a, b]
                    .iter()
                    .any(|q| (q.0 - point.0).hypot(q.1 - point.1) < 1e-7)),
                "joined edge preserves its independent geometry at {point:?}"
            );
        }
    }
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
fn component_typography_preserves_vertical_text_tracks_and_native_editing() {
    for rotation in [0, 45, 90, 135] {
        for vertical in [false, true] {
            for side in ["top", "middle", "bottom"] {
                let attrs = json!({"names":["駅名\n支線","Station\nBranch"],"lines":[-2,0,1],"rotate":rotation,"textVertical":vertical,"nameOffsetX":"middle","nameOffsetY":side,"preciseNameOffsets":{"x":13,"y":-17,"anchor":"middle"}});
                let input = source(
                    vec![
                        json!({"key":"stn_random","attributes":{"type":"jr-east-basic","x":200,"y":300,"jr-east-basic":attrs}}),
                    ],
                    vec![],
                );
                let mut p = import(&input);
                let id = p["nodes"][0]["id"].as_u64().unwrap();
                assert_eq!(p["nodes"][0]["labelLayout"]["main"]["vertical"], vertical);
                assert_eq!(
                    p["nodes"][0]["labelLayout"]["secondary"]["rotation"],
                    if vertical { 270. } else { 0. }
                );
                assert_eq!(
                    array(&p, "stationStyles")[0]["layers"]
                        .as_array()
                        .unwrap()
                        .len(),
                    3
                );
                let mut cache = rail_cache(&p);
                let before = cache.node_label_bounds(id).unwrap();
                p["nodes"][0]["position"] = json!([230, 350]);
                cache.update_node(&p, id);
                let after = cache.node_label_bounds(id).unwrap();
                assert!((after.0 - before.0 - 30.).abs() < 1e-6);
                assert!((after.1 - before.1 - 50.).abs() < 1e-6);
                p["nodes"][0]["name"] = json!("更长的可编辑车站名称");
                cache.update_node(&p, id);
                assert_ne!(cache.node_label_bounds(id).unwrap(), after);
                let saved = railx::encode(&p).unwrap();
                assert_eq!(document_io::load(&saved, "any.railx").unwrap().project, p);
                let mut renamed = rmp::import_rmp(&input, "unrelated-city.json")
                    .unwrap()
                    .project;
                renamed["metadata"]["name"] = json!("test.json");
                assert_eq!(renamed, import(&input));
            }
        }
    }
}
fn rail_cache(p: &Value) -> railability::canvas::render::RenderCache {
    railability::canvas::render::RenderCache::build(p)
}

#[test]
fn component_important_markers_and_badges_keep_names_and_sizes() {
    let v = source(
        vec![
            json!({"key":"stn_imp","attributes":{"x":0,"y":0,"type":"jr-east-imp","jr-east-imp":{"names":["中央","Central"],"textVertical":true,"mostImportant":true,"minLength":30}}}),
            json!({"key":"misc_node_badge","attributes":{"x":50,"y":60,"type":"jr-east-line-badge","jr-east-line-badge":{"names":["本線","Main Line"],"num":7,"color":["arbitrary","arbitrary","#ff8800","#000"]}}}),
        ],
        vec![],
    );
    let p = import(&v);
    let style = &p["stationStyles"][0]["layers"][0];
    assert_eq!(style["width"], 16.5);
    assert_eq!(style["height"], 37.5);
    assert_eq!(p["nodes"][0]["labelLayout"]["main"]["color"], "#ffffff");
    assert!(p["annotations"][0]["text"]
        .as_str()
        .unwrap()
        .contains("本線"));
    assert_eq!(p["annotations"][0]["secondaryText"], "Main Line");
}
