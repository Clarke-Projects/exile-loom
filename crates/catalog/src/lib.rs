pub mod coverage;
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
    let pinned = Path::new(ROOT).join("data").join(DATASET);
    if pinned.is_dir() {
        return pinned;
    }
    // Staged installs (prefix layouts, Flatpak /app) ship the dataset
    // beside or above the executable. Walk up from the exe so an
    // installed binary is not bound to the build machine's compile-time
    // root; the pinned path stays the honest fallback for error reports.
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(d) = dir else { break };
            let candidate = d.join("data").join(DATASET);
            if candidate.is_dir() {
                return candidate;
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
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
                "schema":1,"id":DATASET,"catalog_sha256":CATALOG_SHA,"tree_content_sha256":TREE_SHA,"files":files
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
       CREATE TABLE class_index(name TEXT PRIMARY KEY,raw TEXT NOT NULL);")?;
    let t = c.transaction()?;
    {
        let items = tree["nodes"].as_object().ok_or("no official nodes")?;
        let mut nodes = t.prepare("INSERT INTO nodes VALUES(?,?,?,?,?,?,?)")?;
        let mut links = t.prepare("INSERT OR IGNORE INTO edges VALUES(?,?)")?;
        let mut groups = t.prepare("INSERT INTO groups VALUES(?,?)")?;
        let mut classes = t.prepare("INSERT INTO class_index VALUES(?,?)")?;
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

fn verify_snapshot(release: &Path, required: Option<&str>) -> Result<VerifiedRuleCatalog> {
    let mut metadata = Vec::new();
    fs::File::open(release.join("manifest.json"))?
        .take(65_537)
        .read_to_end(&mut metadata)?;
    if metadata.len() > 65_536 {
        return Err("Seed release manifest is too large.".into());
    }
    let m: Value = serde_json::from_slice(&metadata)?;
    let id = m["id"].as_str().unwrap_or_default();
    let legacy_migration = required == Some(LEGACY_PATCH_100C_SNAPSHOT);
    let known = if legacy_migration {
        id == LEGACY_PATCH_100C_SNAPSHOT && m["catalog_sha256"] == LEGACY_CATALOG_SHA
    } else {
        [DATASET, PATCH_100C_SNAPSHOT, PATCH_100C_V3_SNAPSHOT].contains(&id)
            && m["catalog_sha256"] == CATALOG_SHA
    };
    if m["schema"] != 1
        || !known
        || required.is_some_and(|required| required != id)
        || m["tree_content_sha256"] != TREE_SHA
    {
        return Err("Seed release manifest mismatch".into());
    }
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
    for (module, expected) in Module::ALL
        .into_iter()
        .zip([3474, 517, 3074, 2820, 12803, 644, 708, 318, 356])
    {
        let actual = count(module.file(), "entries")?;
        if actual != expected {
            return Err(format!("{} expected {expected}, found {actual}", module.file()).into());
        }
        sum += actual;
    }
    if sum != 24714
        || count("item-pools.sqlite", "base_pool")? != 2114
        || count("item-pools.sqlite", "pool_mods")? != 102627
        || count("tree-graph.sqlite", "nodes")? != 5593
        || count("tree-graph.sqlite", "groups")? != 2046
        || count("tree-graph.sqlite", "class_index")? != 12
    {
        return Err("release does not match the baseline count contract".into());
    }
    let mut anchor: BTreeMap<String, String> = serde_json::from_str(if legacy_migration {
        LEGACY_PATCH_100C_ROWS
    } else {
        include_str!("../../../sources/seed-row-fingerprints.json")
    })?;
    if id == PATCH_100C_SNAPSHOT || id == PATCH_100C_V3_SNAPSHOT {
        for (file, hash) in PATCH_100C_FINGERPRINTS {
            anchor.insert(file.into(), hash.into());
        }
    }
    if id == PATCH_100C_V3_SNAPSHOT {
        anchor.insert(
            "uniques.sqlite".into(),
            "1e0d1a10f425028d217d4928da5413d8835656c2b830b2f0b9aff8dccb7c12a9".into(),
        );
        anchor.insert(
            "skill-gems.sqlite".into(),
            "05b8bec65de4cc71a1d778c45fe80e78ea2eadaee0ce027fb6bda0c129b4a1c4".into(),
        );
    }
    let actual = semantic::fingerprints(release)?;
    for (name, value) in &actual {
        if anchor.get(name) != Some(value) {
            return Err(format!("Pinned game content changed in {name}, even though the release manifest verifies. Do not edit the dataset in place.").into());
        }
    }
    if anchor.len() != actual.len() {
        return Err("Pinned semantic audit does not cover this release.".into());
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
        snapshot: id.to_owned(),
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
