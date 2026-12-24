//! Write actual native SQLite candidate modules from versioned normalized
//! source records. This is deliberately separate from activation: tree
//! topology/overrides, exact unique modifier templates and a compatible
//! calculation-table contract must be validated before Apply.
use crate::{Module, source_items::SourceItems, source_skills::SourceGem};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Change this when the on-disk projection contract changes; raw source
/// archives remain immutable across normalizer upgrades.
pub const LEGACY_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v8";
pub const PREVIOUS_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v9";
pub const ACTOR_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v10";
pub const COMMAND_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v11";
pub const SCALED_COMMAND_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v12";
pub const GRANTED_COMMAND_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v13";
pub const WEAPON_COMMAND_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v14";
pub const RAGE_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v15";
pub const ICE_ARMOUR_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v16";
pub const FIXED_COMPANION_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v17";
pub const EQUIPPED_COMPANION_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v18";
pub const COMPANION_INVENTORY_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v19";
pub const HAND_POLICY_ADAPTER_DIRECTORY: &str = "native-catalog-projection-v20";
pub const ADAPTER_DIRECTORY: &str = "native-catalog-projection-v21";

fn item_kind(module: Module) -> Result<&'static str, Box<dyn std::error::Error>> {
    Ok(match module {
        Module::Bases => "Base items",
        Module::Uniques => "Uniques",
        Module::Prefixes | Module::Suffixes | Module::Specials => "Modifiers",
        Module::Augments => "Augments",
        Module::Other => "Reference data",
        _ => return Err("Item appeared in skill module.".into()),
    })
}

pub(crate) const SOURCE_POOL_DDL: &str = "CREATE TABLE base_pool(base_id TEXT PRIMARY KEY NOT NULL,pool_id TEXT NOT NULL); CREATE TABLE pool_mods(pool_id TEXT NOT NULL,mod_id TEXT NOT NULL,generation TEXT NOT NULL,family TEXT NOT NULL,required_level INTEGER NOT NULL,PRIMARY KEY(pool_id,mod_id,generation)); CREATE INDEX pool_items ON pool_mods(pool_id,generation,required_level,mod_id);";

/// Authenticate the candidate contents against projections recomputed from
/// the verified versioned source, not a candidate's own receipt. Every row,
/// identity, kind, category, detail and pool membership must agree exactly.
pub(crate) fn verify_content(
    target: &Path,
    gems: &BTreeMap<String, SourceGem>,
    items: &SourceItems,
) -> crate::Result<BTreeMap<&'static str, i64>> {
    let mut counts = BTreeMap::new();
    for module in Module::ALL {
        let path = target.join(module.file());
        if !std::fs::symlink_metadata(&path)?.is_file() {
            return Err("Candidate module must be a regular file.".into());
        }
        let db = crate::read_only(&path)?;
        if db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok" {
            return Err("Candidate SQLite integrity failure.".into());
        }
        let mut expected = BTreeMap::new();
        for r in gems.values().filter(|r| r.module == module) {
            if expected
                .insert(
                    r.id.as_str(),
                    (r.name.as_str(), r.kind, r.category.as_str(), &r.detail),
                )
                .is_some()
            {
                return Err("Duplicate source gem identity.".into());
            }
        }
        for r in items.rows.values().filter(|r| r.module == module) {
            if expected
                .insert(
                    r.id.as_str(),
                    (
                        r.name.as_str(),
                        item_kind(module)?,
                        r.category.as_str(),
                        &r.detail,
                    ),
                )
                .is_some()
            {
                return Err("Duplicate source item identity.".into());
            }
        }
        let count = i64::try_from(expected.len())?;
        let mut q =
            db.prepare("SELECT id,name,kind,category,detail_json,links_json FROM entries")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let (name, kind, category, detail) = expected
                .remove(id.as_str())
                .ok_or("Unknown or duplicate candidate row.")?;
            let actual: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
            let links: Value = serde_json::from_str(&row.get::<_, String>(5)?)?;
            if row.get::<_, String>(1)? != name
                || row.get::<_, String>(2)? != kind
                || row.get::<_, String>(3)? != category
                || actual != *detail
                || links != json!([])
            {
                return Err(format!(
                    "Candidate content differs from verified source: {} {id}.",
                    module.file()
                )
                .into());
            }
        }
        if !expected.is_empty() {
            return Err("Candidate omitted source rows.".into());
        }
        counts.insert(module.file(), count);
    }
    let path = target.join("item-pools.sqlite");
    if !std::fs::symlink_metadata(&path)?.is_file() {
        return Err("Candidate pools must be a regular file.".into());
    }
    let db = crate::read_only(&path)?;
    if db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok" {
        return Err("Candidate pool SQLite integrity failure.".into());
    }
    let mut expected_links = items.base_pool.clone();
    {
        let mut q = db.prepare("SELECT base_id,pool_id FROM base_pool")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let base: String = row.get(0)?;
            let pool: String = row.get(1)?;
            if expected_links.remove(&base).as_deref() != Some(pool.as_str()) {
                return Err("Candidate base pool link differs from source.".into());
            }
        }
    }
    if !expected_links.is_empty() {
        return Err("Candidate omitted base pool links.".into());
    }
    let mut expected_members = BTreeMap::new();
    for m in &items.pool_members {
        if expected_members
            .insert(
                (m.pool_id.clone(), m.mod_id.clone(), m.generation.clone()),
                (m.family.as_str(), m.required_level),
            )
            .is_some()
        {
            return Err("Duplicate source pool membership.".into());
        }
    }
    {
        let mut q =
            db.prepare("SELECT pool_id,mod_id,generation,family,required_level FROM pool_mods")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let pool: String = row.get(0)?;
            let id: String = row.get(1)?;
            let generation: String = row.get(2)?;
            let family: String = row.get(3)?;
            let level = u64::try_from(row.get::<_, i64>(4)?)?;
            if expected_members.remove(&(pool, id, generation)) != Some((family.as_str(), level)) {
                return Err("Candidate pool membership differs from source.".into());
            }
        }
    }
    if !expected_members.is_empty() {
        return Err("Candidate omitted pool members.".into());
    }
    Ok(counts)
}

pub(crate) fn module_identity(
    version: &str,
    source_sha: &str,
    gems: &BTreeMap<String, SourceGem>,
    items: &SourceItems,
) -> crate::Result<Value> {
    let unique_rows = items
        .rows
        .values()
        .filter(|r| r.module == Module::Uniques && r.detail["currentTemplate"].is_object())
        .count();
    let unique_sources = items
        .rows
        .values()
        .filter_map(|r| r.detail["referenceSourceSha256"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if unique_sources.len() > 1 {
        return Err("Candidate combines inconsistent current unique reference revisions.".into());
    }
    let identity = json!({"schema":"normalized-source-candidate-v1","version":version,"source_sha256":source_sha,"gem_rows":gems.len(),"item_rows":items.rows.len(),"base_pool_links":items.base_pool.len(),"pool_members":items.pool_members.len(),"unique_identities":items.unique_identities,"unique_reference_templates":unique_rows,"unique_reference_sha256":unique_sources.iter().next(),"activation_ready":false,"remaining":["verified official tree composition","current engine compatibility","unresolved unique identities and exact roll semantics"]});
    Ok(identity)
}

pub fn stage_modules(
    target: &Path,
    version: &str,
    source_sha: &str,
    gems: &BTreeMap<String, SourceGem>,
    items: &SourceItems,
) -> Result<Value, Box<dyn std::error::Error>> {
    if source_sha.len() != 64
        || !source_sha.bytes().all(|b| b.is_ascii_hexdigit())
        || gems.is_empty()
        || items.rows.is_empty()
    {
        return Err("Missing exact normalized source receipt.".into());
    }
    let identity = module_identity(version, source_sha, gems, items)?;
    if target.exists() {
        let meta = std::fs::read(target.join("source-candidate.json"))?;
        let r: Value = serde_json::from_slice(&meta)?;
        if r["identity"] != identity {
            return Err("Existing native candidate belongs to a different source receipt.".into());
        }
        for (file, hash) in r["module_hashes"]
            .as_object()
            .ok_or("Missing staged module hashes")?
        {
            if !Module::ALL.iter().any(|m| m.file() == file) && file != "item-pools.sqlite" {
                return Err("Unknown candidate module.".into());
            }
            if crate::digest(&target.join(file))? != hash.as_str().ok_or("Invalid digest")? {
                return Err("Candidate module changed.".into());
            }
        }
        if r["module_hashes"].as_object().map_or(0, |v| v.len()) != 10 {
            return Err("Candidate module set incomplete.".into());
        }
        let counts = verify_content(target, gems, items)?;
        if r["module_rows"] != serde_json::to_value(counts)? {
            return Err("Candidate row count receipt differs from source.".into());
        }
        return Ok(r);
    }
    let parent = target
        .parent()
        .ok_or("Missing candidate parent directory")?;
    let temp = parent.join(format!(".source-modules-{}", std::process::id()));
    std::fs::create_dir(&temp)?;
    let result = (|| -> Result<Value, Box<dyn std::error::Error>> {
        let mut counts = BTreeMap::new();
        let mut hashes = BTreeMap::new();
        for module in Module::ALL {
            let path = temp.join(module.file());
            let mut db = Connection::open(&path)?;
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE entries(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,category TEXT NOT NULL,detail_json TEXT NOT NULL,links_json TEXT NOT NULL); CREATE INDEX entry_name ON entries(name COLLATE NOCASE);")?;
            {
                let mut insert = tx.prepare("INSERT INTO entries VALUES(?1,?2,?3,?4,?5,'[]')")?;
                for r in gems.values().filter(|r| r.module == module) {
                    insert.execute(params![
                        r.id,
                        r.name,
                        r.kind,
                        r.category,
                        serde_json::to_string(&r.detail)?
                    ])?;
                }
                for r in items.rows.values().filter(|r| r.module == module) {
                    let kind = item_kind(module)?;
                    insert.execute(params![
                        r.id,
                        r.name,
                        kind,
                        r.category,
                        serde_json::to_string(&r.detail)?
                    ])?;
                }
            }
            tx.commit()?;
            let n: i64 = db.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?;
            let check: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            if check != "ok" {
                return Err("Normalized SQLite module integrity check failed.".into());
            }
            drop(db);
            counts.insert(module.file(), n);
            hashes.insert(module.file(), crate::digest(&path)?);
        }
        let path = temp.join("item-pools.sqlite");
        let mut db = Connection::open(&path)?;
        let tx = db.transaction()?;
        tx.execute_batch(SOURCE_POOL_DDL)?;
        {
            let mut links = tx.prepare("INSERT INTO base_pool VALUES(?1,?2)")?;
            for (base, pool) in &items.base_pool {
                links.execute(params![base, pool])?;
            }
            let mut insert = tx.prepare("INSERT INTO pool_mods VALUES(?1,?2,?3,?4,?5)")?;
            for m in &items.pool_members {
                insert.execute(params![
                    m.pool_id,
                    m.mod_id,
                    m.generation,
                    m.family,
                    i64::try_from(m.required_level)?
                ])?;
            }
        }
        tx.commit()?;
        let counts_check: (i64, i64) = db.query_row(
            "SELECT (SELECT count(*) FROM base_pool),(SELECT count(*) FROM pool_mods)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if counts_check
            != (
                i64::try_from(items.base_pool.len())?,
                i64::try_from(items.pool_members.len())?,
            )
        {
            return Err("Crafting pool count mismatch.".into());
        }
        if db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? != "ok" {
            return Err("Normalized crafting pool integrity failure.".into());
        }
        drop(db);
        hashes.insert("item-pools.sqlite", crate::digest(&path)?);
        if verify_content(&temp, gems, items)? != counts {
            return Err("Staged candidate row counts differ from source.".into());
        }
        let report = json!({"identity":identity,"module_rows":counts,"module_hashes":hashes});
        std::fs::write(
            temp.join("source-candidate.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        std::fs::rename(&temp, target)?;
        Ok(report)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

/// A combined, immutable catalog candidate. The engine compatibility contract
/// is deliberately distinct from source integrity, so assembling the source
/// cannot silently activate an incompatible calculator.
pub struct CombinedInputs<'a> {
    pub version: &'a str,
    pub archive_sha: &'a str,
    pub manifest_sha: &'a str,
    pub gems: &'a BTreeMap<String, SourceGem>,
    pub items: &'a SourceItems,
    pub official: &'a Value,
    pub graph: &'a Value,
    pub official_sha: &'a str,
}

/// Re-derive both source projections, then verify every copied record in the
/// combined candidate. Never trust a receipt generated by a candidate itself.
/// Keep a same-version corrected source or a new tree revision side by side.
pub fn assemble_candidate(root: &Path, i: CombinedInputs<'_>) -> crate::Result<Value> {
    use sha2::{Digest, Sha256};
    let valid_sha = |hash: &str| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !(4..=5).contains(&i.version.split('.').count())
        || i.version.len() > 40
        || !i
            .version
            .split('.')
            .all(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
        || ![i.archive_sha, i.manifest_sha, i.official_sha]
            .into_iter()
            .all(valid_sha)
    {
        return Err("Invalid combined source identity.".into());
    }
    let modules = root.join("normalized-modules");
    let tree = root.join(format!("official-native-tree-{}", i.official_sha));
    let normalized = stage_modules(&modules, i.version, i.archive_sha, i.gems, i.items)?;
    let topology = crate::source_tree::stage_official(&tree, i.official, i.graph, i.official_sha)?;
    let tree_fingerprint = topology["semantic_sha256"]
        .as_str()
        .ok_or("Missing verified tree fingerprint.")?;
    let identity = json!({"schema":"native-source-composition-v1","version":i.version,"archive_sha256":i.archive_sha,"manifest_sha256":i.manifest_sha,"adapter":ADAPTER_DIRECTORY,"module_source":normalized["identity"],"official_tree":topology});
    let id = format!(
        "poe2-{}-native-source-{:x}",
        i.version,
        Sha256::digest(serde_json::to_vec(&identity)?)
    );
    let parent = root.join("combined-candidates");
    std::fs::create_dir_all(&parent)?;
    let target = parent.join(&id);
    let temp = parent.join(format!(".compose-{}", std::process::id()));
    let names = Module::ALL
        .map(Module::file)
        .into_iter()
        .chain(["item-pools.sqlite", "tree-graph.sqlite"])
        .collect::<Vec<_>>();
    let verify = |path: &Path| -> crate::Result<Value> {
        for name in &names {
            if !std::fs::symlink_metadata(path.join(name))?.is_file() {
                return Err("Combined module is not a regular file.".into());
            }
        }
        let rows = verify_content(path, i.gems, i.items)?;
        let actual_tree =
            crate::source_tree::official_tree_fingerprint(&path.join("tree-graph.sqlite"))?;
        if actual_tree != tree_fingerprint {
            return Err(
                "Combined tree differs from independently rederived official source.".into(),
            );
        }
        let semantic = crate::semantic::fingerprints(path)?;
        let hashes = names
            .iter()
            .map(|name| Ok((*name, crate::digest(&path.join(name))?)))
            .collect::<crate::Result<BTreeMap<_, _>>>()?;
        Ok(
            json!({"identity":identity,"id":id,"catalog_module_count":names.len(),"module_rows":rows,"semantic_fingerprints":semantic,"file_digests":hashes,"activation_ready":false,"remaining":["current engine compatibility and exact unresolved source coverage"]}),
        )
    };
    if target.exists() {
        let report = verify(&target)?;
        let previous: Value =
            serde_json::from_slice(&std::fs::read(target.join("combined-source.json"))?)?;
        if previous != report {
            return Err("Combined source receipt differs from rederived contents.".into());
        }
        return Ok(report);
    }
    std::fs::create_dir(&temp)?;
    let result = (|| -> crate::Result<Value> {
        for name in &names {
            let source = if *name == "tree-graph.sqlite" {
                &tree
            } else {
                &modules
            };
            std::fs::copy(source.join(name), temp.join(name))?;
            std::fs::File::open(temp.join(name))?.sync_all()?;
        }
        let report = verify(&temp)?;
        let mut receipt = std::fs::File::create(temp.join("combined-source.json"))?;
        use std::io::Write;
        receipt.write_all(&serde_json::to_vec_pretty(&report)?)?;
        receipt.sync_all()?;
        std::fs::File::open(&temp)?.sync_all()?;
        std::fs::rename(&temp, &target)?;
        std::fs::File::open(&parent)?.sync_all()?;
        Ok(report)
    })();
    if temp.exists() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_items::{ItemRow, PoolMember};
    #[test]
    #[ignore = "requires independently verified official/client source and unique reference fixtures"]
    fn actual_combined_source_replays_and_refuses_tampered_rows() {
        let source =
            std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_SOURCE_TREE").unwrap());
        let load = |name: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(source.join(name)).unwrap()).unwrap()
        };
        let raw = |name: &str| load(&format!("normalizer-inputs-1.0.1.1/rep-{name}"));
        let gems_source = raw("skill_gems.min.json");
        let gems =
            crate::source_skills::normalize_gems(&gems_source, &raw("skills.min.json")).unwrap();
        let mut items = crate::source_items::normalize(crate::source_items::Inputs {
            bases: &raw("base_items.json"),
            classes: &raw("item_classes.json"),
            gems: &gems_source,
            mods: &raw("mods.min.json"),
            pools: &raw("mods_by_base.min.json"),
            augments: &raw("augments.min.json"),
            uniques: &raw("uniques.min.json"),
            unique_details: &raw("unique_details.min.json"),
        })
        .unwrap();
        let cards = load("poe2db-current-unique-templates/native-cards-supplemented.json");
        let reference_pin = crate::digest(
            &source.join("poe2db-current-unique-templates/native-cards-supplemented.json"),
        )
        .unwrap();
        let coverage =
            crate::source_items::apply_unique_references(&mut items, &cards, &reference_pin)
                .unwrap();
        assert_eq!(coverage["matched_templates"], 512);
        let tree = |name: &str| load(&format!("tree-normalizer-inputs/{name}"));
        let graph = crate::source_tree::normalize(
            &tree("Default.min.json"),
            &tree("characters.min.json"),
            &tree("ascendancies.min.json"),
        )
        .unwrap();
        let official = load("ggg-official-tree-1.0.1/data.json");
        let archive_sha = crate::digest(&source.join("exiledata-1.0.1.1.zip")).unwrap();
        let manifest_sha = crate::digest(&source.join("exiledata-manifest.json")).unwrap();
        let official_sha =
            crate::digest(&source.join("ggg-official-tree-1.0.1/data.json")).unwrap();
        let dir =
            std::env::temp_dir().join(format!("eloom-combined-source-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let make = || {
            assemble_candidate(
                &dir,
                CombinedInputs {
                    version: "1.0.1.1",
                    archive_sha: &archive_sha,
                    manifest_sha: &manifest_sha,
                    gems: &gems,
                    items: &items,
                    official: &official,
                    graph: &graph,
                    official_sha: &official_sha,
                },
            )
        };
        let receipt = make().unwrap();
        assert_eq!(receipt["catalog_module_count"], 11);
        assert_eq!(
            receipt["semantic_fingerprints"].as_object().unwrap().len(),
            11
        );
        assert_eq!(receipt["activation_ready"], false);
        assert_eq!(make().unwrap(), receipt);
        let combined = dir
            .join("combined-candidates")
            .join(receipt["id"].as_str().unwrap());
        let db = Connection::open(combined.join(Module::Skills.file())).unwrap();
        db.execute(
            "UPDATE entries SET name='Forged' WHERE id=(SELECT id FROM entries LIMIT 1)",
            [],
        )
        .unwrap();
        drop(db);
        assert!(
            make()
                .unwrap_err()
                .to_string()
                .contains("differs from verified source")
        );
        std::fs::remove_dir_all(&dir).unwrap();
        println!(
            "Eleven-module exact prior source composition, replay and forged row refusal verified."
        );
    }

    #[test]
    fn self_consistent_forged_receipt_does_not_authorize_changed_rows() {
        let target =
            std::env::temp_dir().join(format!("eloom-source-row-auth-{}", std::process::id()));
        std::fs::create_dir(&target).unwrap();
        let dir = target.join("modules");
        let gems = BTreeMap::from([(
            "gem".into(),
            SourceGem {
                id: "gem".into(),
                name: "Example".into(),
                category: "Active".into(),
                module: Module::Skills,
                kind: "Skills",
                detail: json!({"state":"released"}),
                icon_dds_file: None,
            },
        )]);
        let items = SourceItems {
            rows: BTreeMap::from([(
                "base".into(),
                ItemRow {
                    id: "base".into(),
                    name: "Base".into(),
                    category: "Wands".into(),
                    module: Module::Bases,
                    detail: json!({"state":"released"}),
                    icon_dds_file: None,
                },
            )]),
            base_pool: BTreeMap::from([("base".into(), "pool".into())]),
            pool_members: vec![PoolMember {
                pool_id: "pool".into(),
                mod_id: "mod".into(),
                generation: "prefix".into(),
                family: "grp".into(),
                required_level: 1,
            }],
            unique_identities: 0,
        };
        let hash = "a".repeat(64);
        let receipt = stage_modules(&dir, "test", &hash, &gems, &items).unwrap();
        assert_eq!(
            stage_modules(&dir, "test", &hash, &gems, &items).unwrap(),
            receipt
        );
        let path = dir.join(Module::Skills.file());
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE entries SET name='Forged'", []).unwrap();
        drop(db);
        let mut forged = receipt;
        forged["module_hashes"][Module::Skills.file()] = json!(crate::digest(&path).unwrap());
        std::fs::write(
            dir.join("source-candidate.json"),
            serde_json::to_vec(&forged).unwrap(),
        )
        .unwrap();
        assert!(
            stage_modules(&dir, "test", &hash, &gems, &items)
                .unwrap_err()
                .to_string()
                .contains("differs from verified source")
        );
        std::fs::remove_dir_all(target).unwrap();
    }
}
