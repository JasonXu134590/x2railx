// SPDX-License-Identifier: AGPL-3.0-only
use serde_json::{json, Value};
use x2railx::{aarc::vm, cslmap::TransitMode, prepare, storage::railx};

#[test]
fn request_shares_remapped_ids_and_only_embeds_referenced_scripts() {
    let src = json!({"points":[{"id":-25,"pos":[0,0],"sta":1,"name":"A"},{"id":2,"pos":[14,0],"sta":1,"name":"B"}],
      "config":{"staStyleChain":["res:4","default","res:5"]},
      "lines":[{"id":3,"pts":[-25,2],"name":"Blue","width":1,"type":0,"color":"#1122FF"}],
      "staStyles":[{"id":4,"code":"selected-script"},{"id":5,"code":"unreachable-script"}]});
    let mut request = None;
    let mut out = prepare(
        &serde_json::to_vec(&src).unwrap(),
        "input.json",
        TransitMode::Both,
        true,
        Some(&mut request),
    )
    .unwrap();
    let r: Value = serde_json::from_str(&request.unwrap()).unwrap();
    let id = out.project["nodes"][0]["id"].as_u64().unwrap();
    assert_eq!(r["points"][0]["id"], id);
    assert_eq!(r["clusters"][0], json!([id, 2]));
    assert_eq!(r["staStyles"].as_array().unwrap().len(), 1);
    assert!(!out.project.to_string().contains("selected-script"));
    let mut patch = json!({"styles":[{"schema":2,"name":"A","layers":[{"shape":"ellipse","width":5,"height":5}]}],
        "bindings":[{"id":id,"style":0,"params":{}},{"id":2,"style":3,"params":{}}],"notes":[]});
    let old = out.project.clone();
    assert!(vm::apply(&mut out, &patch.to_string()).is_err());
    assert_eq!(old, out.project);
    patch["bindings"][1]["style"] = json!(0);
    patch["bindings"][1]["label"] = json!({"size":-1,"offset":[0,0]});
    assert!(vm::apply(&mut out, &patch.to_string()).is_err());
    assert_eq!(old, out.project);
    patch["bindings"][1]["label"] = Value::Null;
    patch["interchangeColor"] = json!("invalid");
    assert!(vm::apply(&mut out, &patch.to_string()).is_err());
    assert_eq!(old, out.project);
    patch["interchangeColor"] = json!("#123ABC");
    vm::apply(&mut out, &patch.to_string()).unwrap();
    assert_eq!(out.project["settings"]["interchangeColor"], "#123ABC");
    assert_eq!(
        out.project["nodes"][0]["stationStyleId"],
        out.project["nodes"][1]["stationStyleId"]
    );
    assert_eq!(
        railx::decode(&railx::encode(&out.project).unwrap()).unwrap(),
        out.project
    );
}

#[test]
#[ignore = "requires external project and built VM"]
fn lanwan_native_styles_survive_roundtrip() {
    let input = std::fs::read("../Examples/岚湾轨道交通.aarc.json").unwrap();
    let mut request = None;
    let mut out = prepare(
        &input,
        "renamed.json",
        TransitMode::Both,
        true,
        Some(&mut request),
    )
    .unwrap();
    let baseline = out.project.clone();
    vm::run_cli(request, &mut out).unwrap();
    let p = out.project;
    for field in ["paths", "interchanges", "annotations"] {
        assert_eq!(p[field], baseline[field]);
    }
    let styles = p["stationStyles"].as_array().unwrap();
    assert!(
        styles.len() <= 6
            && styles
                .iter()
                .all(|s| s["schema"] == 2 && !s.to_string().contains("<svg"))
    );
    let nodes = p["nodes"].as_array().unwrap();
    assert_eq!(nodes.iter().filter(|n| n["station"] == true).count(), 875);
    assert_eq!(
        nodes
            .iter()
            .filter(|n| n["clusterStyleId"].is_u64())
            .count(),
        115
    );
    for (i, n) in nodes.iter().enumerate() {
        if n["station"] != true {
            continue;
        }
        for k in [
            "name",
            "secondaryName",
            "position",
            "labelOffset",
            "labelLayout",
        ] {
            assert_eq!(n[k], baseline["nodes"][i][k]);
        }
        assert!(styles.iter().any(|s| s["id"] == n["stationStyleId"]));
    }
    assert!(!p.to_string().contains("drawPoint"));
    let back = railx::decode(&railx::encode(&p).unwrap()).unwrap();
    assert_eq!(back["stationStyles"], p["stationStyles"]);
    assert!(back["nodes"] == p["nodes"]);
}
