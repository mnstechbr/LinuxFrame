//! Packs the node names used by the world state (fissures) from Public Export `ExportRegions_pt`.
//!
//! cargo run --example pack_nodes -- <regions-pt.json> assets/nodes.json
use std::{collections::BTreeMap, env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [source, target] = args.as_slice() else { return Err("uso: pack_nodes <regions-pt.json> <nodes.json>".into()) };
    let regions: serde_json::Value = serde_json::from_slice(&fs::read(source)?)?;
    let nodes: BTreeMap<&str, [&str; 2]> = regions["ExportRegions"].as_array().ok_or("ExportRegions")?.iter()
        .filter_map(|region| Some((region["uniqueName"].as_str()?, [region["name"].as_str()?, region["systemName"].as_str()?])))
        .collect();
    fs::write(target, serde_json::to_string(&nodes)?)?;
    println!("{} nós", nodes.len());
    Ok(())
}
