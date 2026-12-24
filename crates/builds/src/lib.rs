//! Native build directory. Built-in content is protected. User workspaces currently
//! hold a blank model or a copy of the pinned source; they don't change legacy files.
pub mod actual_read;
pub mod reference_equipment;
pub mod strict_json;
use rusqlite::{Connection, OptionalExtension, params};
mod deletion;
pub use deletion::DeletedBuild;
pub mod captured_gems;
pub mod filter_proposals;
pub mod gem_picker;
pub mod managed_filter;
mod passive_edits;
mod planned_hound;
pub mod proposal_campaign;
pub mod proposal_jewel;
pub mod proposal_lifecycle;
pub mod proposal_route;
pub mod proposal_workspace;
pub mod proposals;
pub mod readings;
pub mod rolls;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CLASSES: &str = include_str!("../../../assets/preview/classes.json");
const BUNDLED: &str = include_str!("../../../assets/preview/planned-input.json");
pub static CLASSES_BY_NAME: LazyLock<BTreeMap<String, Vec<String>>> =
    LazyLock::new(|| serde_json::from_str(CLASSES).expect("pinned classes"));
const DATASET: &str = "1.0.0.4";
const TREE: &str = "73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18";
const BACKUP_KIND: &str = "demon-magus-native-build";
const MAX_BACKUP: usize = 2_000_000;

pub mod rule_provenance;
#[derive(Clone, Debug)]
pub struct Build {
    pub id: i64,
    pub name: String,
    pub class: String,
    pub ascendancy: String,
    pub snapshot: bool,
    pub archived: bool,
    payload: Option<Value>,
}
impl Build {
    pub fn no_active() -> Self {
        Self {
            id: -1,
            name: String::new(),
            class: String::new(),
            ascendancy: String::new(),
            snapshot: false,
            archived: false,
            payload: None,
        }
    }
    pub fn original() -> Self {
        Self {
            id: 0,
            name: "Demon Magus".into(),
            class: "Witch".into(),
            ascendancy: "Infernalist".into(),
            snapshot: true,
            archived: false,
            payload: None,
        }
    }
    pub fn is_reference(&self) -> bool {
        self.payload
            .as_ref()
            .is_some_and(|p| p["kind"] == "external-reference")
    }
    pub fn model(&self, seed: Value) -> Value {
        let mut v = if self.snapshot {
            self.payload.clone().unwrap_or(seed)
        } else {
            json!({"schema":1,"catalog":DATASET,"tree_revision":TREE,"items":[],"gems":[],"tree":[],"level":null})
        };
        v["name"] = json!(self.name);
        v["character_class"] = json!(self.class);
        v["ascendancy"] = json!(self.ascendancy);
        v["workspace_id"] = json!(self.id);
        if self.id == 0 && self.snapshot {
            // This changes the protected active plan, not previously saved copies.
            let _ = planned_hound::add(&mut v);
        }
        gem_picker::project(&mut v);
        v
    }
}
fn current_plan_payload() -> Result<Value> {
    let mut v = pinned_payload(BUNDLED)?;
    planned_hound::add(&mut v)?;
    Ok(v)
}
fn pinned_payload(text: &str) -> Result<Value> {
    if text.len() > 2_000_000 {
        return Err("Saved build snapshot is too large.".into());
    }
    let v: Value = serde_json::from_str(text)?;
    if v["schema"] != 1
        || v["catalog"] != DATASET
        || v["tree_revision"] != TREE
        || ["items", "gems", "tree"].iter().any(|k| !v[k].is_array())
    {
        return Err("Saved build snapshot has unusable data.".into());
    }
    Ok(v)
}
pub struct Store {
    db: Connection,
}
/// A read-only view of committed MCP build receipts. The receipt is inserted
/// in the same SQLite transaction as the build mutation. A separate connection
/// sees both agent and locally approved commits, never previews or half writes.
/// The GTK poll performs only PRAGMA data_version while idle and never waits on
/// a writer's lock. A busy read leaves the cursor unchanged for the next tick.
pub struct BuildUpdateWatch {
    db: Connection,
    version: i64,
    cursor: i64,
}
impl BuildUpdateWatch {
    fn version(db: &Connection) -> Result<i64> {
        Ok(db.query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }
    fn exists(db: &Connection) -> Result<bool> {
        Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='applied_build_proposals' AND type='table')", [], |row| row.get(0))?)
    }
    fn open(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        let version = Self::version(&db)?;
        let cursor = if Self::exists(&db)? {
            db.query_row(
                "SELECT coalesce(max(rowid),0) FROM applied_build_proposals",
                [],
                |r| r.get(0),
            )?
        } else {
            0
        };
        Ok(Self {
            db,
            version,
            cursor,
        })
    }
    pub fn poll(&mut self) -> Result<Vec<i64>> {
        let version = Self::version(&self.db)?;
        if version == self.version {
            return Ok(Vec::new());
        }
        let mut cursor = self.cursor;
        let mut ids = std::collections::BTreeSet::new();
        if Self::exists(&self.db)? {
            let mut query = self.db.prepare("SELECT rowid, summary FROM applied_build_proposals WHERE rowid > ?1 ORDER BY rowid")?;
            let rows = query.query_map([self.cursor], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (receipt, summary) = row?;
                let summary: Value = serde_json::from_str(&summary)?;
                ids.insert(
                    summary["build_id"]
                        .as_i64()
                        .ok_or("Missing committed proposal build ID")?,
                );
                cursor = receipt;
            }
        }
        self.cursor = cursor;
        self.version = version;
        Ok(ids.into_iter().collect())
    }
}
impl Store {
    pub fn watch_build_updates(&self) -> Result<Option<BuildUpdateWatch>> {
        self.db
            .path()
            .filter(|p| !p.is_empty() && *p != ":memory:")
            .map(|p| BuildUpdateWatch::open(Path::new(p)))
            .transpose()
    }
}
#[cfg(test)]
mod build_update_tests {
    use super::*;
    #[test]
    fn committed_receipts_only_refresh_once_even_for_local_approval() {
        let dir = std::env::temp_dir().join(format!("exile-build-update-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("builds.sqlite");
        let ui = Store::open(&path).unwrap();
        let agent = Store::open(&path).unwrap();
        let mut watch = ui.watch_build_updates().unwrap().unwrap();
        assert!(watch.poll().unwrap().is_empty());
        agent.db.execute_batch("CREATE TABLE applied_build_proposals(proposal_id TEXT PRIMARY KEY NOT NULL, summary TEXT NOT NULL)").unwrap();
        assert!(watch.poll().unwrap().is_empty());
        let insert = |db: &Connection, key: &str, id: i64| {
            db.execute(
                "INSERT INTO applied_build_proposals(proposal_id,summary) VALUES(?1,?2)",
                params![key, json!({"build_id":id}).to_string()],
            )
            .unwrap()
        };
        {
            let tx = agent.db.unchecked_transaction().unwrap();
            insert(&tx, "rolled-back", 4);
            assert!(watch.poll().unwrap().is_empty());
            tx.rollback().unwrap();
        }
        assert!(watch.poll().unwrap().is_empty());
        {
            let tx = agent.db.unchecked_transaction().unwrap();
            insert(&tx, "agent-1", 4);
            insert(&tx, "agent-2", 4);
            insert(&tx, "agent-3", 8);
            tx.commit().unwrap();
        }
        assert_eq!(watch.poll().unwrap(), vec![4, 8]);
        assert!(watch.poll().unwrap().is_empty());
        // Manual approval writes using the UI's own Store connection.
        insert(&ui.db, "local-approval", 4);
        assert_eq!(watch.poll().unwrap(), vec![4]);
        let mut reopened = ui.watch_build_updates().unwrap().unwrap();
        assert!(reopened.poll().unwrap().is_empty());
        drop(reopened);
        drop(watch);
        drop(agent);
        drop(ui);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
pub fn path() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    xdg.or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(".local/share"))
    })
    .map(|p| p.join("demon-magus/builds-v1.sqlite"))
}
/// Local guide import result. A repeated file does not create or select a workspace.
#[derive(Debug)]
pub enum ReferenceImport {
    Created(Build),
    AlreadyImported { name: String, archived: bool },
}

fn validate_reference(v: &Value) -> Result<()> {
    if v["schema"] != 1
        || v["kind"] != "external-reference"
        || !matches!(v["source_format"].as_str(), Some("ggg-json" | "pob2"))
        || v["catalog"] != DATASET
        || v["tree_revision"] != TREE
        || !v["level"].is_null()
        || !v["items"].as_array().is_some_and(Vec::is_empty)
        || !v["gems"].as_array().is_some_and(Vec::is_empty)
        || !v["reference"].is_object()
    {
        return Err("Invalid read-only reference payload.".into());
    }
    if let Some(hash) = v.get("source_sha256")
        && !hash.as_str().is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return Err("Invalid reference source checksum.".into());
    }
    let nodes = v["tree"]
        .as_array()
        .ok_or("Reference passive rows missing.")?;
    if nodes.len() > 300
        || nodes.iter().any(|n| {
            !n["id"].as_str().is_some_and(|id| {
                !id.is_empty() && id.len() <= 6 && id.bytes().all(|b| b.is_ascii_digit())
            })
        })
    {
        return Err("Invalid reference passive IDs.".into());
    }
    Ok(())
}
fn route_shape(v: &Value) -> Result<passives::RouteState> {
    passives::RouteState::from_json(v).map_err(Into::into)
}
fn verified_route(release: &Path, class: &str, ascendancy: &str, v: &Value) -> Result<()> {
    let state = route_shape(v)?;
    if state.allocated.is_empty() && state.ascendancy.is_empty() && state.marks.is_empty() {
        return Ok(());
    }
    let tree = catalog::tree(release)?;
    passives::RouteGraph::with_ascendancy(&tree, class, ascendancy)
        .and_then(|graph| graph.validate(&state))
        .map_err(|e| e.note().into())
}
fn validate_worksheet(release: &Path, doc: &Value) -> Result<()> {
    if doc.to_string().len() > 32_768 {
        return Err("Worksheet exceeds the format size limit.".into());
    }
    let catalog = sockets::read_catalog(release)?;
    sockets::decode(doc, &catalog)?;
    Ok(())
}
fn clean_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(|c| c.is_control()) {
        Err("Use a build name between 1 and 60 characters.".into())
    } else {
        Ok(name)
    }
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let parent = path.parent().ok_or("No build directory")?;
        if !parent.exists() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        // Only a new file needs permissions set. Existing user or admin
        // permissions are not rewritten.
        match std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
        {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        Self::init(Connection::open(path)?)
    }
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(mut db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Read version only after taking the SQLite writer lock: opening two
        // windows must not run a DDL migration twice or observe a half-upgrade.
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => {
                let tables: i64 = tx.query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                    [],
                    |r| r.get(0),
                )?;
                if tables != 0 {
                    return Err("Unrecognized builds database; it has been left untouched.".into());
                }
                tx.execute_batch("CREATE TABLE builds(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL,class TEXT NOT NULL,ascendancy TEXT NOT NULL,
                    snapshot INTEGER NOT NULL CHECK(snapshot IN(0,1)),archived INTEGER NOT NULL CHECK(archived IN(0,1)),
                    dataset TEXT NOT NULL,tree TEXT NOT NULL,payload TEXT);
                    CREATE TABLE preferences(id INTEGER PRIMARY KEY CHECK(id=1),active INTEGER NOT NULL);
                    INSERT INTO preferences VALUES(1,0);")?;
            }
            1 => {
                let bad: i64 = tx.query_row(
                    "SELECT count(*) FROM builds WHERE dataset<>?1 OR tree<>?2",
                    params![DATASET, TREE],
                    |r| r.get(0),
                )?;
                if bad != 0 {
                    return Err("The initial build directory contains a different dataset; nothing was changed.".into());
                }
                tx.execute_batch("ALTER TABLE builds ADD COLUMN payload TEXT;")?;
                tx.execute("UPDATE builds SET payload=?1 WHERE snapshot=1", [BUNDLED])?;
            }
            2..=11 => {}
            _ => {
                return Err(
                    "Unsupported builds database schema; it has been left untouched.".into(),
                );
            }
        }
        if version < 3 {
            tx.execute_batch("CREATE TABLE route_drafts(build_id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, payload TEXT NOT NULL);
            CREATE TABLE gear_history(id INTEGER PRIMARY KEY AUTOINCREMENT,build_id INTEGER NOT NULL,payload TEXT NOT NULL);")?;
        }
        if version < 4 {
            tx.execute_batch("CREATE TABLE socket_worksheets(build_id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, payload TEXT NOT NULL);")?;
        }
        if version < 5 {
            tx.execute_batch("CREATE TABLE workspace_drafts(build_id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, payload TEXT NOT NULL);")?;
        }
        if version < 6 {
            tx.execute_batch("CREATE TABLE campaign_ledgers(build_id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, payload TEXT NOT NULL);
                              PRAGMA user_version=6;")?;
        }
        if version < 7 {
            tx.execute_batch("CREATE TABLE skill_history(id INTEGER PRIMARY KEY AUTOINCREMENT,build_id INTEGER NOT NULL,payload TEXT NOT NULL);
                              PRAGMA user_version=7;")?;
        }
        if version < 8 {
            tx.execute_batch("CREATE TABLE observations(id INTEGER PRIMARY KEY AUTOINCREMENT,build_id INTEGER NOT NULL,payload TEXT NOT NULL);
                              CREATE INDEX observations_by_build ON observations(build_id,id);
                              PRAGMA user_version=8;")?;
        }
        if version < 9 {
            tx.execute_batch(
                "CREATE TABLE builtin_gem_edits(
                singleton INTEGER PRIMARY KEY CHECK(singleton=0), payload TEXT NOT NULL);
                PRAGMA user_version=9;",
            )?;
        }
        if version < 10 {
            tx.execute_batch(
                "CREATE TABLE captured_gem_edits(
                build_id INTEGER NOT NULL,
                weapon_set TEXT NOT NULL CHECK(weapon_set IN ('I','II')),
                payload TEXT NOT NULL,
                PRIMARY KEY(build_id,weapon_set));
                PRAGMA user_version=10;",
            )?;
        }
        if version < 11 {
            tx.execute_batch("ALTER TABLE preferences ADD COLUMN builtin_visible INTEGER NOT NULL DEFAULT 1 CHECK(builtin_visible IN (0,1)); PRAGMA user_version=11;")?;
        }
        tx.commit()?;
        let result = Self { db };
        result.list()?;
        result.active()?;
        Ok(result)
    }
    fn read_builtin_gem_edits(db: &Connection) -> Result<Option<Value>> {
        let raw: Option<String> = db
            .query_row(
                "SELECT payload FROM builtin_gem_edits WHERE singleton=0",
                [],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|s| {
            if s.len() > 64_000 {
                return Err("Saved built-in gem edits are too large.".into());
            }
            Ok(serde_json::from_str(&s)?)
        })
        .transpose()
    }
    /// The displayed Demon Magus plan is ID 0, with only its saved local
    /// gem edits layered onto the immutable shipped seed.
    pub fn builtin_plan(&self) -> Result<Build> {
        let mut b = Build::original();
        if let Some(edits) = Self::read_builtin_gem_edits(&self.db)? {
            let mut payload = current_plan_payload()?;
            payload[gem_picker::KEY] = edits;
            rolls::validate(&payload)?;
            b.payload = Some(payload);
        }
        Ok(b)
    }
    pub fn list(&self) -> Result<Vec<Build>> {
        let mut b = if self.example_visible()? {
            vec![self.builtin_plan()?]
        } else {
            Vec::new()
        };
        let mut q=self.db.prepare("SELECT id,name,class,ascendancy,snapshot,archived,dataset,tree,payload FROM builds ORDER BY class,name COLLATE NOCASE,id")?;
        for entry in q.query_map([], |r| {
            Ok((
                Build {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    class: r.get(2)?,
                    ascendancy: r.get(3)?,
                    snapshot: r.get(4)?,
                    archived: r.get(5)?,
                    payload: None,
                },
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })? {
            let (mut f, version, tree, payload) = entry?;
            if version != DATASET || tree != TREE {
                return Err(format!("Build {} belongs to an unavailable dataset.", f.name).into());
            }
            let loaded = match (f.snapshot, payload) {
                (true, Some(s)) => {
                    if s.len() > MAX_BACKUP {
                        return Err("Saved build snapshot is too large.".into());
                    }
                    let v: Value = serde_json::from_str(&s)?;
                    if v["kind"] == "external-reference" {
                        validate_reference(&v)?;
                        Some(v)
                    } else {
                        Some(pinned_payload(&s)?)
                    }
                }
                (false, None) => None,
                _ => return Err("Saved build is missing its expected snapshot.".into()),
            };
            f.payload = loaded;
            if !CLASSES_BY_NAME
                .get(&f.class)
                .is_some_and(|a| f.ascendancy.is_empty() || a.contains(&f.ascendancy))
                || f.snapshot
                    && !f.is_reference()
                    && (f.class != "Witch" || f.ascendancy != "Infernalist")
            {
                return Err("Saved build contains an incompatible class.".into());
            }
            b.push(f);
        }
        Ok(b)
    }
    pub fn active(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT active FROM preferences WHERE id=1", [], |r| {
                r.get(0)
            })?)
    }
    pub fn example_visible(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT builtin_visible FROM preferences WHERE id=1",
            [],
            |row| row.get(0),
        )?)
    }
    pub fn restore_example(&self) -> Result<Build> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if self.example_visible()? {
            return Err("The Demon Magus example is already in the library.".into());
        }
        let example = self.builtin_plan()?;
        tx.execute(
            "UPDATE preferences SET builtin_visible=1, active=0 WHERE id=1",
            [],
        )?;
        tx.commit()?;
        Ok(example)
    }
    pub fn active_build(&self) -> Result<Build> {
        let id = self.active()?;
        Ok(self
            .list()?
            .into_iter()
            .find(|f| f.id == id && !f.archived)
            .unwrap_or_else(Build::no_active))
    }
    fn fallback_id(&self) -> Result<i64> {
        if self.example_visible()? {
            return Ok(0);
        }
        Ok(self
            .db
            .query_row(
                "SELECT id FROM builds WHERE archived=0 ORDER BY id LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(-1))
    }
    pub fn select(&self, id: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if (id == 0 && !self.example_visible()?)
            || (id != 0
                && tx
                    .query_row("SELECT archived FROM builds WHERE id=?1", [id], |r| {
                        r.get::<_, bool>(0)
                    })
                    .optional()?
                    != Some(false))
        {
            return Err("The build is not available to open.".into());
        }
        tx.execute("UPDATE preferences SET active=?1 WHERE id=1", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn create(&self, name: &str, class: &str, asc: &str, copy: bool) -> Result<Build> {
        let payload = if copy {
            Some(current_plan_payload()?)
        } else {
            None
        };
        self.insert(name, class, asc, payload)
    }
    /// Start an editable native lineup from the socketable rows of a pinned
    /// plan. Not a complete plan copy: granted skills and gear are not inferred.
    pub fn fork_gems(&self, id: i64, release: &Path) -> Result<Build> {
        use loadout::{Compatibility, GemKind, Resolver};
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let source = self
            .list()?
            .into_iter()
            .find(|f| f.id == id && f.snapshot && !f.archived && !f.is_reference())
            .ok_or("Only an available pinned plan can seed a gem draft.")?;
        let plan = source.model(calc::planned());
        let mut w = drafts::Workspace {
            level: plan["level"].as_u64().and_then(|n| u8::try_from(n).ok()),
            ..Default::default()
        };
        let cat = drafts::Catalog::new(release);
        for row in plan["gems"].as_array().into_iter().flatten() {
            let Some(skill) = row["id"].as_str().and_then(|id| cat.socketable_skill(id)) else {
                continue;
            };
            let index = w.loadout.groups().len();
            w.loadout = w.loadout.set_skill_group(index, &skill.id, &cat)?;
            let level = row["lv"].as_u64().and_then(|n| u8::try_from(n).ok());
            w.loadout = w.loadout.set_gem_level(index, level, &cat)?;
            for link in row["links"].as_array().into_iter().flatten() {
                let Some(support) = link["id"].as_str().and_then(|id| cat.gem(id)).filter(|s| {
                    s.kind == GemKind::Support
                        && cat.compatibility(&skill, s) == Compatibility::Verified
                }) else {
                    continue;
                };
                w.loadout = w.loadout.add_support(index, &support.id, &cat)?;
            }
        }
        if w.loadout.groups().is_empty() {
            return Err("The pinned catalog did not resolve any socketable skill gems.".into());
        }
        drafts::Workspace::from_json(&w.to_json(), release)?;
        let name = format!(
            "{} · gem draft",
            source.name.chars().take(47).collect::<String>()
        );
        let new = Self::insert_on(&tx, &name, &source.class, &source.ascendancy, None)?;
        Self::insert_workspace(&tx, new.id, Some(&w))?;
        tx.execute("UPDATE preferences SET active=?1 WHERE id=1", [new.id])?;
        tx.commit()?;
        Ok(new)
    }
    pub fn duplicate(&self, source: &Build, name: &str) -> Result<Build> {
        self.duplicate_at(source, name, &catalog::default_release())
    }
    pub fn duplicate_at(&self, source: &Build, name: &str, release: &Path) -> Result<Build> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let copy = self.duplicate_on(&tx, source, name, release)?;
        tx.commit()?;
        Ok(copy)
    }
    fn duplicate_on(
        &self,
        tx: &Connection,
        source: &Build,
        name: &str,
        release: &Path,
    ) -> Result<Build> {
        // Obtain the current snapshot inside the same transaction, rather than
        // copying an earlier UI card that may predate a roll edit.
        let current = self
            .list()?
            .into_iter()
            .find(|f| f.id == source.id)
            .ok_or("The source workspace is unavailable.")?;
        let route = self.load_route(current.id)?.map(|(_, v)| v);
        if let Some(ref r) = route {
            verified_route(release, &current.class, &current.ascendancy, r)?;
        }
        let campaign = self.load_campaign(current.id)?.map(|(_, v)| v);
        let draft = self.load_workspace(current.id, release)?.map(|(_, d)| d);
        let worksheet = self.load_worksheet(current.id)?.map(|(_, v)| v);
        if let Some(ref w) = worksheet {
            validate_worksheet(release, w)?;
        }
        let captured = captured_gems::portable_export(tx, current.id)?;
        let new = Self::insert_on(
            tx,
            name,
            &current.class,
            &current.ascendancy,
            if current.id == 0 && current.payload.is_none() {
                Some(current_plan_payload()?)
            } else {
                current.payload
            },
        )?;
        Self::insert_route(tx, new.id, route.as_ref())?;
        Self::insert_worksheet(tx, new.id, worksheet.as_ref())?;
        Self::insert_workspace(tx, new.id, draft.as_ref())?;
        Self::insert_campaign(tx, new.id, campaign.as_ref())?;
        captured_gems::write_portable(tx, new.id, captured.as_ref())?;
        Ok(new)
    }
    pub fn campaign_id(id: i64) -> String {
        format!("build-{id}")
    }
    fn insert_campaign(db: &Connection, id: i64, v: Option<&Value>) -> Result<()> {
        if let Some(v) = v {
            let mut v = v.clone();
            v["character_id"] = json!(Self::campaign_id(id));
            calc::campaign::evaluate(&v)?;
            db.execute(
                "INSERT INTO campaign_ledgers(build_id,rev,payload) VALUES(?1,1,?2)",
                params![id, v.to_string()],
            )?;
        }
        Ok(())
    }
    pub fn load_campaign(&self, id: i64) -> Result<Option<(i64, Value)>> {
        let row: Option<(i64, String)> = self
            .db
            .query_row(
                "SELECT rev,payload FROM campaign_ledgers WHERE build_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(rev, s)| {
            if rev < 1 {
                return Err("Invalid campaign revision.".into());
            }
            Ok((
                rev,
                calc::campaign::parse(s.as_bytes(), &Self::campaign_id(id))?,
            ))
        })
        .transpose()
    }
    pub fn save_campaign(&self, build: &Build, expected_rev: i64, next: &Value) -> Result<i64> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let rev = self.save_campaign_on(&tx, build, expected_rev, next)?;
        tx.commit()?;
        Ok(rev)
    }
    fn workspace_row(db: &Connection, id: i64) -> Result<Option<(i64, Value)>> {
        let row: Option<(i64, String)> = db
            .query_row(
                "SELECT rev,payload FROM workspace_drafts WHERE build_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(r, s)| {
            if r < 1 || s.len() > 75_000 {
                return Err("Invalid loadout draft storage.".into());
            }
            Ok((r, serde_json::from_str(&s)?))
        })
        .transpose()
    }
    fn workspace_text(w: &Value) -> Result<String> {
        let text = w.to_string();
        if text.len() > 75_000 {
            return Err("Workspace exceeds native storage size limit.".into());
        }
        Ok(text)
    }
    // Never inspect the raw outer wrapper for ordinary route ownership:
    // item grants, companion plans and equipment overlays all nest the root.
    fn has_scoped_workspace(db: &Connection, id: i64, release: &Path) -> Result<bool> {
        Ok(Self::workspace_row(db, id)?
            .map(|(_, v)| drafts::Workspace::from_json(&v, release))
            .transpose()?
            .is_some_and(|w| w.weapon_scope.is_some()))
    }

    /// The UI's route proof could become stale between clicking Save and the
    /// SQLite transaction. Revalidate only newly created or changed plans
    /// using the same transaction's selected class and future/current route.
    /// Unchanged dormant history survives rollback or a class-grant refund.
    fn verify_hand_changes(
        db: &Connection,
        id: i64,
        next: &drafts::Workspace,
        release: &Path,
    ) -> Result<()> {
        let prior = Self::workspace_row(db, id)?
            .map(|(_, v)| drafts::Workspace::from_json(&v, release))
            .transpose()?;
        let cat = drafts::Catalog::new(release);
        fn checked(
            prior: Option<&drafts::Workspace>,
            next: &drafts::Workspace,
            cat: &drafts::Catalog<'_>,
        ) -> Result<()> {
            for set in [1, 2] {
                if prior
                    .map(|w| w.hand_identities(set))
                    .unwrap_or([None, None])
                    != next.hand_identities(set)
                {
                    next.validate_hand_policy(set, cat)?;
                }
            }
            for (index, overlay) in next.equipment_edits.iter().enumerate() {
                if let Some(overlay) = overlay {
                    checked(
                        prior.and_then(|w| w.equipment_edits[index].as_deref()),
                        overlay,
                        cat,
                    )?;
                }
            }
            Ok(())
        }
        checked(prior.as_ref(), next, &cat)?;
        Ok(())
    }
    fn verify_companion_changes(
        db: &Connection,
        id: i64,
        next: &drafts::Workspace,
        class: &str,
        ascendancy: &str,
        future_route: Option<&Value>,
        release: &Path,
    ) -> Result<()> {
        if next.companion_plans().is_empty() {
            return Ok(());
        }
        let prior = Self::workspace_row(db, id)?
            .map(|(_, v)| drafts::Workspace::from_json(&v, release))
            .transpose()?;
        let changed = next
            .companion_plans()
            .iter()
            .filter(|p| {
                !prior
                    .as_ref()
                    .is_some_and(|w| w.companion_plans().contains(p))
            })
            .collect::<Vec<_>>();
        if changed.is_empty() {
            return Ok(());
        }
        let saved: Option<String> = if future_route.is_some() {
            None
        } else {
            db.query_row(
                "SELECT payload FROM route_drafts WHERE build_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
        };
        let saved = saved
            .as_deref()
            .map(serde_json::from_str::<Value>)
            .transpose()?;
        let route = future_route
            .or(saved.as_ref())
            .map(passives::RouteState::from_json)
            .transpose()?
            .unwrap_or_default();
        let tree = catalog::tree_for(release, class, Some(ascendancy))?;
        let cat = drafts::Catalog::new(release);
        for plan in changed {
            let grant = drafts::equipped_companion::Grant::checked(
                &tree,
                class,
                ascendancy,
                &route,
                &cat,
                plan.owner(),
            )
            .ok_or("Allocate the exact verified companion grant before changing its plan.")?;
            plan.intrinsic_reference(&grant, &cat, next.level)?;
        }
        Ok(())
    }

    fn insert_workspace(db: &Connection, id: i64, w: Option<&drafts::Workspace>) -> Result<()> {
        if let Some(w) = w {
            db.execute(
                "INSERT INTO workspace_drafts(build_id,rev,payload) VALUES(?1,1,?2)",
                params![id, Self::workspace_text(&w.to_json())?],
            )?;
        }
        Ok(())
    }
    pub fn load_workspace(
        &self,
        id: i64,
        release: &Path,
    ) -> Result<Option<(i64, drafts::Workspace)>> {
        Self::workspace_row(&self.db, id)?
            .map(|(r, v)| Ok((r, drafts::Workspace::from_json(&v, release)?)))
            .transpose()
    }
    /// Store the independent My loadout draft; never edits a snapshot payload
    /// or the equipped capture. Fixed snapshots accept equipment and its own level.
    pub fn save_workspace(
        &self,
        id: i64,
        expected_rev: i64,
        next: &drafts::Workspace,
        release: &Path,
    ) -> Result<i64> {
        let json = next.to_json();
        let checked = drafts::Workspace::from_json(&json, release)?;
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let (class, snapshot, ascendancy) = if id == 0 && self.example_visible()? {
            let original = Build::original();
            (original.class, true, original.ascendancy)
        } else {
            let (class, snapshot, payload, ascendancy): (String, bool, Option<String>, String) = tx
                .query_row(
                    "SELECT class,snapshot,payload,ascendancy FROM builds WHERE id=?1 AND archived=0",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?
                .ok_or("Only an unarchived native build accepts a loadout draft.")?;
            if snapshot {
                let v = pinned_payload(payload.as_deref().ok_or("Snapshot payload is missing.")?)?;
                if v["kind"] == "external-reference" {
                    return Err(
                        "Imported references do not accept a personal loadout draft.".into(),
                    );
                }
            }
            (class, snapshot, ascendancy)
        };
        if snapshot {
            if self.active()? != id {
                return Err("Choose this snapshot as the active build to edit My loadout.".into());
            }
            checked.validate_snapshot_equipment()?;
        }
        if let Some(ref path) = checked.weapon_scope
            && path["class"] != class
        {
            return Err("The scoped route cannot cross to another class.".into());
        }
        let rev = Self::workspace_row(&tx, id)?.map_or(0, |(r, _)| r);
        if rev != expected_rev {
            return Err(
                "This loadout changed in another window. Reopen this build before editing.".into(),
            );
        }
        Self::verify_hand_changes(&tx, id, &checked, release)?;
        Self::verify_companion_changes(&tx, id, &checked, &class, &ascendancy, None, release)?;
        let next = rev
            .checked_add(1)
            .ok_or("Native loadout revision exhausted.")?;
        tx.execute(
            "INSERT INTO workspace_drafts(build_id,rev,payload) VALUES(?1,?2,?3)
           ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload",
            params![id, next, Self::workspace_text(&json)?],
        )?;
        tx.commit()?;
        Ok(next)
    }
    fn insert_worksheet(db: &Connection, id: i64, v: Option<&Value>) -> Result<()> {
        if let Some(w) = v {
            db.execute(
                "INSERT INTO socket_worksheets(build_id,rev,payload) VALUES(?1,1,?2)",
                params![id, w.to_string()],
            )?;
        }
        Ok(())
    }
    pub fn load_worksheet(&self, id: i64) -> Result<Option<(i64, Value)>> {
        let row: Option<(i64, String)> = self
            .db
            .query_row(
                "SELECT rev,payload FROM socket_worksheets WHERE build_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(rev, s)| {
            if rev < 1 || s.len() > 32_768 {
                return Err("Invalid socket worksheet storage.".into());
            }
            Ok((rev, serde_json::from_str(&s)?))
        })
        .transpose()
    }
    pub fn save_worksheet(
        &self,
        id: i64,
        expected_rev: i64,
        doc: &Value,
        release: &Path,
    ) -> Result<i64> {
        validate_worksheet(release, doc)?;
        let tx = self.db.unchecked_transaction()?;
        if id == 0 && !self.example_visible()? {
            return Err("The Demon Magus example was removed.".into());
        }
        if id != 0 {
            let payload: Option<String> = tx
                .query_row(
                    "SELECT payload FROM builds WHERE id=?1 AND snapshot=1 AND archived=0",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let payload =
                payload.ok_or("Only an open native planned build can save a worksheet.")?;
            rolls::validate(&pinned_payload(&payload)?)?;
        }
        let rev: Option<i64> = tx
            .query_row(
                "SELECT rev FROM socket_worksheets WHERE build_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if rev.unwrap_or(0) != expected_rev {
            return Err(
                "This worksheet changed in another window. Reopen the build before editing.".into(),
            );
        }
        let next = expected_rev
            .checked_add(1)
            .ok_or("Worksheet revision exhausted.")?;
        tx.execute(
            "INSERT INTO socket_worksheets(build_id,rev,payload) VALUES(?1,?2,?3)
                    ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload",
            params![id, next, doc.to_string()],
        )?;
        tx.commit()?;
        Ok(next)
    }
    fn insert_route(db: &Connection, id: i64, v: Option<&Value>) -> Result<()> {
        if let Some(r) = v {
            db.execute(
                "INSERT INTO route_drafts(build_id,rev,payload) VALUES(?1,1,?2)",
                params![id, r.to_string()],
            )?;
        }
        Ok(())
    }
    fn insert(&self, name: &str, class: &str, asc: &str, payload: Option<Value>) -> Result<Build> {
        Self::insert_on(&self.db, name, class, asc, payload)
    }
    fn insert_on(
        db: &Connection,
        name: &str,
        class: &str,
        asc: &str,
        payload: Option<Value>,
    ) -> Result<Build> {
        let name = clean_name(name)?;
        let copy = payload.is_some();
        if !CLASSES_BY_NAME
            .get(class)
            .is_some_and(|a| asc.is_empty() || a.iter().any(|x| x == asc))
            || copy
                && !payload
                    .as_ref()
                    .is_some_and(|p| p["kind"] == "external-reference")
                && (class != "Witch" || asc != "Infernalist")
        {
            return Err("Choose a supported class and ascendancy.".into());
        }
        db.execute("INSERT INTO builds(name,class,ascendancy,snapshot,archived,dataset,tree,payload) VALUES(?1,?2,?3,?4,0,?5,?6,?7)",
            params![name,class,asc,copy,DATASET,TREE,payload.as_ref().map(Value::to_string)])?;
        Ok(Build {
            id: db.last_insert_rowid(),
            name,
            class: class.into(),
            ascendancy: asc.into(),
            snapshot: copy,
            archived: false,
            payload,
        })
    }
    pub fn create_reference(
        &self,
        name: &str,
        class: &str,
        asc: &str,
        mut payload: Value,
        source_bytes: &[u8],
    ) -> Result<ReferenceImport> {
        validate_reference(&payload)?;
        // Hash the original file/code bytes, never the projected model or filename.
        let digest = format!("{:x}", Sha256::digest(source_bytes));
        payload["source_sha256"] = json!(digest);
        if payload.to_string().len() > MAX_BACKUP {
            return Err("Reference snapshot is too large.".into());
        }

        // Lock the writer before checking; two app windows must not insert the
        // same file after both observe it missing. Native backup and Duplicate
        // remain deliberate copies. Hashless old references cannot be matched.
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let existing = tx
            .query_row(
                "SELECT name,archived FROM builds WHERE
                 json_extract(payload,'$.kind')='external-reference'
                 AND json_extract(payload,'$.source_format')=?1
                 AND json_extract(payload,'$.source_sha256')=?2
                 ORDER BY archived,id LIMIT 1",
                params![payload["source_format"].as_str(), digest],
                |r| {
                    Ok(ReferenceImport::AlreadyImported {
                        name: r.get(0)?,
                        archived: r.get(1)?,
                    })
                },
            )
            .optional()?;
        let result = match existing {
            Some(existing) => existing,
            None => {
                ReferenceImport::Created(Self::insert_on(&tx, name, class, asc, Some(payload))?)
            }
        };
        tx.commit()?;
        Ok(result)
    }
    /// Native portable backup. IDs and Undo history remain local. The pinned
    /// source, verified tree draft and validated worksheet are portable.
    pub fn export_backup(&self, id: i64) -> Result<Vec<u8>> {
        let tx = self.db.unchecked_transaction()?;
        let document = self.export_backup_on(&tx, id)?;
        tx.commit()?;
        Ok(document)
    }
    fn export_backup_on(&self, tx: &Connection, id: i64) -> Result<Vec<u8>> {
        let b = self
            .list()?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or("Build not found.")?;
        let source = if b.id == 0 && b.payload.is_none() {
            Some(current_plan_payload()?)
        } else {
            b.payload
        };
        let draft = self.load_route(id)?.map(|(_, r)| r);
        let worksheet = self.load_worksheet(id)?.map(|(_, w)| w);
        let workspace = Self::workspace_row(tx, id)?.map(|(_, w)| w);
        let campaign = self.load_campaign(id)?.map(|(_, mut v)| {
            v["character_id"] = json!("portable");
            v
        });
        let records = self.readings(id)?;
        let mut doc = json!({
            "kind":BACKUP_KIND,"schema":5,"catalog":DATASET,"tree_revision":TREE,
            "profile":{"name":b.name,"class":b.class,"ascendancy":b.ascendancy,"snapshot":source,"route_draft":draft,"socket_worksheet":worksheet,"workspace":workspace,"campaign":campaign}
        });
        if !records.is_empty() {
            doc["schema"] = json!(6);
            doc["profile"]["readings"] = json!(
                records
                    .iter()
                    .map(readings::Reading::to_json)
                    .collect::<Vec<_>>()
            );
        }
        if let Some(captured) = captured_gems::portable_export(tx, id)? {
            doc["schema"] = json!(7);
            doc["profile"]["captured_gem_edits"] = captured;
            if records.is_empty() {
                doc["profile"]["readings"] = json!([]);
            }
        }
        let document = serde_json::to_vec_pretty(&doc)?;
        if document.len() > MAX_BACKUP {
            return Err("Build backup exceeds the 2 MB limit.".into());
        }
        Ok(document)
    }
    /// Accept only the reviewed native format. An unreviewed item/skill payload
    /// must never become input to the scoped Entangle model.
    pub fn import_backup(&self, bytes: &[u8]) -> Result<Build> {
        self.import_backup_at(bytes, &catalog::default_release())
    }
    pub fn import_backup_at(&self, bytes: &[u8], release: &Path) -> Result<Build> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let build = self.import_backup_on(&tx, bytes, release)?;
        tx.commit()?;
        Ok(build)
    }
    fn import_backup_on(&self, tx: &Connection, bytes: &[u8], release: &Path) -> Result<Build> {
        if bytes.len() > MAX_BACKUP {
            return Err("Build backup exceeds the 2 MB limit.".into());
        }
        let doc = strict_json::parse(bytes)?;
        if doc["kind"] != BACKUP_KIND || !matches!(doc["schema"].as_u64(), Some(1..=7)) {
            return Err("Not a supported native planner backup. Use Import .build reference for a GGG guide.".into());
        }
        if doc["catalog"] != DATASET || doc["tree_revision"] != TREE {
            return Err("This backup uses an unavailable catalog or passive tree.".into());
        }
        let p = &doc["profile"];
        let name = p["name"].as_str().ok_or("Build name is missing.")?;
        let class = p["class"].as_str().ok_or("Build class is missing.")?;
        let asc = p["ascendancy"]
            .as_str()
            .ok_or("Build ascendancy is missing.")?;
        let snapshot = p.get("snapshot").ok_or("Build snapshot is missing.")?;
        let payload = if snapshot.is_null() {
            None
        } else {
            if snapshot["kind"] == "external-reference" {
                validate_reference(snapshot)?;
            } else {
                rolls::validate(snapshot)?;
            }
            Some(snapshot.clone())
        };
        let route = match doc["schema"].as_u64() {
            Some(2..=7) => p
                .get("route_draft")
                .ok_or("Backup is missing its route draft field.")?,
            _ if !p["route_draft"].is_null() => {
                return Err("Unexpected route in a v1 backup.".into());
            }
            _ => &Value::Null,
        };
        let route = (!route.is_null()).then_some(route);
        if let Some(r) = route {
            verified_route(release, class, asc, r)?;
        }
        let worksheet = match doc["schema"].as_u64() {
            Some(3..=7) => p
                .get("socket_worksheet")
                .ok_or("Backup is missing its socket worksheet field.")?,
            _ if !p["socket_worksheet"].is_null() => {
                return Err("Unexpected socket worksheet in an older backup.".into());
            }
            _ => &Value::Null,
        };
        let worksheet = (!worksheet.is_null()).then_some(worksheet);
        if let Some(w) = worksheet {
            rolls::validate(
                payload
                    .as_ref()
                    .ok_or("Socket worksheets require a known planned item model.")?,
            )?;
            validate_worksheet(release, w)?;
        }
        let workspace = match doc["schema"].as_u64() {
            Some(4..=7) => p
                .get("workspace")
                .ok_or("Backup is missing native workspace data field.")?,
            _ if !p["workspace"].is_null() => {
                return Err("Unexpected workspace draft in an older backup.".into());
            }
            _ => &Value::Null,
        };
        let workspace = if workspace.is_null() {
            None
        } else {
            let checked = drafts::Workspace::from_json(workspace, release)?;
            if let Some(snapshot) = payload.as_ref() {
                if snapshot["kind"] == "external-reference" {
                    return Err(
                        "Imported references do not accept a personal loadout draft.".into(),
                    );
                }
                checked.validate_snapshot_equipment()?;
            }
            if checked
                .weapon_scope
                .as_ref()
                .is_some_and(|p| p["class"] != class)
            {
                return Err("The scoped route cannot cross to another class.".into());
            }
            Some(checked)
        };
        let campaign = match doc["schema"].as_u64() {
            Some(5..=7) => p
                .get("campaign")
                .ok_or("Backup is missing its campaign ledger field.")?,
            _ if !p["campaign"].is_null() => {
                return Err("Unexpected campaign ledger in an older backup.".into());
            }
            _ => &Value::Null,
        };
        let campaign = if campaign.is_null() {
            None
        } else {
            if payload
                .as_ref()
                .is_some_and(|p| p["kind"] == "external-reference")
            {
                return Err("Read-only references cannot contain campaign claims.".into());
            }
            Some(calc::campaign::parse(
                campaign.to_string().as_bytes(),
                "portable",
            )?)
        };
        let measured = if matches!(doc["schema"].as_u64(), Some(6 | 7)) {
            if payload
                .as_ref()
                .is_some_and(|p| p["kind"] == "external-reference")
            {
                return Err("Published guide references cannot contain local measurements.".into());
            }
            readings::portable(&p["readings"])?
        } else {
            if p.get("readings").is_some() {
                return Err("Unexpected measurement history in an older backup.".into());
            }
            Vec::new()
        };
        let captured = if doc["schema"] == 7 {
            if class != "Witch"
                || asc != "Infernalist"
                || !payload
                    .as_ref()
                    .is_some_and(|p| p["kind"] != "external-reference")
            {
                return Err("Captured gem records require a native Demon Magus snapshot.".into());
            }
            let capture = p
                .get("captured_gem_edits")
                .ok_or("Backup is missing captured gem edits.")?;
            captured_gems::validate_portable(capture)?;
            Some(capture)
        } else {
            if p.get("captured_gem_edits").is_some() {
                return Err("Unexpected captured gem edits in an older backup.".into());
            }
            None
        };
        // Always allocates a different workspace, and never switches the active ID.
        let b = Self::insert_on(tx, name, class, asc, payload)?;
        Self::insert_route(tx, b.id, route)?;
        Self::insert_worksheet(tx, b.id, worksheet)?;
        Self::insert_workspace(tx, b.id, workspace.as_ref())?;
        Self::insert_campaign(tx, b.id, campaign.as_ref())?;
        readings::write_to(tx, b.id, &measured)?;
        captured_gems::write_portable(tx, b.id, captured)?;
        Ok(b)
    }
    /// Read the local route overlay; the original snapshot remains separate.
    pub fn load_route(&self, id: i64) -> Result<Option<(i64, Value)>> {
        let row: Option<(i64, String)> = self
            .db
            .query_row(
                "SELECT rev,payload FROM route_drafts WHERE build_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(rev, text)| {
            let value = serde_json::from_str(&text)?;
            route_shape(&value)?;
            Ok((rev, value))
        })
        .transpose()
    }
    pub fn save_route(&self, id: i64, expected_rev: i64, draft: &Value) -> Result<i64> {
        self.save_route_at(id, expected_rev, draft, &catalog::default_release())
    }
    pub fn save_route_at(
        &self,
        id: i64,
        expected_rev: i64,
        draft: &Value,
        release: &Path,
    ) -> Result<i64> {
        route_shape(draft)?;
        let tx = self.db.unchecked_transaction()?;
        if Self::has_scoped_workspace(&tx, id, release)? {
            return Err(
                "This build uses scoped weapon routes. Edit its shared nodes there instead.".into(),
            );
        }
        let (class, ascendancy) = if id == 0 && self.example_visible()? {
            let original = Build::original();
            (original.class, original.ascendancy)
        } else {
            tx.query_row(
                "SELECT class,ascendancy FROM builds WHERE id=?1 AND archived=0",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
            .ok_or("This build is archived or no longer available.")?
        };
        verified_route(release, &class, &ascendancy, draft)?;
        let rev = tx
            .query_row(
                "SELECT rev FROM route_drafts WHERE build_id=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if rev.unwrap_or(0) != expected_rev {
            return Err(
                "This route changed in another window. Reopen the build before editing.".into(),
            );
        }
        let next = expected_rev
            .checked_add(1)
            .ok_or("Route revision exhausted.")?;
        tx.execute(
            "INSERT INTO route_drafts(build_id,rev,payload) VALUES(?1,?2,?3)
           ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload",
            params![id, next, draft.to_string()],
        )?;
        tx.commit()?;
        Ok(next)
    }
    /// Save a workspace edit and a route edit atomically: one transaction,
    /// both expected revisions checked inside it, either both written or
    /// neither. This closes the window where a concurrent editor could land
    /// between two sequential saves and leave a half-applied proposal
    /// (equipment committed, route refused). Mirrors the guards of
    /// `save_workspace` and `save_route_at` exactly.
    pub fn save_build_edit_transactional(
        &self,
        id: i64,
        workspace: Option<(&drafts::Workspace, i64)>,
        route: Option<(&Value, i64)>,
        release: &Path,
    ) -> Result<(Option<i64>, Option<i64>)> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let result = self.save_build_edit_on(&tx, id, workspace, route, release, false)?;
        tx.commit()?;
        Ok(result)
    }

    fn save_build_edit_on(
        &self,
        tx: &Connection,
        id: i64,
        workspace: Option<(&drafts::Workspace, i64)>,
        route: Option<(&Value, i64)>,
        release: &Path,
        reviewed_snapshot: bool,
    ) -> Result<(Option<i64>, Option<i64>)> {
        // Pure validation first; nothing is written unless everything passes.
        let checked_ws = if let Some((next, _)) = workspace {
            let json = next.to_json();
            let checked = drafts::Workspace::from_json(&json, release)?;
            Some((json, checked))
        } else {
            None
        };
        if let Some((draft, _)) = route {
            route_shape(draft)?;
        }
        let (class, snapshot, payload, ascendancy) = if id == 0 && self.example_visible()? {
            let original = Build::original();
            (original.class, true, None::<String>, original.ascendancy)
        } else {
            tx.query_row(
                "SELECT class,snapshot,payload,ascendancy FROM builds WHERE id=?1 AND archived=0",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or("This build is archived or no longer available.")?
        };
        if let Some((_, checked)) = checked_ws.as_ref() {
            if snapshot {
                if !reviewed_snapshot && id != 0 && self.active()? != id {
                    return Err(
                        "Choose this snapshot as the active build to edit My loadout.".into(),
                    );
                }
                if let Some(p) = payload.as_deref() {
                    let v = pinned_payload(p)?;
                    if v["kind"] == "external-reference" {
                        return Err(
                            "Imported references do not accept a personal loadout draft.".into(),
                        );
                    }
                }
                checked.validate_snapshot_equipment()?;
            }
            if let Some(ref path) = checked.weapon_scope
                && path["class"] != class
            {
                return Err("The scoped route cannot cross to another class.".into());
            }
        }
        if route.is_some() && Self::has_scoped_workspace(tx, id, release)? {
            return Err(
                "This build uses scoped weapon routes. Edit its shared nodes there instead.".into(),
            );
        }
        if let Some((draft, _)) = route {
            verified_route(release, &class, &ascendancy, draft)?;
        }
        if let Some((_, checked)) = checked_ws.as_ref() {
            Self::verify_hand_changes(tx, id, checked, release)?;
            Self::verify_companion_changes(
                tx,
                id,
                checked,
                &class,
                &ascendancy,
                route.map(|(r, _)| r),
                release,
            )?;
        }
        let mut ws_rev = None;
        if let Some((json, _)) = checked_ws.as_ref() {
            let (_, expected) = workspace.unwrap();
            let rev = Self::workspace_row(tx, id)?.map_or(0, |(r, _)| r);
            if rev != expected {
                return Err(
                    "This loadout changed in another window. Reopen this build before editing."
                        .into(),
                );
            }
            let next = rev
                .checked_add(1)
                .ok_or("Native loadout revision exhausted.")?;
            tx.execute(
                "INSERT INTO workspace_drafts(build_id,rev,payload) VALUES(?1,?2,?3)
               ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload",
                params![id, next, Self::workspace_text(json)?],
            )?;
            ws_rev = Some(next);
        }
        let mut route_rev = None;
        if let Some((draft, expected)) = route {
            let rev = tx
                .query_row(
                    "SELECT rev FROM route_drafts WHERE build_id=?1",
                    [id],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0);
            if rev != expected {
                return Err(
                    "This route changed in another window. Reopen the build before editing.".into(),
                );
            }
            let next = expected.checked_add(1).ok_or("Route revision exhausted.")?;
            tx.execute(
                "INSERT INTO route_drafts(build_id,rev,payload) VALUES(?1,?2,?3)
               ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload",
                params![id, next, draft.to_string()],
            )?;
            route_rev = Some(next);
        }
        Ok((ws_rev, route_rev))
    }
    pub fn gear_options(&self, b: &Build) -> Result<Vec<rolls::Choice>> {
        let payload = b
            .payload
            .as_ref()
            .ok_or("Copy the pinned planned build before editing its rolls.")?;
        if b.id == 0 || b.archived {
            return Err("This build is read-only.".into());
        }
        rolls::options(payload)
    }
    pub fn set_roll(
        &self,
        build: &Build,
        slot: &str,
        modifier: &str,
        field: usize,
        value: i64,
    ) -> Result<Build> {
        if build.id == 0 || build.archived {
            return Err("This build is read-only.".into());
        }
        let old = build
            .payload
            .as_ref()
            .ok_or("Build has no gear snapshot.")?;
        let next = rolls::change(old, slot, modifier, field, value)?;
        let tx = self.db.unchecked_transaction()?;
        if tx.execute(
            "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
            params![next.to_string(), build.id, old.to_string()],
        )? != 1
        {
            return Err("Gear changed in another window. Reopen this build before editing.".into());
        }
        tx.execute(
            "INSERT INTO gear_history(build_id,payload) VALUES(?1,?2)",
            params![build.id, old.to_string()],
        )?;
        tx.commit()?;
        let mut b = build.clone();
        b.payload = Some(next);
        Ok(b)
    }
    pub fn undo_roll(&self, build: &Build) -> Result<Build> {
        let old = build
            .payload
            .as_ref()
            .ok_or("Build has no gear snapshot.")?;
        let tx = self.db.unchecked_transaction()?;
        let record: Option<(i64, String)> = tx
            .query_row(
                "SELECT id,payload FROM gear_history WHERE build_id=?1 ORDER BY id DESC LIMIT 1",
                [build.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (id, prior) = record.ok_or("No gear roll edit to undo.")?;
        let prior = pinned_payload(&prior)?;
        let mut next = old.clone();
        next["items"] = prior["items"].clone();
        rolls::validate(&next)?;
        if tx.execute(
            "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
            params![next.to_string(), build.id, old.to_string()],
        )? != 1
        {
            return Err("Gear changed in another window. Reopen the build before undoing.".into());
        }
        tx.execute("DELETE FROM gear_history WHERE id=?1", [id])?;
        tx.commit()?;
        let mut b = build.clone();
        b.payload = Some(next);
        Ok(b)
    }
    /// Edit the selected planned slot in place. The built-in profile uses a
    /// separate singleton overlay, preserving the shipped seed and build ID.
    pub fn edit_gem(
        &self,
        source: &Build,
        target: gem_picker::Target,
        id: Option<&str>,
        level: u8,
    ) -> Result<Build> {
        if !source.snapshot || source.archived || source.is_reference() {
            return Err("This skill record is read-only.".into());
        }
        let mut next = if source.id == 0 && source.payload.is_none() {
            current_plan_payload()?
        } else {
            source
                .payload
                .clone()
                .ok_or("Build has no skill snapshot.")?
        };
        rolls::validate(&next)?;
        gem_picker::apply(&mut next, target, id, level)?;
        rolls::validate(&next)?;
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let changed = if source.id == 0 {
            if !self.example_visible()? {
                return Err("The Demon Magus example was removed.".into());
            }
            let stored = Self::read_builtin_gem_edits(&tx)?;
            let previous = source.payload.as_ref().and_then(|v| v.get(gem_picker::KEY));
            if stored.as_ref() != previous {
                return Err("This plan changed in another window. Reopen before editing.".into());
            }
            if let Some(edits) = next.get(gem_picker::KEY) {
                tx.execute(
                    "INSERT INTO builtin_gem_edits(singleton,payload) VALUES(0,?1)
                    ON CONFLICT(singleton) DO UPDATE SET payload=excluded.payload",
                    [edits.to_string()],
                )?;
            } else {
                tx.execute("DELETE FROM builtin_gem_edits WHERE singleton=0", [])?;
            }
            let mut changed = Build::original();
            if next.get(gem_picker::KEY).is_some() {
                changed.payload = Some(next);
            }
            changed
        } else {
            let old = source
                .payload
                .as_ref()
                .ok_or("Build has no skill snapshot.")?;
            if tx.execute(
                "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
                params![next.to_string(), source.id, old.to_string()],
            )? != 1
            {
                return Err("This plan changed in another window. Reopen before editing.".into());
            }
            tx.execute(
                "INSERT INTO skill_history(build_id,payload) VALUES(?1,?2)",
                params![source.id, old.to_string()],
            )?;
            let mut changed = source.clone();
            changed.payload = Some(next);
            changed
        };
        tx.commit()?;
        Ok(changed)
    }
    /// Revert only local ID-0 gem edits; campaign, gear and any other
    /// saved build remain untouched.
    pub fn reset_builtin_gems(&self, source: &Build) -> Result<Build> {
        if source.id != 0 {
            return Err("Only the Demon Magus seed plan can reset its local gem edits.".into());
        }
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if !self.example_visible()? {
            return Err("The Demon Magus example was removed.".into());
        }
        let stored = Self::read_builtin_gem_edits(&tx)?;
        let previous = source.payload.as_ref().and_then(|v| v.get(gem_picker::KEY));
        if stored.as_ref() != previous {
            return Err("This plan changed in another window. Reopen before resetting.".into());
        }
        tx.execute("DELETE FROM builtin_gem_edits WHERE singleton=0", [])?;
        tx.commit()?;
        Ok(Build::original())
    }
    pub fn entangle_settings(&self, b: &Build) -> Result<skill_edits::Settings> {
        if b.id == 0 || b.archived || b.is_reference() {
            return Err("Use an editable copy of the bundled plan.".into());
        }
        let input = b
            .payload
            .as_ref()
            .ok_or("Build has no reviewed Entangle settings.")?;
        rolls::validate(input)?;
        skill_edits::options(input)
    }
    pub fn set_entangle(&self, b: &Build, settings: skill_edits::Settings) -> Result<Build> {
        if self.entangle_settings(b)? == settings {
            return Err("These skill settings are already saved.".into());
        }
        let prior = b.payload.as_ref().ok_or("Build has no skill snapshot.")?;
        let mut next = prior.clone();
        skill_edits::set(&mut next, settings)?;
        rolls::validate(&next)?;
        calc::evaluate(&next)
            .map_err(|why| format!("These settings cannot be calculated: {why}"))?;
        let tx = self.db.unchecked_transaction()?;
        if tx.execute(
            "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
            params![next.to_string(), b.id, prior.to_string()],
        )? != 1
        {
            return Err("This plan changed in another window. Reopen before editing.".into());
        }
        tx.execute(
            "INSERT INTO skill_history(build_id,payload) VALUES(?1,?2)",
            params![b.id, prior.to_string()],
        )?;
        tx.commit()?;
        let mut b = b.clone();
        b.payload = Some(next);
        Ok(b)
    }
    pub fn undo_entangle(&self, b: &Build) -> Result<Build> {
        self.entangle_settings(b)?;
        let current = b.payload.as_ref().ok_or("Build has no skill snapshot.")?;
        let tx = self.db.unchecked_transaction()?;
        let historic: Option<(i64, String)> = tx
            .query_row(
                "SELECT id,payload FROM skill_history WHERE build_id=?1 ORDER BY id DESC LIMIT 1",
                [b.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (row, prior) = historic.ok_or("No skill edit to undo.")?;
        let old = pinned_payload(&prior)?;
        let mut next = current.clone();
        next["gems"] = old["gems"].clone();
        if let Some(edits) = old.get(gem_picker::KEY) {
            next[gem_picker::KEY] = edits.clone();
        } else {
            next.as_object_mut().unwrap().remove(gem_picker::KEY);
        }
        rolls::validate(&next)?;
        if tx.execute(
            "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
            params![next.to_string(), b.id, current.to_string()],
        )? != 1
        {
            return Err("This plan changed in another window. Reopen before undoing.".into());
        }
        tx.execute("DELETE FROM skill_history WHERE id=?1", [row])?;
        tx.commit()?;
        let mut b = b.clone();
        b.payload = Some(next);
        Ok(b)
    }
    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        if id == 0
            || self.db.execute(
                "UPDATE builds SET name=?1 WHERE id=?2",
                params![clean_name(name)?, id],
            )? != 1
        {
            return Err("This build cannot be renamed.".into());
        }
        Ok(())
    }
    pub fn archive(&self, id: i64, archived: bool) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        self.archive_on(&tx, id, archived, true)?;
        tx.commit()?;
        Ok(())
    }
    fn archive_on(
        &self,
        tx: &Connection,
        id: i64,
        archived: bool,
        allow_active: bool,
    ) -> Result<()> {
        if id == 0 {
            return Err("The bundled build cannot be archived.".into());
        }
        if archived && !allow_active && self.active()? == id {
            return Err(
                "Select another build explicitly before archiving the active build.".into(),
            );
        }
        if tx.execute(
            "UPDATE builds SET archived=?1 WHERE id=?2",
            params![archived, id],
        )? != 1
        {
            return Err("Build not found.".into());
        }
        if archived {
            tx.execute(
                "UPDATE preferences SET active=?2 WHERE id=1 AND active=?1",
                params![id, self.fallback_id()?],
            )?;
        }
        Ok(())
    }
}
pub fn read_backup_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    if !std::fs::metadata(path)?.is_file() {
        return Err("Select a regular local backup file.".into());
    }
    let f = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    f.take((MAX_BACKUP + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BACKUP {
        return Err("Build backup exceeds the 2 MB limit.".into());
    }
    Ok(bytes)
}
pub fn write_backup_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or("No backup destination directory.")?;
    let tag = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".demon-backup-{}-{tag}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let saved = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)
    })();
    if saved.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    Ok(saved?)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample_reference() -> Value {
        json!({
            "schema": 1, "kind": "external-reference", "source_format": "ggg-json",
            "catalog": DATASET, "tree_revision": TREE, "level": null,
            "items": [], "gems": [], "tree": [], "reference": {}
        })
    }

    #[test]
    fn exact_reference_bytes_deduplicate_across_windows_and_preserve_backups() {
        let folder = std::env::temp_dir().join(format!(
            "demon-ref-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&folder).unwrap();
        let db_path = folder.join("guide.sqlite");
        let store = Store::open(&db_path).unwrap();
        // A v5 backup without the original bytes remains supported, but no
        // fingerprint is invented from the transformed reference payload.
        let legacy = json!({
            "schema": 5, "kind": BACKUP_KIND, "catalog": DATASET, "tree_revision": TREE,
            "profile": {
                "name": "Legacy guide", "class": "Witch", "ascendancy": "Infernalist",
                "snapshot": sample_reference(), "route_draft": null, "socket_worksheet": null,
                "workspace": null, "campaign": null
            }
        });
        let legacy = store
            .import_backup(&serde_json::to_vec(&legacy).unwrap())
            .unwrap();
        assert!(legacy.model(Value::Null)["source_sha256"].is_null());
        store.select(legacy.id).unwrap();

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let join = (0..2)
            .map(|i| {
                let path = db_path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let other = Store::open(&path).unwrap();
                    barrier.wait();
                    other
                        .create_reference(
                            &format!("Guide {i}"),
                            "Witch",
                            "Infernalist",
                            sample_reference(),
                            b"abc",
                        )
                        .unwrap()
                })
            })
            .collect::<Vec<_>>();
        let results = join
            .into_iter()
            .map(|j| j.join().unwrap())
            .collect::<Vec<_>>();
        let [one, two] = &results[..] else {
            panic!("expected two imports")
        };
        let (created, duplicate) = match (one, two) {
            (
                ReferenceImport::Created(b),
                ReferenceImport::AlreadyImported {
                    name,
                    archived: false,
                },
            )
            | (
                ReferenceImport::AlreadyImported {
                    name,
                    archived: false,
                },
                ReferenceImport::Created(b),
            ) => (b, name),
            other => panic!("expected one import and one duplicate: {other:?}"),
        };
        assert_eq!(&created.name, duplicate);
        assert_eq!(
            created.model(Value::Null)["source_sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(store.active().unwrap(), legacy.id);
        assert_eq!(store.list().unwrap().len(), 3); // original, legacy, newly imported
        assert!(matches!(
            store
                .create_reference(
                    "Different bytes",
                    "Witch",
                    "Infernalist",
                    sample_reference(),
                    b"abc "
                )
                .unwrap(),
            ReferenceImport::Created(_)
        ));

        // Explicit copying/export/import still works, independent of guide dedup.
        let backup = store.export_backup(created.id).unwrap();
        let copy = store.import_backup(&backup).unwrap();
        assert_ne!(copy.id, created.id);
        assert_eq!(
            copy.model(Value::Null)["source_sha256"],
            created.model(Value::Null)["source_sha256"]
        );
        assert_eq!(store.active().unwrap(), legacy.id);
        drop(store);
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn concurrent_legacy_open_migrates_once() {
        let folder = std::env::temp_dir().join(format!("demon-migrate-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let db_path = folder.join("v2.sqlite");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE builds(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL,class TEXT NOT NULL,ascendancy TEXT NOT NULL,
               snapshot INTEGER NOT NULL,archived INTEGER NOT NULL,dataset TEXT NOT NULL,tree TEXT NOT NULL,payload TEXT);
               CREATE TABLE preferences(id INTEGER PRIMARY KEY,active INTEGER NOT NULL);
               INSERT INTO preferences VALUES(1,0);
               PRAGMA user_version=2;").unwrap();
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let joins = (0..4)
            .map(|i| {
                let p = db_path.clone();
                let b = barrier.clone();
                std::thread::spawn(move || {
                    b.wait();
                    let s = Store::open(&p).unwrap();
                    s.create(&format!("Build {i}"), "Witch", "Infernalist", false)
                        .unwrap();
                })
            })
            .collect::<Vec<_>>();
        for j in joins {
            j.join().unwrap();
        }
        let s = Store::open(&db_path).unwrap();
        assert_eq!(s.list().unwrap().len(), 5);
        assert_eq!(
            s.db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            11
        );
        drop(s);
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn builtin_gem_edits_migrate_persist_in_place_and_reset_without_new_builds() {
        let folder =
            std::env::temp_dir().join(format!("magus-builtin-gem-v9-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let db_path = folder.join("v8.sqlite");
        let seed = Build::original().model(calc::planned());
        {
            let store = Store::open(&db_path).unwrap();
            let copy = store
                .duplicate(&Build::original(), "Existing copy")
                .unwrap();
            assert_ne!(copy.id, 0);
            store
                .db
                .execute_batch("DROP TABLE builtin_gem_edits; DROP TABLE captured_gem_edits; ALTER TABLE preferences DROP COLUMN builtin_visible; PRAGMA user_version=8;")
                .unwrap();
        }
        let status = gem_picker::Target {
            group: 0,
            socket: Some(4),
        };
        let efficiency = "Metadata/Items/Gems/SupportGemInspirationTwo";
        {
            let store = Store::open(&db_path).unwrap();
            let source = store.builtin_plan().unwrap();
            let changed = store
                .edit_gem(&source, status, Some(efficiency), 20)
                .unwrap();
            assert_eq!(changed.id, 0);
            assert_eq!(store.active().unwrap(), 0);
            assert_eq!(store.list().unwrap().len(), 2);
            assert!(
                store
                    .edit_gem(&source, status, Some(efficiency), 20)
                    .is_err()
            );
            assert!(store.reset_builtin_gems(&source).is_err());
        }
        {
            let store = Store::open(&db_path).unwrap();
            let current = store.builtin_plan().unwrap();
            let v = current.model(calc::planned());
            assert_eq!(v["gems"][0]["links"][4]["id"], efficiency);
            assert_eq!(v["items"], seed["items"]);
            assert_eq!(v["tree"], seed["tree"]);
            assert_eq!(v["gems"][1], seed["gems"][1]);
            assert_eq!(Build::original().model(calc::planned()), seed);
            let existing = store
                .list()
                .unwrap()
                .into_iter()
                .find(|b| b.name == "Existing copy")
                .unwrap()
                .model(calc::planned());
            assert_eq!(existing["gems"], seed["gems"]);
            let exported = store.export_backup(0).unwrap();
            let imported = Store::memory()
                .unwrap()
                .import_backup(&exported)
                .unwrap()
                .model(calc::planned());
            assert_eq!(imported["gems"], v["gems"]);
            let copy = store
                .duplicate(&current, "Deliberate copy")
                .unwrap()
                .model(calc::planned());
            assert_eq!(copy["gems"], v["gems"]);
            store.reset_builtin_gems(&current).unwrap();
            assert_eq!(store.builtin_plan().unwrap().model(calc::planned()), seed);
            assert_eq!(store.active().unwrap(), 0);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn planned_skill_and_gear_undo_are_scope_independent() {
        let db = Store::memory().unwrap();
        let original = db
            .create("Fixture edit", "Witch", "Infernalist", true)
            .unwrap();
        let core = original.payload.as_ref().unwrap();
        let base = calc::evaluate(core).unwrap();
        let wand = db
            .gear_options(&original)
            .unwrap()
            .into_iter()
            .find(|f| f.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let gear = db
            .set_roll(&original, &wand.slot, &wand.modifier, wand.field, 52)
            .unwrap();
        let skills = db
            .set_entangle(
                &gear,
                skill_edits::Settings {
                    level: 20,
                    support: skill_edits::EntangleSupport::EfficiencyTwo,
                },
            )
            .unwrap();
        let current = skills.payload.as_ref().unwrap();
        assert!(calc::evaluate(current).unwrap().mana_per_second < base.mana_per_second);
        assert!(
            db.set_entangle(
                &gear,
                skill_edits::Settings {
                    level: 19,
                    support: skill_edits::EntangleSupport::EfficiencyTwo
                }
            )
            .is_err()
        );
        let reverted_gear = db.undo_roll(&skills).unwrap();
        assert_eq!(
            reverted_gear.payload.as_ref().unwrap()["items"],
            core["items"]
        );
        assert_eq!(
            reverted_gear.payload.as_ref().unwrap()["gems"],
            current["gems"]
        );
        let edited_again = db
            .set_roll(&reverted_gear, &wand.slot, &wand.modifier, wand.field, 52)
            .unwrap();
        let undone = db.undo_entangle(&edited_again).unwrap();
        assert_eq!(undone.payload.as_ref().unwrap()["items"], current["items"]);
        assert_eq!(undone.payload.as_ref().unwrap()["gems"], core["gems"]);
        let mut bad = undone.payload.unwrap();
        bad["gems"][0]["links"][4]["stat"][0] = json!("Made up bonus");
        assert!(rolls::validate(&bad).is_err());
    }
    #[test]
    fn builtin_campaign_overlay_persists_but_hidden_example_cannot_be_written() {
        let path = std::env::temp_dir().join(format!(
            "demon-builtin-campaign-{}.sqlite",
            std::process::id()
        ));
        let campaign = calc::campaign::set(
            &calc::campaign::empty(&Store::campaign_id(0)).unwrap(),
            "draught",
            calc::campaign::State::Claimed("clarity"),
        )
        .unwrap();
        {
            let store = Store::open(&path).unwrap();
            let original = store.builtin_plan().unwrap();
            assert_eq!(store.save_campaign(&original, 0, &campaign).unwrap(), 1);
            assert!(store.save_campaign(&original, 0, &campaign).is_err());
            assert_eq!(store.list().unwrap().len(), 1);
        }
        {
            let store = Store::open(&path).unwrap();
            let original = store.builtin_plan().unwrap();
            assert_eq!(store.load_campaign(0).unwrap(), Some((1, campaign.clone())));
            assert_eq!(
                original.model(calc::planned()),
                Build::original().model(calc::planned())
            );
            store.delete(0).unwrap();
            assert!(store.save_campaign(&original, 0, &campaign).is_err());
            assert!(store.load_campaign(0).unwrap().is_none());
            store.restore_example().unwrap();
            assert!(store.load_campaign(0).unwrap().is_none());
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn campaign_portable_rebinds_only_to_new_workspace() {
        let db = Store::memory().unwrap();
        let a = db.create("Original", "Witch", "Infernalist", true).unwrap();
        let ledger = calc::campaign::empty(&Store::campaign_id(a.id)).unwrap();
        assert_eq!(db.save_campaign(&a, 0, &ledger).unwrap(), 1);
        assert!(db.save_campaign(&a, 0, &ledger).is_err());
        assert_eq!(db.load_campaign(a.id).unwrap(), Some((1, ledger.clone())));
        let b = db.duplicate(&a, "Sibling").unwrap();
        assert_eq!(
            db.load_campaign(b.id).unwrap().unwrap().1["character_id"],
            Store::campaign_id(b.id)
        );
        let c = db.import_backup(&db.export_backup(a.id).unwrap()).unwrap();
        assert_eq!(
            db.load_campaign(c.id).unwrap().unwrap().1["character_id"],
            Store::campaign_id(c.id)
        );
        assert!(db.save_campaign(&c, 1, &ledger).is_err());
        assert_eq!(db.active().unwrap(), 0);
    }
    #[test]
    fn snapshot_my_loadout_stays_independent_through_backup_and_deletion() {
        let db = Store::memory().unwrap();
        let data = catalog::default_release();
        let r = drafts::Catalog::new(&data);
        let seed = calc::planned();
        let original = db.builtin_plan().unwrap().model(seed.clone());
        assert_eq!(db.active().unwrap(), 0);
        let w = drafts::Workspace {
            level: Some(40),
            loadout: loadout::Draft::default()
                .equip(
                    loadout::Slot::MainHand,
                    Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
                    &r,
                )
                .unwrap(),
            ..Default::default()
        };
        assert_eq!(db.save_workspace(0, 0, &w, &data).unwrap(), 1);
        assert!(db.save_workspace(0, 0, &w, &data).is_err());
        let forbidden = drafts::Workspace {
            loadout: w
                .loadout
                .set_skill_group(0, "Metadata/Items/Gem/SkillGemEntangle", &r)
                .unwrap(),
            ..w.clone()
        };
        assert!(db.save_workspace(0, 1, &forbidden, &data).is_err());
        let invalid_level = drafts::Workspace {
            level: Some(101),
            ..w.clone()
        };
        assert!(db.save_workspace(0, 1, &invalid_level, &data).is_err());
        assert_eq!(db.builtin_plan().unwrap().model(seed.clone()), original);
        assert_eq!(db.load_workspace(0, &data).unwrap(), Some((1, w.clone())));
        let raw = db.export_backup(0).unwrap();
        let restored = db.import_backup(&raw).unwrap();
        assert!(restored.snapshot);
        assert_eq!(db.active().unwrap(), 0);
        assert_eq!(
            db.load_workspace(restored.id, &data).unwrap(),
            Some((1, w.clone()))
        );
        assert!(db.save_workspace(restored.id, 1, &w, &data).is_err());
        let mut bad: Value = serde_json::from_slice(&raw).unwrap();
        bad["profile"]["workspace"] = forbidden.to_json();
        assert!(
            db.import_backup(&serde_json::to_vec(&bad).unwrap())
                .is_err()
        );
        let sibling = db
            .duplicate(&db.builtin_plan().unwrap(), "Independent copy")
            .unwrap();
        assert_eq!(
            db.load_workspace(sibling.id, &data).unwrap(),
            Some((1, w.clone()))
        );
        db.select(restored.id).unwrap();
        assert!(db.save_workspace(0, 1, &w, &data).is_err());
        assert_eq!(
            db.save_workspace(restored.id, 1, &drafts::Workspace::default(), &data)
                .unwrap(),
            2
        );
        assert_eq!(db.load_workspace(0, &data).unwrap(), Some((1, w.clone())));
        db.archive(restored.id, true).unwrap();
        assert!(db.save_workspace(restored.id, 2, &w, &data).is_err());
        db.delete(0).unwrap();
        assert!(db.load_workspace(0, &data).unwrap().is_none());
        assert!(db.save_workspace(0, 0, &w, &data).is_err());
        db.restore_example().unwrap();
        assert!(db.load_workspace(0, &data).unwrap().is_none());
        assert_eq!(db.builtin_plan().unwrap().model(seed), original);
        assert_eq!(db.load_workspace(sibling.id, &data).unwrap(), Some((1, w)));
    }
    #[test]
    fn exact_spectre_binding_is_validated_scoped_and_portable() {
        let db = Store::memory().unwrap();
        let data = catalog::default_release();
        let r = drafts::Catalog::new(&data);
        let source = db
            .create("Monster plan", "Ranger", "Pathfinder", false)
            .unwrap();
        let other = db.create("Unbound", "Witch", "Infernalist", false).unwrap();
        let beasts = catalog::spectres::load().unwrap();
        let row = beasts.search("Plague Harvester", None, catalog::spectres::Order::Name)[0];
        let other_row = beasts.search("Sea-tribe Caster", None, catalog::spectres::Order::Name)[0];
        let mut w = drafts::Workspace::default();
        assert!(w.set_bound_spectre(Some(&row.id)).is_err());
        w.place_skill(0, drafts::BIND_SPECTRE, &r).unwrap();
        assert!(w.set_bound_spectre(Some(&row.name)).is_err());
        assert_eq!(w.to_json()["schema"], 1);
        w.set_bound_spectre(Some(&row.id)).unwrap();
        assert_eq!(w.to_json()["schema"], 6);
        assert!(w.to_json()["item_sockets"].as_array().unwrap().is_empty());
        assert_eq!(db.save_workspace(source.id, 0, &w, &data).unwrap(), 1);
        let raw = db.export_backup(source.id).unwrap();
        let imported = db.import_backup_at(&raw, &data).unwrap();
        assert_eq!(db.load_workspace(imported.id, &data).unwrap().unwrap().1, w);
        let mut forged = w.to_json();
        forged["bound_spectre"] = json!("Made up");
        assert!(drafts::Workspace::from_json(&forged, &data).is_err());
        let mut orphan = w.to_json();
        orphan["loadout"] = loadout::Draft::default().to_json();
        assert!(drafts::Workspace::from_json(&orphan, &data).is_err());
        w.set_bound_spectre(Some(&other_row.id)).unwrap();
        assert_eq!(w.bound_spectre(), Some(other_row.id.as_str()));
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &r)
            .unwrap();
        assert_eq!(w.bound_spectre(), None);
        w.place_skill(0, drafts::BIND_SPECTRE, &r).unwrap();
        w.set_bound_spectre(Some(&row.id)).unwrap();
        w.remove_skill(0, &r).unwrap();
        assert_eq!(w.bound_spectre(), None);
        assert_eq!(db.load_workspace(other.id, &data).unwrap(), None);
    }

    #[test]
    fn exact_workspace_backup_and_duplicate_do_not_overwrite_existing() {
        let db = Store::memory().unwrap();
        let data = catalog::default_release();
        let r = drafts::Catalog::new(&data);
        let a = db.create("Archer", "Witch", "Infernalist", false).unwrap();
        let other = db.create("Other", "Druid", "Oracle", false).unwrap();
        db.select(other.id).unwrap();
        let loadout = loadout::Draft::default()
            .equip(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
                &r,
            )
            .unwrap();
        let w = drafts::Workspace {
            level: Some(40),
            loadout,
            ..Default::default()
        };
        assert_eq!(db.save_workspace(a.id, 0, &w, &data).unwrap(), 1);
        assert!(db.save_workspace(a.id, 0, &w, &data).is_err());
        let clone = db.duplicate(&a, "Sibling").unwrap();
        assert_eq!(
            db.load_workspace(clone.id, &data).unwrap(),
            Some((1, w.clone()))
        );
        let raw = db.export_backup(a.id).unwrap();
        let c = db.import_backup(&raw).unwrap();
        assert_eq!(db.load_workspace(c.id, &data).unwrap(), Some((1, w)));
        assert!(db.load_workspace(other.id, &data).unwrap().is_none());
        assert_eq!(db.active().unwrap(), other.id);
        let mut bad: Value = serde_json::from_slice(&raw).unwrap();
        bad["profile"]["workspace"]["level"] = json!(101);
        assert!(
            db.import_backup(&serde_json::to_vec(&bad).unwrap())
                .is_err()
        );
        assert_eq!(db.active().unwrap(), other.id);
    }
    #[test]
    fn native_socket_worksheet_roundtrip_validates_and_never_touches_other_profiles() {
        let db = Store::memory().unwrap();
        let data = catalog::default_release();
        let draft = json!({"schema":1,"slots":{"boots":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneColdGreater"},{"state":"empty"}]}});
        let a = db.create("Source", "Witch", "Infernalist", true).unwrap();
        let untouched = db
            .create("Unchanged", "Witch", "Infernalist", true)
            .unwrap();
        db.select(untouched.id).unwrap();
        assert_eq!(db.save_worksheet(a.id, 0, &draft, &data).unwrap(), 1);
        assert!(db.save_worksheet(a.id, 0, &draft, &data).is_err());
        assert_eq!(db.load_worksheet(untouched.id).unwrap(), None);
        let out = db.export_backup(a.id).unwrap();
        let b = db.import_backup(&out).unwrap();
        assert_eq!(db.load_worksheet(b.id).unwrap(), Some((1, draft.clone())));
        let c = db.duplicate(&a, "Duplicate").unwrap();
        assert_eq!(db.load_worksheet(c.id).unwrap(), Some((1, draft)));
        assert_eq!(db.active().unwrap(), untouched.id);
        let mut bad: Value = serde_json::from_slice(&out).unwrap();
        bad["profile"]["socket_worksheet"]["slots"]["boots"][0]["id"] =
            json!("Metadata/Items/SoulCores/TalismanMonkey");
        assert!(
            db.import_backup(&serde_json::to_vec(&bad).unwrap())
                .is_err()
        );
    }
    #[test]
    fn backup_and_duplicate_preserve_route_without_accepting_invalid_graphs() {
        let db = Store::memory().unwrap();
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let graph = passives::RouteGraph::new(&data, "Witch").unwrap();
        let on = graph
            .set_budget(&passives::RouteState::default(), 10)
            .unwrap();
        let live = data
            .nodes
            .iter()
            .find_map(|n| graph.toggle(&on, &n.id).ok())
            .unwrap();
        let a = db.create("Source", "Witch", "Infernalist", false).unwrap();
        db.select(a.id).unwrap();
        let draft = live.to_json();
        db.save_route(a.id, 0, &draft).unwrap();
        let c = db.duplicate(&a, "Copy").unwrap();
        assert_eq!(db.load_route(c.id).unwrap(), Some((1, draft.clone())));
        let out = db.export_backup(a.id).unwrap();
        let b = db.import_backup(&out).unwrap();
        assert_ne!(b.id, a.id);
        assert_eq!(db.load_route(b.id).unwrap(), Some((1, draft)));
        assert_eq!(db.active().unwrap(), a.id);
        let mut tampered: Value = serde_json::from_slice(&out).unwrap();
        tampered["profile"]["route_draft"]["allocated"] = json!([graph.root()]);
        let initial = db.list().unwrap().len();
        assert!(
            db.import_backup(&serde_json::to_vec(&tampered).unwrap())
                .is_err()
        );
        assert_eq!(db.list().unwrap().len(), initial);
        assert_eq!(db.active().unwrap(), a.id);
        tampered["schema"] = json!(1);
        tampered["profile"]
            .as_object_mut()
            .unwrap()
            .remove("route_draft");
        let v1 = db
            .import_backup(&serde_json::to_vec(&tampered).unwrap())
            .unwrap();
        assert!(db.load_route(v1.id).unwrap().is_none());
    }
    #[test]
    fn tree_drafts_are_isolated_and_revision_checked() {
        let db = Store::memory().unwrap();
        let a = db.create("A", "Warrior", "", false).unwrap();
        let b = db.create("B", "Monk", "", false).unwrap();
        let value = json!({"budget":2,"allocated":[]});
        assert_eq!(db.save_route(a.id, 0, &value).unwrap(), 1);
        assert!(db.save_route(a.id, 0, &value).is_err());
        assert_eq!(db.load_route(a.id).unwrap(), Some((1, value.clone())));
        assert_eq!(db.load_route(b.id).unwrap(), None);
        assert!(
            db.save_route(b.id, 0, &json!({"budget":1,"allocated":["1","2"]}))
                .is_err()
        );
        assert!(
            db.save_route(0, 0, &json!({"budget":2,"allocated":["123"]}))
                .is_err()
        );
        assert_eq!(db.load_route(0).unwrap(), None);
        db.archive(a.id, true).unwrap();
        assert!(db.save_route(a.id, 1, &value).is_err());
    }
    #[test]
    fn exact_roll_scope_backup_and_undo() {
        let db = Store::memory().unwrap();
        let base = db.create("Roll QA", "Witch", "Infernalist", true).unwrap();
        let found = db
            .gear_options(&base)
            .unwrap()
            .into_iter()
            .find(|f| f.modifier == "MoreSpellDamageOnWeapon8")
            .unwrap();
        assert_eq!(
            (found.slot.as_str(), found.min, found.max, found.current),
            ("main", 52, 57, 57)
        );
        assert!(
            db.set_roll(&base, "off", &found.modifier, found.field, 52)
                .is_err()
        );
        assert!(
            db.set_roll(&base, "main", &found.modifier, found.field, 51)
                .is_err()
        );
        let lower = db
            .set_roll(&base, "main", &found.modifier, found.field, 52)
            .unwrap();
        assert!(
            db.set_roll(&base, "main", &found.modifier, found.field, 53)
                .is_err()
        );
        assert!(
            lower.model(json!({}))["items"][0]["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|line| line.as_str() == Some("52% more Spell Damage"))
        );
        let copy = db
            .import_backup(&db.export_backup(lower.id).unwrap())
            .unwrap();
        assert_eq!(copy.payload, lower.payload);
        assert!(db.undo_roll(&copy).is_err());
        assert_eq!(db.undo_roll(&lower).unwrap().payload, base.payload);
    }
    #[test]
    fn native_backup_rejects_duplicate_fields_before_creating_build() {
        let db = Store::memory().unwrap();
        let exported = db.export_backup(0).unwrap();
        let text = std::str::from_utf8(&exported).unwrap();
        let duplicate = text.replacen('{', "{\"kind\":\"forged\",", 1);
        assert!(db.import_backup(duplicate.as_bytes()).is_err());
        let nested = text.replacen("\"profile\": {", "\"profile\": {\"name\":\"forged\",", 1);
        assert_ne!(nested, text);
        assert!(db.import_backup(nested.as_bytes()).is_err());
        assert_eq!(db.list().unwrap().len(), 1);
    }
    #[test]
    fn backup_roundtrip_isolated_and_fails_closed() {
        let db = Store::memory().unwrap();
        let normal = db
            .create("Oracle sandbox", "Druid", "Oracle", false)
            .unwrap();
        db.select(normal.id).unwrap();
        let clean = db.export_backup(0).unwrap();
        let copy = db.import_backup(&clean).unwrap();
        assert_ne!(copy.id, 0);
        assert_eq!(copy.model(json!({}))["items"].as_array().unwrap().len(), 15);
        assert_eq!(db.active().unwrap(), normal.id);
        let empty = db
            .import_backup(&db.export_backup(normal.id).unwrap())
            .unwrap();
        assert_eq!(empty.class, "Druid");
        assert_eq!(empty.model(json!({}))["items"], json!([]));
        let mut tamper: Value = serde_json::from_slice(&clean).unwrap();
        tamper["profile"]["snapshot"]["items"][0]["stats"][0][1] = json!(12);
        assert!(
            db.import_backup(&serde_json::to_vec(&tamper).unwrap())
                .is_err()
        );
        assert!(db.import_backup(b"[]").is_err());
        assert!(db.import_backup(&vec![0; MAX_BACKUP + 1]).is_err());
        assert_eq!(db.list().unwrap().len(), 4);
    }
    #[test]
    fn class_validation_and_workspace_isolation() {
        let db = Store::memory().unwrap();
        assert_eq!(CLASSES_BY_NAME.len(), 10);
        assert!(db.create("Bad", "Warrior", "Infernalist", false).is_err());
        let build = db
            .create("Oracle sandbox", "Druid", "Oracle", false)
            .unwrap();
        let dup = db
            .create("Demon Magus copy", "Witch", "Infernalist", true)
            .unwrap();
        assert_eq!(build.model(json!({"items":[1]}))["items"], json!([]));
        assert_eq!(
            dup.model(json!({"items":[1]}))["items"]
                .as_array()
                .unwrap()
                .len(),
            15
        );
        let copy = db.duplicate(&dup, "second copy").unwrap();
        assert_eq!(
            copy.model(json!({}))["items"],
            dup.model(json!({}))["items"]
        );
        db.select(build.id).unwrap();
        assert_eq!(db.active().unwrap(), build.id);
        db.rename(build.id, "Leveling").unwrap();
        db.archive(build.id, true).unwrap();
        assert_eq!(db.active().unwrap(), 0);
        assert!(db.select(build.id).is_err());
        db.archive(build.id, false).unwrap();
        db.select(build.id).unwrap();
        assert!(db.archive(0, true).is_err());
        assert!(db.rename(0, "Changed").is_err());
    }
    #[test]
    fn durable_selection_and_no_overwrite_on_unknown_version() {
        let p = std::env::temp_dir().join(format!("native-builds-test-{}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        let f = p.join("builds.sqlite");
        let id = {
            let s = Store::open(&f).unwrap();
            let b = s.create("New tree", "Monk", "Invoker", false).unwrap();
            s.select(b.id).unwrap();
            b.id
        };
        assert_eq!(Store::open(&f).unwrap().active().unwrap(), id);
        {
            let c = Connection::open(&f).unwrap();
            c.execute_batch("PRAGMA user_version=99").unwrap();
        }
        let before = std::fs::read(&f).unwrap();
        assert!(Store::open(&f).is_err());
        assert_eq!(std::fs::read(&f).unwrap(), before);
        std::fs::remove_dir_all(p).unwrap();
    }
}

pub mod drafts;

pub mod skill_edits;

pub mod socket_projection;

pub mod calculation_snapshot;
