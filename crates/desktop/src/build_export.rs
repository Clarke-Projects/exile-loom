//! Export a planner build to the official GGG Build Planner `.build` format.
//!
//! Slot mapping is fail-closed: only the nine app equipment slot keys with an
//! official `inventory_id` verified from the official Titan Warrior example
//! (fixture SHA fa8bb4eb1be8d996ec6b211965cc5fb9734783273e552e8dd82509f1d13d59e0)
//! and the developer-docs inventory-id list are mapped. Off-hand, flask and
//! charm slots have no verified official id in either source and are counted
//! as skipped, never guessed.

use std::collections::BTreeMap;
use std::path::Path;

use imports::{ModelExportReport, model_to_ggg};
use serde_json::Value;

/// App equipment slot key -> official Inventories id.
/// Provenance: the official Titan Warrior .build example (GGG developer docs,
/// fixture SHA fa8bb4eb…) and the docs' inventory-id list; extend ONLY with
/// verified ids.
const SLOT_MAP: [(&str, &str); 9] = [
    ("main", "Weapon1"),
    ("head", "Helm1"),
    ("body", "BodyArmour1"),
    ("amulet", "Amulet1"),
    ("ring1", "Ring1"),
    ("ring2", "Ring2"),
    ("gloves", "Gloves1"),
    ("boots", "Boots1"),
    ("belt", "Belt1"),
];

/// Reverse node-hash -> PassiveSkills id index from the pinned seed tree.
fn reverse_passive_ids(release: &Path) -> catalog::Result<BTreeMap<u32, String>> {
    let mut map = BTreeMap::new();
    for n in catalog::tree(release)?.nodes {
        let Ok(hash) = n.id.parse::<u32>() else {
            continue;
        };
        let raw: Value = serde_json::from_str(&n.raw).unwrap_or_default();
        if let Some(slug) = raw
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            map.entry(hash).or_insert_with(|| slug.to_owned());
        }
    }
    Ok(map)
}

/// Export a build model (`Build::model` shape) to the official .build object.
/// Gaps are reported by `ModelExportReport`, never fabricated.
pub fn export_model(release: &Path, model: &Value) -> Result<(Value, ModelExportReport), String> {
    let ids = reverse_passive_ids(release).map_err(|e| e.to_string())?;
    let mut slots = Vec::new();
    let mut skipped = 0usize;
    if let Some(items) = model.get("items").and_then(Value::as_array) {
        for row in items {
            let Some(key) = row.get("slot").and_then(Value::as_str) else {
                continue;
            };
            let Some((_, official)) = SLOT_MAP.iter().find(|(k, _)| *k == key) else {
                skipped += 1;
                continue;
            };
            let unique = if row.get("rarity").and_then(Value::as_str) == Some("Unique") {
                row.get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
            } else {
                None
            };
            slots.push(((*official).to_owned(), unique));
        }
    }
    let (out, mut report) =
        model_to_ggg(model, &|h: u32| ids.get(&h).cloned(), &slots).map_err(|e| e.to_string())?;
    report.skipped_unmapped_slots = skipped;
    Ok((out, report))
}

/// Write the official .build JSON for a build model, atomically.
pub fn write_ggg_build(
    path: &Path,
    release: &Path,
    model: &Value,
) -> Result<ModelExportReport, String> {
    let (out, report) = export_model(release, model)?;
    let bytes = serde_json::to_vec_pretty(&out).map_err(|e| e.to_string())?;
    builds::write_backup_file(path, &bytes).map_err(|e| e.to_string())?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real pinned preview model (assets/preview/planned-input.json) —
    /// NOT synthetic: a real 128-node Witch/Infernalist planner plan.
    const PLANNED: &str = include_str!("../../../assets/preview/planned-input.json");

    #[test]
    fn planned_model_exports_with_verified_slots_and_resolved_nodes() {
        let model: Value = serde_json::from_str(PLANNED).unwrap();
        let release = catalog::default_release();
        let (out, report) = export_model(&release, &model).unwrap();
        assert_eq!(out["name"], model["name"]);
        // Verified reverse pair: the planned model is an Infernalist Witch.
        assert_eq!(out["ascendancy"], "Witch1");
        let tree = model["tree"].as_array().unwrap();
        let passives = out["passives"].as_array().unwrap();
        assert_eq!(
            passives.len() + report.unresolved_passives.len(),
            tree.len()
        );
        assert!(
            passives.len() > 100,
            "the real seed-lineage tree must mostly resolve, got {}",
            passives.len()
        );
        assert_eq!(report.malformed_tree_rows, 0);
        assert_eq!(report.malformed_gem_rows, 0);
        // 8 gem rows -> 8 skills with classified supports.
        let skills = out["skills"].as_array().unwrap();
        assert_eq!(skills.len(), 8);
        let supports: usize = skills
            .iter()
            .filter_map(|s| s.get("support_skills"))
            .filter_map(Value::as_array)
            .map(Vec::len)
            .sum();
        assert!(supports > 0);
        // Slots: the nine verified keys mapped; off/flasks/charms skipped.
        assert_eq!(report.skipped_unmapped_slots, 6);
        let slots = out["inventory_slots"].as_array().unwrap();
        assert_eq!(slots.len(), 9);
        let boots = slots
            .iter()
            .find(|s| s["inventory_id"] == "Boots1")
            .unwrap();
        assert_eq!(boots["unique_name"], "Bones of Ullr");
        assert!(slots.iter().any(|s| s["inventory_id"] == "Weapon1"));
        // Rare slots carry no unique_name.
        let weapon = slots
            .iter()
            .find(|s| s["inventory_id"] == "Weapon1")
            .unwrap();
        assert!(weapon.get("unique_name").is_none());
    }

    #[test]
    fn export_without_name_fails_closed() {
        let release = catalog::default_release();
        assert!(export_model(&release, &serde_json::json!({"tree": []})).is_err());
    }

    #[test]
    fn written_file_is_official_shape_and_parseable() {
        let model: Value = serde_json::from_str(PLANNED).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-ggg-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("planned.build");
        let report = write_ggg_build(&path, &catalog::default_release(), &model).unwrap();
        assert!(!report.ascendancy_unverified);
        let bytes = std::fs::read(&path).unwrap();
        let back: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back["name"], model["name"]);
        assert_eq!(back["ascendancy"], "Witch1");
        // Official-shape parse with an empty resolver: passives stay
        // Missing (fail-closed), but the document itself is valid.
        let parsed = imports::parse_ggg(&bytes, &()).unwrap();
        assert_eq!(parsed.name, model["name"].as_str().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On-demand artifact generator (run with --ignored): writes the sample
    /// .build produced by THIS exporter from the real pinned preview model,
    /// for BuildPlanner placement verification. Not part of the normal suite.
    #[test]
    #[ignore]
    fn write_preview_build_artifact() {
        let model: Value = serde_json::from_str(PLANNED).unwrap();
        // Default: the repo-layout coordination dir. Worktrees live outside
        // the repo, so operators can point the artifact anywhere with
        // EXILE_GGG_ARTIFACT; the file is always written by THIS exporter.
        let out = std::env::var_os("EXILE_GGG_ARTIFACT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../coordination/next-workstreams-20261224/ggg-devdocs-integration/sample-preview-planner.build")
            });
        let report = write_ggg_build(&out, &catalog::default_release(), &model).unwrap();
        eprintln!(
            "artifact written: {} (unresolved passives: {}, skipped slots: {})",
            out.display(),
            report.unresolved_passives.len(),
            report.skipped_unmapped_slots
        );
    }
}
