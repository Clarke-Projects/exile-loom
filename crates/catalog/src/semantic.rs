//! SQLite-layout-independent release anchors. Canonical row content, not page
//! layout or SQLite version, is the authoritative fingerprint.
use super::{Module, Result, read_only};
use rusqlite::types::ValueRef;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn add(out: &mut Sha256, bytes: &[u8]) {
    out.update((bytes.len() as u64).to_be_bytes());
    out.update(bytes);
}
pub(crate) fn table(
    db: &rusqlite::Connection,
    out: &mut Sha256,
    key: &str,
    query: &str,
) -> Result<()> {
    add(out, key.as_bytes());
    let mut q = db.prepare(query)?;
    let fields = q.column_count();
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        out.update([0xff]); // start of one full row, fixed field count per table
        for i in 0..fields {
            match row.get_ref(i)? {
                ValueRef::Null => out.update([0]),
                ValueRef::Integer(v) => {
                    out.update([1]);
                    out.update(v.to_be_bytes());
                }
                ValueRef::Real(v) => {
                    out.update([2]);
                    out.update(v.to_bits().to_be_bytes());
                }
                ValueRef::Text(s) => {
                    out.update([3]);
                    add(out, s);
                }
                ValueRef::Blob(s) => {
                    out.update([4]);
                    add(out, s);
                }
            }
        }
    }
    out.update([0xfe]); // explicit end of table
    Ok(())
}
pub fn fingerprints(release: &Path) -> Result<BTreeMap<String, String>> {
    let mut all = BTreeMap::new();
    for file in Module::ALL
        .map(Module::file)
        .into_iter()
        .chain(["item-pools.sqlite", "tree-graph.sqlite"])
    {
        let db = read_only(&release.join(file))?;
        let mut h = Sha256::new();
        add(&mut h, b"demon-magus-native-canonical-rows-v1");
        add(&mut h, file.as_bytes());
        match file {
            "item-pools.sqlite" => {
                table(
                    &db,
                    &mut h,
                    "base_pool",
                    "SELECT base_id,pool_id FROM base_pool ORDER BY base_id COLLATE BINARY",
                )?;
                table(
                    &db,
                    &mut h,
                    "pool_mods",
                    "SELECT pool_id,mod_id,generation,family,required_level FROM pool_mods ORDER BY pool_id COLLATE BINARY,mod_id COLLATE BINARY,generation COLLATE BINARY,family COLLATE BINARY,required_level",
                )?;
            }
            "tree-graph.sqlite" => {
                table(
                    &db,
                    &mut h,
                    "nodes",
                    "SELECT id,name,x,y,kind,ascendancy,raw FROM nodes ORDER BY id COLLATE BINARY",
                )?;
                table(
                    &db,
                    &mut h,
                    "edges",
                    "SELECT a,b FROM edges ORDER BY a COLLATE BINARY,b COLLATE BINARY",
                )?;
                table(
                    &db,
                    &mut h,
                    "groups",
                    "SELECT id,raw FROM groups ORDER BY id COLLATE BINARY",
                )?;
                table(
                    &db,
                    &mut h,
                    "class_index",
                    "SELECT name,raw FROM class_index ORDER BY name COLLATE BINARY",
                )?;
            }
            _ => table(
                &db,
                &mut h,
                "entries",
                "SELECT id,name,kind,category,detail_json,links_json FROM entries ORDER BY id COLLATE BINARY",
            )?,
        }
        all.insert(file.to_owned(), format!("{:x}", h.finalize()));
    }
    Ok(all)
}
