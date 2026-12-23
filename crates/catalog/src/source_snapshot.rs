//! Write actual native SQLite candidate modules from versioned normalized
//! source records. This is deliberately separate from activation: tree
//! topology/overrides, exact unique modifier templates and a compatible
//! calculation-table contract must be validated before Apply.
use crate::{Module, source_items::SourceItems, source_skills::SourceGem};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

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
    let identity = json!({"schema":"normalized-source-candidate-v1","version":version,"source_sha256":source_sha,"gem_rows":gems.len(),"item_rows":items.rows.len(),"base_pool_links":items.base_pool.len(),"pool_members":items.pool_members.len(),"unique_identities":items.unique_identities,"activation_ready":false,"remaining":["verified passive graph and class overrides","exact unique modifier templates","compatible versioned calculation data"]});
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
                    let kind = match module {
                        Module::Bases => "Base items",
                        Module::Uniques => "Uniques",
                        Module::Prefixes | Module::Suffixes | Module::Specials => "Modifiers",
                        Module::Augments => "Augments",
                        Module::Other => "Reference data",
                        _ => return Err("Item appeared in skill module.".into()),
                    };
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
        tx.execute_batch("CREATE TABLE base_pool(base_id TEXT PRIMARY KEY NOT NULL,pool_id TEXT NOT NULL); CREATE TABLE pool_mods(pool_id TEXT NOT NULL,mod_id TEXT NOT NULL,generation TEXT NOT NULL,family TEXT NOT NULL,required_level INTEGER NOT NULL,PRIMARY KEY(pool_id,mod_id,generation)); CREATE INDEX pool_items ON pool_mods(pool_id,generation,required_level,mod_id);")?;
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
