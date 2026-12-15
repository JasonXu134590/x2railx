// SPDX-License-Identifier: AGPL-3.0-only
//! Only native styles cross this boundary. Source code stays in the transient request.
use super::*;
use crate::rmp::Imported;
use anyhow::{ensure, Result};
use serde::Deserialize;

pub(super) fn request(source: &Value, clusters: &[Vec<u64>]) -> Result<Option<String>> {
    let mut keys = HashSet::new();
    let config = &source["config"];
    for owner in [config, &config["lineGroupDefault"]].into_iter().chain(
        ["points", "lines", "lineGroups"]
            .into_iter()
            .flat_map(|k| items(source, k)),
    ) {
        for key in items(owner, "staStyleChain")
            .iter()
            .filter_map(Value::as_str)
        {
            if key == "default" {
                break;
            }
            if let Some(id) = key.strip_prefix("res:").and_then(|v| v.parse::<u64>().ok()) {
                keys.insert(id);
            }
        }
    }
    if keys.is_empty() {
        return Ok(None);
    }
    let resources: Vec<_> = items(source, "staStyles")
        .iter()
        .filter(|s| s["id"].as_u64().is_some_and(|id| keys.contains(&id)))
        .collect();
    if resources.is_empty() {
        return Ok(None);
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Request<'a> {
        points: &'a Value,
        lines: &'a Value,
        config: &'a Value,
        line_groups: &'a Value,
        point_links: &'a Value,
        cvs_size: &'a Value,
        sta_styles: Vec<&'a Value>,
        clusters: &'a [Vec<u64>],
    }
    Ok(Some(serde_json::to_string(&Request {
        points: &source["points"],
        lines: &source["lines"],
        config,
        line_groups: &source["lineGroups"],
        point_links: &source["pointLinks"],
        cvs_size: &source["cvsSize"],
        sta_styles: resources,
        clusters,
    })?))
}

#[derive(Deserialize)]
struct NamePlacement {
    offset: [f64; 2],
    size: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Binding {
    id: u64,
    style: usize,
    params: Value,
    #[serde(default)]
    cluster: bool,
    #[serde(default)]
    no_leader: bool,
    label: Option<NamePlacement>,
}
#[derive(Deserialize)]
struct Patch {
    styles: Vec<Value>,
    bindings: Vec<Binding>,
    notes: Vec<String>,
    #[serde(default, rename = "interchangeColor")]
    interchange_color: Option<String>,
}

pub fn apply(imported: &mut Imported, raw: &str) -> Result<()> {
    ensure!(raw.len() <= 16 * 1024 * 1024, "样式输出过大");
    let Patch {
        mut styles,
        bindings,
        notes,
        interchange_color,
    } = serde_json::from_str(raw)?;
    let doc = &mut imported.project;
    let base = doc["nextEntityId"].as_u64().context("缺少实体编号")?;
    ensure!(
        styles.len() <= 1024 && base + (styles.len() as u64) < MAX_ID,
        "样式数量超过上限"
    );
    for (i, st) in styles.iter_mut().enumerate() {
        ensure!(
            st["schema"] == 2
                && st["layers"]
                    .as_array()
                    .is_some_and(|l| !l.is_empty() && l.len() <= 128),
            "无效车站样式"
        );
        st["id"] = json!(base + i as u64);
    }
    let ids: HashMap<_, _> = items(doc, "nodes")
        .iter()
        .enumerate()
        .filter(|(_, n)| n["station"] == true)
        .filter_map(|(i, n)| Some((n["id"].as_u64()?, i)))
        .collect();
    ensure!(
        bindings
            .iter()
            .all(|b| ids.contains_key(&b.id) && b.style < styles.len() && b.params.is_object()),
        "无效车站绑定"
    );
    for label in bindings.iter().filter_map(|b| b.label.as_ref()) {
        ensure!(
            label.size.is_finite()
                && (1.0..=256.0).contains(&label.size)
                && label
                    .offset
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 1000.0),
            "无效站名定位参数"
        );
    }
    if let Some(color) = interchange_color {
        ensure!(
            color.len() == 7
                && color.starts_with('#')
                && color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
            "无效换乘颜色"
        );
        doc["settings"]["interchangeColor"] = json!(color);
    }
    if bindings.is_empty() {
        imported.notes.extend(notes);
        return Ok(());
    }
    let mut replaced = HashSet::new();
    for b in bindings {
        let n = &mut doc["nodes"][ids[&b.id]];
        let id = json!(base + b.style as u64);
        if b.cluster {
            n["clusterStyleId"] = id;
            n["clusterAppearance"] = json!({"styleParams":b.params});
        } else {
            if let Some(old) = n["stationStyleId"].as_u64() {
                replaced.insert(old);
            }
            n["stationStyleId"] = id;
            n["styleParams"] = b.params;
        }
        if let Some(label) = b.label {
            n["labelOffset"] = json!(label.offset);
            n["anchor"] = json!([0, 0]);
            n["labelScale"] = json!(1);
            if let Some(main) = n["labelLayout"]["main"].as_object_mut() {
                main.insert("size".into(), json!(label.size));
                main.insert("lineHeight".into(), json!(label.size * 1.16));
                main.insert("anchor".into(), json!([0, 0]));
                main.insert("offset".into(), json!([0, 0]));
            }
            if let Some(sub) = n["labelLayout"]["secondary"].as_object_mut() {
                sub.insert("anchor".into(), json!([0, 1]));
                sub.insert("offset".into(), json!([0, label.size * 0.8]));
            }
        }
        if b.no_leader {
            n["noLeader"] = json!(true)
        }
    }
    for n in items(doc, "nodes") {
        for key in ["stationStyleId", "clusterStyleId"] {
            if let Some(id) = n[key].as_u64() {
                replaced.remove(&id);
            }
        }
    }
    doc["nextEntityId"] = json!(base + styles.len() as u64);
    if !doc["stationStyles"].is_array() {
        doc["stationStyles"] = json!([])
    }
    let out = doc["stationStyles"].as_array_mut().unwrap();
    out.retain(|s| !s["id"].as_u64().is_some_and(|id| replaced.contains(&id)));
    out.extend(styles);
    imported.notes.retain(|s| !s.starts_with("自定义车站脚本"));
    imported.notes.extend(notes);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run_cli(request: Option<String>, imported: &mut Imported) -> Result<()> {
    use std::process::{Command, Stdio};
    let Some(input) = request else {
        return Ok(());
    };
    let file = std::env::current_exe()?.with_file_name("aarcs-vm.mjs");
    let file = if file.is_file() {
        file
    } else {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("packages/x2railx-aarcs-vm/dist/cli.mjs")
    };
    ensure!(file.is_file(), "请构建 x2railx-aarcs-vm");
    let mut child = Command::new("node")
        .arg("--max-old-space-size=384")
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let result = communicate(&mut child, input, std::time::Duration::from_secs(45))?;
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        let detail = err.trim();
        let detail: String = detail.chars().take(200).collect();
        if detail.is_empty() {
            anyhow::bail!("样式 VM 未能完成转换");
        }
        anyhow::bail!("样式 VM 未能完成转换：{detail}");
    }
    apply(imported, std::str::from_utf8(&result.stdout)?)
}

// Keep the deadline independent of Node's event loop, including blocked pipe I/O.
#[cfg(not(target_arch = "wasm32"))]
fn communicate(
    child: &mut std::process::Child,
    input: String,
    limit: std::time::Duration,
) -> Result<std::process::Output> {
    use std::{
        io::{Read, Write},
        thread,
        time::{Duration, Instant},
    };
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input.as_bytes()));
        let drain = |stream: &mut dyn Read, cap: u64| -> std::io::Result<Vec<u8>> {
            let mut data = Vec::new();
            stream.take(cap).read_to_end(&mut data)?;
            std::io::copy(stream, &mut std::io::sink())?;
            Ok(data)
        };
        let out = scope.spawn(move || drain(&mut { stdout }, 16 * 1024 * 1024 + 1));
        let err = scope.spawn(move || drain(&mut { stderr }, 4096));
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() < limit => thread::sleep(Duration::from_millis(10)),
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    result?;
                    anyhow::bail!("车站样式转换超时")
                }
            }
        };
        let sent = writer.join().unwrap();
        if status.success() {
            sent?;
        }
        Ok(std::process::Output {
            status,
            stdout: out.join().unwrap()?,
            stderr: err.join().unwrap()?,
        })
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn parent_stops_unresponsive_vm() {
    use std::{
        process::{Command, Stdio},
        time::Duration,
    };
    let mut child = Command::new("node")
        .args(["-e", "setInterval(()=>{}, 1000)"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let err = communicate(
        &mut child,
        " ".repeat(2_000_000),
        Duration::from_millis(100),
    )
    .unwrap_err();
    assert!(err.to_string().contains("超时"));
    assert!(child.try_wait().unwrap().is_some());
}
