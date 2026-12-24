//! Version-independent installation of an acquired, independently verified
//! catalog. Source files are included with the immutable installed snapshot;
//! local activation anchors are separate from the self-declared manifest.
//! Every verification of a new source release re-derives the exact catalog
//! rows and official topology, not merely its own file hashes.
use crate::{
    Module, Result, VerifiedRuleCatalog, source_items, source_skills, source_snapshot, source_tree,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
pub const KIND: &str = "official-acquired-source-v1";
const LEGACY_ENGINE: &str = "source-calculator-contract-v1";
const PREVIOUS_ENGINE: &str = "source-calculator-contract-v2";
const ACTOR_ENGINE: &str = "source-calculator-contract-v3";
const COMMAND_ENGINE: &str = "source-calculator-contract-v4";
const SCALED_COMMAND_ENGINE: &str = "source-calculator-contract-v5";
const GRANTED_COMMAND_ENGINE: &str = "source-calculator-contract-v6";
const WEAPON_COMMAND_ENGINE: &str = "source-calculator-contract-v7";
const RAGE_ENGINE: &str = "source-calculator-contract-v8";
const ICE_ARMOUR_ENGINE: &str = "source-calculator-contract-v9";
const FIXED_COMPANION_ENGINE: &str = "source-calculator-contract-v10";
const EQUIPPED_COMPANION_ENGINE: &str = "source-calculator-contract-v11";
const COMPANION_INVENTORY_ENGINE: &str = "source-calculator-contract-v12";
const HAND_POLICY_ENGINE: &str = "source-calculator-contract-v13";
const ENGINE: &str = "source-calculator-contract-v14";
fn engine_for(adapter: &Value) -> Option<&'static str> {
    match adapter.as_str()? {
        source_snapshot::LEGACY_ADAPTER_DIRECTORY => Some(LEGACY_ENGINE),
        source_snapshot::PREVIOUS_ADAPTER_DIRECTORY => Some(PREVIOUS_ENGINE),
        source_snapshot::ACTOR_ADAPTER_DIRECTORY => Some(ACTOR_ENGINE),
        source_snapshot::COMMAND_ADAPTER_DIRECTORY => Some(COMMAND_ENGINE),
        source_snapshot::SCALED_COMMAND_ADAPTER_DIRECTORY => Some(SCALED_COMMAND_ENGINE),
        source_snapshot::GRANTED_COMMAND_ADAPTER_DIRECTORY => Some(GRANTED_COMMAND_ENGINE),
        source_snapshot::WEAPON_COMMAND_ADAPTER_DIRECTORY => Some(WEAPON_COMMAND_ENGINE),
        source_snapshot::RAGE_ADAPTER_DIRECTORY => Some(RAGE_ENGINE),
        source_snapshot::ICE_ARMOUR_ADAPTER_DIRECTORY => Some(ICE_ARMOUR_ENGINE),
        source_snapshot::FIXED_COMPANION_ADAPTER_DIRECTORY => Some(FIXED_COMPANION_ENGINE),
        source_snapshot::EQUIPPED_COMPANION_ADAPTER_DIRECTORY => Some(EQUIPPED_COMPANION_ENGINE),
        source_snapshot::COMPANION_INVENTORY_ADAPTER_DIRECTORY => Some(COMPANION_INVENTORY_ENGINE),
        source_snapshot::HAND_POLICY_ADAPTER_DIRECTORY => Some(HAND_POLICY_ENGINE),
        source_snapshot::ADAPTER_DIRECTORY => Some(ENGINE),
        _ => None,
    }
}
static SEQ: AtomicU64 = AtomicU64::new(0);
static VERIFIED: std::sync::LazyLock<std::sync::Mutex<BTreeMap<String, VerifiedRuleCatalog>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let m = std::fs::symlink_metadata(path)?;
    if !m.is_file() || m.len() > max {
        return Err("Invalid source activation file.".into());
    }
    let data = std::fs::read(path)?;
    if data.len() as u64 != m.len() {
        return Err("Source activation file changed while reading.".into());
    }
    Ok(data)
}
fn json_file(path: &Path, max: u64) -> Result<Value> {
    Ok(serde_json::from_slice(&read(path, max)?)?)
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| format!("Missing source activation field {key}.").into())
}
fn scratch(parent: &Path, tag: &str) -> Result<PathBuf> {
    let p = parent.join(format!(
        ".eloom-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&p)?;
    Ok(p)
}
fn names() -> Vec<&'static str> {
    Module::ALL
        .map(Module::file)
        .into_iter()
        .chain(["item-pools.sqlite", "tree-graph.sqlite"])
        .collect()
}
fn copy_checked(src: &Path, dst: &Path) -> Result<()> {
    if !std::fs::symlink_metadata(src)?.is_file() {
        return Err("Acquired source artifact must be a regular file.".into());
    }
    std::fs::copy(src, dst)?;
    std::fs::File::open(dst)?.sync_all()?;
    Ok(())
}
fn copy_dir(src: &Path, dst: &Path, depth: u8) -> Result<()> {
    if depth > 3 {
        return Err("Unexpected activation source nesting.".into());
    }
    std::fs::create_dir(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let p = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &p, depth + 1)?;
        } else {
            copy_checked(&entry.path(), &p)?;
        }
    }
    std::fs::File::open(dst)?.sync_all()?;
    Ok(())
}
fn write(path: &Path, v: &Value) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    f.write_all(&serde_json::to_vec_pretty(v)?)?;
    f.sync_all()?;
    Ok(())
}
fn valid_id(id: &str, identity: &Value) -> Result<()> {
    let version = text(identity, "version")?;
    if !(4..=5).contains(&version.split('.').count())
        || version.len() > 40
        || !version
            .split('.')
            .all(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
        || id
            != format!(
                "poe2-{version}-native-source-{}",
                sha(&serde_json::to_vec(identity)?)
            )
    {
        return Err("Invalid content-addressed source snapshot identity.".into());
    }
    Ok(())
}

struct Derived {
    gems: BTreeMap<String, source_skills::SourceGem>,
    items: source_items::SourceItems,
    official: Value,
    graph: Value,
    geometry: Value,
}
/// One current/historical gem derivation used by the native Pull stage and
/// independent Apply validation. Never stage a weaker projection than Apply.
fn project_gems(
    gems: &mut BTreeMap<String, source_skills::SourceGem>,
    tables: &BTreeMap<String, Value>,
    engine: &str,
) -> Result<()> {
    let t = |key: &str| {
        tables
            .get(key)
            .ok_or_else(|| format!("Missing exact source table {key}."))
    };
    let inputs = crate::source_actors::Inputs {
        raw_skills: t("skills.min.json")?,
        actors: t("calculator/Minions.min.json")?,
        actor_actions: t("calculator/Skills/minion.min.json")?,
        misc: t("calculator/Misc.min.json")?,
        level_scaling: t("level_scaling.min.json")?,
        default_monster_stats: t("default_monster_stats.min.json")?,
    };
    let count = match Some(engine) {
        Some(LEGACY_ENGINE) => crate::source_actors::apply_basic_attacks(gems, inputs)?,
        Some(PREVIOUS_ENGINE) => crate::source_actors::apply_current_basic_actions(
            gems,
            inputs,
            t("game_constants.min.json")?,
        )?,
        Some(ACTOR_ENGINE) => crate::source_actor_rules::apply_current_contract(
            gems,
            inputs,
            t("game_constants.min.json")?,
            t("monsters.min.json")?,
        )?,
        Some(COMMAND_ENGINE) => crate::source_commands::apply_contract(
            gems,
            inputs,
            t("game_constants.min.json")?,
            t("monsters.min.json")?,
        )?,
        Some(SCALED_COMMAND_ENGINE) => crate::source_commands::apply_scaled_contract(
            gems,
            inputs,
            t("game_constants.min.json")?,
            t("monsters.min.json")?,
            t("character_constants.min.json")?,
        )?,
        Some(
            GRANTED_COMMAND_ENGINE
            | WEAPON_COMMAND_ENGINE
            | RAGE_ENGINE
            | ICE_ARMOUR_ENGINE
            | FIXED_COMPANION_ENGINE
            | EQUIPPED_COMPANION_ENGINE
            | COMPANION_INVENTORY_ENGINE
            | HAND_POLICY_ENGINE
            | ENGINE,
        ) => crate::source_granted_commands::apply_contract(
            gems,
            inputs,
            t("game_constants.min.json")?,
            t("monsters.min.json")?,
            t("character_constants.min.json")?,
            t("passive_skill_trees/Default.min.json")?,
        )?,
        _ => return Err("Unknown source actor engine contract.".into()),
    };
    if matches!(
        Some(engine),
        Some(
            WEAPON_COMMAND_ENGINE
                | RAGE_ENGINE
                | ICE_ARMOUR_ENGINE
                | FIXED_COMPANION_ENGINE
                | EQUIPPED_COMPANION_ENGINE
                | COMPANION_INVENTORY_ENGINE
                | HAND_POLICY_ENGINE
                | ENGINE
        )
    ) {
        crate::source_minion_weapon::apply(
            gems,
            inputs,
            t("monsters.min.json")?,
            t("calculator/Skills/act_int.min.json")?,
        );
        crate::source_minion_weapon::apply_class_grant(
            gems,
            t("passive_skill_trees/Default.min.json")?,
        );
    }
    if matches!(
        Some(engine),
        Some(
            RAGE_ENGINE
                | ICE_ARMOUR_ENGINE
                | FIXED_COMPANION_ENGINE
                | EQUIPPED_COMPANION_ENGINE
                | COMPANION_INVENTORY_ENGINE
                | HAND_POLICY_ENGINE
                | ENGINE
        )
    ) {
        crate::source_minion_rage::apply(
            gems,
            inputs,
            t("monsters.min.json")?,
            t("calculator/Skills/act_int.min.json")?,
            t("game_constants.min.json")?,
            t("character_constants.min.json")?,
        );
    }
    if matches!(
        Some(engine),
        Some(
            ICE_ARMOUR_ENGINE
                | FIXED_COMPANION_ENGINE
                | EQUIPPED_COMPANION_ENGINE
                | COMPANION_INVENTORY_ENGINE
                | HAND_POLICY_ENGINE
                | ENGINE
        )
    ) {
        crate::source_minion_ice_armour::apply(
            gems,
            inputs,
            t("monsters.min.json")?,
            t("calculator/Skills/act_int.min.json")?,
            t("game_constants.min.json")?,
        );
    }
    if matches!(
        Some(engine),
        Some(
            FIXED_COMPANION_ENGINE
                | EQUIPPED_COMPANION_ENGINE
                | COMPANION_INVENTORY_ENGINE
                | HAND_POLICY_ENGINE
                | ENGINE
        )
    ) {
        crate::source_companions::apply(gems, tables);
    }
    if matches!(
        Some(engine),
        Some(EQUIPPED_COMPANION_ENGINE | COMPANION_INVENTORY_ENGINE | HAND_POLICY_ENGINE | ENGINE)
    ) {
        crate::source_equipped_companions::apply(gems, tables);
    }
    if matches!(
        Some(engine),
        Some(COMPANION_INVENTORY_ENGINE | HAND_POLICY_ENGINE | ENGINE)
    ) {
        crate::source_companion_inventory::apply(gems, tables);
    }
    if engine == ENGINE {
        crate::source_companion_cap::apply_gems(gems, tables);
    }
    if count == 0 {
        return Err("No exact current-source minion actor projections.".into());
    }
    Ok(())
}
pub fn project_current_gems(
    gems: &mut BTreeMap<String, source_skills::SourceGem>,
    tables: &BTreeMap<String, Value>,
) -> Result<()> {
    project_gems(gems, tables, ENGINE)
}
pub fn project_current_items(
    items: &mut source_items::SourceItems,
    tables: &BTreeMap<String, Value>,
) {
    crate::source_hand_policy::apply(items, tables);
}
pub fn project_current_unique_rules(
    items: &mut source_items::SourceItems,
    tables: &BTreeMap<String, Value>,
) {
    crate::source_companion_cap::apply_unique(items, tables);
}
fn derive(root: &Path, ident: &Value) -> Result<Derived> {
    let source = root.join("source");
    let version = text(ident, "version")?;
    let acquired = patches::source_tables::open_verified_source(
        &source.join("raw"),
        version,
        text(ident, "archive_sha256")?,
        text(ident, "manifest_sha256")?,
    )?;
    let manifest = json_file(&source.join("raw/manifest.json"), 2 * 1024 * 1024)?;
    // The full engine inputs and verified direct exporter report are required;
    // an older mirror-only or partially projected candidate cannot activate.
    if manifest["source"]["provider"] != "official_cdn"
        || manifest["source"]["calculator_report"]["version"] != version
        || !manifest["source"]["calculator_report"]["modules_failed"]
            .as_object()
            .is_some_and(|m| m.is_empty())
    {
        return Err("Missing compatible current-source calculator export.".into());
    }
    let t = |key: &str| {
        acquired
            .tables
            .get(key)
            .ok_or_else(|| format!("Missing exact source table {key}."))
    };
    let mut gems = source_skills::normalize_gems(t("skill_gems.min.json")?, t("skills.min.json")?)?;
    project_gems(
        &mut gems,
        &acquired.tables,
        engine_for(&ident["adapter"]).ok_or("Unknown source engine contract.")?,
    )?;
    let mut items = source_items::normalize(source_items::Inputs {
        bases: t("base_items.min.json")?,
        classes: t("item_classes.min.json")?,
        gems: t("skill_gems.min.json")?,
        mods: t("mods.min.json")?,
        pools: t("mods_by_base.min.json")?,
        augments: t("augments.min.json")?,
        uniques: t("uniques.min.json")?,
        unique_details: t("unique_details.min.json")?,
    })?;
    if matches!(
        engine_for(&ident["adapter"]),
        Some(HAND_POLICY_ENGINE | ENGINE)
    ) {
        project_current_items(&mut items, &acquired.tables);
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for r in t("uniques.min.json")?
        .as_object()
        .ok_or("Missing exact source unique inventory.")?
        .values()
        .filter(|r| r["is_alternate_art"] != true)
    {
        if let Some(name) = r["name"].as_str() {
            *counts.entry(name.into()).or_default() += 1;
        }
    }
    let variants = counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(name, _)| name)
        .collect();
    let unique_sha = text(&ident["module_source"], "unique_reference_sha256")?;
    let refs = patches::discovery::unique_templates::replay(
        &source.join("unique"),
        unique_sha,
        &variants,
    )?;
    source_items::apply_unique_references(&mut items, &refs.cards, &refs.sha256)?;
    if engine_for(&ident["adapter"]) == Some(ENGINE) {
        project_current_unique_rules(&mut items, &acquired.tables);
    }
    crate::source_art::bind_verified_paths(&mut gems, &mut items, t("base_items.min.json")?)?;
    let observed =
        source_snapshot::module_identity(version, text(ident, "archive_sha256")?, &gems, &items)?;
    if observed != ident["module_source"] {
        return Err(
            "Source module composition differs from the independently derived catalog.".into(),
        );
    }
    let graph = source_tree::normalize(
        t("passive_skill_trees/Default.min.json")?,
        t("characters.min.json")?,
        t("ascendancies.min.json")?,
    )?;
    drop(acquired);
    let official = patches::official_tree::replay(
        &source.join("official"),
        version,
        text(&ident["official_tree"], "official_sha256")?,
    )?
    .tree;
    let geometry = json!(
        graph["ascendancies"]
            .as_object()
            .ok_or("Missing source ascendancy map.")?
            .iter()
            .filter_map(|(id, v)| v["overrides_ascendancy"].as_str().map(|g| (id, g)))
            .collect::<BTreeMap<_, _>>()
    );
    Ok(Derived {
        gems,
        items,
        official,
        graph,
        geometry,
    })
}
fn validate_files(root: &Path, m: &Value) -> Result<BTreeMap<String, String>> {
    let expected = names().into_iter().collect::<BTreeSet<_>>();
    let files = m["files"]
        .as_object()
        .ok_or("Missing activation file inventory.")?;
    if files.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
        return Err("Unexpected activation file inventory.".into());
    }
    let mut hashes = BTreeMap::new();
    for (name, digest) in files {
        let path = root.join(name);
        for suffix in ["-wal", "-shm", "-journal"] {
            match std::fs::symlink_metadata(root.join(format!("{name}{suffix}"))) {
                Ok(_) => {
                    return Err("Mutable SQLite sidecar beside an immutable source module.".into());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        if !std::fs::symlink_metadata(&path)?.is_file() {
            return Err("Activation module is not a regular file.".into());
        }
        let actual = crate::digest(&path)?;
        if digest.as_str() != Some(&actual) {
            return Err(format!("Activation module digest differs: {name}").into());
        }
        hashes.insert(name.clone(), actual);
    }
    Ok(hashes)
}
fn verify_unanchored(root: &Path, m: &Value) -> Result<VerifiedRuleCatalog> {
    if m["schema"] != 3
        || m["source_kind"] != KIND
        || engine_for(&m["identity"]["adapter"]).is_none_or(|engine| m["engine_contract"] != engine)
    {
        return Err("Unsupported versioned source engine contract.".into());
    }
    let id = text(m, "id")?;
    let identity = &m["identity"];
    valid_id(id, identity)?;
    validate_files(root, m)?;
    let d = derive(root, identity)?;
    if d.geometry != m["geometry"] {
        return Err("Current source ascendancy geometry binding changed.".into());
    }
    let rows = source_snapshot::verify_content(root, &d.gems, &d.items)?;
    if m["module_rows"] != serde_json::to_value(rows)? {
        return Err("Current source row counts changed.".into());
    }
    let tmp = scratch(&std::env::temp_dir(), "source-tree-check")?;
    let result = source_tree::stage_official(
        &tmp.join("tree"),
        &d.official,
        &d.graph,
        text(&identity["official_tree"], "official_sha256")?,
    );
    let _ = std::fs::remove_dir_all(&tmp);
    let topology = result?;
    if topology != identity["official_tree"]
        || source_tree::official_tree_fingerprint(&root.join("tree-graph.sqlite"))?
            != text(&topology, "semantic_sha256")?
    {
        return Err("Official source tree differs from rederived topology.".into());
    }
    let actual = crate::semantic::fingerprints(root)?;
    if m["semantic_fingerprints"] != serde_json::to_value(&actual)? {
        return Err("Activation semantic fingerprints differ.".into());
    }
    let mut digest = Sha256::new();
    digest.update(b"exile-loom-rule-catalog-v1\0");
    for (name, v) in &actual {
        if name != "tree-graph.sqlite" {
            digest.update(name.as_bytes());
            digest.update([0]);
            digest.update(v.as_bytes());
            digest.update([0]);
        }
    }
    Ok(VerifiedRuleCatalog {
        snapshot: id.into(),
        module_rows_sha256: format!("{:x}", digest.finalize()),
        tree_rows_sha256: actual["tree-graph.sqlite"].clone(),
    })
}
fn anchor_path(parent: &Path, id: &str) -> PathBuf {
    parent.join(".verified-source").join(format!("{id}.json"))
}
fn verify_anchor(root: &Path, m: &Value) -> Result<()> {
    let id = text(m, "id")?;
    valid_id(id, &m["identity"])?;
    if root.file_name().and_then(|x| x.to_str()) != Some(id) {
        return Err("Installed source directory identity differs.".into());
    }
    let raw = read(&root.join("manifest.json"), 65536)?;
    if serde_json::from_slice::<Value>(&raw)? != *m {
        return Err("Catalog manifest changed during verification.".into());
    }
    let anchor = json_file(
        &anchor_path(root.parent().ok_or("Missing activation parent.")?, id),
        8192,
    )?;
    if anchor["id"] != id || anchor["manifest_sha256"] != sha(&raw) || anchor["kind"] != KIND {
        return Err("No independent local acquisition anchor for this source snapshot.".into());
    }
    Ok(())
}
/// A cached semantic proof is usable only after hashing every actual module
/// and every acquired input again. It cannot authorize changed source bytes,
/// rewritten self-declared receipts, or SQLite sidecars.
fn current_source_bytes(root: &Path, m: &Value) -> Result<String> {
    let id = &m["identity"];
    let version = text(id, "version")?;
    let source = root.join("source");
    let mut key = Sha256::new();
    key.update(read(&root.join("manifest.json"), 65536)?);
    let check = |p: &Path, max: u64, expected: &str| -> Result<Vec<u8>> {
        let b = read(p, max)?;
        if sha(&b) != expected {
            return Err(
                "Acquired source bytes differ from the independently pinned identity.".into(),
            );
        }
        Ok(b)
    };
    check(
        &source.join("raw/manifest.json"),
        2 * 1024 * 1024,
        text(id, "manifest_sha256")?,
    )?;
    check(
        &source.join(format!("raw/poe2-{version}.zip")),
        128 * 1024 * 1024,
        text(id, "archive_sha256")?,
    )?;
    check(
        &source.join("official/data.json"),
        32 * 1024 * 1024,
        text(&id["official_tree"], "official_sha256")?,
    )?;
    key.update(read(&source.join("official/receipt.json"), 8192)?);
    let unique = source.join("unique");
    let raw = check(
        &unique.join("receipt.json"),
        2 * 1024 * 1024,
        text(&id["module_source"], "unique_reference_sha256")?,
    )?;
    let pins: Value = serde_json::from_slice(&raw)?;
    let mut expected = BTreeSet::from(["receipt.json".to_owned()]);
    for r in pins
        .as_array()
        .ok_or("Invalid unique reference source inventory.")?
    {
        let name = text(r, "name")?;
        if name.contains('/')
            || name.contains('\\')
            || name == "."
            || name == ".."
            || !expected.insert(name.into())
        {
            return Err("Invalid unique reference path.".into());
        }
        check(&unique.join(name), 2 * 1024 * 1024, text(r, "sha256")?)?;
    }
    let actual = std::fs::read_dir(&unique)?
        .map(|e| {
            Ok(e?
                .file_name()
                .to_str()
                .ok_or("Invalid unique source filename.")?
                .to_owned())
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if actual != expected {
        return Err("Unexpected unique reference source artifacts.".into());
    }
    Ok(format!("{:x}", key.finalize()))
}
pub fn verify(root: &Path, m: &Value) -> Result<VerifiedRuleCatalog> {
    verify_anchor(root, m)?;
    validate_files(root, m)?;
    let key = current_source_bytes(root, m)?;
    if let Some(proof) = VERIFIED
        .lock()
        .map_err(|_| "Source proof cache lock failed.")?
        .get(&key)
        .cloned()
    {
        return Ok(proof);
    }
    let proof = verify_unanchored(root, m)?;
    let mut cache = VERIFIED
        .lock()
        .map_err(|_| "Source proof cache lock failed.")?;
    if cache.len() >= 8
        && let Some(old) = cache.keys().next().cloned()
    {
        cache.remove(&old);
    }
    cache.insert(key, proof.clone());
    Ok(proof)
}

/// The prepared candidate stays outside the active installation directory.
/// Its source evidence is copied, never linked back to a mutable workspace.
#[derive(Clone, Debug)]
pub struct PreparedSource {
    path: PathBuf,
    id: String,
    manifest_sha: String,
}
impl PreparedSource {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn version(&self) -> &str {
        self.id
            .strip_prefix("poe2-")
            .and_then(|id| id.split_once("-native-source-"))
            .map(|(v, _)| v)
            .unwrap_or("")
    }
}
pub fn prepare(
    candidate: &Path,
    archive: &Path,
    official: &Path,
    unique: &Path,
) -> Result<PreparedSource> {
    let combined = json_file(&candidate.join("combined-source.json"), 65536)?;
    let id = text(&combined, "id")?;
    let identity = &combined["identity"];
    valid_id(id, identity)?;
    if candidate.file_name().and_then(|n| n.to_str()) != Some(id) {
        return Err("Candidate path identity differs.".into());
    }
    let parent = candidate
        .parent()
        .ok_or("Missing candidate directory.")?
        .join("activation-ready");
    std::fs::create_dir_all(&parent)?;
    let target = parent.join(id);
    if target.exists() {
        let m = json_file(&target.join("manifest.json"), 65536)?;
        let proof = verify_unanchored(&target, &m)?;
        if proof.snapshot() != id {
            return Err("Prepared source differs.".into());
        }
        return Ok(PreparedSource {
            path: target.clone(),
            id: id.into(),
            manifest_sha: sha(&read(&target.join("manifest.json"), 65536)?),
        });
    }
    let tmp = scratch(&parent, "prepare")?;
    let result = (|| -> Result<PreparedSource> {
        let source = tmp.join("source");
        std::fs::create_dir(&source)?;
        let raw = source.join("raw");
        std::fs::create_dir(&raw)?;
        let version = text(identity, "version")?;
        let zip = format!("poe2-{version}.zip");
        copy_checked(&archive.join(&zip), &raw.join(&zip))?;
        copy_checked(&archive.join("manifest.json"), &raw.join("manifest.json"))?;
        copy_dir(official, &source.join("official"), 0)?;
        copy_dir(unique, &source.join("unique"), 0)?;
        for name in names() {
            copy_checked(&candidate.join(name), &tmp.join(name))?;
        }
        let d = derive(&tmp, identity)?;
        let m = json!({"schema":3,"id":id,"source_kind":KIND,"engine_contract":engine_for(&identity["adapter"]).ok_or("Unknown source engine contract.")?,"identity":identity,"files":combined["file_digests"],"semantic_fingerprints":combined["semantic_fingerprints"],"module_rows":combined["module_rows"],"geometry":d.geometry});
        verify_unanchored(&tmp, &m)?;
        write(&tmp.join("manifest.json"), &m)?;
        let pin = sha(&read(&tmp.join("manifest.json"), 65536)?);
        std::fs::File::open(&tmp)?.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        std::fs::File::open(&parent)?.sync_all()?;
        Ok(PreparedSource {
            path: target,
            id: id.into(),
            manifest_sha: pin,
        })
    })();
    if tmp.exists() {
        let _ = std::fs::remove_dir_all(tmp);
    }
    result
}

/// Publish a verified source snapshot and its separate acquisition anchor;
/// the caller changes the atomic active pointer only after this succeeds.
pub fn install(prepared: &PreparedSource, parent: &Path) -> Result<PathBuf> {
    let m = json_file(&prepared.path.join("manifest.json"), 65536)?;
    if sha(&read(&prepared.path.join("manifest.json"), 65536)?) != prepared.manifest_sha
        || verify_unanchored(&prepared.path, &m)?.snapshot() != prepared.id
    {
        return Err("Prepared source changed before installation.".into());
    }
    std::fs::create_dir_all(parent)?;
    let target = parent.join(&prepared.id);
    let anchors = parent.join(".verified-source");
    std::fs::create_dir_all(&anchors)?;
    if target.exists() {
        verify_unanchored(&target, &json_file(&target.join("manifest.json"), 65536)?)?;
        if sha(&read(&target.join("manifest.json"), 65536)?) != prepared.manifest_sha {
            return Err("Existing source release differs from the acquired identity.".into());
        }
    } else {
        let tmp = scratch(parent, "publish")?;
        let inner = tmp.join("release");
        let result = (|| -> Result<()> {
            copy_dir(&prepared.path, &inner, 0)?;
            verify_unanchored(&inner, &json_file(&inner.join("manifest.json"), 65536)?)?;
            std::fs::rename(&inner, &target)?;
            std::fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        result?;
    }
    let anchor = anchor_path(parent, &prepared.id);
    let value = json!({"kind":KIND,"id":prepared.id,"manifest_sha256":prepared.manifest_sha});
    if anchor.exists() {
        if json_file(&anchor, 8192)? != value {
            return Err("Conflicting source acquisition anchor.".into());
        }
    } else {
        let temp = scratch(&anchors, "anchor")?;
        let file = temp.join("anchor.json");
        let result = (|| -> Result<()> {
            write(&file, &value)?;
            std::fs::hard_link(&file, &anchor)?;
            std::fs::File::open(&anchors)?.sync_all()?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&temp);
        result?;
    }
    verify(&target, &json_file(&target.join("manifest.json"), 65536)?)?;
    Ok(target)
}

pub(crate) fn tree_for(
    root: &Path,
    m: &Value,
    class: &str,
    ascendancy: Option<&str>,
) -> Result<crate::Tree> {
    verify_anchor(root, m)?;
    // The independently pinned acquisition manifest and tree semantic digest
    // protect this faster tree-only read. Full selection verifies every module.
    let path = root.join("tree-graph.sqlite");
    if !std::fs::symlink_metadata(&path)?.is_file()
        || crate::digest(&path)? != m["files"]["tree-graph.sqlite"].as_str().unwrap_or("")
        || source_tree::official_tree_fingerprint(&path)?
            != m["identity"]["official_tree"]["semantic_sha256"]
                .as_str()
                .unwrap_or("")
    {
        return Err("Verified current tree content changed.".into());
    }
    let overrides = crate::skill_overrides_rows(&path)?
        .ok_or("Missing independently verified current override table.")?;
    crate::resolve_tree_for(
        root,
        class,
        ascendancy,
        &overrides,
        crate::AUDITED_OVERRIDE_EXCLUSIONS,
        &|id| m["geometry"][id].as_str().unwrap_or(id).to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires exact real native direct official source archive and independently captured current reference/official tree evidence"]
    fn actual_acquired_source_publishes_and_rechecks_every_artifact() {
        let source = PathBuf::from(std::env::var_os("EXILE_ACQUIRED_SOURCE").unwrap());
        let one = |p: &Path| {
            let v = std::fs::read_dir(p)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect::<Vec<_>>();
            assert_eq!(v.len(), 1);
            v[0].clone()
        };
        let unique = one(&source.join("unique-references"));
        let official = one(&source.join("official-tree"));
        let raw = read(&source.join("manifest.json"), 2 * 1024 * 1024).unwrap();
        let m: Value = serde_json::from_slice(&raw).unwrap();
        let version = m["gameVersion"].as_str().unwrap();
        let manifest_sha = sha(&raw);
        let archive_sha = m["archive"]["sha256"].as_str().unwrap();
        let acquired = patches::source_tables::open_verified_source(
            &source,
            version,
            archive_sha,
            &manifest_sha,
        )
        .unwrap();
        let t = |key: &str| &acquired.tables[key];
        let mut gems =
            source_skills::normalize_gems(t("skill_gems.min.json"), t("skills.min.json")).unwrap();
        crate::source_granted_commands::apply_contract(
            &mut gems,
            crate::source_actors::Inputs {
                raw_skills: t("skills.min.json"),
                actors: t("calculator/Minions.min.json"),
                actor_actions: t("calculator/Skills/minion.min.json"),
                misc: t("calculator/Misc.min.json"),
                level_scaling: t("level_scaling.min.json"),
                default_monster_stats: t("default_monster_stats.min.json"),
            },
            t("game_constants.min.json"),
            t("monsters.min.json"),
            t("character_constants.min.json"),
            t("passive_skill_trees/Default.min.json"),
        )
        .unwrap();
        let weapons = crate::source_minion_weapon::apply(
            &mut gems,
            crate::source_actors::Inputs {
                raw_skills: t("skills.min.json"),
                actors: t("calculator/Minions.min.json"),
                actor_actions: t("calculator/Skills/minion.min.json"),
                misc: t("calculator/Misc.min.json"),
                level_scaling: t("level_scaling.min.json"),
                default_monster_stats: t("default_monster_stats.min.json"),
            },
            t("monsters.min.json"),
            t("calculator/Skills/act_int.min.json"),
        );
        let tactician = crate::source_minion_weapon::apply_class_grant(
            &mut gems,
            t("passive_skill_trees/Default.min.json"),
        );
        let rage = crate::source_minion_rage::apply(
            &mut gems,
            crate::source_actors::Inputs {
                raw_skills: t("skills.min.json"),
                actors: t("calculator/Minions.min.json"),
                actor_actions: t("calculator/Skills/minion.min.json"),
                misc: t("calculator/Misc.min.json"),
                level_scaling: t("level_scaling.min.json"),
                default_monster_stats: t("default_monster_stats.min.json"),
            },
            t("monsters.min.json"),
            t("calculator/Skills/act_int.min.json"),
            t("game_constants.min.json"),
            t("character_constants.min.json"),
        );
        let ice_armour = crate::source_minion_ice_armour::apply(
            &mut gems,
            crate::source_actors::Inputs {
                raw_skills: t("skills.min.json"),
                actors: t("calculator/Minions.min.json"),
                actor_actions: t("calculator/Skills/minion.min.json"),
                misc: t("calculator/Misc.min.json"),
                level_scaling: t("level_scaling.min.json"),
                default_monster_stats: t("default_monster_stats.min.json"),
            },
            t("monsters.min.json"),
            t("calculator/Skills/act_int.min.json"),
            t("game_constants.min.json"),
        );
        let companions = crate::source_companions::apply(&mut gems, &acquired.tables);
        if version == "1.0.1.2.2"
            && acquired
                .tables
                .contains_key("raw-tables/GrantedEffects.min.json")
        {
            assert_eq!(companions, 1);
            assert!(crate::source_equipped_companions::apply(
                &mut gems,
                &acquired.tables
            ));
            if acquired
                .tables
                .contains_key("raw-tables/Inventories.min.json")
            {
                assert_eq!(
                    crate::source_companion_inventory::apply(&mut gems, &acquired.tables),
                    1
                );
            }
        }
        if matches!(version, "1.0.1.2" | "1.0.1.2.2") {
            assert_eq!(ice_armour, 1);
            assert_eq!(weapons, 3);
            assert!(tactician);
            assert_eq!(rage, 1);
        }
        crate::source_companion_cap::apply_gems(&mut gems, &acquired.tables);
        let mut items = source_items::normalize(source_items::Inputs {
            bases: t("base_items.min.json"),
            classes: t("item_classes.min.json"),
            gems: t("skill_gems.min.json"),
            mods: t("mods.min.json"),
            pools: t("mods_by_base.min.json"),
            augments: t("augments.min.json"),
            uniques: t("uniques.min.json"),
            unique_details: t("unique_details.min.json"),
        })
        .unwrap();
        project_current_items(&mut items, &acquired.tables);
        if acquired
            .tables
            .contains_key("raw-tables/WieldableClasses.min.json")
            && version == "1.0.1.2.2"
        {
            let restricted = items
                .rows
                .values()
                .filter(|r| r.detail.get("sourceHandPolicy").is_some())
                .collect::<Vec<_>>();
            assert!(restricted.len() > 20);
            for row in restricted {
                let rule = if row.detail["sourceClass"] == "Claw" {
                    "onlyClaw"
                } else {
                    "noDualWield"
                };
                assert_eq!(row.detail["sourceHandPolicy"]["rule"], rule, "{}", row.id);
            }
        }
        let mut counts = BTreeMap::<String, usize>::new();
        for r in t("uniques.min.json")
            .as_object()
            .unwrap()
            .values()
            .filter(|r| r["is_alternate_art"] != true)
        {
            if let Some(name) = r["name"].as_str() {
                *counts.entry(name.into()).or_default() += 1;
            }
        }
        let variants = counts
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(name, _)| name)
            .collect();
        let unique_sha = unique.file_name().unwrap().to_str().unwrap();
        let refs =
            patches::discovery::unique_templates::replay(&unique, unique_sha, &variants).unwrap();
        source_items::apply_unique_references(&mut items, &refs.cards, &refs.sha256).unwrap();
        project_current_unique_rules(&mut items, &acquired.tables);
        if version == "1.0.1.2.2"
            && acquired
                .tables
                .contains_key("raw-tables/MinionType.min.json")
        {
            let rows = gems
                .values()
                .filter(|g| g.detail["sourceCompanionCapacity"]["status"] == "verified")
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 16);
            assert_eq!(
                rows.iter()
                    .filter(|g| g.detail["sourceCompanionCapacity"]["action"]["pack"] == true)
                    .count(),
                3
            );
            assert_eq!(
                gems["Metadata/Items/Gems/SkillGemAscendancySquireCompanion"].detail["sourceCompanionCapacity"]
                    ["action"]["minion_type"],
                "MercenaryCompanion"
            );
            assert_eq!(
                gems["Metadata/Items/Gems/SkillGemSummonMercenaryCompanion"].detail["sourceCompanionCapacity"]
                    ["action"]["minion_type"],
                "MercenaryCompanion"
            );
            assert_eq!(
                items
                    .rows
                    .values()
                    .filter(|r| r.detail.get("sourceCompanionCapacityExemption").is_some())
                    .count(),
                1
            );
            assert_eq!(
                items
                    .rows
                    .values()
                    .find(|r| r.id == "unique:443")
                    .unwrap()
                    .detail["sourceCompanionCapacityExemption"]["rule"],
                "different_types"
            );
        }
        let art =
            crate::source_art::bind_verified_paths(&mut gems, &mut items, t("base_items.min.json"))
                .unwrap();
        println!("Current exact local artwork binding counts {art}");
        assert!(gems["Metadata/Items/Gem/SupportGemArbitersReach"].detail["art"].is_string());
        assert!(gems["Metadata/Items/Gem/SkillGemEntangle"].detail["art"].is_string());
        let graph = source_tree::normalize(
            t("passive_skill_trees/Default.min.json"),
            t("characters.min.json"),
            t("ascendancies.min.json"),
        )
        .unwrap();
        let official_pin = json_file(&official.join("receipt.json"), 8192).unwrap();
        let official_sha = official_pin["sha256"].as_str().unwrap();
        let official_tree =
            patches::official_tree::replay(&official, version, official_sha).unwrap();
        let root = scratch(&std::env::temp_dir(), "source-activation-qa").unwrap();
        let combined = source_snapshot::assemble_candidate(
            &root,
            source_snapshot::CombinedInputs {
                version,
                archive_sha,
                manifest_sha: &manifest_sha,
                gems: &gems,
                items: &items,
                official: &official_tree.tree,
                graph: &graph,
                official_sha,
            },
        )
        .unwrap();
        let id = combined["id"].as_str().unwrap();
        let candidate = root.join("combined-candidates").join(id);
        let prepared = prepare(&candidate, &source, &official, &unique).unwrap();
        let selected = root.join("installed");
        let active = install(&prepared, &selected).unwrap();
        let proof = crate::verify_rule_catalog(&active).unwrap();
        assert_eq!(proof.snapshot(), id);
        let before = std::time::Instant::now();
        assert_eq!(crate::verify_rule_catalog(&active).unwrap(), proof);
        println!(
            "Rehash all immutable source and database files with prior independent semantic proof: {:.3}s",
            before.elapsed().as_secs_f64()
        );
        let file = active.join("source/raw/manifest.json");
        let old = std::fs::read(&file).unwrap();
        std::fs::write(&file, b"corrupt source").unwrap();
        assert!(crate::verify_rule_catalog(&active).is_err());
        std::fs::write(&file, &old).unwrap();
        let db = active.join(Module::Skills.file());
        let bytes = std::fs::read(&db).unwrap();
        let sql = rusqlite::Connection::open(&db).unwrap();
        sql.execute(
            "UPDATE entries SET name='Forged' WHERE id=(SELECT id FROM entries LIMIT 1)",
            [],
        )
        .unwrap();
        drop(sql);
        assert!(crate::verify_rule_catalog(&active).is_err());
        std::fs::write(&db, bytes).unwrap();
        let wal = active.join(format!("{}-wal", Module::Skills.file()));
        std::fs::write(&wal, b"mutable sidecar").unwrap();
        assert!(crate::verify_rule_catalog(&active).is_err());
        std::fs::remove_file(wal).unwrap();
        assert_eq!(crate::verify_rule_catalog(&active).unwrap(), proof);
        let witch = crate::tree_for(&active, "Witch", Some("Infernalist")).unwrap();
        assert!(
            witch
                .nodes
                .iter()
                .any(|n| n.id == "4739" && n.raw.contains("Minion"))
        );
        let compare = crate::candidate::compare(&crate::default_release(), &active).unwrap();
        assert!(compare.reviewable, "{compare:?}");
        assert_eq!(install(&prepared, &selected).unwrap(), active);
        // Keep only an explicit disposable fixture for subsequent native executable
        // tests; no user data is copied into or modified by this test.
        if std::env::var_os("EXILE_KEEP_SOURCE_QA").is_some() {
            println!("SOURCE_QA_RELEASE={}", active.display());
        } else {
            std::fs::remove_dir_all(&root).unwrap();
        }
        println!(
            "Exact direct source activation, independent replay, cached-byte tamper rejection, class path, full comparison and idempotent install verified"
        );
    }
}
