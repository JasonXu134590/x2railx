// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) Railability contributors
use serde_json::{json, Value};
use x2railx::aarc;

fn source() -> Value {
    json!({"points":[
        {"id":1,"pos":[100,100],"sta":1,"name":"中央","nameS":"Central","nameSize":1.5,"nameSSize":0.8,"nameAngle":0.5,"nameScaleX":0.7,"nameScaleY":1.2,"nameSScaleX":1.1,"nameCarpet":{"width":2,"opacity":0.4,"color":"#aabbcc"},"noCluster":true,"staNumberPerLine":{"10":"01"},"staNumberSkipPerLine":{"10":true},"runningDirPerLine":{"10":1},"turnRadiusPerLine":{"10":{"corner":0,"segHead":12}}},
        {"id":2,"pos":[300,100],"sta":true,"name":"北","staNumberPerLine":{"10":"02"}},
        {"id":3,"pos":[300,300],"sta":1,"name":"东"}
    ],"lines":[
        {"id":10,"pts":[1,2,3],"name":"支线","nameShort":"A","color":"#ff0000","parent":11,"gradient":{"targetColor":"#0000ff","angle":0.,"range":[0.2,0.8]},"carpet":true,"carpetWidth":12,"carpetOpacity":0.3,"locked":true,"style":20},
        {"id":11,"pts":[1,3],"name":"主线","color":"#ff0000"}
    ],"textTags":[{"id":30,"pos":[220,200],"text":"测试","angle":1.,"zIndex":4,"carpet":false}],
    "lineStyles":[{"id":20,"layers":[{"width":1,"colorMode":"bg","patternEmbedded":{"width":12,"height":12,"grid":{"width":2,"color":"#112233","horizontal":true,"fall45":true}}}]}],
    "selectionGroups":[{"id":40,"name":"中心组合","ptIds":[1,2],"tagIds":[30]}],
    "config":{"staNameCarpet":{"width":1.3,"color":"#eeeeee","opacity":0.6},"lineCarpetOpacity":0.8},"cvsSize":[600,400]})
}

#[test]
fn current_fields_become_editable_native_data_and_survive_storage() {
    let input = source();
    let doc = x2railx::import(input.to_string().as_bytes(), "new format.aarc.json")
        .unwrap()
        .project;
    assert_eq!(doc["paths"][0]["numbering"]["prefix"], "A");
    assert_eq!(doc["paths"][0]["numbering"]["numbers"]["1"], "01");
    assert_eq!(doc["paths"][0]["stationDirections"]["1"], "forward");
    assert_eq!(doc["paths"][0]["backdropPadding"], 12);
    assert_eq!(doc["paths"][0]["paint"]["color"], "#0000ff");
    assert_eq!(doc["paths"][0]["locked"], true);
    assert_eq!(doc["nodes"][1]["station"], true);
    assert_eq!(doc["nodes"][0]["separateCluster"], true);
    assert_eq!(doc["nodes"][0]["labelHaloColor"], "#aabbcc");
    assert_eq!(doc["nodes"][0]["labelLayout"]["main"]["scaleX"], 0.7);
    assert_eq!(doc["nodes"][0]["labelLayout"]["secondary"]["scaleY"], 1.2);
    assert_eq!(
        doc["nodes"][0]["combinationId"],
        doc["annotations"][0]["combinationId"]
    );
    assert_eq!(doc["annotations"][0]["layer"], 4.);
    assert_eq!(doc["annotations"][0]["labelHaloOpacity"], 0.);
    assert_eq!(doc["pathStyles"][0]["layers"][0]["colorMode"], "background");
    assert!(doc["pathStyles"][0]["layers"][0]["hatch"].is_object());
    assert!(x2railx::storage::railx4::encode(&doc)
        .unwrap()
        .starts_with(b"RAILX"));
    let serialized = doc.to_string();
    for key in [
        "runningDirPerLine",
        "staNumberPerLine",
        "patternEmbedded",
        "staStyles",
        "tagStyles",
        "nameAngle",
        "nameScaleX",
        "carpetWidth",
    ] {
        assert!(!serialized.contains(key), "external field leaked: {key}");
    }
}

#[test]
fn repeated_stations_resolve_to_the_correct_native_occurrence() {
    let doc=aarc::import_aarc(&json!({"points":[{"id":1,"pos":[0,0]},{"id":2,"pos":[100,0]},{"id":3,"pos":[100,100]}],"lines":[{"id":10,"pts":[1,2,3,1]}],"lineStyles":[{"id":20,"layers":[]}],"styleSlices":[{"id":30,"line":10,"fromPt":2,"toPt":1,"style":20}]}),"loop").unwrap();
    assert_eq!(doc["pathOverrides"][0]["startVertexId"], 2);
    assert_eq!(doc["pathOverrides"][0]["endVertexId"], 4);
}

#[test]
fn signed_aarc_ids_keep_references_and_style_inheritance() {
    let input = json!({
        "idIncre": 20,
        "points": [
            {"id":-2,"pos":[0,0],"turnRadiusPerLine":{"-3":{"corner":12}},
             "staNumberPerLine":{"-3":"01"},"runningDirPerLine":{"-3":2}},
            {"id":2,"pos":[100,0]},
            {"id":3,"pos":[100,100]}
        ],
        "lines": [
            {"id":-3,"pts":[-2,2,27,3],"parent":-4,"style":-1,"group":-5,
             "gradient":{"targetLine":-4}},
            {"id":-4,"pts":[2,3],"color":"#123456","style":-6}
        ],
        "pointLinks":[{"pts":[-2,2],"type":4}],
        "lineGroups":[{"id":-5}],
        "lineStyles":[{"id":-6,"layers":[{"pattern":-8}]},{"id":-1,"layers":[]}],
        "patterns":[{"id":-8,"grid":{"horizontal":true}}],
        "styleSlices":[{"line":-3,"fromPt":-2,"toPt":3,"style":-6}],
        "textTags":[{"id":-7,"pos":[0,0],"text":"Branch","forId":-3,"icon":-9}],
        "textTagIcons":[{"id":-9,"name":"airport"}],
        "selectionGroups":[{"ptIds":[-2],"tagIds":[-7]}]
    });
    let doc = x2railx::import(input.to_string().as_bytes(), "signed.aarc.json")
        .unwrap()
        .project;
    let node = &doc["nodes"][0];
    let id = node["id"].as_u64().unwrap();
    let key = id.to_string();
    let branch = &doc["paths"][0];
    let parent = &doc["paths"][1];
    let tag = &doc["annotations"][0];
    let span = &doc["pathOverrides"][0];
    assert_eq!(branch["nodeIds"], json!([id, 2, 3]));
    assert_eq!(doc["interchanges"][0]["nodeIds"], json!([id, 2]));
    assert_eq!(branch["parentId"], parent["id"]);
    assert_eq!(branch["groupId"], doc["groups"][0]["id"]);
    assert_eq!(branch["styleId"], "inherit");
    assert_eq!(branch["paint"]["color"], "#123456");
    assert_eq!(branch["geometry"]["corners"][&key]["radius"], 12);
    assert_eq!(branch["numbering"]["numbers"][&key], "01");
    assert_eq!(branch["stationDirections"][&key], "reverse");
    assert_eq!(tag["targetId"], branch["id"]);
    assert_eq!(tag["iconId"], doc["icons"][0]["id"]);
    assert!(node["combinationId"].is_u64());
    assert_eq!(tag["combinationId"], node["combinationId"]);
    assert_eq!(span["pathId"], branch["id"]);
    assert_eq!(span["styleId"], parent["styleId"]);
    assert_eq!(span["startNodeId"], id);
    assert_eq!(span["endNodeId"], 3);
    assert_eq!(
        doc["pathStyles"][0]["layers"][0]["hatch"]["angles"],
        json!([0.0])
    );
}

#[test]
fn missing_line_styles_follow_aarc_fallbacks() {
    let input = json!({
        "points": [
            {"id":1,"pos":[0,0]}, {"id":2,"pos":[100,0]}, {"id":3,"pos":[200,0]},
            {"id":4,"pos":[300,0]}, {"id":5,"pos":[400,0]}, {"id":6,"pos":[500,0]}
        ],
        "lines": [
            {"id":10,"pts":[1,2],"parent":11,"style":283,"color":"#8246AF","width":1.75},
            {"id":11,"pts":[1,2,3,4,5,6],"style":20},
            {"id":12,"pts":[1,2],"parent":11,"style":-1}
        ],
        "lineStyles": [{"id":20,"layers":[]},{"id":21,"layers":[]}],
        "styleSlices": [
            {"id":30,"line":11,"fromPt":1,"toPt":2,"style":283},
            {"id":31,"line":11,"fromPt":2,"toPt":3,"style":-283},
            {"id":32,"line":11,"fromPt":3,"toPt":4,"style":-1},
            {"id":33,"line":11,"fromPt":4,"toPt":5,"style":0},
            {"id":34,"line":11,"fromPt":5,"toPt":6,"style":21}
        ]
    });
    let doc = x2railx::import(input.to_string().as_bytes(), "deleted-style.aarc.json")
        .unwrap()
        .project;

    assert_eq!(doc["paths"][0]["styleId"], 0);
    assert_eq!(doc["paths"][0]["color"], "#8246AF");
    assert_eq!(doc["paths"][0]["width"], 1.75);
    assert_eq!(doc["paths"][1]["styleId"], 20);
    assert_eq!(doc["paths"][2]["styleId"], "inherit");
    let spans = doc["pathOverrides"].as_array().unwrap();
    assert_eq!(spans.len(), 5);
    for span in &spans[..3] {
        assert!(span.get("styleId").is_none());
    }
    assert_eq!(spans[3]["styleId"], 0);
    assert_eq!(spans[4]["styleId"], 21);
    assert!(x2railx::storage::railx4::encode(&doc).is_ok());

    let mut malformed = input;
    malformed["lines"][0]["style"] = json!("283");
    assert!(aarc::import_aarc(&malformed, "invalid-style").is_err());
}

#[test]
fn aarc_string_style_numbers_convert_before_native_validation_and_reopen() {
    let source = json!({"points":[{"id":1,"pos":[0,0],"sta":1},{"id":2,"pos":[100,0],"sta":1}],
        "lines":[{"id":10,"pts":[1,2],"style":18912}],
        "lineStyles":[{"id":18912,"name":"0123","layers":[
            {"width":" 0.6 ","offset":"-4","opacity":"5e-1","dash":"4 4","color":"#ffffff"},
            {"width":0,"offset":0,"opacity":0}, {"width":null,"offset":null,"opacity":null}]}]});
    let doc = x2railx::import(source.to_string().as_bytes(), "older.aarc.json")
        .unwrap()
        .project;
    let layer = &doc["pathStyles"][0]["layers"][0];
    assert_eq!(
        layer,
        &json!({"width":0.6,"offset":-4.0,"opacity":0.5,"dash":"4 4","color":"#ffffff"})
    );
    assert_eq!(doc["pathStyles"][0]["name"], "0123");
    assert_eq!(
        doc["pathStyles"][0]["layers"][1],
        source["lineStyles"][0]["layers"][1]
    );
    assert_eq!(doc["pathStyles"][0]["layers"][2], json!({}));
    for bad in ["NaN", "inf", "1e999", "invalid"] {
        let mut broken = source.clone();
        broken["lineStyles"][0]["layers"][0]["width"] = json!(bad);
        assert!(aarc::import_aarc(&broken, "invalid").is_err());
    }
}

#[test]
fn text_export_preserves_static_map_and_reports_script_fallback() {
    let mut input = source();
    input["schema"] = json!("aarc.project");
    input["config"]["staStyleChain"] = json!(["custom"]);
    input["staStyles"] = json!([{"id":"custom","code":"untrusted code"}]);
    let wrapped = serde_json::to_string(&input.to_string()).unwrap();
    let converted = x2railx::import(wrapped.as_bytes(), "export.txt").unwrap();
    assert_eq!(converted.project["paths"][0]["nodeIds"], json!([1, 2, 3]));
    assert!(converted
        .notes
        .iter()
        .any(|note| note.contains("自定义车站脚本")));
    assert!(!converted.project.to_string().contains("untrusted code"));
}

#[test]
fn leveled_style_chains_and_time_slices_report_static_fallback() {
    let mut input = source();
    input["points"][0]["staStyleChain"] = json!(["res:40"]);
    input["lines"][0]["staStyleChain"] = json!(["res:40"]);
    input["lineGroups"] = json!([{"id":50,"staStyleChain":["res:40"]}]);
    input["config"]["lineGroupDefault"] = json!({"staStyleChain":["res:40"]});
    input["config"]["staStyleChain"] = json!(["default", "res:40"]);
    input["timeSlices"] = json!([{"id":60,"line":10,"fromPt":1,"toPt":2,"time":{"open":20261001}}]);
    let imported = x2railx::import(input.to_string().as_bytes(), "modern.aarc.json").unwrap();
    assert!(imported.notes.iter().any(|note| {
        note.contains("默认线路组、线路组、线路、控制点") && !note.contains("全局")
    }));
    assert!(imported.notes.iter().any(|note| note.contains("时间切片")));
}

#[test]
fn label_defaults_preserve_alignment_fonts_and_line_badge_colors() {
    let input = json!({
        "points": [{"id":1,"pos":[0,0]},{"id":2,"pos":[100,0]}],
        "lines": [{"id":10,"pts":[1,2],"tagTextColor":"#ffffff"}],
        "textTags": [
            {"id":20,"pos":[0,0],"forId":10,"anchorX":-1,"textAlign":null,
             "textOp":{"color":"#000000","size":2}},
            {"id":21,"pos":[0,0],"text":"Plain","textOp":{"font":"Local Font"}}
        ],
        "config": {
            "textTagForLine":{"anchorY":1,"textAlign":1},
            "textTagPlain":{"textAlign":1},
            "textTagFont":"Map Font","textTagFontWeight":"500","textTagFontStyle":"italic",
            "textTagSubFont":"Secondary Font"
        }
    });
    let doc = aarc::import_aarc(&input, "labels").unwrap();
    let badge = &doc["annotations"][0];
    let plain = &doc["annotations"][1];
    assert_eq!(badge["anchor"], json!([-1.0, 1.0]));
    assert_eq!(badge["align"], -1.0);
    assert_eq!(
        badge["style"],
        json!({"color":"#ffffff","size":2,"font":"Map Font","weight":"500","style":"italic"})
    );
    assert_eq!(
        badge["secondaryStyle"],
        json!({"color":"#ffffff","font":"Secondary Font"})
    );
    assert_eq!(plain["style"]["font"], "Local Font");
    assert_eq!(plain["align"], 1.0);
}

#[test]
fn sub_unit_scales_and_line_badges_match_aarc_rendering() {
    let input = json!({
        "points": [
            {"id":1,"pos":[100,100],"sta":1,"name":"北山","nameS":"Beishan","nameP":[10,10],"nameSize":0,"nameSSize":0},
            {"id":2,"pos":[300,100],"sta":0},
            {"id":3,"pos":[500,100],"sta":1,"name":"电车站","nameP":[0,-12]},
            {"id":4,"pos":[100,200],"sta":0},
            {"id":5,"pos":[500,200],"sta":0}
        ],
        "lines": [
            {"id":10,"pts":[1,2],"name":"1号线","color":"#00a2e0","width":0.75,"ptNameSize":0.675,"ptNameSSize":0.5625,"carpet":false},
            {"id":11,"pts":[2,3],"name":"T1线","color":"#5eb3e4","width":0.5,"ptSize":0.5,"ptNameSize":0.4,"ptNameSSize":0.3,"carpet":false},
            {"id":12,"pts":[4,5],"name":"兰江","type":1,"colorPre":2,"width":5.3}
        ],
        "textTags": [
            {"id":20,"pos":[200,100],"forId":10,"text":"快","padding":0,"width":0,
             "textOp":{"size":0.5,"color":"#333333"},"textSOp":{"size":0,"color":"#999999"}},
            {"id":21,"pos":[250,150],"forId":12,"text":"兰江",
             "textOp":{"size":1,"color":"#333333"}}
        ],
        "config": {
            "lineCarpet": false,
            "lineTurn45Ratio": 0.5,
            "lineTurn135Ratio": 1.8,
            "textTagForLine": {"edgeAnchorOutsidePadding": true, "fontSize": 1, "subFontSize": 1, "padding": 1, "width": 0}
        }
    });
    let doc = aarc::import_aarc(&input, "sub-unit").unwrap();
    // Node 1 (metro): labelScale = 0.675, secondary size = 18 * 0.5625 / 0.675 = 15.0
    let n1 = &doc["nodes"][0];
    assert_eq!(n1["labelScale"], 0.675);
    assert!((n1["labelLayout"]["secondary"]["size"].as_f64().unwrap() - 15.0).abs() < 1e-6);
    assert!(n1["stationStyleId"].is_u64());
    // Node 2 (unnamed bend point): no labelLayout generated
    assert!(doc["nodes"][1].get("labelLayout").is_none());
    // Node 3 (tram): labelScale = 0.4, smaller station style
    let n3 = &doc["nodes"][2];
    assert_eq!(n3["labelScale"], 0.4);
    assert!(n3["stationStyleId"].is_u64());
    assert_ne!(n1["stationStyleId"], n3["stationStyleId"]);
    assert_eq!(doc["stationStyles"].as_array().unwrap().len(), 2);
    // Rail line badge: textOp.color stripped, padding: 0 preserved, size not bloated, halo disabled
    let badge = &doc["annotations"][0];
    assert!(badge["style"].get("color").is_none());
    assert_eq!(badge["padding"], 0);
    assert!(badge.get("width").is_none());
    assert!((badge["style"]["size"].as_f64().unwrap() - 0.5).abs() < 1e-6);
    assert_eq!(doc["settings"]["lineBadgeHaloOpacity"], 0.0);
    // Terrain tag: white text on water #c3e5eb, water-colored halo
    let terrain_tag = &doc["annotations"][1];
    assert!((terrain_tag["style"]["size"].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert_eq!(terrain_tag["style"]["color"], "#ffffff");
    assert_eq!(terrain_tag["labelHaloColor"], "#c3e5eb");
    // angleRadii order is [135°, 45°]
    assert_eq!(doc["paths"][0]["geometry"]["angleRadii"], json!([1.8, 0.5]));
    // Terrain line with width 5.3 keeps AARC corner = 30 + 14 * 5.3 / 2 = 67.1
    assert!((doc["paths"][2]["geometry"]["corner"].as_f64().unwrap() - 67.1).abs() < 1e-6);
}

#[test]
fn free_points_become_direct_polyline_overrides() {
    let input = json!({
        "points": [
            {"id":1,"pos":[0,0],"sta":1},
            {"id":2,"pos":[100,40],"sta":1,"free":true},
            {"id":3,"pos":[220,120],"sta":1},
            {"id":4,"pos":[320,120],"sta":1}
        ],
        "lines": [{"id":10,"pts":[1,2,3,4],"color":"#ff0000"}]
    });
    let doc = aarc::import_aarc(&input, "free").unwrap();
    let overrides = doc["pathOverrides"].as_array().unwrap();
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0]["startNodeId"], 1);
    assert_eq!(overrides[0]["endNodeId"], 3);
    assert_eq!(overrides[0]["geometry"]["kind"], "polyline");
}

#[test]
fn side_placed_station_names_stay_vertically_centered_with_label_layout() {
    let input = json!({
        "points": [
            {"id":1,"pos":[100,100],"sta":1,"name":"燕子矶东","nameS":"Yanziji East","nameP":[13.5,0]},
            {"id":2,"pos":[100,300],"sta":1}
        ],
        "lines": [
            {"id":10,"pts":[1,2],"width":0.75,"ptNameSize":0.675,"ptNameSSize":0.5625,"color":"#00a2e0"}
        ]
    });
    let doc = aarc::import_aarc(&input, "vertical").unwrap();
    let layout = &doc["nodes"][0]["labelLayout"];
    let main_row = layout["main"]["lineHeight"].as_f64().unwrap();
    let sub_row = layout["secondary"]["lineHeight"].as_f64().unwrap();
    let expected_top = -(main_row + sub_row) / 2.0;
    let main_oy = layout["main"]["offset"][1].as_f64().unwrap();
    assert!(
        (main_oy - expected_top).abs() < 1e-6,
        "expected vertically centered main offset {expected_top}, got {main_oy}"
    );
}

#[test]
fn independent_station_names_keep_inherited_cluster_scale() {
    let mut input = json!({
        "points":[
            {"id":1,"pos":[100,100],"sta":1,"name":"First","nameAngle":0.25},
            {"id":2,"pos":[105,100],"sta":1,"name":"Second"},
            {"id":3,"pos":[300,100],"sta":1}
        ],
        "lines":[{"id":10,"pts":[2,3],"ptNameSize":2.5}]
    });
    let normal = aarc::import_aarc(&input, "cluster").unwrap();
    assert_eq!(normal["nodes"][0]["labelScale"], 2.5);

    input["config"]["automaticStationClusters"] = json!(false);
    let separate = aarc::import_aarc(&input, "separate").unwrap();
    assert_eq!(separate["nodes"][0]["labelScale"], 1.0);

    input["pointLinks"] = json!([{"pts":[1,2],"type":4}]);
    let explicit = aarc::import_aarc(&input, "explicit").unwrap();
    assert_eq!(explicit["nodes"][0]["labelScale"], 2.5);
}
