//! Schema-1 candidate release comparison. Read-only and never a promotion API.
//!
//! Run compare on a background worker; verifying a real release takes several
//! seconds. File/size/schema problems produce per-module blockers without hiding
//! other inspected modules. A corrupt baseline fails the call instead.
//!
//! Stable row keys: catalog ID, base-pool base ID, (pool, mod, generation),
//! numeric node ID as stored, (source, target), group ID, and class name.
//! JSON objects are canonicalized in key order; arrays retain their order.
//! Aliases are exact raw tree export slugs. Display names do not substitute for
//! an absent slug or collapse ambiguous mappings.
//!
//! The manifest describes its own source hashes and bytes; it is not evidence
//! of where those bytes came from. Sidecar fingerprints are intentionally not
//! used. Reviewable only means no structural blocker was observed.
use super::{Module, Result, ro_uri, verify};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::{fs, io};

const MAX_MANIFEST: u64 = 65_536;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_STAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ROW: usize = 2 * 1024 * 1024;
const MAX_EXAMPLES: usize = 8;
const MAX_ROWS: usize = 240_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Blocking,
    Review,
}
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
}
#[derive(Clone, Debug, Default)]
pub struct TableDiff {
    pub module: String,
    pub table: String,
    pub baseline_count: usize,
    pub candidate_count: usize,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    /// Separate sorted samples of stable identifiers; never unbounded cell text.
    pub added_examples: Vec<String>,
    pub removed_examples: Vec<String>,
    pub changed_examples: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct AliasAudit {
    pub compared: bool,
    pub baseline_missing_node_aliases: usize,
    pub candidate_missing_node_aliases: usize,
    pub baseline_ambiguous_aliases: usize,
    pub candidate_ambiguous_aliases: usize,
    /// Previously unique slugs absent or no longer uniquely mapped in the candidate.
    pub unresolved_aliases: usize,
    /// Previously unique slugs that now uniquely point at a different stable node ID.
    pub remapped_aliases: usize,
    pub unresolved_examples: Vec<String>,
    pub remapped_examples: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct CandidateReport {
    pub candidate_id: Option<String>,
    pub tables: Vec<TableDiff>,
    pub aliases: AliasAudit,
    pub diagnostics: Vec<Diagnostic>,
    /// All structural checks passed; this means suitable for human review, never approved.
    pub reviewable: bool,
}
impl CandidateReport {
    fn note(&mut self, severity: Severity, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            severity,
            message: message.into(),
        });
    }
    fn finish(mut self) -> Self {
        self.reviewable = !self
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Blocking);
        self
    }
}

struct Table {
    name: &'static str,
    cols: &'static [&'static str],
    keys: usize,
    json: &'static [usize],
}
const ENTRIES: &[Table] = &[Table {
    name: "entries",
    cols: &[
        "id",
        "name",
        "kind",
        "category",
        "detail_json",
        "links_json",
    ],
    keys: 1,
    json: &[4, 5],
}];
const POOLS: &[Table] = &[
    Table {
        name: "base_pool",
        cols: &["base_id", "pool_id"],
        keys: 1,
        json: &[],
    },
    Table {
        name: "pool_mods",
        cols: &[
            "pool_id",
            "mod_id",
            "generation",
            "family",
            "required_level",
        ],
        keys: 3,
        json: &[],
    },
];
const TREE: &[Table] = &[
    Table {
        name: "nodes",
        cols: &["id", "name", "x", "y", "kind", "ascendancy", "raw"],
        keys: 1,
        json: &[6],
    },
    Table {
        name: "edges",
        cols: &["a", "b"],
        keys: 2,
        json: &[],
    },
    Table {
        name: "groups",
        cols: &["id", "raw"],
        keys: 1,
        json: &[1],
    },
    Table {
        name: "class_index",
        cols: &["name", "raw"],
        keys: 1,
        json: &[1],
    },
    Table {
        name: "skill_overrides",
        cols: &["id", "raw"],
        keys: 1,
        json: &[1],
    },
];
fn files() -> impl Iterator<Item = (&'static str, &'static [Table])> {
    Module::ALL
        .into_iter()
        .map(|m| (m.file(), ENTRIES))
        .chain([("item-pools.sqlite", POOLS), ("tree-graph.sqlite", TREE)])
}
fn regular(p: &Path) -> Result<u64> {
    let m = fs::symlink_metadata(p)?;
    if !m.file_type().is_file() {
        return Err("Not a regular staged file (symlinks are not followed).".into());
    }
    Ok(m.len())
}
fn read_bounded(p: &Path, max: u64) -> Result<Vec<u8>> {
    if regular(p)? > max {
        return Err("File exceeds the inspection size limit.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(p)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err("File exceeds the inspection size limit.".into());
    }
    Ok(bytes)
}
fn hash_file(p: &Path) -> Result<String> {
    if regular(p)? > MAX_FILE {
        return Err("Database exceeds the inspection size limit.".into());
    }
    let mut reader = fs::File::open(p)?.take(MAX_FILE + 1);
    let mut out = Sha256::new();
    let mut chunk = [0; 32 * 1024];
    let mut bytes = 0;
    loop {
        let n = reader.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        out.update(&chunk[..n]);
    }
    if bytes > MAX_FILE {
        return Err("Database exceeds the inspection size limit.".into());
    }
    Ok(format!("{:x}", out.finalize()))
}
fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn connect(p: &Path) -> Result<Connection> {
    let uri = ro_uri(p)?;
    let c = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    Ok(c)
}
type Column = (i64, String, String, i64, Option<String>, i64, i64);
fn columns(c: &Connection, name: &str) -> Result<Vec<Column>> {
    // All callers only supply the compile-time table names above.
    let mut q = c.prepare(&format!("PRAGMA table_xinfo({name})"))?;
    Ok(q.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
        ))
    })?
    .take(32)
    .collect::<rusqlite::Result<_>>()?)
}
type Schema = BTreeMap<(String, String), (String, Option<String>)>;

fn read_schema(db: &Connection, tables: &[Table]) -> Result<Schema> {
    let names = tables.iter().map(|t| t.name).collect::<BTreeSet<_>>();
    let mut q =
        db.prepare("SELECT type,name,tbl_name,substr(sql,1,4097) FROM sqlite_schema LIMIT 65")?;
    let mut rows = q.query([])?;
    let mut ids = Schema::new();
    while let Some(row) = rows.next()? {
        if ids.len() >= 64 {
            return Err("Unexpected additional SQLite schema objects.".into());
        }
        let typ: String = row.get(0)?;
        let name: String = row.get(1)?;
        let on: String = row.get(2)?;
        let sql: Option<String> = row.get(3)?;
        if name.len() > 128
            || !names.contains(on.as_str())
            || sql.as_ref().is_some_and(|s| s.len() > 4096)
        {
            return Err("Unexpected SQLite object or table.".into());
        }
        match typ.as_str() {
            "table"
                if name == on
                    && sql
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_uppercase().starts_with("CREATE TABLE ")) => {}
            "index" => {}
            _ => return Err(
                "Candidate contains a view, trigger, virtual table, or unsupported schema object."
                    .into(),
            ),
        }
        let ddl = sql.map(|s| {
            s.split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase()
        });
        if ids.insert((typ, name), (on, ddl)).is_some() {
            return Err("Duplicate SQLite schema object.".into());
        }
    }
    Ok(ids)
}

// Source snapshots strengthen the historically unkeyed pool membership table.
// Only the exact old and new DDL are accepted, and only for an independently
// verified source snapshot. All other modules retain identical-schema checks.
const BASELINE_POOL_DDL: &str = "CREATE TABLE base_pool(base_id TEXT PRIMARY KEY NOT NULL,pool_id TEXT NOT NULL); CREATE TABLE pool_mods( pool_id TEXT, mod_id TEXT, generation TEXT, family TEXT, required_level INT ); CREATE INDEX pool_items ON pool_mods(pool_id,generation,required_level,mod_id);";

fn validate_schema(
    base: &Connection,
    cand: &Connection,
    tables: &[Table],
    verified_source_pool: bool,
) -> Result<()> {
    let before = read_schema(base, tables)?;
    let after = read_schema(cand, tables)?;
    let migrated = if verified_source_pool && before != after {
        let old = Connection::open_in_memory()?;
        old.execute_batch(BASELINE_POOL_DDL)?;
        let new = Connection::open_in_memory()?;
        new.execute_batch(crate::source_snapshot::SOURCE_POOL_DDL)?;
        before == read_schema(&old, tables)? && after == read_schema(&new, tables)?
    } else {
        false
    };
    // Refuse unreviewed candidate DDL, including expression indexes or hidden
    // constraints, before preparing any row queries or checking data pages.
    if before != after && !migrated {
        return Err("Candidate table or index definitions differ from the fixed schema.".into());
    }
    for t in tables {
        let orig = columns(base, t.name)?;
        let new = columns(cand, t.name)?;
        if (!migrated && orig != new)
            || new.len() != t.cols.len()
            || new
                .iter()
                .zip(t.cols)
                .any(|(c, name)| c.1 != *name || c.6 != 0)
        {
            return Err(format!("Columns differ from fixed schema for table {}.", t.name).into());
        }
    }
    let integrity: String = cand.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err("SQLite integrity check failed.".into());
    }
    Ok(())
}

type Key = Vec<String>;
type Rows = BTreeMap<Key, [u8; 32]>;
#[derive(Default)]
struct Aliases {
    by_slug: BTreeMap<String, BTreeSet<String>>,
    missing: usize,
}
fn put(h: &mut Sha256, b: &[u8]) {
    h.update((b.len() as u64).to_be_bytes());
    h.update(b);
}
fn canonical(h: &mut Sha256, v: &Value) {
    match v {
        Value::Null => h.update([0]),
        Value::Bool(v) => h.update([1, u8::from(*v)]),
        Value::Number(v) => {
            h.update([2]);
            put(h, v.to_string().as_bytes());
        }
        Value::String(v) => {
            h.update([3]);
            put(h, v.as_bytes());
        }
        Value::Array(a) => {
            h.update([4]);
            h.update((a.len() as u64).to_be_bytes());
            for v in a {
                canonical(h, v);
            }
        }
        Value::Object(o) => {
            h.update([5]);
            h.update((o.len() as u64).to_be_bytes());
            let mut keys = o.keys().collect::<Vec<_>>();
            keys.sort_unstable();
            for k in keys {
                put(h, k.as_bytes());
                canonical(h, &o[k]);
            }
        }
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 1024
        && id.chars().all(|c| {
            !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}
fn record_alias(aliases: &mut Aliases, id: &str, v: &Value) {
    let raw = v["id"].as_str().filter(|s| valid_id(s));
    if let Some(slug) = raw {
        aliases
            .by_slug
            .entry(slug.to_owned())
            .or_default()
            .insert(id.to_owned());
    } else {
        aliases.missing += 1;
    }
}
fn read_rows(c: &Connection, table: &Table, aliases: &mut Aliases) -> Result<Rows> {
    // No ordering, joins, schema-provided code or external references. The
    // memory map sorts only bounded stable keys, not arbitrary detail fields.
    let sql = format!(
        "SELECT {} FROM {} LIMIT {}",
        table.cols.join(","),
        table.name,
        MAX_ROWS + 1
    );
    let mut q = c.prepare(&sql)?;
    let mut all = q.query([])?;
    let mut rows = Rows::new();
    let mut bytes = 0usize;
    while let Some(row) = all.next()? {
        if rows.len() >= MAX_ROWS {
            return Err("Too many rows in candidate table.".into());
        }
        let mut key = Key::new();
        for i in 0..table.keys {
            let id: String = row.get(i)?;
            if !valid_id(&id) {
                return Err("Invalid stable identifier in candidate rows.".into());
            }
            key.push(id);
        }
        let mut h = Sha256::new();
        let mut size = 0;
        for i in table.keys..table.cols.len() {
            let v = row.get_ref(i)?;
            if table.json.contains(&i) {
                let ValueRef::Text(s) = v else {
                    return Err("Expected JSON text in known canonical field.".into());
                };
                size += s.len();
                if size > MAX_ROW {
                    return Err("Candidate row exceeds field size limits.".into());
                }
                let parsed: Value = serde_json::from_slice(s)?;
                let valid = if table.name == "entries" && i == 5 {
                    parsed.is_array()
                } else {
                    parsed.is_object()
                };
                if !valid {
                    return Err("JSON field differs from its fixed object or array schema.".into());
                }
                if table.name == "nodes" {
                    record_alias(aliases, &key[0], &parsed);
                }
                h.update([0xf0]);
                canonical(&mut h, &parsed);
            } else {
                let is_text = matches!(v, ValueRef::Text(_));
                let valid = match (table.name, i) {
                    ("nodes", 2 | 3) => {
                        matches!(v, ValueRef::Null | ValueRef::Integer(_))
                            || matches!(v,ValueRef::Real(x) if x.is_finite())
                    }
                    ("nodes", 5) => is_text || matches!(v, ValueRef::Null),
                    ("pool_mods", 4) => matches!(v,ValueRef::Integer(n) if (0..=1000).contains(&n)),
                    _ => is_text,
                };
                if !valid {
                    return Err("SQLite value type differs from schema-1 row contract.".into());
                }
                match v {
                    ValueRef::Null => h.update([0]),
                    ValueRef::Integer(v) => {
                        h.update([1]);
                        h.update(v.to_be_bytes());
                    }
                    ValueRef::Real(v) => {
                        h.update([2]);
                        h.update(v.to_bits().to_be_bytes());
                    }
                    ValueRef::Text(s) => {
                        size += s.len();
                        if size > MAX_ROW {
                            return Err("Candidate row exceeds field size limits.".into());
                        }
                        std::str::from_utf8(s)?;
                        h.update([3]);
                        put(&mut h, s);
                    }
                    _ => return Err("Unsupported SQLite value in known table.".into()),
                }
            }
        }
        bytes = bytes
            .saturating_add(size)
            .saturating_add(key.iter().map(String::len).sum());
        if bytes > MAX_FILE as usize || rows.insert(key, h.finalize().into()).is_some() {
            return Err("Duplicate stable row ID or oversized table contents.".into());
        }
    }
    Ok(rows)
}

fn sample(events: &mut Vec<String>, key: &[String]) {
    if events.len() < MAX_EXAMPLES {
        events.push(key.join(" · ").chars().take(180).collect());
    }
}
fn diff(module: &str, table: &str, base: &Rows, cand: &Rows) -> TableDiff {
    let mut d = TableDiff {
        module: module.to_owned(),
        table: table.to_owned(),
        baseline_count: base.len(),
        candidate_count: cand.len(),
        ..TableDiff::default()
    };
    for (k, v) in base {
        match cand.get(k) {
            None => {
                d.removed += 1;
                sample(&mut d.removed_examples, k);
            }
            Some(next) if next != v => {
                d.changed += 1;
                sample(&mut d.changed_examples, k);
            }
            _ => {}
        }
    }
    for k in cand.keys() {
        if !base.contains_key(k) {
            d.added += 1;
            sample(&mut d.added_examples, k);
        }
    }
    d
}
fn alias_diff(base: &Aliases, cand: &Aliases) -> AliasAudit {
    let mut out = AliasAudit {
        compared: true,
        baseline_missing_node_aliases: base.missing,
        candidate_missing_node_aliases: cand.missing,
        baseline_ambiguous_aliases: base.by_slug.values().filter(|s| s.len() > 1).count(),
        candidate_ambiguous_aliases: cand.by_slug.values().filter(|s| s.len() > 1).count(),
        ..AliasAudit::default()
    };
    for (slug, old) in &base.by_slug {
        if old.len() != 1 {
            continue;
        }
        let Some(next) = cand.by_slug.get(slug).filter(|s| s.len() == 1) else {
            out.unresolved_aliases += 1;
            sample(&mut out.unresolved_examples, std::slice::from_ref(slug));
            continue;
        };
        if next != old {
            out.remapped_aliases += 1;
            sample(&mut out.remapped_examples, std::slice::from_ref(slug));
        }
    }
    out
}

/// Verify the baseline with its compiled semantic anchors; compare a separate,
/// self-described stage. No candidate can become active by calling this.
pub fn compare(baseline: &Path, candidate: &Path) -> Result<CandidateReport> {
    verify(baseline)?;
    let mut report = CandidateReport::default();
    report.note(Severity::Review,"Candidate hashes are self-declared consistency checks, not official source authenticity. This comparison cannot approve, import, or activate data.");
    let read_manifest = || -> Result<Value> {
        if !fs::symlink_metadata(candidate)?.is_dir() {
            return Err("Select a regular staged catalog directory (not a symlink).".into());
        }
        Ok(serde_json::from_slice(&read_bounded(
            &candidate.join("manifest.json"),
            MAX_MANIFEST,
        )?)?)
    };
    let manifest = match read_manifest() {
        Ok(v) => v,
        Err(e) => {
            report.note(
                Severity::Blocking,
                format!("Candidate manifest unavailable: {e}"),
            );
            return Ok(report.finish());
        }
    };
    let id = manifest["id"]
        .as_str()
        .filter(|s| s.len() <= 128 && valid_id(s));
    report.candidate_id = id.map(str::to_owned);
    let expected = files().map(|(f, _)| f).collect::<BTreeSet<_>>();
    let declared = manifest["files"].as_object();
    let source_versioned =
        manifest["schema"] == 3 && manifest["source_kind"] == crate::source_activation::KIND;
    if id.is_none()
        || declared
            .is_none_or(|m| m.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected)
        || (!source_versioned
            && (manifest["schema"] != 1
                || ["catalog_sha256", "tree_content_sha256"]
                    .iter()
                    .any(|k| !manifest[*k].as_str().is_some_and(is_hash))))
    {
        report.note(
            Severity::Blocking,
            "Candidate must name the fixed module set with a supported exact source manifest.",
        );
        return Ok(report.finish());
    }
    if source_versioned
        && crate::verify_rule_catalog(candidate)
            .ok()
            .is_none_or(|p| Some(p.snapshot()) != id)
    {
        report.note(Severity::Blocking,"Versioned source comparison requires an independently verified installed source identity.");
        return Ok(report.finish());
    }
    let module_entries = declared.unwrap();
    let mut stage_bytes = 0u64;
    for (file, tables) in files() {
        let path = candidate.join(file);
        let baseline_path = baseline.join(file);
        let checked = (|| -> Result<(Vec<TableDiff>, Option<AliasAudit>)> {
            for suffix in ["-wal", "-shm", "-journal"] {
                // An immutable audit ignores mutable sidecars, so demand an
                // exported/sealed stage instead of pretending WAL data is absent.
                match fs::symlink_metadata(candidate.join(format!("{file}{suffix}"))) {
                    Ok(_) => {
                        return Err("SQLite sidecar found; stage a sealed database copy.".into());
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            let size = regular(&path)?;
            stage_bytes = stage_bytes.saturating_add(size);
            if stage_bytes > MAX_STAGE_BYTES {
                return Err("Candidate exceeds the total database size limit.".into());
            }
            let claimed = module_entries[file]
                .as_str()
                .filter(|s| is_hash(s))
                .ok_or("Malformed candidate file hash.")?;
            if hash_file(&path)? != claimed {
                return Err("Candidate file hash differs from its manifest.".into());
            }
            let bc = connect(&baseline_path)?;
            let cc = connect(&path)?;
            validate_schema(
                &bc,
                &cc,
                tables,
                source_versioned && file == "item-pools.sqlite",
            )?;
            let mut aliases0 = Aliases::default();
            let mut aliases1 = Aliases::default();
            let mut diffs = Vec::new();
            for table in tables {
                let base = read_rows(&bc, table, &mut aliases0)?;
                let cand = read_rows(&cc, table, &mut aliases1)?;
                diffs.push(diff(file, table.name, &base, &cand));
            }
            if hash_file(&path)? != claimed {
                return Err("Candidate file changed during inspection.".into());
            }
            Ok((
                diffs,
                (file == "tree-graph.sqlite").then(|| alias_diff(&aliases0, &aliases1)),
            ))
        })();
        match checked {
            Ok((diffs, aliases)) => {
                report.tables.extend(diffs);
                if let Some(a) = aliases {
                    report.aliases = a;
                }
            }
            Err(e) => report.note(Severity::Blocking, format!("{file}: {e}")),
        }
    }
    if report.aliases.unresolved_aliases + report.aliases.remapped_aliases > 0
        || report.aliases.candidate_ambiguous_aliases > report.aliases.baseline_ambiguous_aliases
        || report.aliases.candidate_missing_node_aliases
            > report.aliases.baseline_missing_node_aliases
    {
        report.note(Severity::Review,"Passive aliases changed, failed to resolve, or became ambiguous. Review exact stable node IDs before rebuilding any imported build.");
    }
    if report
        .tables
        .iter()
        .any(|t| t.added + t.removed + t.changed > 0)
    {
        report.note(Severity::Review,"Canonical rows differ. Validate the candidate's provenance and affected calculation fixtures independently.");
        if report.candidate_id.as_deref() == Some(super::DATASET) {
            report.note(Severity::Blocking,"Changed content declares the pinned baseline ID. Use a distinct staged revision ID; never replace the baseline.");
        }
        if manifest["catalog_sha256"] == super::CATALOG_SHA
            && manifest["tree_content_sha256"] == super::TREE_SHA
        {
            report.note(Severity::Review,"Changed rows with unchanged claimed upstream hashes require an independent explanation of the derivation or transformation.");
        }
    }
    Ok(report.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    #[test]
    fn exact_skill_resource_stage_changes_only_requested_rows_and_is_not_activatable() {
        use crate::skill_patch::{GemModule, Resource, ResourceEdit};
        let base = crate::default_release();
        let parent = Stage::from(&base);
        let id = "Metadata/Items/Gem/SkillGemShockburstRounds";
        let support = "Metadata/Items/Gem/SupportGemStreamlinedRounds";
        let read = |root: &Path, module: Module, id: &str| {
            let item = crate::exact(root, module, id).unwrap().unwrap();
            serde_json::from_str::<Value>(&item.detail).unwrap()
        };
        let before = read(&base, Module::Skills, id);
        let support_before = read(&base, Module::Supports, support);
        let rank_edit = ResourceEdit::RankCost {
            effect: "GalvanicRoundsPlayer".into(),
            rank: 20,
            kind: Resource::Mana,
            before: Some(18),
            after: Some(19),
        };
        let support_edit = ResourceEdit::SupportCostMultiplier {
            effect: "SupportStreamlinedRoundsPlayer".into(),
            before: Some(120),
            after: Some(121),
        };
        // Deliberately synthetic edits, never claimed as actual 1.0.1 values.
        let provenance =
            json!({"fixture":"synthetic resource patch proof","replay_sha256":"a".repeat(64)});
        let staged = stage_patch_rows(
            &base,
            &parent.0,
            &provenance,
            &[
                PatchRow::SkillResources {
                    module: GemModule::Active,
                    id: id.into(),
                    edits: vec![rank_edit.clone()],
                },
                PatchRow::SkillResources {
                    module: GemModule::Support,
                    id: support.into(),
                    edits: vec![support_edit],
                },
            ],
        )
        .unwrap();
        let after = read(&staged, Module::Skills, id);
        let mut expected = before.clone();
        let action = expected["effects"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["id"] == "GalvanicRoundsPlayer")
            .unwrap();
        assert_eq!(action["levels"]["20"]["costs"]["Mana"], 18);
        action["levels"]["20"]["costs"]["Mana"] = json!(19);
        assert_eq!(after, expected);
        let mut expected_support = support_before.clone();
        expected_support["effects"][0]["static"]["cost_multiplier"] = json!(121);
        assert_eq!(read(&staged, Module::Supports, support), expected_support);
        assert_eq!(read(&base, Module::Skills, id), before);
        assert_eq!(read(&base, Module::Supports, support), support_before);
        assert!(
            crate::verify(&staged).is_err(),
            "an unreviewed candidate cannot become the active catalog"
        );
        let diff = compare(&base, &staged).unwrap();
        assert!(diff.reviewable);
        assert_eq!(diff.tables.iter().map(|t| t.changed).sum::<usize>(), 2);
        // Bad expected before-value or duplicate exact edits must refuse the
        // entire staging operation, leaving no orphan directory.
        let previous = fs::read_dir(&parent.0).unwrap().count();
        let bad = PatchRow::SkillResources {
            module: GemModule::Active,
            id: id.into(),
            edits: vec![rank_edit.clone(), rank_edit],
        };
        assert!(stage_patch_rows(&base, &parent.0, &provenance, &[bad]).is_err());
        assert_eq!(fs::read_dir(&parent.0).unwrap().count(), previous);
        crate::verify_base(&base).unwrap();
    }
    struct Stage(PathBuf);
    impl Stage {
        fn from(src: &Path) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "magus-candidate-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            for f in files().map(|(f, _)| f).chain(["manifest.json"]) {
                fs::copy(src.join(f), dir.join(f)).unwrap();
            }
            Self(dir)
        }
        fn manifest(&self) -> Value {
            serde_json::from_slice(&fs::read(self.0.join("manifest.json")).unwrap()).unwrap()
        }
        fn manifest_write(&self, v: &Value) {
            fs::write(self.0.join("manifest.json"), serde_json::to_vec(v).unwrap()).unwrap();
        }
        fn edit(&self, file: &str, f: impl FnOnce(&Connection)) {
            let path = self.0.join(file);
            let c = Connection::open(&path).unwrap();
            f(&c);
            c.close().unwrap();
            let mut manifest = self.manifest();
            manifest["id"] = json!("synthetic-review-candidate");
            manifest["files"][file] = json!(hash_file(&path).unwrap());
            self.manifest_write(&manifest);
        }
    }
    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn exact_source_pool_schema_migration_only() {
        let old = Connection::open_in_memory().unwrap();
        old.execute_batch(BASELINE_POOL_DDL).unwrap();
        let new = Connection::open_in_memory().unwrap();
        new.execute_batch(crate::source_snapshot::SOURCE_POOL_DDL)
            .unwrap();
        assert!(validate_schema(&old, &new, POOLS, false).is_err());
        assert!(validate_schema(&old, &new, POOLS, true).is_ok());
        new.execute_batch("CREATE INDEX unexpected ON pool_mods(family);")
            .unwrap();
        assert!(validate_schema(&old, &new, POOLS, true).is_err());
    }

    #[test]
    fn canonical_json_ignores_only_object_key_order() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(r#"CREATE TABLE entries(id TEXT,name TEXT,kind TEXT,category TEXT,detail_json TEXT,links_json TEXT);
          INSERT INTO entries VALUES('a','Example','Base items','Wands','{"a":1,"b":[2,3]}','[]');"#).unwrap();
        let base = read_rows(&c, &ENTRIES[0], &mut Aliases::default()).unwrap();
        c.execute(
            "UPDATE entries SET detail_json=?1",
            [r#"{ "b":[2,3], "a":1 }"#],
        )
        .unwrap();
        let new = read_rows(&c, &ENTRIES[0], &mut Aliases::default()).unwrap();
        assert_eq!(diff("test", "entries", &base, &new).changed, 0);
        c.execute(
            "UPDATE entries SET detail_json=?1",
            [r#"{"b":[3,2],"a":1}"#],
        )
        .unwrap();
        let new = read_rows(&c, &ENTRIES[0], &mut Aliases::default()).unwrap();
        assert_eq!(diff("test", "entries", &base, &new).changed, 1);
    }

    #[test]
    fn verifies_baseline_and_reports_stable_candidate_delta_not_authenticity() {
        let base = super::super::default_release();
        let stage = Stage::from(&base);
        stage.edit("base-items.sqlite",|c|{
            assert_eq!(c.execute("UPDATE entries SET name='Synthetic Wand' WHERE name='Bone Wand'",[]).unwrap(),1);
            c.execute("DELETE FROM entries WHERE id=(SELECT id FROM entries WHERE name != 'Synthetic Wand' ORDER BY id LIMIT 1)",[]).unwrap();
            c.execute("INSERT INTO entries VALUES('test-added','Added synthetic row','Base items','Wands','{}','[]')",[]).unwrap();
        });
        stage.edit("tree-graph.sqlite", |c| {
            assert_eq!(
                c.execute(
                    "UPDATE nodes SET raw=json_set(raw,'$.id','synthetic_alias') WHERE id='49363'",
                    []
                )
                .unwrap(),
                1
            );
        });
        fs::write(
            stage.0.join("semantic-fingerprints.json"),
            br#"{"claimed":"official"}"#,
        )
        .unwrap();
        let report = compare(&base, &stage.0).unwrap();
        for d in &report.diagnostics {
            eprintln!("{:?}: {}", d.severity, d.message);
        }
        assert!(report.reviewable);
        assert!(super::super::verify(&stage.0).is_err());
        assert_eq!(report.tables.len(), 16);
        let d = report
            .tables
            .iter()
            .find(|t| t.module == "base-items.sqlite")
            .unwrap();
        assert_eq!((d.added, d.removed, d.changed), (1, 1, 1));
        assert_eq!(d.added_examples, vec!["test-added"]);
        assert!(report.aliases.compared);
        assert_eq!(report.aliases.unresolved_aliases, 1);
        assert_eq!(
            report.aliases.unresolved_examples,
            vec!["passive_keystone_wildsurge_incantation"]
        );
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.message.contains("not official source authenticity"))
        );
    }

    #[test]
    fn missing_tampered_and_view_databases_are_blocked_without_hiding_valid_tables() {
        let base = super::super::default_release();
        let stage = Stage::from(&base);
        fs::remove_file(stage.0.join("uniques.sqlite")).unwrap();
        stage.edit("skill-gems.sqlite", |c| {
            c.execute_batch(
                "ALTER TABLE entries RENAME TO other; CREATE VIEW entries AS SELECT * FROM other;",
            )
            .unwrap();
        });
        let mut m = stage.manifest();
        m["files"]["prefixes.sqlite"] = json!("f".repeat(64));
        stage.manifest_write(&m);
        let report = compare(&base, &stage.0).unwrap();
        assert!(!report.reviewable);
        for module in ["uniques.sqlite", "prefixes.sqlite", "skill-gems.sqlite"] {
            assert!(
                report
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == Severity::Blocking && d.message.starts_with(module)),
                "{module}"
            );
            assert!(report.tables.iter().all(|d| d.module != module));
        }
        assert!(
            report
                .tables
                .iter()
                .any(|d| d.module == "support-gems.sqlite")
        );
        assert!(report.aliases.compared);
    }
}

// Creates a separate Codex candidate from exact reviewed row edits. Does not
// alter either the source pin or the active release pointer.
#[derive(Clone, Debug)]
pub enum PatchRow {
    BaseName {
        id: String,
        before: String,
        after: String,
    },
    UniqueTemplateLine {
        id: String,
        before: String,
        after: String,
    },
    CurrentUniqueTemplateLine {
        id: String,
        before: String,
        after: String,
    },
    SkillEvidence {
        id: String,
        effect: String,
        evidence: Value,
    },
    SkillResources {
        module: crate::skill_patch::GemModule,
        id: String,
        edits: Vec<crate::skill_patch::ResourceEdit>,
    },
    RuneAvailability {
        id: String,
        name: String,
        effect: RuneAvailability,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuneAvailability {
    NoLongerObtainable,
    DisabledForNew,
}

pub fn stage_patch_rows(
    baseline: &Path,
    parent: &Path,
    provenance: &Value,
    changes: &[PatchRow],
) -> Result<std::path::PathBuf> {
    write_patch_snapshot(baseline, parent, provenance, changes, None)
}

/// Install only the embedded, exact 1.0.0c transition. A candidate or edited
/// manifest does not authorize an active snapshot.
pub fn install_supported_100c(
    baseline: &Path,
    parent: &Path,
    provenance: &Value,
    changes: &[PatchRow],
) -> Result<(std::path::PathBuf, bool)> {
    install_snapshot(
        baseline,
        parent,
        provenance,
        changes,
        super::PATCH_100C_SNAPSHOT,
    )
}
pub fn install_supported_100c_v3(
    baseline: &Path,
    parent: &Path,
    provenance: &Value,
    changes: &[PatchRow],
) -> Result<(std::path::PathBuf, bool)> {
    install_snapshot(
        baseline,
        parent,
        provenance,
        changes,
        super::PATCH_100C_V3_SNAPSHOT,
    )
}
fn install_snapshot(
    baseline: &Path,
    parent: &Path,
    provenance: &Value,
    changes: &[PatchRow],
    snapshot: &str,
) -> Result<(std::path::PathBuf, bool)> {
    let path = parent.join(snapshot);
    let verify = |p: &Path| super::verify_snapshot(p, Some(snapshot));
    super::verify_base(baseline)?;
    if path.exists() {
        verify(&path)?;
        return Ok((path, false));
    }
    match write_patch_snapshot(baseline, parent, provenance, changes, Some(snapshot)) {
        Ok(path) => Ok((path, true)),
        Err(_) if path.exists() => {
            // Another instance may have finished the exact same transaction.
            verify(&path)?;
            Ok((path, false))
        }
        Err(e) => Err(e),
    }
}
fn write_patch_snapshot(
    baseline: &Path,
    parent: &Path,
    provenance: &Value,
    changes: &[PatchRow],
    snapshot: Option<&str>,
) -> Result<std::path::PathBuf> {
    let audit_digest = provenance["replay_sha256"]
        .as_str()
        .filter(|s| is_hash(s))
        .or_else(|| {
            // Migration uses the separately verified, compiled legacy
            // semantic anchor, not an unverified prior replay manifest.
            let supplied = provenance["verified_legacy_migration_sha256"].as_str()?;
            (snapshot == Some(super::PATCH_100C_SNAPSHOT)
                && supplied == super::legacy_supported_100c_anchor())
            .then_some(supplied)
        })
        .ok_or("Missing verified replay or migration digest.")?;
    if changes.is_empty() || changes.len() > 128 {
        return Err("Invalid candidate row count.".into());
    }
    super::verify_base(baseline)?;
    fs::create_dir_all(parent)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let id = format!(
        "poe2-reviewed-patch-preview-{}-{timestamp}",
        &audit_digest[..12]
    );
    let temp = parent.join(format!(".{id}-{}.staging", std::process::id()));
    let final_id = snapshot.unwrap_or(id.as_str());
    let out = parent.join(final_id);
    fs::create_dir(&temp)?;
    let result = (|| -> Result<()> {
        for (file, _) in files() {
            fs::copy(baseline.join(file), temp.join(file))?;
        }
        let base = Connection::open(temp.join(Module::Bases.file()))?;
        let unique = Connection::open(temp.join(Module::Uniques.file()))?;
        let augments = Connection::open(temp.join(Module::Augments.file()))?;
        let skills = Connection::open(temp.join(Module::Skills.file()))?;
        let supports = Connection::open(temp.join(Module::Supports.file()))?;
        let mut used = BTreeSet::new();
        for change in changes {
            let (module, key) = match change {
                PatchRow::BaseName { id, .. } => (Module::Bases, id),
                PatchRow::UniqueTemplateLine { id, .. }
                | PatchRow::CurrentUniqueTemplateLine { id, .. } => (Module::Uniques, id),
                PatchRow::SkillEvidence { id, .. } => (Module::Skills, id),
                PatchRow::SkillResources { module, id, .. } => (module.module(), id),
                PatchRow::RuneAvailability { id, .. } => (Module::Augments, id),
            };
            if !used.insert((module.file(), key)) {
                return Err("Duplicate reviewed candidate row.".into());
            }
            match change {
                PatchRow::RuneAvailability { id, name, effect } => {
                    let before: String = augments.query_row(
                        "SELECT detail_json FROM entries WHERE id=?1 AND name=?2",
                        [id, name],
                        |r| r.get(0),
                    )?;
                    let mut raw: Value = serde_json::from_str(&before)?;
                    if raw["state"] != "released" || !raw["patchAvailability"].is_null() {
                        return Err(
                            "Prior rune availability does not match the pinned record.".into()
                        );
                    }
                    let state = match effect {
                        RuneAvailability::NoLongerObtainable => "no_longer_obtainable",
                        RuneAvailability::DisabledForNew => "disabled_for_new",
                    };
                    raw["state"] = Value::String(state.into());
                    raw["patchAvailability"] = serde_json::json!({"newAcquisition":false,"existingItemRecordPreserved":true});
                    if augments.execute("UPDATE entries SET detail_json=?1 WHERE id=?2 AND name=?3 AND detail_json=?4",rusqlite::params![serde_json::to_string(&raw)?,id,name,before])? != 1 {
                        return Err("Rune availability did not match exactly one row.".into());
                    }
                }
                PatchRow::BaseName { id, before, after } => {
                    let allowed = |s: &str| {
                        !s.trim().is_empty() && s.len() <= 150 && !s.chars().any(|c| c.is_control())
                    };
                    if !allowed(after) || before == after {
                        return Err("Invalid reviewed currency rename.".into());
                    }
                    let row:String=base.query_row("SELECT detail_json FROM entries WHERE id=?1 AND name=?2 AND category='Stackable Currency'",[id,before],|r|r.get(0))?;
                    let mut detail: Value = serde_json::from_str(&row)?;
                    // GGG says the art changed too; old artwork must not be
                    // presented as the new asset. Keep the missing art visible.
                    let d = detail.as_object_mut().ok_or("Invalid base detail.")?;
                    d.remove("art");
                    d.remove("artSource");
                    d.insert(
                        "patchArtStatus".into(),
                        Value::String("Changed in source; replacement asset not verified".into()),
                    );
                    if base.execute(
                        "UPDATE entries SET name=?1,detail_json=?2 WHERE id=?3 AND name=?4",
                        rusqlite::params![after, serde_json::to_string(&detail)?, id, before],
                    )? != 1
                    {
                        return Err("Currency rename did not match exactly one row.".into());
                    }
                }
                PatchRow::SkillResources { module, id, edits } => {
                    let db = match module {
                        crate::skill_patch::GemModule::Active => &skills,
                        crate::skill_patch::GemModule::Support => &supports,
                    };
                    let raw: String =
                        db.query_row("SELECT detail_json FROM entries WHERE id=?1", [id], |r| {
                            r.get(0)
                        })?;
                    let detail: Value = serde_json::from_str(&raw)?;
                    let updated = crate::skill_patch::apply(&detail, *module, edits)?;
                    if db.execute(
                        "UPDATE entries SET detail_json=?1 WHERE id=?2 AND detail_json=?3",
                        rusqlite::params![serde_json::to_string(&updated)?, id, raw],
                    )? != 1
                    {
                        return Err("Skill resource update did not match exactly one row.".into());
                    }
                }
                PatchRow::SkillEvidence {
                    id,
                    effect,
                    evidence,
                } => {
                    let raw: String = skills.query_row(
                        "SELECT detail_json FROM entries WHERE id=?1",
                        [id],
                        |r| r.get(0),
                    )?;
                    let mut detail: Value = serde_json::from_str(&raw)?;
                    if detail.get("patchSkill").is_some()
                        || !evidence.is_object()
                        || detail["effects"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|e| e["id"] == effect.as_str())
                            .count()
                            != 1
                    {
                        return Err(
                            "Skill evidence does not match exactly one pinned effect.".into()
                        );
                    }
                    detail["patchSkill"] = evidence.clone();
                    if skills.execute(
                        "UPDATE entries SET detail_json=?1 WHERE id=?2 AND detail_json=?3",
                        rusqlite::params![serde_json::to_string(&detail)?, id, raw],
                    )? != 1
                    {
                        return Err("Skill update did not match exactly one row.".into());
                    }
                }
                PatchRow::CurrentUniqueTemplateLine { id, before, after } => {
                    let raw: String = unique.query_row(
                        "SELECT detail_json FROM entries WHERE id=?1",
                        [id],
                        |r| r.get(0),
                    )?;
                    let mut detail: Value = serde_json::from_str(&raw)?;
                    let lines = detail["currentTemplate"]["explicit"]
                        .as_array_mut()
                        .ok_or("Missing current unique template.")?;
                    let indexes = lines
                        .iter()
                        .enumerate()
                        .filter_map(|(i, v)| (v == before.as_str()).then_some(i))
                        .collect::<Vec<_>>();
                    let [index] = indexes.as_slice() else {
                        return Err("Current unique line is missing or ambiguous.".into());
                    };
                    if before == after
                        || after.is_empty()
                        || after.len() > 300
                        || after.chars().any(|c| c.is_control())
                    {
                        return Err("Invalid current unique update.".into());
                    }
                    // Historical variant rows remain source evidence.
                    lines[*index] = Value::String(after.clone());
                    if unique.execute(
                        "UPDATE entries SET detail_json=?1 WHERE id=?2 AND detail_json=?3",
                        rusqlite::params![serde_json::to_string(&detail)?, id, raw],
                    )? != 1
                    {
                        return Err("Current unique update did not match exactly one row.".into());
                    }
                }
                PatchRow::UniqueTemplateLine { id, before, after } => {
                    if before == after
                        || after.is_empty()
                        || after.len() > 300
                        || after.chars().any(|c| c.is_control())
                    {
                        return Err("Invalid reviewed unique modifier.".into());
                    }
                    let raw: String = unique.query_row(
                        "SELECT detail_json FROM entries WHERE id=?1",
                        [id],
                        |r| r.get(0),
                    )?;
                    let mut detail: Value = serde_json::from_str(&raw)?;
                    let templates = detail["templates"]
                        .as_array_mut()
                        .ok_or("No pinned unique template.")?;
                    if templates.len() != 1 {
                        return Err(
                            "Unique has multiple or no templates; verify each variant first."
                                .into(),
                        );
                    }
                    let replace = |v: &mut Value, key: &str| -> Result<()> {
                        let lines = v[key]
                            .as_array_mut()
                            .ok_or("Missing expected unique modifier list.")?;
                        let mut matches = lines
                            .iter_mut()
                            .filter(|l| l.as_str() == Some(before.as_str()));
                        let first = matches.next().ok_or("Prior unique modifier not found.")?;
                        if matches.next().is_some() {
                            return Err("Ambiguous prior unique modifier.".into());
                        }
                        *first = Value::String(after.clone());
                        Ok(())
                    };
                    replace(&mut templates[0], "lines")?;
                    if !detail["currentTemplate"].is_null() {
                        replace(&mut detail["currentTemplate"], "explicit")?;
                    }
                    if unique.execute(
                        "UPDATE entries SET detail_json=?1 WHERE id=?2 AND detail_json=?3",
                        rusqlite::params![serde_json::to_string(&detail)?, id, raw],
                    )? != 1
                    {
                        return Err("Unique modifier did not match exactly one row.".into());
                    }
                }
            }
        }
        drop((base, unique, augments, skills, supports));
        let mut manifest: Value = serde_json::from_slice(&read_bounded(
            &baseline.join("manifest.json"),
            MAX_MANIFEST,
        )?)?;
        manifest["id"] = Value::String(final_id.into());
        for (file, _) in files() {
            manifest["files"][file] = Value::String(hash_file(&temp.join(file))?);
        }
        fs::write(
            temp.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        fs::write(
            temp.join("PATCH-PROVENANCE.json"),
            serde_json::to_vec_pretty(provenance)?,
        )?;
        let check = compare(baseline, &temp)?;
        if !check.reviewable
            || check.tables.iter().map(|t| t.changed).sum::<usize>() != changes.len()
            || check.tables.iter().any(|t| t.added + t.removed > 0)
        {
            return Err(format!(
                "Candidate did not pass the structural and exact-row audit: {:?}",
                check.diagnostics
            )
            .into());
        }
        if let Some(snapshot) = snapshot {
            super::verify_snapshot(&temp, Some(snapshot))?;
            for item in fs::read_dir(&temp)? {
                fs::File::open(item?.path())?.sync_all()?;
            }
            fs::File::open(&temp)?.sync_all()?;
            // Check that the parent supports directory sync before committing.
            fs::File::open(parent)?.sync_all()?;
        }
        if out.exists() {
            return Err("Candidate already exists.".into());
        }
        fs::rename(&temp, &out)?;
        if snapshot.is_some()
            && let Err(e) = fs::File::open(parent).and_then(|d| d.sync_all())
        {
            eprintln!("Catalog installed, but directory sync failed: {e}");
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result?;
    Ok(out)
}
