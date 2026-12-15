use std::io::Write;
use x2railx::{cslmap::TransitMode, import_with_options};
fn fixture(second: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><CSLExportXML><City>A &amp; B</City><Nodes>
<Node id="1"><Pos x="0" z="0"/></Node><Node id="2"><Pos x="1000" z="0"/></Node><Node id="3"><Pos x="500" z="1000"/></Node>
<Node id="4"><Pos x="4" z="0"/></Node><Node id="5"><Pos x="1004" z="0"/></Node><Node id="6"><Pos x="504" z="1000"/></Node>
</Nodes><Segments>
<Seg sn="10" en="11" icls="Train Track"><Points><P x="0" z="0"/><P x="500" z="-300"/><P x="1000" z="0"/></Points></Seg>
<Seg sn="11" en="12" icls="Train Track"><Points><P x="1000" z="0"/><P x="500" z="1000"/></Points></Seg>
<Seg sn="12" en="10" icls="Train Track"><Points><P x="500" z="1000"/><P x="0" z="0"/></Points></Seg>
<Seg sn="20" en="21" icls="Metro Track"><Points><P x="0" z="0"/><P x="500" z="-200"/><P x="1000" z="0"/></Points></Seg>
</Segments><Transports>
<Trans name="Outer" type="Train"><color r="12" g="34" b="56"/><Stops><Stop node="1"/><Stop node="2"/><Stop node="3"/></Stops></Trans>
<Trans name="Inner" type="Train"><Stops>{second}</Stops></Trans>
<Trans name="Metro" type="Metro"><Stops><Stop node="1"/><Stop node="2"/></Stops></Trans>
<Trans name="Empty" type="Train"><Stops/></Trans></Transports></CSLExportXML>"#
    )
}
fn source() -> String {
    fixture(r#"<Stop node="4"/><Stop node="6"/><Stop node="5"/>"#)
}
#[test]
fn xml_gzip_modes_and_native_roundtrip() {
    let xml = source();
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(xml.as_bytes()).unwrap();
    let gzip = gzip.finish().unwrap();
    for (mode, count) in [
        (TransitMode::Both, 2),
        (TransitMode::Train, 1),
        (TransitMode::Metro, 1),
    ] {
        let a = import_with_options(xml.as_bytes(), "map.cslmap", mode, true).unwrap();
        let b = import_with_options(&gzip, "map.cslmap.gz", mode, true).unwrap();
        assert_eq!(a.project, b.project);
        assert_eq!(a.project["paths"].as_array().unwrap().len(), count);
        assert_eq!(a.project["metadata"]["name"], "A & B");
        let encoded = x2railx::storage::railx::encode(&a.project).unwrap();
        assert_eq!(
            x2railx::storage::railx::decode(&encoded).unwrap(),
            a.project
        );
        let nodes = a.project["nodes"].as_array().unwrap();
        for path in a.project["paths"].as_array().unwrap() {
            let ids = path["nodeIds"].as_array().unwrap();
            if path["name"] == "Metro" {
                assert_ne!(ids.first(), ids.last());
            } else {
                assert_eq!(ids.first(), ids.last());
            }
            for id in ids {
                assert!(nodes.iter().any(|n| n["id"] == *id));
            }
            for pair in ids.windows(2) {
                if a.project["pathOverrides"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| {
                        s["startNodeId"] == pair[0]
                            && s["endNodeId"] == pair[1]
                            && s["geometry"]["kind"] == "quadratic"
                    })
                {
                    continue;
                }
                let p = |id: &serde_json::Value| {
                    nodes.iter().find(|n| n["id"] == *id).unwrap()["position"]
                        .as_array()
                        .unwrap()
                };
                let a = p(&pair[0]);
                let b = p(&pair[1]);
                let dx = (a[0].as_f64().unwrap() - b[0].as_f64().unwrap()).abs();
                let dy = (a[1].as_f64().unwrap() - b[1].as_f64().unwrap()).abs();
                assert!(
                    dx < 1e-6 || dy < 1e-6 || (dx - dy).abs() < 1e-6,
                    "geographic schematic edges must be octilinear"
                );
            }
        }
    }
}
#[test]
fn merge_opposite_rings_is_automatic_and_removes_unused_stations() {
    let xml = source();
    let result = import_with_options(xml.as_bytes(), "m", TransitMode::Train, true).unwrap();
    assert_eq!(result.project["paths"].as_array().unwrap().len(), 1);
    assert_eq!(result.project["paths"][0]["name"], "Outer");
    assert_eq!(result.project["paths"][0]["color"], "#0c2238");
    assert_eq!(
        result.project["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["station"] == true)
            .count(),
        3
    );
    assert!(result.notes.iter().any(|s| s.contains("自动合并")));
}
#[test]
fn incomplete_or_return_services_do_not_merge() {
    for stops in [
        r#"<Stop node="4"/><Stop node="5"/>"#,
        r#"<Stop node="4"/><Stop node="5"/><Stop node="6"/><Stop node="5"/>"#,
    ] {
        let xml = fixture(stops);
        let result = import_with_options(xml.as_bytes(), "m", TransitMode::Train, true).unwrap();
        assert_eq!(result.project["paths"].as_array().unwrap().len(), 2);
    }
    let xml = source().replace("x=\"504\"", "x=\"600\"");
    let result = import_with_options(xml.as_bytes(), "m", TransitMode::Train, true).unwrap();
    assert_eq!(result.project["paths"].as_array().unwrap().len(), 2);
}
#[test]
fn bad_xml_references_coordinates_and_gzip_fail() {
    for xml in [
        source().replace("node=\"6\"", "node=\"999\""),
        source().replace("x=\"504\"", "x=\"NaN\""),
        "<CSLExportXML>".into(),
        "<!DOCTYPE CSLExportXML [<!ENTITY a 'bad'>]><CSLExportXML>&a;</CSLExportXML>".into(),
    ] {
        assert!(import_with_options(xml.as_bytes(), "m.cslmap", TransitMode::Both, false).is_err());
    }
    assert!(import_with_options(&[0x1f, 0x8b, 0], "m.gz", TransitMode::Both, false).is_err());
}

#[test]
fn return_trip_becomes_an_open_trunk_even_when_simplification_is_off() {
    let xml = fixture(r#"<Stop node="4"/><Stop node="5"/><Stop node="6"/><Stop node="5"/>"#);
    let result = import_with_options(xml.as_bytes(), "map", TransitMode::Train, false).unwrap();
    let path = &result.project["paths"][1];
    let ids = path["nodeIds"].as_array().unwrap();
    assert_ne!(ids.first(), ids.last());
    let nodes = result.project["nodes"].as_array().unwrap();
    assert_eq!(
        ids.iter()
            .filter(|id| nodes
                .iter()
                .any(|n| n["id"] == **id && n["station"] == true))
            .count(),
        3
    );
}
#[test]
fn virtual_service_edges_cannot_shortcut_physical_track_bends() {
    let xml=source().replace("</Segments>", r#"<Seg sn="1" en="2" icls="Train Line"><Name>Train Line</Name><Points><P x="0" z="0"/><P x="1000" z="0"/></Points></Seg></Segments>"#);
    let a = import_with_options(source().as_bytes(), "m", TransitMode::Train, false).unwrap();
    let b = import_with_options(xml.as_bytes(), "m", TransitMode::Train, false).unwrap();
    assert_eq!(a.project, b.project);
}
#[test]
fn disconnected_tracks_fail_instead_of_inventing_a_connection() {
    let xml = source()
        .replace("en=\"11\"", "en=\"99\"")
        .replace("en=\"10\"", "en=\"98\"");
    assert!(import_with_options(xml.as_bytes(), "m", TransitMode::Train, false).is_err());
}

#[test]
fn multiple_stations_split_one_track_without_detours_to_its_endpoints() {
    let xml = r#"<CSLExportXML><Nodes><Node id="1"><Pos x="200" z="0"/></Node><Node id="2"><Pos x="500" z="0"/></Node><Node id="3"><Pos x="800" z="0"/></Node></Nodes><Segments><Seg sn="a" en="b" icls="Train Track"><Points><P x="0" z="0"/><P x="1000" z="0"/></Points></Seg></Segments><Transports><Trans type="Train"><Stops><Stop node="1"/><Stop node="2"/><Stop node="3"/><Stop node="2"/></Stops></Trans></Transports></CSLExportXML>"#;
    let result = import_with_options(xml.as_bytes(), "m", TransitMode::Train, false).unwrap();
    let nodes = result.project["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3);
    let ids = result.project["paths"][0]["nodeIds"].as_array().unwrap();
    assert_eq!(ids.len(), 3);
    assert_ne!(ids.first(), ids.last());
    let p = |i: usize| {
        [
            nodes[i]["position"][0].as_f64().unwrap(),
            nodes[i]["position"][1].as_f64().unwrap(),
        ]
    };
    let a = p(0);
    let b = p(1);
    let c = p(2);
    assert!(((a[0] - b[0]).hypot(a[1] - b[1]) - (b[0] - c[0]).hypot(b[1] - c[1])).abs() < 1e-6);
}

#[test]
fn explicit_transfer_clusters_survive_railx_roundtrip() {
    let result = import_with_options(
        fixture(r#"<Stop node="4"/><Stop node="5"/>"#).as_bytes(),
        "m",
        TransitMode::Train,
        false,
    )
    .unwrap();
    let clusters = result.project["interchanges"].as_array().unwrap();
    assert_eq!(clusters.len(), 2);
    for cluster in clusters {
        assert_eq!(cluster["connectionType"], 4);
        assert_eq!(cluster["nodeIds"].as_array().unwrap().len(), 2);
        for id in cluster["nodeIds"].as_array().unwrap() {
            assert!(result.project["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == *id && n["station"] == true));
        }
    }
    let encoded = x2railx::storage::railx::encode(&result.project).unwrap();
    assert_eq!(
        x2railx::storage::railx::decode(&encoded).unwrap()["interchanges"],
        result.project["interchanges"]
    );
    let simplified = import_with_options(
        fixture(r#"<Stop node="4"/><Stop node="5"/>"#).as_bytes(),
        "m",
        TransitMode::Train,
        true,
    )
    .unwrap();
    assert_eq!(
        simplified.project["interchanges"],
        result.project["interchanges"]
    );
}

#[test]
fn simplify_switch_preserves_samples_when_off_and_uses_native_curves_when_on() {
    let samples = (0..=1000)
        .map(|i| {
            let x = i as f64;
            let z = -300. * (i as f64 * std::f64::consts::PI / 1000.).sin();
            format!("<P x=\"{x}\" z=\"{z}\"/>")
        })
        .collect::<String>();
    let xml = source().replace(
        "<P x=\"0\" z=\"0\"/><P x=\"500\" z=\"-300\"/><P x=\"1000\" z=\"0\"/>",
        &samples,
    );
    let original = import_with_options(xml.as_bytes(), "m", TransitMode::Train, false).unwrap();
    let simple = import_with_options(xml.as_bytes(), "m", TransitMode::Train, true).unwrap();
    assert_eq!(original.project["paths"].as_array().unwrap().len(), 1);
    assert_eq!(simple.project["paths"].as_array().unwrap().len(), 1);
    assert!(
        original.project["nodes"].as_array().unwrap().len()
            > simple.project["nodes"].as_array().unwrap().len()
    );
    assert!(original.project["pathOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["geometry"]["kind"] != "quadratic"));
    assert!(simple.project["pathOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["geometry"]["kind"] == "quadratic"));
    let stations = |p: &serde_json::Value| {
        p["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["station"] == true)
            .map(|n| {
                [
                    n["position"][0].as_f64().unwrap(),
                    n["position"][1].as_f64().unwrap(),
                ]
            })
            .collect::<Vec<_>>()
    };
    let a = stations(&original.project);
    let b = stations(&simple.project);
    assert_eq!(a.len(), b.len());
    for i in 1..a.len() {
        for k in 0..2 {
            assert!(((a[i][k] - a[0][k]) - (b[i][k] - b[0][k])).abs() < 1e-7);
        }
    }
    assert_eq!(
        x2railx::import_with_mode(xml.as_bytes(), "m", TransitMode::Train).unwrap().project,
        simple.project
    );
}
