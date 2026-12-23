//! Compiled contracts for immutable, independently verified game-data releases.
//! A manifest's own hashes do not authorize a new version. Add a new contract
//! only after verifying its complete source, row fingerprints, counts and
//! class/ascendancy topology. Never change an existing release's anchors.
use crate::{
    ASCENDANCY_GEOMETRY, AUDITED_OVERRIDE_EXCLUSIONS, CATALOG_SHA, DATASET, LEGACY_CATALOG_SHA,
    LEGACY_PATCH_100C_ROWS, LEGACY_PATCH_100C_SNAPSHOT, PATCH_100C_FINGERPRINTS,
    PATCH_100C_SNAPSHOT, PATCH_100C_V3_SNAPSHOT, Result, SKILL_OVERRIDES_SHA, TREE_SHA,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct SnapshotContract {
    pub id: &'static str,
    pub source_sha: &'static str,
    pub tree_sha: &'static str,
    pub module_counts: [i64; 9],
    pub module_total: i64,
    pub base_pool: i64,
    pub pool_mods: i64,
    pub nodes: i64,
    pub groups: i64,
    pub classes: i64,
    pub override_count: i64,
    pub override_sha: &'static str,
    pub allows_legacy_tree_schema: bool,
    pub migration_only: bool,
    pub exclusions: &'static [(&'static str, &'static str, &'static str)],
    pub ascendancy_geometry: &'static [(&'static str, &'static str)],
    row_anchor: &'static str,
    row_replacements: &'static [(&'static str, &'static str)],
}
const BASE_ANCHOR: &str = include_str!("../../../sources/seed-row-fingerprints.json");
const V3_REPLACEMENTS: &[(&str, &str)] = &[
    PATCH_100C_FINGERPRINTS[0],
    PATCH_100C_FINGERPRINTS[2],
    (
        "uniques.sqlite",
        "1e0d1a10f425028d217d4928da5413d8835656c2b830b2f0b9aff8dccb7c12a9",
    ),
    (
        "skill-gems.sqlite",
        "05b8bec65de4cc71a1d778c45fe80e78ea2eadaee0ce027fb6bda0c129b4a1c4",
    ),
];
const BASE: SnapshotContract = SnapshotContract {
    id: DATASET,
    source_sha: CATALOG_SHA,
    tree_sha: TREE_SHA,
    module_counts: [3474, 517, 3074, 2820, 12803, 644, 708, 318, 356],
    module_total: 24714,
    base_pool: 2114,
    pool_mods: 102627,
    nodes: 5593,
    groups: 2046,
    classes: 12,
    override_count: 324,
    override_sha: SKILL_OVERRIDES_SHA,
    allows_legacy_tree_schema: false,
    migration_only: false,
    exclusions: AUDITED_OVERRIDE_EXCLUSIONS,
    ascendancy_geometry: ASCENDANCY_GEOMETRY,
    row_anchor: BASE_ANCHOR,
    row_replacements: &[],
};
const V2: SnapshotContract = SnapshotContract {
    id: PATCH_100C_SNAPSHOT,
    allows_legacy_tree_schema: true,
    row_replacements: &PATCH_100C_FINGERPRINTS,
    ..BASE
};
const V3: SnapshotContract = SnapshotContract {
    id: PATCH_100C_V3_SNAPSHOT,
    allows_legacy_tree_schema: true,
    row_replacements: V3_REPLACEMENTS,
    ..BASE
};
const LEGACY: SnapshotContract = SnapshotContract {
    id: LEGACY_PATCH_100C_SNAPSHOT,
    source_sha: LEGACY_CATALOG_SHA,
    allows_legacy_tree_schema: true,
    migration_only: true,
    row_anchor: LEGACY_PATCH_100C_ROWS,
    ..BASE
};

pub(crate) fn for_manifest(manifest: &Value, required: Option<&str>) -> Result<SnapshotContract> {
    let contract = match manifest["id"].as_str() {
        Some(DATASET) => BASE,
        Some(PATCH_100C_SNAPSHOT) => V2,
        Some(PATCH_100C_V3_SNAPSHOT) => V3,
        Some(LEGACY_PATCH_100C_SNAPSHOT) => LEGACY,
        _ => {
            return Err("Seed release manifest mismatch: unknown compiled catalog version.".into());
        }
    };
    if manifest["schema"] != 1
        || required.is_some_and(|id| id != contract.id)
        || (contract.migration_only && required != Some(contract.id))
        || manifest["catalog_sha256"] != contract.source_sha
        || manifest["tree_content_sha256"] != contract.tree_sha
    {
        return Err("Seed release manifest mismatch".into());
    }
    contract.tree_schema(manifest)?;
    Ok(contract)
}

impl SnapshotContract {
    pub(crate) fn tree_schema(self, manifest: &Value) -> Result<i64> {
        match manifest.get("tree_schema").and_then(Value::as_i64) {
            Some(2) => Ok(2),
            Some(1) if self.allows_legacy_tree_schema => Ok(1),
            None if manifest.get("tree_schema").is_none() && self.allows_legacy_tree_schema => {
                Ok(1)
            }
            _ => Err(
                "Seed release manifest declares an unsupported tree schema for this version."
                    .into(),
            ),
        }
    }
    pub(crate) fn row_anchors(self) -> Result<BTreeMap<String, String>> {
        let mut anchors: BTreeMap<String, String> = serde_json::from_str(self.row_anchor)?;
        for (file, hash) in self.row_replacements {
            if !anchors.contains_key(*file) {
                return Err("Compiled semantic replacement references an unknown module.".into());
            }
            anchors.insert((*file).into(), (*hash).into());
        }
        Ok(anchors)
    }
    pub(crate) fn geometry(self, id: &str) -> &str {
        self.ascendancy_geometry
            .iter()
            .find(|(ascendancy, _)| *ascendancy == id)
            .map_or(id, |(_, geometry)| *geometry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_exact_compiled_versions_can_activate_and_legacy_is_migration_only() {
        let mut m = json!({"schema":1,"id":DATASET,"catalog_sha256":CATALOG_SHA,"tree_content_sha256":TREE_SHA,"tree_schema":2});
        assert_eq!(for_manifest(&m, None).unwrap().id, DATASET);
        m["tree_schema"] = json!("2");
        assert!(for_manifest(&m, None).is_err());
        m["tree_schema"] = json!(1);
        assert!(for_manifest(&m, None).is_err());
        m["id"] = json!(PATCH_100C_V3_SNAPSHOT);
        assert_eq!(for_manifest(&m, None).unwrap().id, PATCH_100C_V3_SNAPSHOT);
        assert!(for_manifest(&m, Some(DATASET)).is_err());
        m["id"] = json!(LEGACY_PATCH_100C_SNAPSHOT);
        m["catalog_sha256"] = json!(LEGACY_CATALOG_SHA);
        assert!(for_manifest(&m, None).is_err());
        assert!(
            for_manifest(&m, Some(LEGACY_PATCH_100C_SNAPSHOT))
                .unwrap()
                .migration_only
        );
        m["id"] = json!("poe2-1.0.1-unverified");
        assert!(for_manifest(&m, None).is_err());
    }
}
