//! Shared verified recoup projection for captured and bundled snapshots.
use calc::life_recoup::{self, Passive, Report};
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn from_active_nodes(
    data: &catalog::Tree,
    active: &BTreeSet<String>,
) -> Result<Vec<(String, String, Vec<String>)>> {
    data.nodes
        .iter()
        .filter(|node| active.contains(&node.id))
        .map(|node| {
            let raw: Value = serde_json::from_str(&node.raw)?;
            let lines = raw["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Ok((node.id.clone(), node.name.clone(), lines))
        })
        .collect()
}

fn rows(owned: &[(String, String, Vec<String>)]) -> Vec<Passive<'_>> {
    owned
        .iter()
        .map(|(id, name, lines)| Passive { id, name, lines })
        .collect()
}

pub fn snapshot(data: &Value, release: &Path) -> Result<Report> {
    let tree_rows = data["tree"]
        .as_array()
        .ok_or("Missing pinned snapshot route.")?;
    // Most reference snapshots have no recoup passives; the snapshot's
    // checked equipment is still evaluated without loading the graph.
    let recoup_allocated = tree_rows.iter().any(|row| {
        row["id"] == calc::passive_coverage::NECROMANTIC_TALISMAN
            || row["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|text| text.to_ascii_lowercase().contains("recoup"))
    });
    let owned = if recoup_allocated {
        let class = data["character_class"].as_str().ok_or("Missing class.")?;
        let ascendancy = data["ascendancy"].as_str().ok_or("Missing ascendancy.")?;
        let tree = catalog::tree_for(release, class, Some(ascendancy))?;
        let graph = passives::RouteGraph::with_ascendancy(&tree, class, ascendancy)
            .map_err(|error| error.note())?;
        let checked = graph
            .seed_snapshot(&data["tree"])
            .map_err(|error| error.note())?;
        from_active_nodes(&tree, &checked.all_allocated())?
    } else {
        Vec::new()
    };
    Ok(life_recoup::evaluate_snapshot(&rows(&owned), data)?)
}
