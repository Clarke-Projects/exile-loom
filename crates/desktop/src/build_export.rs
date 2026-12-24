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

use builds::actual_read::ActualRead;
use imports::{ModelExportReport, model_to_ggg};
use serde_json::{Value, json};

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

/// HAL review item (1) (2026-12-24): build the .build export model from the
/// shared persisted projection — `Store::actual_read`, the same source the
/// app and MCP planned views use — instead of `Build::model` alone.
///
/// Why: `Build::model` returns empty items/gems/tree for non-snapshot builds
/// and never reads the persisted workspace/route rows, so a populated local
/// draft would export an empty plan. `actual_read` reads the persisted
/// workspace + route in one transaction, applies the saved-route passive
/// overlay (`overlay_passives`), and projects per-weapon-set gear
/// (`planned: [Value; 2]`, slot-keyed views).
///
/// Weapon sets: the official .build schema has NO weapon-set dimension, so
/// exactly one set is exported — the viewed one (`workspace.weapon_view`,
/// 1-based) — and the other is reported as omitted, never silently dropped.
///
/// Returns (export model, exported set 1-based, omitted set).
pub fn planned_export_model(read: &ActualRead, release: &Path) -> Result<(Value, u8, u8), String> {
    let set_idx = match read.workspace.weapon_view {
        1 => 0,
        2 => 1,
        _ => return Err("Invalid viewed weapon set.".into()),
    };
    let mut model = read.model.clone();
    // Ordinary planned groups live in the persisted workspace, not Build::model.
    // The snapshot model already carries its own actual saved gem rows.
    if !read.build.snapshot {
        model["gems"] =
            json!(
                read.workspace
                    .loadout
                    .groups()
                    .iter()
                    .map(|g| {
                        let links =
                            g.supports()
                                .iter()
                                .map(|id| json!({"id":id,"kind":"support"}))
                                .chain(g.linked_skills().iter().map(
                                    |link| json!({"id":link.gem,"kind":"skill","lv":link.level}),
                                ))
                                .collect::<Vec<_>>();
                        json!({"id":g.gem(),"lv":g.level(),"links":links})
                    })
                    .collect::<Vec<_>>()
            );
        model["level"] = json!(read.workspace.level);
    }
    // A scoped route has a separate validated allocation for each weapon set.
    // Use the same active-set projection as calculations, not the union of both.
    if read.workspace.weapon_scope.is_some() {
        let tree = catalog::tree_for(release, &read.build.class, Some(&read.build.ascendancy))
            .map_err(|e| e.to_string())?;
        let graph = builds::drafts::scoped_weapon_graph(
            release,
            &tree,
            &read.build.class,
            read.workspace.jewels.as_ref(),
        )
        .map_err(|e| e.to_string())?;
        let route = read
            .route
            .as_ref()
            .map(passives::RouteState::from_json)
            .transpose()?
            .unwrap_or_default();
        let active =
            app_core::saved_calculation::active_passives(&read.workspace, &route, Some(&graph))
                .map_err(|e| e.to_string())?;
        model["tree"] = json!(active.iter().map(|id| json!({"id":id})).collect::<Vec<_>>());
    }
    // Persisted per-set gear (slot-keyed) -> items array with slot stamps.
    model["items"] = slot_keyed_items(&read.planned[set_idx]);
    // Internal projection key — never part of an export.
    if let Some(o) = model.as_object_mut() {
        o.remove("_equipment_plan_set_ii");
    }
    let exported = set_idx as u8 + 1;
    let omitted = if set_idx == 0 { 2 } else { 1 };
    Ok((model, exported, omitted))
}

/// Slot-keyed gear view -> items-array rows stamped with their slot key.
/// Non-object input yields an empty array, never a panic.
fn slot_keyed_items(v: &Value) -> Value {
    Value::Array(
        v.as_object()
            .into_iter()
            .flatten()
            .map(|(slot, row)| {
                let mut r = row.clone();
                r["slot"] = json!(slot);
                r
            })
            .collect(),
    )
}

/// HAL review item (1): export-model assembly from the shared persisted
/// projection, plus a real-store wiring proof.
#[cfg(test)]
mod planned_export_tests {
    use super::{planned_export_model, slot_keyed_items, write_ggg_build};
    use builds::actual_read::ActualRead;
    use builds::drafts::Workspace;
    use serde_json::{Value, json};

    fn actual(view: u8, model: Value, planned: [Value; 2]) -> ActualRead {
        let mut workspace = Workspace::default();
        workspace.weapon_view = view;
        ActualRead {
            build: builds::Build::original(),
            workspace,
            model,
            route: None,
            campaign: None,
            planned,
            captured: [json!({}), json!({})],
            captured_skills: [None, None],
            capture_stats: None,
            pin: json!({}),
        }
    }

    fn gear_model() -> Value {
        json!({
            "name": "Probe",
            "items": [{"slot": "main", "id": "stale"}],
            "gems": [{"id": "g1"}],
            "tree": [{"id": "4739", "name": "N"}],
            "_equipment_plan_set_ii": {"head": {"id": "ii-head"}},
            "level": null
        })
    }

    fn planned_sets() -> [Value; 2] {
        [
            json!({"main": {"id": "wand", "ilvl": 68}, "head": {"id": "tiara"}}),
            json!({"main": {"id": "sceptre"}, "head": {"id": "hood"}}),
        ]
    }

    #[test]
    fn viewed_set_one_exports_persisted_gear_with_slot_stamps() {
        let read = actual(1, gear_model(), planned_sets());
        let (model, exported, omitted) =
            planned_export_model(&read, &catalog::default_release()).unwrap();
        assert_eq!((exported, omitted), (1, 2));
        let items = model["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        // Rows are stamped with their slot key; stale model items replaced.
        let main = items.iter().find(|r| r["slot"] == "main").unwrap();
        assert_eq!(main["id"], "wand");
        assert_eq!(main["ilvl"], 68);
        let head = items.iter().find(|r| r["slot"] == "head").unwrap();
        assert_eq!(head["id"], "tiara");
        // The internal projection key never leaks into the export model.
        assert!(model.get("_equipment_plan_set_ii").is_none());
        // Tree (saved-route overlay) and gems pass through untouched.
        assert_eq!(model["tree"], json!([{"id": "4739", "name": "N"}]));
        assert_eq!(model["gems"], json!([{"id": "g1"}]));
        assert_eq!(model["name"], "Probe");
    }

    #[test]
    fn viewed_set_two_exports_the_secondary_set() {
        let read = actual(2, gear_model(), planned_sets());
        let (model, exported, omitted) =
            planned_export_model(&read, &catalog::default_release()).unwrap();
        assert_eq!((exported, omitted), (2, 1));
        let items = model["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                .any(|r| r["slot"] == "main" && r["id"] == "sceptre")
        );
        assert!(
            items
                .iter()
                .any(|r| r["slot"] == "head" && r["id"] == "hood")
        );
    }

    #[test]
    fn empty_planned_set_exports_empty_items_without_failing() {
        let read = actual(1, gear_model(), [json!({}), json!({})]);
        let (model, exported, omitted) =
            planned_export_model(&read, &catalog::default_release()).unwrap();
        assert_eq!((exported, omitted), (1, 2));
        assert_eq!(model["items"], json!([]));
    }

    #[test]
    fn slot_keyed_items_stamps_every_key() {
        let v = json!({"main": {"id": "a"}, "belt": {"id": "b"}});
        let out = slot_keyed_items(&v);
        assert_eq!(out.as_array().unwrap().len(), 2);
        assert!(
            out.as_array()
                .unwrap()
                .iter()
                .all(|r| r["slot"].is_string())
        );
        // Non-object input -> empty array, never a panic.
        assert_eq!(slot_keyed_items(&json!("x")), json!([]));
    }

    /// Real-store wiring proof: a genuine non-snapshot draft exports through
    /// Store::actual_read (the shared persisted projection the app/MCP use),
    /// on a disposable store — the owner store is untouched.
    #[test]
    fn non_snapshot_build_exports_through_shared_actual_read() {
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-ggg-actual-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = builds::Store::open(&dir.join("store.sqlite")).unwrap();
        let release = catalog::default_release();
        let b = store
            .create("ActualRead Probe", "Witch", "Infernalist", false)
            .unwrap();
        assert!(
            !b.snapshot,
            "create(copy=false) must yield a non-snapshot draft"
        );
        let read = store.actual_read(b.id, &release).unwrap();
        let (model, exported, omitted) = planned_export_model(&read, &release).unwrap();
        assert_eq!((exported, omitted), (1, 2));
        let out = dir.join("probe.build");
        let report = write_ggg_build(&out, &release, &model).unwrap();
        assert!(out.exists());
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(doc["name"], "ActualRead Probe");
        assert_eq!(report.unresolved_passives.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn populated_persisted_draft_exports_skills_route_and_viewed_gear() {
        let release = std::env::var_os("EXILE_QA_SOURCE_RELEASE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(catalog::default_release);
        let catalog = builds::drafts::Catalog::new(&release);
        let store = builds::Store::memory().unwrap();
        let build = store
            .create("Populated export QA", "Witch", "Infernalist", false)
            .unwrap();
        let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let budget = graph
            .set_budget(&passives::RouteState::default(), 10)
            .unwrap();
        let route = tree
            .nodes
            .iter()
            .find_map(|node| {
                graph
                    .toggle(&budget, &node.id)
                    .ok()
                    .filter(|r| !r.allocated.is_empty() && r.attributes.is_empty())
            })
            .unwrap();
        store
            .save_route_at(build.id, 0, &route.to_json(), &release)
            .unwrap();
        let expected_passive = route.allocated.iter().next().unwrap();
        let passive_slug = tree
            .nodes
            .iter()
            .find(|n| &n.id == expected_passive)
            .and_then(|n| serde_json::from_str::<Value>(&n.raw).ok())
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut draft = Workspace::default();
        draft.level = Some(90);
        const GEM: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        const SUPPORT: &str = "Metadata/Items/Gems/SupportGemElementalArmy";
        const WAND_I: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
        const WAND_II: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        draft.place_skill(0, GEM, &catalog).unwrap();
        draft.set_planned_gem_level(0, Some(20), &catalog).unwrap();
        draft.loadout = draft.loadout.add_support(0, SUPPORT, &catalog).unwrap();
        draft
            .equip_base(loadout::Slot::MainHand, Some(WAND_I), &catalog)
            .unwrap();
        draft
            .equip_base(loadout::Slot::Boots, Some("unique:110"), &catalog)
            .unwrap();
        draft.weapon_view = 2;
        draft
            .equip_base(loadout::Slot::MainHand, Some(WAND_II), &catalog)
            .unwrap();
        draft.weapon_view = 1;
        let mut revision = 0;
        for (set, wand) in [(1, WAND_I), (2, WAND_II)] {
            draft.weapon_view = set;
            revision = store
                .save_workspace(build.id, revision, &draft, &release)
                .unwrap();
            let backup = store.export_backup(build.id).unwrap();
            let read = store.actual_read(build.id, &release).unwrap();
            let (model, exported, omitted) = planned_export_model(&read, &release).unwrap();
            assert_eq!((exported, omitted), (set, 3 - set));
            assert_eq!(model["gems"][0]["id"], GEM);
            assert_eq!(model["gems"][0]["lv"], 20);
            assert_eq!(model["gems"][0]["links"][0]["id"], SUPPORT);
            assert!(
                model["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["slot"] == "main" && r["id"] == wand),
                "{model}"
            );
            let (official, report) = super::export_model(&release, &model).unwrap();
            assert_eq!(official["skills"][0]["id"], GEM);
            assert_eq!(official["skills"][0]["support_skills"], json!([SUPPORT]));
            assert!(
                official["passives"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(passive_slug))
            );
            assert!(
                official["inventory_slots"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["inventory_id"] == "Boots1" && r["unique_name"] == "Bones of Ullr"),
                "{official}"
            );
            assert!(report.unresolved_passives.is_empty());
            assert_eq!(report.malformed_gem_rows, 0);
            let bytes = serde_json::to_vec(&official).unwrap();
            assert_eq!(imports::parse_ggg(&bytes, &()).unwrap().name, build.name);
            assert_eq!(store.export_backup(build.id).unwrap(), backup);
        }
        // Distinct per-weapon allocations are stored on the workspace, not
        // ordinary route_draft. Export exactly the selected scope, not both.
        use passives::weapon_sets::{Budget, Scope, WeaponRoutes};
        let scoped = store
            .create("Scoped export QA", "Witch", "Infernalist", false)
            .unwrap();
        let weapon_graph =
            builds::drafts::scoped_weapon_graph(&release, &tree, "Witch", None).unwrap();
        let empty = WeaponRoutes::new(
            &weapon_graph,
            Budget {
                shared_pool: 10,
                per_set_cap: 10,
            },
        )
        .unwrap();
        let (first, routes) = tree
            .nodes
            .iter()
            .find_map(|n| {
                empty
                    .toggle(&n.id, Scope::Set1, &weapon_graph)
                    .ok()
                    .filter(|r| r.allocated(Scope::Set1).contains(&n.id))
                    .map(|r| (n.id.clone(), r))
            })
            .unwrap();
        let (second, routes) = tree
            .nodes
            .iter()
            .filter(|n| n.id != first)
            .find_map(|n| {
                routes
                    .toggle(&n.id, Scope::Set2, &weapon_graph)
                    .ok()
                    .filter(|r| r.allocated(Scope::Set2).contains(&n.id))
                    .map(|r| (n.id.clone(), r))
            })
            .unwrap();
        let mut w = Workspace::default();
        w.weapon_scope = Some(routes.to_json());
        let mut rev = 0;
        for (set, active, inactive) in [(1, &first, &second), (2, &second, &first)] {
            w.weapon_view = set;
            rev = store.save_workspace(scoped.id, rev, &w, &release).unwrap();
            let read = store.actual_read(scoped.id, &release).unwrap();
            let (model, exported, _) = planned_export_model(&read, &release).unwrap();
            assert_eq!(exported, set);
            assert!(
                model["tree"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["id"] == *active)
            );
            assert!(
                !model["tree"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["id"] == *inactive)
            );
        }
    }
}
