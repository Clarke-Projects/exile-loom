//! An explicitly granted, SQLite-backed editor copy. A repository handle is
//! never translated into a caller-selected filesystem path.
use crate::Store;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const HANDLE: &str = "managed-filter";
pub(crate) const MAX_BYTES: usize = crate::filter_proposals::MAX_BYTES;

#[derive(Clone)]
pub(crate) struct CopyState {
    pub grant: String,
    pub revision: i64,
    pub text: String,
}
/// A protocol read or submission never creates/migrates the app database.
pub fn open_reader(path: &std::path::Path) -> crate::Result<Store> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(std::time::Duration::from_secs(2))?;
    Ok(Store { db })
}
fn tx(store: &Store) -> crate::Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(
        &store.db,
        TransactionBehavior::Immediate,
    )?)
}
fn setup(db: &Connection) -> crate::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS managed_filter_copy (
             singleton INTEGER PRIMARY KEY CHECK(singleton=0), grant_id TEXT NOT NULL,
             revision INTEGER NOT NULL, source TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS managed_filter_receipts (
             proposal_id TEXT PRIMARY KEY NOT NULL, summary TEXT NOT NULL, previous_source TEXT NOT NULL);",
    )?;
    Ok(())
}
fn table_exists(db: &Connection, table: &str) -> crate::Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
        [table],
        |row| row.get(0),
    )?)
}
fn load(db: &Connection) -> crate::Result<Option<CopyState>> {
    if !table_exists(db, "managed_filter_copy")? {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT grant_id,revision,source FROM managed_filter_copy WHERE singleton=0",
            [],
            |r| {
                Ok(CopyState {
                    grant: r.get(0)?,
                    revision: r.get(1)?,
                    text: r.get(2)?,
                })
            },
        )
        .optional()?)
}
fn checked(text: &str) -> crate::Result<()> {
    if text.len() > MAX_BYTES || text.contains('\0') {
        return Err("The managed filter must be bounded UTF-8 filter text.".into());
    }
    Ok(())
}
/// Only native owner actions call this. MCP has no grant or revoke operation.
pub fn grant_copy(store: &Store, text: &str) -> crate::Result<()> {
    checked(text)?;
    if text.trim().is_empty() {
        return Err("Open or enter filter rules before granting a copy.".into());
    }
    let transaction = tx(store)?;
    setup(&transaction)?;
    let grant = crate::filter_proposals::make_id();
    transaction.execute(
        "INSERT INTO managed_filter_copy VALUES(0,?1,1,?2)
         ON CONFLICT(singleton) DO UPDATE SET grant_id=excluded.grant_id,revision=1,source=excluded.source",
        params![grant,text],
    )?;
    transaction.commit()?;
    Ok(())
}
pub fn revoke_copy(store: &Store) -> crate::Result<()> {
    let transaction = tx(store)?;
    if table_exists(&transaction, "managed_filter_copy")? {
        transaction.execute("DELETE FROM managed_filter_copy WHERE singleton=0", [])?;
    }
    transaction.commit()?;
    Ok(())
}
pub fn editor_copy(store: &Store) -> crate::Result<Option<String>> {
    Ok(load(&store.db)?.map(|s| s.text))
}
pub(crate) fn require_target(store: &Store, handle: &str) -> crate::Result<CopyState> {
    if handle != HANDLE {
        return Err("Unknown filter target. Only the exact managed-filter handle is supported; paths are not accepted.".into());
    }
    load(&store.db)?.ok_or_else(|| {
        "No MCP filter copy is granted. Select Grant MCP copy in Loot Filters first.".into()
    })
}
impl CopyState {
    pub fn fingerprint(&self) -> String {
        format!("{:x}", Sha256::digest(self.text.as_bytes()))
    }
}
pub(crate) fn receipt(db: &Connection, id: &str) -> crate::Result<Option<Value>> {
    if !table_exists(db, "managed_filter_receipts")? {
        return Ok(None);
    }
    let summary: Option<String> = db
        .query_row(
            "SELECT summary FROM managed_filter_receipts WHERE proposal_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    summary.map(|s| Ok(serde_json::from_str(&s)?)).transpose()
}
pub(crate) fn apply_approved(store: &Store, id: &str, doc: &Value) -> crate::Result<Value> {
    if doc["target"] != HANDLE
        || doc["status"] != "approved"
        || doc["kind"] != "filter"
        || doc["id"] != id
    {
        return Err(
            "Only an approved proposal for the managed filter handle can be applied.".into(),
        );
    }
    let transaction = tx(store)?;
    if let Some(record) = receipt(&transaction, id)? {
        return Ok(record);
    }
    let current = load(&transaction)?.ok_or("The filter grant no longer exists.")?;
    if doc["base_grant"].as_str() != Some(&current.grant)
        || doc["base_revision"].as_i64() != Some(current.revision)
        || doc["base_sha256"].as_str() != Some(&current.fingerprint())
    {
        return Err("The approved filter proposal is stale: the copy was changed or the grant was replaced.".into());
    }
    let next = doc["text"]
        .as_str()
        .ok_or("The proposal has no replacement text.")?;
    checked(next)?;
    if crate::filter_proposals::validate_filter_text(next)["valid"] != true {
        return Err(
            "The approved filter replacement does not pass local syntax validation.".into(),
        );
    }
    let new_rev = current
        .revision
        .checked_add(1)
        .ok_or("Managed filter revision exhausted.")?;
    transaction.execute(
        "UPDATE managed_filter_copy SET source=?1,revision=?2 WHERE singleton=0",
        params![next, new_rev],
    )?;
    let summary = json!({"target": HANDLE, "revision": new_rev, "bytes": next.len(), "previous_bytes": current.text.len(), "backup": "managed copy history; filesystem unchanged"});
    transaction.execute(
        "INSERT INTO managed_filter_receipts VALUES(?1,?2,?3)",
        params![id, summary.to_string(), current.text],
    )?;
    transaction.commit()?;
    Ok(summary)
}
