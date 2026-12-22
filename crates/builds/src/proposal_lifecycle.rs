//! Reviewed build-directory lifecycle operations. Exactly one lifecycle command
//! per proposal, pinned to the full portable build state including capture and
//! observations. No permanent deletion or filesystem paths are accepted.
use crate::{Build, Result, Store, clean_name};
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const OPS: &[&str] = &["duplicate_build", "archive_build", "restore_build"];
pub fn is_operation(op: &Value) -> bool {
    op["op"].as_str().is_some_and(|name| OPS.contains(&name))
}

fn decode(op: &Value) -> Result<(&str, &str, Option<String>)> {
    let o = op
        .as_object()
        .ok_or("Expected a build lifecycle operation object.")?;
    let name = op["op"]
        .as_str()
        .filter(|n| OPS.contains(n))
        .ok_or("Unknown build lifecycle operation.")?;
    let hash = op["state_sha"]
        .as_str()
        .filter(|h| {
            h.len() == 64
                && h.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or("Expected the exact lowercase lifecycle_sha from the current build read.")?;
    let new_name = if name == "duplicate_build" {
        if o.len() != 3 {
            return Err("Duplicate operation expects state_sha and name only.".into());
        }
        Some(clean_name(
            op["name"].as_str().ok_or("Expected duplicate name.")?,
        )?)
    } else {
        if o.len() != 2 {
            return Err("Archive and restore accept only state_sha.".into());
        }
        None
    };
    Ok((name, hash, new_name))
}
pub fn parse(op: &Value) -> Result<Value> {
    let (_, _, name) = decode(op)?;
    let mut op = op.clone();
    if let Some(name) = name {
        op["name"] = json!(name);
    }
    Ok(op)
}

/// Canonical digest of the local ID, archive flag and exact native portable
/// snapshot. Portable export contains capture, workspace/gear, skills, route,
/// campaign, worksheet and readings; it excludes Undo history by design.
fn digest(store: &Store, tx: &Connection, id: i64) -> Result<String> {
    let current = store
        .list()?
        .into_iter()
        .find(|f| f.id == id)
        .ok_or("Build not found.")?;
    let mut hash = Sha256::new();
    hash.update(b"exile-loom-lifecycle-v1\0");
    hash.update(id.to_le_bytes());
    hash.update([u8::from(current.archived)]);
    hash.update(store.export_backup_on(tx, id)?);
    Ok(format!("{:x}", hash.finalize()))
}
/// Read under one DB read transaction (standalone read endpoint).
pub fn state_sha(store: &Store, id: i64) -> Result<String> {
    if !store.db.is_autocommit() {
        return digest(store, &store.db, id);
    }
    let tx = store.db.unchecked_transaction()?;
    let digest = digest(store, &tx, id)?;
    tx.commit()?;
    Ok(digest)
}
fn validate_on(store: &Store, tx: &Connection, build: &Build, op: &Value) -> Result<()> {
    let (name, expected, _) = decode(op)?;
    let current = store
        .list()?
        .into_iter()
        .find(|f| f.id == build.id)
        .ok_or("Build not found.")?;
    if expected != digest(store, tx, build.id)? {
        return Err(
            "Build state changed since the lifecycle proposal was prepared; re-read lifecycle_sha."
                .into(),
        );
    }
    match name {
        "archive_build" if current.id == 0 || current.archived => {
            Err("Only an unarchived, non-bundled build can be archived.".into())
        }
        "archive_build" if store.active()? == current.id => {
            Err("Select another build explicitly before archiving the active build.".into())
        }
        "restore_build" if current.id == 0 || !current.archived => {
            Err("Only an archived, non-bundled build can be restored.".into())
        }
        _ => Ok(()),
    }
}
/// Validation does not open a nested transaction. If caller validates outside a
/// transaction it is an advisory check only; apply rechecks under writer lock.
pub fn validate(store: &Store, release: &Path, build: &Build, op: &Value) -> Result<()> {
    validate_on(store, &store.db, build, op)?;
    if op["op"] == "duplicate_build" {
        // Re-run the exact native copy on a different disposable DB via its
        // portable format to reject incompatible data before owner review.
        let bytes = store.export_backup_on(&store.db, build.id)?;
        Store::memory()?.import_backup_at(&bytes, release)?;
    }
    Ok(())
}
/// Must execute inside the proposal writer transaction after owner approval.
/// No implicit selection change: archiving the currently active ID is refused.
pub(crate) fn apply(
    store: &Store,
    tx: &Connection,
    release: &Path,
    build: &Build,
    op: &Value,
) -> Result<Value> {
    validate_on(store, tx, build, op)?;
    let (name, _, new_name) = decode(op)?;
    match name {
        "duplicate_build" => {
            let new = store.duplicate_on(
                tx,
                build,
                &new_name.ok_or("Missing duplicate name.")?,
                release,
            )?;
            Ok(
                json!({"build_id":new.id,"build_name":new.name,"duplicated_from":build.id,"selected":false}),
            )
        }
        "archive_build" | "restore_build" => {
            let archived = name == "archive_build";
            store.archive_on(tx, build.id, archived, false)?;
            Ok(
                json!({"build_id":build.id,"build_name":build.name,"archived":archived,"selected":false}),
            )
        }
        _ => Err("Unknown build lifecycle operation.".into()),
    }
}

/// A native backup is accepted by content only, never by an arbitrary path.
/// Preview validates by importing into a disposable store, and the approved
/// import uses the identical native decoder inside the proposal transaction.
pub fn parse_import(op: &Value) -> Result<Value> {
    let o = op
        .as_object()
        .ok_or("Expected a native backup import operation.")?;
    if o.len() != 2 || op["op"] != "import_native_backup" || !op["backup"].is_object() {
        return Err("Expected import_native_backup with an exact native backup object.".into());
    }
    if serde_json::to_vec(&op["backup"])?.len() > crate::MAX_BACKUP {
        return Err("Build backup exceeds the 2 MB limit.".into());
    }
    Ok(op.clone())
}
pub fn preview_import(release: &Path, op: &Value) -> Result<Value> {
    parse_import(op)?;
    let scratch = Store::memory()?;
    let copy = scratch.import_backup_at(&serde_json::to_vec(&op["backup"])?, release)?;
    Ok(
        json!({"name":copy.name,"class":copy.class,"ascendancy":copy.ascendancy,"snapshot":copy.snapshot,"reference":copy.is_reference(),"creates_new_build":true,"selected":false}),
    )
}
impl Store {
    pub(crate) fn apply_native_backup_on(
        &self,
        tx: &Connection,
        release: &Path,
        op: &Value,
    ) -> Result<Value> {
        parse_import(op)?;
        let build = self.import_backup_on(tx, &serde_json::to_vec(&op["backup"])?, release)?;
        Ok(
            json!({"build_id":build.id,"build_name":build.name,"imported_native_backup":true,"selected":false}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::{Catalog, Workspace};
    use passives::RouteState;
    #[test]
    fn full_source_pin_duplicate_archive_restore_are_atomic_and_do_not_select() {
        let store = Store::memory().unwrap();
        let release = catalog::default_release();
        let original = store
            .create("Original QA", "Witch", "Infernalist", false)
            .unwrap();
        let active = store
            .create("Keep Active", "Ranger", "Pathfinder", false)
            .unwrap();
        store.select(active.id).unwrap();
        let mut ws = Workspace::default();
        ws.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
            &Catalog::new(&release),
        )
        .unwrap();
        store.save_workspace(original.id, 0, &ws, &release).unwrap();
        let mut route = RouteState {
            budget: Some(123),
            ..Default::default()
        };
        store
            .save_route_at(original.id, 0, &route.to_json(), &release)
            .unwrap();
        let op = json!({"op":"duplicate_build","name":"Duplicated QA","state_sha":state_sha(&store,original.id).unwrap()});
        let run = |op: &Value| {
            let tx = rusqlite::Transaction::new_unchecked(
                &store.db,
                rusqlite::TransactionBehavior::Immediate,
            )
            .unwrap();
            let ret = apply(&store, &tx, &release, &original, op)?;
            tx.commit()?;
            Ok::<_, Box<dyn std::error::Error>>(ret)
        };
        validate(&store, &release, &original, &op).unwrap();
        let tx = rusqlite::Transaction::new_unchecked(
            &store.db,
            rusqlite::TransactionBehavior::Immediate,
        )
        .unwrap();
        apply(&store, &tx, &release, &original, &op).unwrap();
        tx.rollback().unwrap();
        assert_eq!(store.list().unwrap().len(), 3);
        let copy = run(&op).unwrap();
        let id = copy["build_id"].as_i64().unwrap();
        assert_ne!(id, original.id);
        assert_eq!(store.load_workspace(id, &release).unwrap().unwrap().1, ws);
        assert_eq!(store.load_route(id).unwrap().unwrap().1, route.to_json());
        assert_eq!(store.active().unwrap(), active.id);
        route.marks.insert("4739".into());
        store
            .save_route_at(original.id, 1, &route.to_json(), &release)
            .unwrap();
        assert!(run(&op).is_err());
        let archive =
            json!({"op":"archive_build","state_sha":state_sha(&store,original.id).unwrap()});
        store.select(original.id).unwrap();
        assert!(run(&archive).is_err());
        assert_eq!(store.active().unwrap(), original.id);
        store.select(active.id).unwrap();
        assert_eq!(run(&archive).unwrap()["archived"], true);
        assert!(run(&archive).is_err());
        let restore =
            json!({"op":"restore_build","state_sha":state_sha(&store,original.id).unwrap()});
        assert_eq!(run(&restore).unwrap()["archived"], false);
        assert_eq!(store.active().unwrap(), active.id);
        assert_eq!(
            store.load_route(original.id).unwrap().unwrap().1,
            route.to_json()
        );
    }
    #[test]
    fn native_backup_content_preview_and_apply_are_independent_copies() {
        let store = Store::memory().unwrap();
        let release = catalog::default_release();
        let source = store.create("Portable", "Witch", "Lich", false).unwrap();
        store.select(source.id).unwrap();
        let bytes = store.export_backup(source.id).unwrap();
        let backup: Value = serde_json::from_slice(&bytes).unwrap();
        let op = json!({"op":"import_native_backup","backup":backup});
        assert_eq!(preview_import(&release, &op).unwrap()["name"], "Portable");
        assert_eq!(store.list().unwrap().len(), 2);
        let tx = rusqlite::Transaction::new_unchecked(
            &store.db,
            rusqlite::TransactionBehavior::Immediate,
        )
        .unwrap();
        let copied = store.apply_native_backup_on(&tx, &release, &op).unwrap();
        assert_ne!(copied["build_id"], source.id);
        tx.commit().unwrap();
        assert_eq!(store.active().unwrap(), source.id);
        assert_eq!(store.list().unwrap().len(), 3);
        let mut bad = op.clone();
        bad["backup"]["catalog"] = json!("unsupported");
        assert!(preview_import(&release, &bad).is_err());
        assert!(
            parse_import(&json!({"op":"import_native_backup","path":"/tmp/backup.json"})).is_err()
        );
    }
}
