//! Reproduce RMP import node counts and station-label bounding-box overlaps.
use railability::{canvas::render::RenderCache, model::project};
use x2railx::rmp;
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let input = args.next().unwrap_or_else(|| "rmp_example.json".into());
    let source = project::parse_json_text(&std::fs::read_to_string(&input)?)?;
    let imported = rmp::import_rmp(&source, &input)?;
    let p = imported.project;
    if let Some(output) = args.next() {
        std::fs::write(output, serde_json::to_vec(&p)?)?;
    }
    let cache = RenderCache::build(&p);
    let nodes = p["nodes"].as_array().unwrap();
    let labels: Vec<_> = nodes
        .iter()
        .filter_map(|n| {
            Some((
                n["name"].as_str()?,
                cache.node_label_bounds(n["id"].as_u64()?)?,
            ))
        })
        .collect();
    let mut overlaps = 0;
    let mut examples = Vec::new();
    for (i, (name, a)) in labels.iter().enumerate() {
        for (other, b) in labels.iter().skip(i + 1) {
            if a.2.min(b.2) - a.0.max(b.0) > 1. && a.3.min(b.3) - a.1.max(b.1) > 1. {
                overlaps += 1;
                if examples.len() < 12 {
                    examples.push(json!([name, other]));
                }
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "sourceNodes":source["graph"]["nodes"].as_array().unwrap().len(),
            "sourceEdges":source["graph"]["edges"].as_array().unwrap().len(),
            "importedNodes":nodes.len(),
            "stations":nodes.iter().filter(|n|n["station"]==true).count(),
            "controls":nodes.iter().filter(|n|n["station"]!=true).count(),
            "paths":p["paths"].as_array().unwrap().len(),
            "labelBoundsOverlaps":overlaps,"overlapExamples":examples
        }))?
    );
    Ok(())
}
