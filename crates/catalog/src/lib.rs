pub mod coverage;
pub mod skill_patch;
mod snapshot_contract;
use flate2::read::GzDecoder;
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub mod spectres;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const DATASET: &str = "poe2-1.0.0.4-native-seed-v1";
pub const CATALOG_SHA: &str = "9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72";
pub const TREE_SHA: &str = "765bcfa6f95d7361d8f0dbd820a38b32fe0a02ecf616bfbac75eba4b8e0f5966";
pub const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Module {
    Bases,
    Uniques,
    Prefixes,
    Suffixes,
    Specials,
    Skills,
    Supports,
    Augments,
    Other,
}
impl Module {
    pub const ALL: [Self; 9] = [
        Self::Bases,
        Self::Uniques,
        Self::Prefixes,
        Self::Suffixes,
        Self::Specials,
        Self::Skills,
        Self::Supports,
        Self::Augments,
        Self::Other,
    ];
    pub fn file(self) -> &'static str {
        match self {
            Self::Bases => "base-items.sqlite",
            Self::Uniques => "uniques.sqlite",
            Self::Prefixes => "prefixes.sqlite",
            Self::Suffixes => "suffixes.sqlite",
            Self::Specials => "special-mods.sqlite",
            Self::Skills => "skill-gems.sqlite",
            Self::Supports => "support-gems.sqlite",
            Self::Augments => "augments.sqlite",
            Self::Other => "reference.sqlite",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Bases => "Base items",
            Self::Uniques => "Uniques",
            Self::Prefixes => "Prefixes",
            Self::Suffixes => "Suffixes",
            Self::Specials => "Special modifiers",
            Self::Skills => "Skill and Spirit gems",
            Self::Supports => "Supports",
            Self::Augments => "Augments",
            Self::Other => "Reference",
        }
    }
    fn predicate(self) -> &'static str {
        match self {
            Self::Bases => "kind='Base items'",
            Self::Uniques => "kind='Uniques'",
            Self::Prefixes => "kind='Modifiers' AND category='Prefix'",
            Self::Suffixes => "kind='Modifiers' AND category='Suffix'",
            Self::Specials => "kind='Modifiers' AND category NOT IN ('Prefix','Suffix')",
            Self::Skills => "kind IN ('Skills','Spirit gems')",
            Self::Supports => "kind='Supports'",
            Self::Augments => "kind='Augments'",
            Self::Other => "kind IN ('Reference data','Other gems')",
        }
    }
}

fn read_only(path: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    c.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")?;
    Ok(c)
}
fn digest(path: &Path) -> Result<String> {
    struct Sink(Sha256);
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink(Sha256::new());
    std::io::copy(&mut fs::File::open(path)?, &mut sink)?;
    Ok(format!("{:x}", sink.0.finalize()))
}
fn ro_uri(path: &Path) -> Result<String> {
    let p = path.canonicalize()?;
    let mut uri = String::from("file:");
    for b in p.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(b) {
            uri.push(*b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    Ok(uri)
}
pub fn default_release() -> PathBuf {
    // Packaged paths take precedence even on the developer's computer:
    // release validation must never accidentally read the source checkout.
    let pinned = Path::new(ROOT).join("data").join(DATASET);
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(d) = dir else { break };
            for candidate in [
                d.join("data").join(DATASET),
                d.join("share/demon-magus/data").join(DATASET),
            ] {
                if candidate.is_dir() {
                    return candidate;
                }
            }
            if d.join("BUNDLE-METADATA.json").is_file() {
                return d.join("share/demon-magus/data").join(DATASET);
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    // Isolated Cargo targets used for development have no installed data.
    pinned
}

pub fn build_data(base: &Path, tree: &Path, release: &Path) -> Result<()> {
    if release.exists() {
        return verify(release);
    }
    if digest(base)? != CATALOG_SHA {
        return Err("Source catalog SHA-256 does not match the baseline pin".into());
    }
    let mut raw = Vec::new();
    GzDecoder::new(fs::File::open(tree)?)
        .take(100_000_001)
        .read_to_end(&mut raw)?;
    if raw.len() > 100_000_000 || format!("{:x}", Sha256::digest(&raw)) != TREE_SHA {
        return Err("Official tree content hash does not match the baseline pin".into());
    }
    let tree: Value = serde_json::from_slice(&raw)?;
    let parent = release.parent().ok_or("release needs a parent directory")?;
    fs::create_dir_all(parent)?;
    let stage = parent.join(format!(".stage-{}-{DATASET}", std::process::id()));
    fs::create_dir(&stage)?;
    let outcome = (|| {
        let uri = ro_uri(base)?;
        for module in Module::ALL {
            let c = Connection::open(stage.join(module.file()))?;
            c.execute("ATTACH DATABASE ? AS seed", [&uri])?;
            c.execute_batch(&format!(
              "CREATE TABLE entries(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,category TEXT NOT NULL,detail_json TEXT NOT NULL,links_json TEXT NOT NULL);
               INSERT INTO entries SELECT * FROM seed.entries WHERE {} ORDER BY id;
               CREATE INDEX entry_name ON entries(name COLLATE NOCASE);",module.predicate()))?;
        }
        let pools = Connection::open(stage.join("item-pools.sqlite"))?;
        pools.execute("ATTACH DATABASE ? AS seed", [&uri])?;
        pools.execute_batch(
            "CREATE TABLE base_pool(base_id TEXT PRIMARY KEY NOT NULL,pool_id TEXT NOT NULL);
            INSERT INTO base_pool SELECT * FROM seed.base_pool ORDER BY base_id;
            CREATE TABLE pool_mods AS SELECT * FROM seed.pool_mods ORDER BY pool_id, mod_id;
            CREATE INDEX pool_items ON pool_mods(pool_id,generation,required_level,mod_id);",
        )?;
        write_tree(&stage, &tree)?;
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(&stage)? {
            let entry = entry?;
            files.insert(
                entry.file_name().to_string_lossy().into_owned(),
                digest(&entry.path())?,
            );
        }
        fs::write(
            stage.join("manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "schema":1,"id":DATASET,"tree_schema":2,"catalog_sha256":CATALOG_SHA,"tree_content_sha256":TREE_SHA,"files":files
            }))?,
        )?;
        verify(&stage)?;
        fs::rename(&stage, release)?;
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    outcome
}
fn write_tree(stage: &Path, tree: &Value) -> Result<()> {
    let mut c = Connection::open(stage.join("tree-graph.sqlite"))?;
    c.execute_batch("CREATE TABLE nodes(id TEXT PRIMARY KEY,name TEXT NOT NULL,x REAL,y REAL,kind TEXT NOT NULL,ascendancy TEXT,raw TEXT NOT NULL);
       CREATE TABLE edges(a TEXT NOT NULL,b TEXT NOT NULL,PRIMARY KEY(a,b));
       CREATE TABLE groups(id TEXT PRIMARY KEY,raw TEXT NOT NULL);
       CREATE TABLE class_index(name TEXT PRIMARY KEY,raw TEXT NOT NULL);
       CREATE TABLE skill_overrides(id TEXT PRIMARY KEY,raw TEXT NOT NULL);")?;
    let t = c.transaction()?;
    {
        let items = tree["nodes"].as_object().ok_or("no official nodes")?;
        let mut nodes = t.prepare("INSERT INTO nodes VALUES(?,?,?,?,?,?,?)")?;
        let mut links = t.prepare("INSERT OR IGNORE INTO edges VALUES(?,?)")?;
        let mut groups = t.prepare("INSERT INTO groups VALUES(?,?)")?;
        let mut classes = t.prepare("INSERT INTO class_index VALUES(?,?)")?;
        let mut overrides = t.prepare("INSERT INTO skill_overrides VALUES(?,?)")?;
        for (id, v) in items {
            let has = |flag: &str| v[flag].as_bool() == Some(true);
            let kind = if has("isKeystone") {
                "keystone"
            } else if has("isMastery") {
                "mastery"
            } else if has("isJewelSocket") {
                "socket"
            } else if has("isNotable") {
                "notable"
            } else {
                "other"
            };
            nodes.execute(params![
                id,
                v["name"].as_str().unwrap_or(""),
                v["x"].as_f64(),
                v["y"].as_f64(),
                kind,
                v["ascendancyId"].as_str(),
                v.to_string()
            ])?;
            for key in ["out", "in"] {
                for dst in v[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if items.contains_key(dst) && id.as_str() != dst {
                        let (lo, hi) = if id.as_str() < dst {
                            (id.as_str(), dst)
                        } else {
                            (dst, id.as_str())
                        };
                        links.execute(params![lo, hi])?;
                    }
                }
            }
        }
        for (id, v) in tree["groups"].as_object().ok_or("no official groups")? {
            groups.execute(params![id, v.to_string()])?;
        }
        for v in tree["classes"].as_array().ok_or("no official classes")? {
            classes.execute(params![
                v["name"].as_str().ok_or("class missing name")?,
                v.to_string()
            ])?;
        }
        // The export's root skillOverrides table is the authoritative source
        // of per-class effect resolution; dropping it here was the root cause
        // of classes sharing generic node effects (Witch vs Sorceress).
        for (id, v) in tree["skillOverrides"]
            .as_object()
            .ok_or("no official skill overrides")?
        {
            overrides.execute(params![id, v.to_string()])?;
        }
    }
    t.commit()?;
    Ok(())
}
/// Immutable snapshot identity for the nine supported 1.0 changes. A version
/// label alone never authorizes different game data.
pub const PATCH_100C_SNAPSHOT: &str = "poe2-1.0.0.4-supported-1.0.0c-v2";
pub const PATCH_100C_V3_SNAPSHOT: &str = "poe2-1.0.0.4-supported-1.0.0c-v3";
pub const LEGACY_PATCH_100C_SNAPSHOT: &str = "poe2-1.0.0.4-supported-1.0.0c-v1";
const LEGACY_PATCH_100C_ROWS: &str = include_str!("legacy-patch-100c-fingerprints.json");
const LEGACY_CATALOG_SHA: &str = "cec2dda7e9752565243ba03b99838835b6288c9c8e8b3562702e5242b45dad9a";
const PATCH_100C_FINGERPRINTS: [(&str, &str); 3] = [
    (
        "base-items.sqlite",
        "f76605f677c2c8541994692e5ae34c590aad893acb3113e66dffbd6b98855a24",
    ),
    (
        "uniques.sqlite",
        "84bf5548392f64e99ebb6fb52843e6a2a6efafe7e7f1b8fe8d05bcc40d85df5c",
    ),
    (
        "augments.sqlite",
        "62fd476bd82b968e2807796f537a58d4f319874838a0376077fc0a2964db1f47",
    ),
];
pub fn verify(release: &Path) -> Result<()> {
    verify_snapshot(release, None).map(|_| ())
}
pub fn verify_base(release: &Path) -> Result<()> {
    verify_snapshot(release, Some(DATASET)).map(|_| ())
}
pub fn verify_supported_100c(release: &Path) -> Result<()> {
    verify_snapshot(release, Some(PATCH_100C_SNAPSHOT)).map(|_| ())
}
pub fn verify_supported_100c_v3(release: &Path) -> Result<()> {
    verify_snapshot(release, Some(PATCH_100C_V3_SNAPSHOT)).map(|_| ())
}
/// The v1 release is accepted only as a read-only source for verified
/// migration. It is not a valid active catalog under the new Codex seed.
pub fn verify_legacy_supported_100c(release: &Path) -> Result<()> {
    verify_snapshot(release, Some(LEGACY_PATCH_100C_SNAPSHOT)).map(|_| ())
}
/// Exact compiled source anchor for a successful, fully verified migration.
pub fn legacy_supported_100c_anchor() -> String {
    let mut sha = Sha256::new();
    sha.update(b"exile-loom-verified-1.0.0c-snapshot-migration-v1\0");
    sha.update(LEGACY_PATCH_100C_SNAPSHOT.as_bytes());
    sha.update(LEGACY_CATALOG_SHA.as_bytes());
    sha.update(LEGACY_PATCH_100C_ROWS.as_bytes());
    format!("{:x}", sha.finalize())
}
/// Immutable semantic identity of an independently verified active catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedRuleCatalog {
    snapshot: String,
    module_rows_sha256: String,
    tree_rows_sha256: String,
}

impl VerifiedRuleCatalog {
    pub fn snapshot(&self) -> &str {
        &self.snapshot
    }
    pub fn module_rows_sha256(&self) -> &str {
        &self.module_rows_sha256
    }
    pub fn tree_rows_sha256(&self) -> &str {
        &self.tree_rows_sha256
    }
}

/// Derive the identity from checked rows, not a filename or caller's patch label.
pub fn verify_rule_catalog(release: &Path) -> Result<VerifiedRuleCatalog> {
    verify_snapshot(release, None)
}

fn read_release_manifest(release: &Path) -> Result<Value> {
    let mut metadata = Vec::new();
    fs::File::open(release.join("manifest.json"))?
        .take(65_537)
        .read_to_end(&mut metadata)?;
    if metadata.len() > 65_536 {
        return Err("Seed release manifest is too large.".into());
    }
    Ok(serde_json::from_slice(&metadata)?)
}

fn verify_snapshot(release: &Path, required: Option<&str>) -> Result<VerifiedRuleCatalog> {
    let m = read_release_manifest(release)?;
    if m["schema"] == 3 && m["source_kind"] == source_activation::KIND {
        if required.is_some_and(|id| m["id"].as_str() != Some(id)) {
            return Err("Selected version has a different identity.".into());
        }
        return source_activation::verify(release, &m);
    }
    let contract = snapshot_contract::for_manifest(&m, required)?;
    let tree_schema = contract.tree_schema(&m)?;
    let expected = Module::ALL
        .map(Module::file)
        .into_iter()
        .chain(["item-pools.sqlite", "tree-graph.sqlite"])
        .collect::<BTreeSet<_>>();
    let files = m["files"]
        .as_object()
        .ok_or("missing manifest file digests")?;
    if files.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
        return Err("unexpected release files".into());
    }
    for (name, hash) in files {
        if Some(digest(&release.join(name))?.as_str()) != hash.as_str() {
            return Err(format!("invalid digest: {name}").into());
        }
    }
    let count = |file: &str, table: &str| -> Result<i64> {
        let db = read_only(&release.join(file))?;
        let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(format!("SQLite integrity check failed for {file}").into());
        }
        Ok(db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
    };
    let mut sum = 0;
    for (module, expected) in Module::ALL.into_iter().zip(contract.module_counts) {
        let actual = count(module.file(), "entries")?;
        if actual != expected {
            return Err(format!("{} expected {expected}, found {actual}", module.file()).into());
        }
        sum += actual;
    }
    if sum != contract.module_total
        || count("item-pools.sqlite", "base_pool")? != contract.base_pool
        || count("item-pools.sqlite", "pool_mods")? != contract.pool_mods
        || count("tree-graph.sqlite", "nodes")? != contract.nodes
        || count("tree-graph.sqlite", "groups")? != contract.groups
        || count("tree-graph.sqlite", "class_index")? != contract.classes
    {
        return Err("release does not match the baseline count contract".into());
    }
    if tree_schema == 2 && count("tree-graph.sqlite", "skill_overrides")? != contract.override_count
    {
        return Err("release does not match the baseline count contract".into());
    }
    let anchor = contract.row_anchors()?;
    let actual = semantic::fingerprints(release)?;
    for (name, value) in &actual {
        if anchor.get(name) != Some(value) {
            return Err(format!("Pinned game content changed in {name}, even though the release manifest verifies. Do not edit the dataset in place.").into());
        }
    }
    if anchor.len() != actual.len() {
        return Err("Pinned semantic audit does not cover this release.".into());
    }
    // The override table is pinned separately: the four-table semantic
    // fingerprint predates it, and pre-table releases legitimately carry no
    // table (tree_for resolves them from the verified baseline instead).
    match skill_overrides_pin(&release.join("tree-graph.sqlite"))? {
        Some(pin) if pin != contract.override_sha => return Err(format!("Pinned per-class effect overrides changed in tree-graph.sqlite: the table hashes to {pin}, expected {}. Do not edit the dataset in place.",contract.override_sha).into()),
        None if tree_schema == 2 => return Err("Verified tree schema 2 requires its exact override table.".into()),
        _ => {}
    }
    let mut digest = Sha256::new();
    digest.update(b"exile-loom-rule-catalog-v1\0");
    // All keys and fingerprints are checked against the exact compiled anchor;
    // key ordering is fixed and delimiters don't occur in those identifiers.
    for (name, value) in &actual {
        if name != "tree-graph.sqlite" {
            digest.update(name.as_bytes());
            digest.update([0]);
            digest.update(value.as_bytes());
            digest.update([0]);
        }
    }
    Ok(VerifiedRuleCatalog {
        snapshot: contract.id.to_owned(),
        module_rows_sha256: format!("{:x}", digest.finalize()),
        tree_rows_sha256: actual["tree-graph.sqlite"].clone(),
    })
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub detail: String,
}
#[derive(Clone, Debug)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub kind: String,
    pub raw: String,
    pub ascendancy: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub edges: Vec<(usize, usize)>,
    /// Canonical display labels → exact ascendancy IDs, keyed by class.
    /// These are owned by the class-index export, not by painted start labels.
    pub class_ascendancies: BTreeMap<String, BTreeMap<String, String>>,
}
/// Exact English base names used by the local filter and guide tools.
pub fn base_names(release: &Path) -> Result<BTreeSet<String>> {
    let c = read_only(&release.join(Module::Bases.file()))?;
    let mut q = c.prepare("SELECT DISTINCT name FROM entries")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
/// Every distinct base-item category in the pinned release — the captured
/// item-class vocabulary the filter generator bridge maps onto its coverage
/// categories. Read-only, same access pattern as [`base_names`].
pub fn item_categories(release: &Path) -> Result<BTreeSet<String>> {
    let c = read_only(&release.join(Module::Bases.file()))?;
    let mut q = c.prepare("SELECT DISTINCT category FROM entries")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
/// Entry count of one module database — existence/emptiness confirmation for
/// bridge inputs (e.g. the gem modules), never a full read.
pub fn entry_count(release: &Path, module: Module) -> Result<usize> {
    let c = read_only(&release.join(module.file()))?;
    let n: i64 = c.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
    Ok(n as usize)
}
/// Exact class-granted command candidates from the selected versioned
/// catalog. Legal passive allocation is checked by the saved-build layer.
pub fn equipped_companion_gem_ids(release: &Path) -> Result<Vec<String>> {
    let c = read_only(&release.join(Module::Skills.file()))?;
    let mut q = c.prepare("SELECT id FROM entries WHERE json_extract(detail_json, '$.sourceEquippedCompanion.schema') = 1 ORDER BY id")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn granted_command_gem_ids(release: &Path) -> Result<Vec<String>> {
    let c = read_only(&release.join(Module::Skills.file()))?;
    let mut q = c.prepare("SELECT id FROM entries WHERE json_extract(detail_json, '$.sourceGrantedCommand.schema') = 1 ORDER BY id")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn search(release: &Path, module: Module, query: &str) -> Result<Vec<Entry>> {
    let c = read_only(&release.join(module.file()))?;
    let mut sql=c.prepare("SELECT id,name,category,detail_json FROM entries WHERE instr(lower(name),lower(?1))>0 OR instr(lower(id),lower(?1))>0 ORDER BY name COLLATE NOCASE,id LIMIT 180")?;
    Ok(sql
        .query_map([query.trim()], |r| {
            Ok(Entry {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                detail: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}
/// Internal placeholder names remain available to raw catalog readers and
/// saved item resolution, but are never offered for a new player selection.
pub fn player_equipment_name(name: &str) -> bool {
    let n = name.trim_start().as_bytes();
    !n.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(b"[DNT"))
}

/// Item identity and pinned details for the slot-aware Equipment picker.
pub fn equipment_picker_entries(release: &Path, module: Module) -> Result<Vec<Entry>> {
    if !matches!(module, Module::Bases | Module::Uniques) {
        return Err("Base or unique catalog required.".into());
    }
    let c = read_only(&release.join(module.file()))?;
    let mut q = c.prepare(
        "SELECT id,name,category,detail_json FROM entries
         WHERE substr(ltrim(name),1,4) <> '[DNT' COLLATE NOCASE
         AND (?1 = 0 OR json_extract(detail_json,'$.state') = 'released')
         ORDER BY name COLLATE NOCASE,id",
    )?;
    Ok(q.query_map([module == Module::Bases], |r| {
        Ok(Entry {
            id: r.get(0)?,
            name: r.get(1)?,
            category: r.get(2)?,
            detail: r.get(3)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone, Debug)]
pub struct GemMatch {
    pub id: String,
    pub name: String,
}

/// Skill editors filter by compatibility after matching. Do not truncate before
/// the rules have seen their candidates (the other search surfaces stay capped).
pub fn search_gems(release: &Path, module: Module, query: &str) -> Result<Vec<GemMatch>> {
    if !matches!(module, Module::Skills | Module::Supports) {
        return Err("Skill or support catalog required.".into());
    }
    let c = read_only(&release.join(module.file()))?;
    // The picker only needs identity; detailed reads come from the cached
    // exact resolver. Do not deserialize every gem's level table up front.
    let mut sql = c.prepare(
        "SELECT id,name FROM entries
         WHERE instr(lower(name),lower(?1))>0 OR instr(lower(id),lower(?1))>0
         ORDER BY name COLLATE NOCASE,id",
    )?;
    Ok(sql
        .query_map([query.trim()], |r| {
            Ok(GemMatch {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
#[test]
fn gem_picker_can_filter_the_complete_pinned_support_list() {
    let path = default_release();
    assert_eq!(search_gems(&path, Module::Supports, "").unwrap().len(), 708);
    assert!(search_gems(&path, Module::Bases, "").is_err());
}

/// Codex-only browsing scope. Other catalog consumers retain their existing queries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemScope {
    All,
    Bases,
    Uniques,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemOrder {
    Name,
    Type,
}

pub const CODEX_ITEM_LIMIT: usize = 180;

// Prefer native exact base classes for uniques; surface genuinely unresolved
// cross-class categories rather than guessing from the unique display name.
const CODEX_ITEMS: &str = "
    WITH base_classes AS (
        SELECT name, min(category) AS category
        FROM main.entries GROUP BY name HAVING count(DISTINCT category) = 1
    ), native_classes AS (
        SELECT DISTINCT category FROM main.entries WHERE category <> ''
    ), template_classes AS (
        SELECT u.id, min(b.category) AS category
        FROM codex_uniques.entries AS u
        JOIN json_each(u.detail_json, '$.templates') AS t
        LEFT JOIN base_classes AS b ON b.name = json_extract(t.value, '$.base')
        WHERE ?1 IN (0,2)
        GROUP BY u.id
        HAVING count(*) = count(b.category) AND count(DISTINCT b.category) = 1
    ), variant_classes AS (
        -- Verified PoB 0.26 base declarations that cover every named variant.
        -- Require the exact stable ID and both unchanged declarations on a repin.
        SELECT u.id, a.category
        FROM codex_uniques.entries AS u
        JOIN base_classes AS a ON a.name = substr(json_extract(u.detail_json, '$.templates[0].base'),
            instr(json_extract(u.detail_json, '$.templates[0].base'), '}') + 1)
        JOIN base_classes AS b ON b.name = substr(json_extract(u.detail_json, '$.templates[0].lines[0]'),
            instr(json_extract(u.detail_json, '$.templates[0].lines[0]'), '}') + 1)
        WHERE ?1 IN (0,2) AND a.category = b.category
          AND json_array_length(u.detail_json, '$.templates') = 1
          AND ((u.id = 'unique:195'
                AND json_extract(u.detail_json, '$.templates[0].base') = '{variant:1,2}Plated Mace'
                AND json_extract(u.detail_json, '$.templates[0].lines[0]') = '{variant:3}Marching Mace'
                AND json_extract(u.detail_json, '$.templates[0].lines[4]') = 'Implicits: 1')
            OR (u.id = 'unique:124'
                AND json_extract(u.detail_json, '$.templates[0].base') = '{variant:1}Stone Tower Shield'
                AND json_extract(u.detail_json, '$.templates[0].lines[0]') = '{variant:2}Vaal Tower Shield'
                AND json_extract(u.detail_json, '$.templates[0].lines[3]') = 'Implicits: 1'))
    ), items AS (
        SELECT id, name, category, detail_json
        FROM main.entries WHERE ?1 IN (0,1)
        UNION ALL
        SELECT u.id, u.name,
            coalesce(b.category, c.category, t.category, v.category,
                CASE u.category WHEN 'Charm' THEN 'Charms' WHEN 'Focii' THEN 'Foci' END,
                'Unclassified (' || nullif(u.category, '') || ')', 'Unclassified'),
            u.detail_json
        FROM codex_uniques.entries AS u
        LEFT JOIN base_classes AS b ON b.name = json_extract(u.detail_json, '$.currentTemplate.base')
        LEFT JOIN native_classes AS c ON c.category = u.category
        LEFT JOIN template_classes AS t ON t.id = u.id
        LEFT JOIN variant_classes AS v ON v.id = u.id
        WHERE ?1 IN (0,2)
    )";

fn codex_item_connection(release: &Path) -> Result<Connection> {
    let c = read_only(&release.join(Module::Bases.file()))?;
    // The pinned, already-verified database is opened read-only even when attached.
    let uri = ro_uri(&release.join(Module::Uniques.file()))?;
    c.execute("ATTACH DATABASE ?1 AS codex_uniques", [uri])?;
    Ok(c)
}

impl ItemScope {
    fn value(self) -> i32 {
        match self {
            Self::All => 0,
            Self::Bases => 1,
            Self::Uniques => 2,
        }
    }
}

/// Return exact item-class keys from the pinned catalog. Never derive them from
/// rarity, arbitrary tag ordering or partial name matches.
pub fn codex_item_types(release: &Path, scope: ItemScope) -> Result<Vec<String>> {
    let c = codex_item_connection(release)?;
    let mut q = c.prepare(&format!(
        "{CODEX_ITEMS} SELECT DISTINCT category FROM items ORDER BY category COLLATE NOCASE, category"
    ))?;
    Ok(q.query_map([scope.value()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn codex_search_items(
    release: &Path,
    scope: ItemScope,
    query: &str,
    item_type: Option<&str>,
    order: ItemOrder,
) -> Result<Vec<Entry>> {
    let c = codex_item_connection(release)?;
    let order = match order {
        ItemOrder::Name => "name COLLATE NOCASE, category COLLATE NOCASE, id",
        ItemOrder::Type => "category COLLATE NOCASE, category, name COLLATE NOCASE, id",
    };
    let mut q = c.prepare(&format!(
        "{CODEX_ITEMS} SELECT id,name,category,detail_json FROM items
        WHERE (?3 IS NULL OR category = ?3 COLLATE BINARY)
          AND (instr(lower(name),lower(?2))>0 OR instr(lower(id),lower(?2))>0)
        ORDER BY {order} LIMIT ?4"
    ))?;
    Ok(q.query_map(
        rusqlite::params![
            scope.value(),
            query.trim(),
            item_type,
            CODEX_ITEM_LIMIT as i64
        ],
        |r| {
            Ok(Entry {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                detail: r.get(3)?,
            })
        },
    )?
    .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod codex_tests {
    use super::*;

    #[test]
    fn codex_variant_base_class_is_unanimous_or_unclassified() {
        let p =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        for (id, class) in [
            ("unique:195", "One Hand Maces"), // Seeing Stars: Plated or Marching
            ("unique:124", "Tower Shields"),  // The Surrender: Stone or Vaal
            ("unique:242", "Life Flasks"),    // Pin template has one exact base
            ("unique:129", "Crest Shields"), // Oaksworn: poe2db fallback resolved Sigil Crest Shield (2026-12-17)
            ("unique:451", "Belts"), // Belmund's Bandolier: poe2db fallback (Loaded Belt), owner-reported Codex gap
            ("unique:463", "Two Hand Swords"), // Agnar: poe2db fallback resolved Vampiric Longsword, matching its existing PoB template (2026-12-17)
        ] {
            let rows = codex_search_items(&p, ItemScope::Uniques, id, Some(class), ItemOrder::Type)
                .unwrap();
            assert!(rows.iter().any(|row| row.id == id), "{id} not in {class}");
        }
    }

    #[test]
    fn codex_does_not_infer_sword_classes_from_exact_art_identity() {
        let p = default_release();
        for id in ["unique:459", "unique:511"] {
            let rows = codex_search_items(
                &p,
                ItemScope::Uniques,
                id,
                Some("Unclassified (Sword)"),
                ItemOrder::Type,
            )
            .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, id);
            for unsupported in ["One Hand Swords", "Two Hand Swords"] {
                assert!(
                    codex_search_items(
                        &p,
                        ItemScope::Uniques,
                        id,
                        Some(unsupported),
                        ItemOrder::Name,
                    )
                    .unwrap()
                    .is_empty()
                );
            }
        }
        for (id, exact) in [("unique:493", "Talismans"), ("unique:504", "Crossbows")] {
            let rows = codex_search_items(&p, ItemScope::Uniques, id, Some(exact), ItemOrder::Type)
                .unwrap();
            assert_eq!(
                rows.len(),
                1,
                "{id} remains classifiable despite missing art"
            );
            assert!(
                serde_json::from_str::<serde_json::Value>(&rows[0].detail).unwrap()["art"]
                    .is_null()
            );
        }
    }

    #[test]
    fn codex_browse_uses_exact_item_types_before_the_display_limit() {
        let p = default_release();
        for class in [
            "Wands",
            "Body Armours",
            "Boots",
            "Rings",
            "One Hand Maces",
            "Foci",
        ] {
            let rows =
                codex_search_items(&p, ItemScope::All, "", Some(class), ItemOrder::Type).unwrap();
            assert!(!rows.is_empty(), "{class}");
            assert!(rows.iter().all(|x| x.category == class), "{class}");
            assert!(
                rows.windows(2)
                    .all(|x| x[0].name.to_ascii_lowercase() <= x[1].name.to_ascii_lowercase())
            );
        }
        let boots = codex_search_items(
            &p,
            ItemScope::All,
            "Bones of Ullr",
            Some("Boots"),
            ItemOrder::Name,
        )
        .unwrap();
        assert_eq!(boots.len(), 1);
        assert!(boots[0].id.starts_with("unique:"));
        assert!(
            codex_search_items(
                &p,
                ItemScope::Bases,
                "Bones of Ullr",
                Some("Boots"),
                ItemOrder::Name
            )
            .unwrap()
            .is_empty()
        );
        // Type options and item results are keys from the same pin.
        let unique_types = codex_item_types(&p, ItemScope::Uniques).unwrap();
        assert!(unique_types.iter().any(|key| key == "Foci"));
        let one_hand = codex_search_items(
            &p,
            ItemScope::Uniques,
            "Brynhand's Mark",
            Some("One Hand Maces"),
            ItemOrder::Type,
        )
        .unwrap();
        assert_eq!(one_hand.len(), 1, "unique follows exact native base class");
        let body = codex_search_items(
            &p,
            ItemScope::All,
            "",
            Some("Body Armours"),
            ItemOrder::Type,
        )
        .unwrap();
        assert_eq!(body.len(), CODEX_ITEM_LIMIT);
        let all_sorted = codex_search_items(&p, ItemScope::All, "", None, ItemOrder::Type).unwrap();
        assert_eq!(all_sorted.len(), CODEX_ITEM_LIMIT);
        assert!(
            all_sorted
                .windows(2)
                .all(|x| x[0].category.to_ascii_lowercase() <= x[1].category.to_ascii_lowercase())
        );
    }
}

pub fn exact(release: &Path, module: Module, id: &str) -> Result<Option<Entry>> {
    use rusqlite::OptionalExtension;
    let c = read_only(&release.join(module.file()))?;
    Ok(c.query_row(
        "SELECT id,name,category,detail_json FROM entries WHERE id=?1",
        [id],
        |r| {
            Ok(Entry {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                detail: r.get(3)?,
            })
        },
    )
    .optional()?)
}
/// Exact released base item identities which grant this skill. This queries
/// the pinned catalog's grant IDs, not the item's display name or tooltip.
pub fn skill_grant_bases(release: &Path, skill_id: &str) -> Result<Vec<String>> {
    let c = read_only(&release.join(Module::Bases.file()))?;
    let mut q=c.prepare("SELECT e.id FROM entries e WHERE json_extract(e.detail_json,'$.state')='released' AND EXISTS (SELECT 1 FROM json_each(e.detail_json,'$.grants') g WHERE g.value=?1) ORDER BY e.id")?;
    Ok(q.query_map([skill_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
/// A unique reference mentions this exact skill label. This is only
/// a potential grant, not proof of identity/variant ownership. It prevents an
/// unlabelled tier-zero record from being evaluated as an ordinary gem after
/// its granting unique has been removed. Exact selected-item resolution is
/// performed by the shared build catalog.
pub fn has_unique_grant_label(release: &Path, label: &str) -> Result<bool> {
    let c = read_only(&release.join(Module::Uniques.file()))?;
    let lines = [
        format!("Grants Skill: {label}"),
        format!("Grants Skill: Level (1-20) {label}"),
    ]
    .into_iter()
    .chain((1..=40).map(|rank| format!("Grants Skill: Level {rank} {label}")))
    .collect::<Vec<_>>();
    let candidates = serde_json::to_string(&lines)?;
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM entries e, json_each(e.detail_json, '$.currentTemplate.implicit') g WHERE g.value IN (SELECT value FROM json_each(?1)) UNION ALL SELECT 1 FROM entries e, json_each(e.detail_json, '$.currentTemplate.explicit') g WHERE g.value IN (SELECT value FROM json_each(?1)))",
        [candidates], |r| r.get(0))?)
}
pub fn named(release: &Path, module: Module, name: &str) -> Result<Vec<Entry>> {
    let c = read_only(&release.join(module.file()))?;
    let mut q=c.prepare("SELECT id,name,category,detail_json FROM entries WHERE name=?1 COLLATE BINARY ORDER BY id LIMIT 2")?;
    Ok(q.query_map([name], |r| {
        Ok(Entry {
            id: r.get(0)?,
            name: r.get(1)?,
            category: r.get(2)?,
            detail: r.get(3)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}
/// Complete released augment records for exact item compatibility filtering.
pub fn released_augments(release: &Path) -> Result<Vec<Entry>> {
    socket_augments(release, false)
}
/// Valid augment records used for opening and displaying old saves. Only
/// explicitly preserved retired rows are included; not every datamined row.
pub fn recorded_augments(release: &Path) -> Result<Vec<Entry>> {
    socket_augments(release, true)
}
fn socket_augments(release: &Path, include_retired: bool) -> Result<Vec<Entry>> {
    let c = read_only(&release.join(Module::Augments.file()))?;
    let mut q = c.prepare("SELECT id,name,category,detail_json FROM entries
        WHERE json_extract(detail_json,'$.state')='released'
           OR (?1 AND json_extract(detail_json,'$.state') IN ('no_longer_obtainable','disabled_for_new')
                  AND json_extract(detail_json,'$.patchAvailability.existingItemRecordPreserved')=1)
        ORDER BY name COLLATE NOCASE,id")?;
    Ok(q.query_map([include_retired], |r| {
        Ok(Entry {
            id: r.get(0)?,
            name: r.get(1)?,
            category: r.get(2)?,
            detail: r.get(3)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}
pub fn class_attributes(release: &Path, class: &str) -> Result<[i64; 3]> {
    let db = read_only(&release.join("tree-graph.sqlite"))?;
    let raw: String = db.query_row("SELECT raw FROM class_index WHERE name=?1", [class], |r| {
        r.get(0)
    })?;
    let v: Value = serde_json::from_str(&raw)?;
    Ok([
        v["base_str"].as_i64().ok_or("Missing class Strength")?,
        v["base_dex"].as_i64().ok_or("Missing class Dexterity")?,
        v["base_int"].as_i64().ok_or("Missing class Intelligence")?,
    ])
}
fn canonical_ascendancies(raw: &str, class: &str) -> Result<BTreeMap<String, String>> {
    let source: Value = serde_json::from_str(raw)?;
    if source["name"] != class {
        return Err("Class index and its source disagree.".into());
    }
    let mut ids = BTreeSet::new();
    let mut choices = BTreeMap::new();
    for row in source["ascendancies"]
        .as_array()
        .ok_or("Missing class ascendancy metadata.")?
    {
        let id = row["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("Invalid ascendancy ID.")?;
        if !ids.insert(id) {
            return Err("Repeated ascendancy ID in class metadata.".into());
        }
        // The source includes reserved, unnamed class slots; they are not choices.
        if row.get("name").is_none_or(Value::is_null) {
            continue;
        }
        let name = row["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .ok_or("Invalid ascendancy name.")?;
        if choices.insert(name.to_owned(), id.to_owned()).is_some() {
            return Err("Repeated canonical ascendancy name in class metadata.".into());
        }
    }
    Ok(choices)
}
/// Resolve an ascendancy against this class' actual pinned metadata.
pub fn ascendancy_id(release: &Path, class: &str, name: &str) -> Result<Option<String>> {
    if name.is_empty() {
        return Ok(None);
    }
    let c = read_only(&release.join("tree-graph.sqlite"))?;
    let raw: String = c.query_row("SELECT raw FROM class_index WHERE name=?1", [class], |r| {
        r.get(0)
    })?;
    Ok(canonical_ascendancies(&raw, class)?.remove(name))
}
/// Exact group centres used to draw same-orbit edges in the pinned export.
pub fn passive_orbit_centres(release: &Path) -> Result<BTreeMap<u64, [f64; 2]>> {
    let c = read_only(&release.join("tree-graph.sqlite"))?;
    let mut q = c.prepare("SELECT id,raw FROM groups ORDER BY id")?;
    let mut result = BTreeMap::new();
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, raw) = row?;
        let data: Value = serde_json::from_str(&raw)?;
        if let (Ok(id), Some(x), Some(y)) =
            (id.parse::<u64>(), data["x"].as_f64(), data["y"].as_f64())
        {
            result.insert(id, [x, y]);
        }
    }
    Ok(result)
}
pub fn tree(release: &Path) -> Result<Tree> {
    let c = read_only(&release.join("tree-graph.sqlite"))?;
    let mut q = c.prepare(
        "SELECT id,name,x,y,kind,raw,ascendancy FROM nodes WHERE x IS NOT NULL AND y IS NOT NULL ORDER BY id",
    )?;
    let nodes: Vec<_> = q
        .query_map([], |r| {
            Ok(Node {
                id: r.get(0)?,
                name: r.get(1)?,
                x: r.get(2)?,
                y: r.get(3)?,
                kind: r.get(4)?,
                raw: r.get(5)?,
                ascendancy: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let ids: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut q = c.prepare("SELECT a,b FROM edges ORDER BY a,b")?;
    let edges = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter_map(|(a, b)| Some((*ids.get(a.as_str())?, *ids.get(b.as_str())?)))
        .collect();
    let mut q = c.prepare("SELECT name,raw FROM class_index ORDER BY name")?;
    let mut class_ascendancies = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (class, raw) = row?;
        let choices = canonical_ascendancies(&raw, &class)?;
        if choices.values().any(|id| !ids.insert(id.clone())) {
            return Err("The same ascendancy ID is declared by different classes.".into());
        }
        class_ascendancies.insert(class, choices);
    }
    Ok(Tree {
        nodes,
        edges,
        class_ascendancies,
    })
}

/// Canonical semantic pin of the per-class effect override table. The table
/// is derived exclusively from the TREE_SHA-pinned official export at seed
/// build time; this pin detects later in-place edits even when the release
/// manifest is rewritten. Releases that predate the table (installed 1.0.0c
/// snapshots v1/v2/v3) carry no table and resolve overrides from the pinned
/// baseline instead (see tree_for).
pub const SKILL_OVERRIDES_SHA: &str =
    "e78c55df4be2c1974d262ae1b6d1627bade3a192d847231d832fc6e0ff453c8f";

fn skill_overrides_pin(db_path: &Path) -> Result<Option<String>> {
    let db = read_only(db_path)?;
    let tables: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='skill_overrides'",
        [],
        |r| r.get(0),
    )?;
    if tables == 0 {
        return Ok(None);
    }
    let mut h = Sha256::new();
    semantic::add(&mut h, b"exile-loom-skill-overrides-v1\0");
    semantic::table(
        &db,
        &mut h,
        "skill_overrides",
        "SELECT id,raw FROM skill_overrides ORDER BY id COLLATE BINARY",
    )?;
    Ok(Some(format!("{:x}", h.finalize())))
}

/// Per-class effect overrides declared by the pinned export. A declared pair
/// whose physical node or effect is missing fails closed, except for exactly
/// the audited exclusions below: the export itself contains no physical nodes
/// 55194 or 19680 (verified 2026-12-21 against sources/official-tree.json.gz,
/// TREE_SHA-pinned), so those two Druid pairs are dead declarations, never
/// invented nodes. A data change invalidates TREE_SHA and must re-audit this
/// list explicitly.
const AUDITED_OVERRIDE_EXCLUSIONS: &[(&str, &str, &str)] =
    &[("Druid", "55194", "57601"), ("Druid", "19680", "40837")];

/// Abyssal Lich (Witch3b) reuses Witch3's physical panel nodes; the export
/// declares no Witch3b-geometry start node. Verified: all 13 Witch3b
/// override pairs key Witch3-geometry node IDs. Lich and Abyssal Lich are
/// never conflated — Witch3b pairs apply only to a Witch3b resolution.
const ASCENDANCY_GEOMETRY: &[(&str, &str)] = &[("Witch3b", "Witch3")];

/// Effect payload fields a resolved class effect replaces. Physical identity
/// is never replaced: the node's ID slug, skill number, ascendancyId,
/// geometry, group and connections stay pinned, because RouteGraph validates
/// raw["skill"] == node ID and raw["ascendancyId"] membership, and saved
/// allocations reference physical IDs.
const OVERRIDE_EFFECT_FIELDS: &[&str] = &[
    "name",
    "stats",
    "icon",
    "isNotable",
    "isMultipleChoiceOption",
    "grantedStrength",
    "grantedDexterity",
    "grantedIntelligence",
    "grantedSkill",
    "grantedPassivePoints",
    "flavourText",
];

/// overridePairs is an object of node ID → effect ID (integer or string).
/// The export declares an empty LIST (not map) for classes without overrides;
/// that is a declared empty set. Anything else malformed fails closed.
fn override_pairs(source: &Value) -> Result<BTreeMap<String, String>> {
    match source.get("overridePairs") {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::Array(rows)) if rows.is_empty() => Ok(BTreeMap::new()),
        Some(Value::Object(rows)) => rows
            .iter()
            .map(|(node, effect)| {
                let effect = match effect {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                Ok((node.clone(), effect))
            })
            .collect(),
        Some(_) => Err("Malformed overridePairs declaration.".into()),
    }
}

fn skill_overrides_rows(path: &Path) -> Result<Option<BTreeMap<String, Value>>> {
    let db = read_only(path)?;
    let tables: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='skill_overrides'",
        [],
        |r| r.get(0),
    )?;
    if tables == 0 {
        return Ok(None);
    }
    let mut q = db.prepare("SELECT id,raw FROM skill_overrides ORDER BY id COLLATE BINARY")?;
    let mut out = BTreeMap::new();
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, raw) = row?;
        out.insert(id, serde_json::from_str(&raw)?);
    }
    Ok(Some(out))
}

fn class_effect_overrides(release: &Path) -> Result<BTreeMap<String, Value>> {
    let manifest = read_release_manifest(release)?;
    let contract = snapshot_contract::for_manifest(&manifest, None)?;
    if let Some(rows) = skill_overrides_rows(&release.join("tree-graph.sqlite"))? {
        return Ok(rows);
    }
    // Only the historical schema-1 snapshots share the unchanged verified
    // old tree. New release contracts must supply their own overrides.
    if !contract.allows_legacy_tree_schema
        || contract.tree_schema(&manifest)? != 1
        || contract.tree_sha != TREE_SHA
    {
        return Err("Release lacks its required per-class override table.".into());
    }
    let baseline = default_release();
    if baseline == release
        || skill_overrides_pin(&baseline.join("tree-graph.sqlite"))?.as_deref()
            != Some(contract.override_sha)
    {
        return Err("Pinned historical override table is missing or changed.".into());
    }
    skill_overrides_rows(&baseline.join("tree-graph.sqlite"))?
        .ok_or("Pinned baseline lacks the per-class override table.".into())
}

/// Apply one declaration map (class pairs or ascendancy-panel pairs) to the
/// nodes in scope. Every declared pair must resolve to a physical node and a
/// pinned effect, except the exact audited exclusions for this class; a
/// missing or malformed reference fails closed instead of falling back to
/// generic effects.
fn resolve_effect_nodes(
    data: &mut Tree,
    pairs: &BTreeMap<String, String>,
    overrides: &BTreeMap<String, Value>,
    exclusions: &[(&str, &str, &str)],
    class: &str,
    in_scope: &dyn Fn(&Node) -> bool,
) -> Result<()> {
    for (node_id, effect_id) in pairs {
        if exclusions
            .iter()
            .any(|(c, n, e)| *c == class && n == node_id && e == effect_id)
        {
            continue;
        }
        let index = data
            .nodes
            .iter()
            .position(|n| &n.id == node_id && in_scope(n))
            .ok_or_else(|| {
                format!(
                    "Declared {class} override pair {node_id}->{effect_id} has no matching physical node."
                )
            })?;
        let effect = overrides.get(effect_id.as_str()).ok_or_else(|| {
            format!(
                "Declared {class} override pair {node_id}->{effect_id} references a missing effect."
            )
        })?;
        let mut raw: Value = serde_json::from_str(&data.nodes[index].raw)?;
        let fields = raw
            .as_object_mut()
            .ok_or("Node raw is not a JSON object.")?;
        for field in OVERRIDE_EFFECT_FIELDS {
            if let Some(value) = effect.get(*field) {
                fields.insert((*field).to_owned(), value.clone());
            }
        }
        let node = &mut data.nodes[index];
        let previous = node.name.clone();
        node.name = raw["name"].as_str().unwrap_or(previous.as_str()).to_owned();
        let has = |flag: &str| raw[flag].as_bool() == Some(true);
        node.kind = if has("isKeystone") {
            "keystone"
        } else if has("isMastery") {
            "mastery"
        } else if has("isJewelSocket") {
            "socket"
        } else if has("isNotable") {
            "notable"
        } else {
            "other"
        }
        .to_owned();
        node.raw = raw.to_string();
    }
    Ok(())
}

/// Class-resolved view of the pinned tree for one class/ascendancy selection.
/// Resolves the export's declared per-class effect overrides (name, stats,
/// icon, classification payload) so renderer, search, inspector and
/// calculation consumers never present another class' generic effects.
/// Physical identity — node IDs, skill numbers, geometry, links, ascendancy
/// membership — is preserved exactly, so saved allocations, route graphs and
/// comparisons are unaffected. `ascendancy` accepts a canonical display name
/// or an exact ascendancy ID; an empty value means no ascendancy selection.
/// Missing or malformed declarations fail closed (except the two audited
/// Druid pairs, which the export itself leaves dead).
pub fn tree_for(release: &Path, class: &str, ascendancy: Option<&str>) -> Result<Tree> {
    let manifest = read_release_manifest(release)?;
    if manifest["schema"] == 3 && manifest["source_kind"] == source_activation::KIND {
        return source_activation::tree_for(release, &manifest, class, ascendancy);
    }
    let contract = snapshot_contract::for_manifest(&manifest, None)?;
    let overrides = class_effect_overrides(release)?;
    resolve_tree_for(
        release,
        class,
        ascendancy,
        &overrides,
        contract.exclusions,
        &|id| contract.geometry(id).to_owned(),
    )
}

/// Common tree resolver. The calling version verifier supplies its checked
/// per-class overrides, audited exclusions and alternate geometry mapping.
fn resolve_tree_for(
    release: &Path,
    class: &str,
    ascendancy: Option<&str>,
    overrides: &BTreeMap<String, Value>,
    exclusions: &[(&str, &str, &str)],
    geometry_for: &dyn Fn(&str) -> String,
) -> Result<Tree> {
    let mut data = tree(release)?;
    if class.is_empty() {
        return Err("Class-resolved tree requires a class.".into());
    }
    let db = read_only(&release.join("tree-graph.sqlite"))?;
    let raw: String = db
        .query_row("SELECT raw FROM class_index WHERE name=?1", [class], |r| {
            r.get(0)
        })
        .map_err(|_| format!("Unknown class '{class}' for tree resolution."))?;
    let source: Value = serde_json::from_str(&raw)?;
    let owned = data
        .class_ascendancies
        .get(class)
        .ok_or_else(|| format!("Unknown class '{class}' for tree resolution."))?;
    let active: Option<String> = match ascendancy
        .map(str::trim)
        .filter(|choice| !choice.is_empty())
    {
        None => None,
        Some(choice) => Some(
            owned
                .get(choice)
                .or_else(|| owned.values().find(|id| id.as_str() == choice))
                .ok_or_else(|| format!("Unknown ascendancy '{choice}' for class '{class}'."))?
                .clone(),
        ),
    };
    let class_exclusions: Vec<(&str, &str, &str)> = exclusions
        .iter()
        .copied()
        .filter(|(excluded, _, _)| *excluded == class)
        .collect();
    resolve_effect_nodes(
        &mut data,
        &override_pairs(&source)?,
        overrides,
        &class_exclusions,
        class,
        &|node| node.ascendancy.is_none(),
    )?;
    if let Some(id) = active.as_deref() {
        // Ascendancy-panel overrides apply to the panel's physical geometry
        // (Witch3b pairs key Witch3 nodes), never to the main tree. A dead
        // panel pair fails closed: the audited exclusions are class-level.
        let panel = source["ascendancies"]
            .as_array()
            .ok_or("Missing class ascendancy metadata.")?
            .iter()
            .find(|row| row["id"].as_str() == Some(id))
            .ok_or_else(|| format!("Ascendancy '{id}' is not declared for class."))?;
        let geometry = geometry_for(id);
        resolve_effect_nodes(
            &mut data,
            &override_pairs(panel)?,
            overrides,
            &[],
            class,
            &|node| node.ascendancy.as_deref() == Some(geometry.as_str()),
        )?;
    }
    Ok(data)
}

pub fn pool_candidates(
    release: &Path,
    base_id: &str,
    ilvl: u16,
) -> Result<Vec<(String, String, String, u16)>> {
    let c = read_only(&release.join("item-pools.sqlite"))?;
    for (schema, module) in [("p", Module::Prefixes), ("s", Module::Suffixes)] {
        c.execute(
            &format!("ATTACH DATABASE ? AS {schema}"),
            [ro_uri(&release.join(module.file()))?],
        )?;
    }
    let mut q=c.prepare("SELECT m.mod_id,coalesce(p.entries.name,s.entries.name),m.generation,m.required_level
        FROM base_pool b JOIN pool_mods m USING(pool_id)
        LEFT JOIN p.entries ON p.entries.id=m.mod_id AND m.generation='prefix'
        LEFT JOIN s.entries ON s.entries.id=m.mod_id AND m.generation='suffix'
        WHERE b.base_id=?1 AND m.required_level<=?2 AND coalesce(p.entries.name,s.entries.name) IS NOT NULL
        ORDER BY m.generation,m.required_level DESC,m.mod_id")?;
    Ok(q.query_map(params![base_id, ilvl], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })?
    .collect::<rusqlite::Result<_>>()?)
}

/// Ordinary item-pool entries with exact affix names, typed stat rows and required level.
pub fn pool_filter_affixes(release: &Path, base_id: &str) -> Result<Vec<(Entry, u16)>> {
    let c = read_only(&release.join("item-pools.sqlite"))?;
    for (schema, module) in [("p", Module::Prefixes), ("s", Module::Suffixes)] {
        c.execute(
            &format!("ATTACH DATABASE ? AS {schema}"),
            [ro_uri(&release.join(module.file()))?],
        )?;
    }
    let mut q=c.prepare("SELECT DISTINCT m.mod_id,coalesce(p.entries.name,s.entries.name),m.generation,coalesce(p.entries.detail_json,s.entries.detail_json),m.required_level FROM base_pool b JOIN pool_mods m USING(pool_id) LEFT JOIN p.entries ON p.entries.id=m.mod_id AND m.generation='prefix' LEFT JOIN s.entries ON s.entries.id=m.mod_id AND m.generation='suffix' WHERE b.base_id=?1 AND coalesce(p.entries.detail_json,s.entries.detail_json) IS NOT NULL ORDER BY m.mod_id")?;
    Ok(q.query_map([base_id], |r| {
        Ok((
            Entry {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                detail: r.get(3)?,
            },
            r.get(4)?,
        ))
    })?
    .collect::<rusqlite::Result<_>>()?)
}

pub mod candidate;
pub mod layouts;
pub mod semantic;

#[cfg(test)]
mod integrity_tests {
    use super::*;
    #[test]
    fn stable_content_detects_consistent_file_manifest_tamper() {
        let src = default_release();
        verify(&src).unwrap();
        let dir = std::env::temp_dir().join(format!("demon-audit-tamper-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for f in fs::read_dir(&src).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), dir.join(f.file_name())).unwrap();
        }
        let file = dir.join(Module::Bases.file());
        let c = Connection::open(&file).unwrap();
        assert_eq!(
            c.execute(
                "UPDATE entries SET name='Tampered Wand' WHERE name='Bone Wand'",
                []
            )
            .unwrap(),
            1
        );
        c.close().unwrap();
        let mf = dir.join("manifest.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&mf).unwrap()).unwrap();
        v["files"][Module::Bases.file()] = json!(digest(&file).unwrap());
        fs::write(&mf, serde_json::to_vec(&v).unwrap()).unwrap();
        let error = verify(&dir).unwrap_err().to_string();
        fs::remove_dir_all(&dir).unwrap();
        assert!(error.contains("Pinned game content changed"), "{error}");
        assert_eq!(semantic::fingerprints(&src).unwrap().len(), 11);
    }
}

#[cfg(test)]
mod class_resolution_tests {
    use super::*;

    fn release() -> PathBuf {
        default_release()
    }

    /// The pinned official export — the authoritative declaration source that
    /// the seed table must match row for row.
    fn export() -> Value {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sources/official-tree.json.gz");
        let mut buf = Vec::new();
        GzDecoder::new(fs::File::open(path).expect("pinned export"))
            .read_to_end(&mut buf)
            .expect("decompress export");
        serde_json::from_slice(&buf).expect("export JSON")
    }

    fn node<'a>(data: &'a Tree, id: &str) -> &'a Node {
        data.nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("node {id} missing"))
    }

    fn expect_stats(v: &Value) -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect()
    }

    fn stats_of(data: &Tree, id: &str) -> Vec<String> {
        let raw: Value = serde_json::from_str(&node(data, id).raw).unwrap();
        raw["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn override_table_matches_the_pinned_export_exactly() {
        let rows = class_effect_overrides(&release()).unwrap();
        let expected = export()["skillOverrides"]
            .as_object()
            .expect("export skillOverrides")
            .clone();
        assert_eq!(rows.len(), expected.len());
        assert_eq!(rows.len(), 324);
        for (id, effect) in &expected {
            assert_eq!(rows.get(id.as_str()), Some(effect), "effect {id}");
        }
    }

    #[test]
    fn witch_resolves_declared_overrides_before_renderers_and_calc() {
        let r = release();
        let base = tree(&r).unwrap();
        let witch = tree_for(&r, "Witch", Some("Infernalist")).unwrap();
        let src = export();
        // #4739 — the owner-reported node: a Witch build must never show the
        // generic base effect again.
        let n = node(&witch, "4739");
        assert_eq!(n.name, "Spell and Minion Damage");
        assert_eq!(
            stats_of(&witch, "4739"),
            expect_stats(&src["skillOverrides"]["17306"]["stats"])
        );
        assert_eq!(
            stats_of(&witch, "4739"),
            vec![
                "10% increased [Spell] Damage",
                "[Minion|Minions] deal 10% increased Damage"
            ]
        );
        // Physical identity survives: RouteGraph validates these exact fields.
        let resolved_raw: Value = serde_json::from_str(&n.raw).unwrap();
        let base_raw: Value = serde_json::from_str(&node(&base, "4739").raw).unwrap();
        assert_eq!(resolved_raw["id"], base_raw["id"]);
        assert_eq!(resolved_raw["skill"], base_raw["skill"]);
        assert_eq!(n.x, node(&base, "4739").x);
        assert_eq!(n.y, node(&base, "4739").y);
        assert_eq!(n.ascendancy, node(&base, "4739").ascendancy);
        // #51184 "Raw Power" -> "Raw Destruction" (Witch/Sorceress notable).
        assert_eq!(node(&witch, "51184").name, "Raw Destruction");
        assert_eq!(
            stats_of(&witch, "51184"),
            expect_stats(&src["skillOverrides"]["5788"]["stats"])
        );
        // The base tree still carries the generic effect (resolution is a
        // view-layer concern, never an in-place dataset edit).
        assert_eq!(node(&base, "4739").name, "Spell Damage");
    }

    #[test]
    fn sorceress_declares_nothing_and_keeps_base_effects() {
        let r = release();
        let base = tree(&r).unwrap();
        let sorceress = tree_for(&r, "Sorceress", Some("Stormweaver")).unwrap();
        assert_eq!(node(&sorceress, "4739").name, "Spell Damage");
        assert_eq!(stats_of(&sorceress, "4739"), stats_of(&base, "4739"));
        // The export declares an empty LIST for Sorceress (not a map); the
        // resolved view must be byte-identical to the raw tree.
        let src = export();
        let sorceress_raw = src["classes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Sorceress")
            .unwrap();
        assert_eq!(sorceress_raw["overridePairs"], json!([]));
        assert_eq!(sorceress.nodes.len(), base.nodes.len());
        for (a, b) in sorceress.nodes.iter().zip(&base.nodes) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.name, b.name);
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.raw, b.raw);
        }
        assert_eq!(sorceress.edges, base.edges);
    }

    #[test]
    fn lich_and_abyssal_lich_are_never_conflated() {
        let r = release();
        let base = tree(&r).unwrap();
        let lich = tree_for(&r, "Witch", Some("Lich")).unwrap();
        let abyssal = tree_for(&r, "Witch", Some("Abyssal Lich")).unwrap();
        // Lich: Witch3 declares no panel pairs — the panel keeps base effects.
        assert_eq!(node(&lich, "23352").name, "Rupture the Soul");
        let panel: Vec<&Node> = base
            .nodes
            .iter()
            .filter(|n| n.ascendancy.as_deref() == Some("Witch3"))
            .collect();
        assert!(!panel.is_empty());
        for p in &panel {
            assert_eq!(node(&lich, &p.id).name, p.name, "Lich panel {}", p.id);
            assert_eq!(node(&lich, &p.id).raw, p.raw, "Lich panel raw {}", p.id);
        }
        // Abyssal Lich: exactly the 13 declared Witch3b pairs apply, on
        // Witch3 geometry; the main tree stays identical to the Lich view.
        let src = export();
        let witch3b = src["classes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["name"] == "Witch")
            .flat_map(|c| c["ascendancies"].as_array().unwrap().iter())
            .find(|a| a["id"] == "Witch3b")
            .unwrap();
        let pairs = witch3b["overridePairs"].as_object().unwrap();
        assert_eq!(pairs.len(), 13);
        let mut changed = 0;
        for (node_id, effect_id) in pairs {
            let effect = &src["skillOverrides"][effect_id.to_string()];
            let n = node(&abyssal, node_id);
            assert_eq!(n.name, effect["name"], "Witch3b pair {node_id}");
            assert_eq!(
                stats_of(&abyssal, node_id),
                expect_stats(&effect["stats"]),
                "Witch3b stats {node_id}"
            );
            changed += 1;
        }
        assert_eq!(changed, 13);
        assert_eq!(node(&abyssal, "23352").name, "Rupture the Flesh");
        // No other node differs between the two ascendancy views.
        let mut diffs = 0;
        for (a, b) in abyssal.nodes.iter().zip(&lich.nodes) {
            if a.raw != b.raw || a.name != b.name || a.kind != b.kind {
                diffs += 1;
            }
        }
        assert_eq!(diffs, 13, "exactly the declared Witch3b pairs may differ");
    }

    #[test]
    fn effective_classification_follows_declared_overrides() {
        let r = release();
        let base = tree(&r).unwrap();
        assert_eq!(node(&base, "22691").kind, "other");
        assert_eq!(node(&base, "42857").kind, "other");
        let witch = tree_for(&r, "Witch", None).unwrap();
        assert_eq!(node(&witch, "22691").kind, "notable");
        let shadow = tree_for(&r, "Shadow", None).unwrap();
        assert_eq!(node(&shadow, "42857").kind, "notable");
        // The raw tree is untouched: classification is a resolved-view property.
        assert_eq!(node(&base, "22691").kind, "other");
        assert_eq!(node(&base, "42857").kind, "other");
    }

    #[test]
    fn physical_identity_survives_resolution_for_every_class() {
        let r = release();
        let base = tree(&r).unwrap();
        let physical = |n: &Node| -> Value {
            let raw: Value = serde_json::from_str(&n.raw).unwrap();
            json!({
                "id": n.id, "x": n.x, "y": n.y, "ascendancy": n.ascendancy,
                "raw_id": raw["id"], "raw_skill": raw["skill"],
                "raw_ascendancy_id": raw["ascendancyId"],
                "raw_in": raw["in"], "raw_out": raw["out"], "raw_group": raw["group"],
            })
        };
        for class in base.class_ascendancies.keys() {
            for ascendancy in [None, Some("")] {
                let resolved = tree_for(&r, class, ascendancy).unwrap();
                assert_eq!(resolved.nodes.len(), base.nodes.len(), "{class}");
                assert_eq!(resolved.edges, base.edges, "{class} edges");
                assert_eq!(resolved.class_ascendancies, base.class_ascendancies);
                for (a, b) in resolved.nodes.iter().zip(&base.nodes) {
                    assert_eq!(physical(a), physical(b), "{class} physical identity");
                }
            }
        }
    }

    #[test]
    fn audited_exclusions_match_the_export_and_fail_closed_others() {
        let src = export();
        let nodes = src["nodes"].as_object().unwrap();
        let mut dead = Vec::new();
        for class in src["classes"].as_array().unwrap() {
            let Some(pairs) = class["overridePairs"].as_object() else {
                continue;
            };
            for (node_id, effect_id) in pairs {
                if !nodes.contains_key(node_id) {
                    dead.push((
                        class["name"].as_str().unwrap().to_owned(),
                        node_id.clone(),
                        effect_id.to_string(),
                    ));
                }
            }
        }
        dead.sort();
        let mut audited: Vec<(String, String, String)> = AUDITED_OVERRIDE_EXCLUSIONS
            .iter()
            .map(|(c, n, e)| (c.to_string(), n.to_string(), e.to_string()))
            .collect();
        audited.sort();
        assert_eq!(
            dead, audited,
            "the export's dead pairs are exactly the audited ones"
        );
        // Druid resolves its remaining 18 declared pairs without error.
        let r = release();
        let druid = tree_for(&r, "Druid", None).unwrap();
        let base = tree(&r).unwrap();
        let changed = druid
            .nodes
            .iter()
            .zip(&base.nodes)
            .filter(|(a, b)| a.raw != b.raw)
            .count();
        assert_eq!(changed, 18);
    }

    #[test]
    fn malformed_or_missing_declarations_fail_closed() {
        assert!(override_pairs(&json!({})).is_ok());
        assert!(override_pairs(&json!({"overridePairs": null})).is_ok());
        assert!(override_pairs(&json!({"overridePairs": []})).is_ok());
        assert!(override_pairs(&json!({"overridePairs": [1, 2]})).is_err());
        assert!(override_pairs(&json!({"overridePairs": "x"})).is_err());
        let parsed = override_pairs(&json!({"overridePairs": {"4739": 17306, "1": "2"}})).unwrap();
        assert_eq!(parsed.get("4739").map(String::as_str), Some("17306"));
        assert_eq!(parsed.get("1").map(String::as_str), Some("2"));
        // A declared pair without a physical node, or without a pinned effect,
        // is an error — never a silent fall back to generic effects.
        let mut data = Tree::default();
        data.nodes.push(Node {
            id: "4739".into(),
            name: "Spell Damage".into(),
            x: 0.,
            y: 0.,
            kind: "other".into(),
            raw: json!({"id": "spells18", "skill": 4739, "stats": []}).to_string(),
            ascendancy: None,
        });
        let overrides: BTreeMap<String, Value> =
            [("17306".to_string(), json!({"name": "x", "stats": []}))]
                .into_iter()
                .collect();
        let pairs: BTreeMap<String, String> = [("99999".to_string(), "17306".to_string())]
            .into_iter()
            .collect();
        let err = resolve_effect_nodes(&mut data, &pairs, &overrides, &[], "Witch", &|n| {
            n.ascendancy.is_none()
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("no matching physical node"), "{err}");
        let pairs: BTreeMap<String, String> = [("4739".to_string(), "404".to_string())]
            .into_iter()
            .collect();
        let err = resolve_effect_nodes(&mut data, &pairs, &overrides, &[], "Witch", &|n| {
            n.ascendancy.is_none()
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("missing effect"), "{err}");
        // The audited exclusion is the only tolerated dead declaration.
        let excluded: Vec<(&str, &str, &str)> = vec![("Witch", "99999", "17306")];
        let pairs: BTreeMap<String, String> = [("99999".to_string(), "17306".to_string())]
            .into_iter()
            .collect();
        resolve_effect_nodes(&mut data, &pairs, &overrides, &excluded, "Witch", &|n| {
            n.ascendancy.is_none()
        })
        .unwrap();
    }

    #[test]
    fn unknown_class_or_ascendancy_fails_closed() {
        let r = release();
        assert!(tree_for(&r, "", None).is_err());
        assert!(tree_for(&r, "NotAnClass", None).is_err());
        assert!(tree_for(&r, "Witch", Some("NotAnAscendancy")).is_err());
        assert!(tree_for(&r, "Sorceress", Some("Lich")).is_err());
        // Exact ascendancy IDs resolve like canonical display names.
        assert!(tree_for(&r, "Witch", Some("Witch3b")).is_ok());
        assert!(tree_for(&r, "Witch", Some("witch3b")).is_err());
    }
}

#[cfg(test)]
#[test]
fn linked_sqlite_version_meets_portable_security_floor() {
    // All app binaries share the workspace bundled SQLite, independent of
    // the distribution's or Flatpak runtime's dynamic SQLite version.
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    let actual: String = conn
        .query_row("SELECT sqlite_version()", [], |row| row.get(0))
        .unwrap();
    assert_eq!(actual, rusqlite::version());
    assert!(
        rusqlite::version_number() >= 3_054_001,
        "SQLite {actual} below verified 3.54.1 floor"
    );
}

pub mod source_activation;
pub mod source_actor_rules;
pub mod source_actors;
pub mod source_art;
pub mod source_commands;
mod source_companion_cap;
pub mod source_companion_inventory;
pub mod source_companions;
pub mod source_equipped_companions;
pub mod source_granted_commands;
mod source_hand_policy;
pub mod source_minion_ice_armour;
pub mod source_minion_rage;
pub mod source_minion_weapon;
pub mod source_skills;

pub mod source_items;

pub mod source_snapshot;

pub mod source_tree;
