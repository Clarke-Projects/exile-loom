//! Class-specific metadata and passive presentation partitions, derived from
//! the same pinned graph. Neither sidecar supplies alternate topology or stats.
use super::{Connection, Result, Value, json, params, read_only};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
pub const CLASSES: [&str; 12] = [
    "Marauder",
    "Witch",
    "Ranger",
    "Duelist",
    "Shadow",
    "Templar",
    "Warrior",
    "Sorceress",
    "Huntress",
    "Mercenary",
    "Monk",
    "Druid",
];
pub const LAYERS: [&str; 5] = ["attributes", "small", "notables", "keystones", "special"];

fn anchor(n: &super::Node) -> Value {
    json!({"id":n.id,"name":n.name,"x":n.x,"y":n.y})
}
pub fn all(release: &Path) -> Result<BTreeMap<String, Value>> {
    let c = read_only(&release.join("tree-graph.sqlite"))?;
    let data = super::tree(release)?;
    let raw = data
        .nodes
        .iter()
        .map(|n| serde_json::from_str::<Value>(&n.raw))
        .collect::<serde_json::Result<Vec<_>>>()?;
    let mut out = BTreeMap::new();
    for (index, name) in CLASSES.into_iter().enumerate() {
        let doc: String =
            c.query_row("SELECT raw FROM class_index WHERE name=?1", [name], |r| {
                r.get(0)
            })?;
        let doc: Value = serde_json::from_str(&doc)?;
        if doc["name"] != name {
            return Err("Class identity mismatch in tree catalog".into());
        }
        let mut starts = data.nodes.iter().zip(&raw).filter(|(_, r)| {
            r["classStartIndex"]
                .as_array()
                .is_some_and(|a| a.iter().any(|i| i.as_u64() == Some(index as u64)))
        });
        let (start, _) = starts.next().ok_or("Missing class start")?;
        if starts.next().is_some() {
            return Err("Ambiguous class start".into());
        }
        let mut ascendancies = Vec::new();
        for entry in doc["ascendancies"]
            .as_array()
            .ok_or("Missing ascendancy catalog")?
        {
            let Some(id) = entry["id"].as_str() else {
                return Err("Missing ascendancy ID".into());
            };
            let mut matching = data.nodes.iter().zip(&raw).filter(|(n, r)| {
                n.ascendancy.as_deref() == Some(id) && r["isAscendancyStart"] == true
            });
            let root = matching.next().map(|(node, _)| anchor(node));
            if matching.next().is_some() {
                return Err("Ambiguous ascendancy start".into());
            }
            let count = data
                .nodes
                .iter()
                .filter(|n| n.ascendancy.as_deref() == Some(id))
                .count();
            ascendancies.push(json!({"id":id,"name":entry["name"],"art_path":entry["image"],"offset":[entry["offsetX"],entry["offsetY"]],
                "start":root,"node_count":count,"flavour":entry["flavourText"]}));
        }
        let attrs =
            ["base_str", "base_dex", "base_int"].map(|k| doc[k].as_u64().unwrap_or(u64::MAX));
        if attrs.iter().any(|n| *n > 100) {
            return Err("Invalid class base attributes".into());
        }
        out.insert(name.to_owned(),json!({
            "schema":1,"catalog":super::DATASET,"tree_source_sha256":super::TREE_SHA,
            "class":name,"index":index,"base_attributes":attrs,"start":anchor(start),
            "image_path":doc["image"],"image_offset":[doc["image_offset_x"],doc["image_offset_y"]],
            "ascendancies":ascendancies
        }));
    }
    Ok(out)
}

fn partitions(release: &Path) -> Result<BTreeMap<&'static str, Vec<super::Node>>> {
    let mut rows: BTreeMap<_, _> = LAYERS
        .into_iter()
        .map(|layer| (layer, Vec::new()))
        .collect();
    for n in super::tree(release)?.nodes {
        let raw: Value = serde_json::from_str(&n.raw)?;
        let special = n.ascendancy.is_some()
            || !raw["classStartIndex"].is_null()
            || matches!(n.kind.as_str(), "mastery" | "socket")
            || raw["isNotable"] != true && raw["isFree"] == true;
        let layer = if special {
            "special"
        } else if n.kind == "keystone" {
            "keystones"
        } else if n.kind == "notable" {
            "notables"
        } else if raw["isGenericAttribute"] == true {
            "attributes"
        } else {
            "small"
        };
        rows.get_mut(layer).unwrap().push(n);
    }
    Ok(rows)
}

pub fn stage(release: &Path, to: &Path) -> Result<()> {
    super::verify(release)?;
    if to.exists() {
        return Err("Class layout output already exists; choose a fresh staging directory.".into());
    }
    let classes = all(release)?;
    let layers = partitions(release)?;
    let parent = to
        .parent()
        .filter(|x| x.is_dir())
        .ok_or("Layout staging parent must exist.")?;
    let tmp = parent.join(format!(".native-layout-stage-{}", std::process::id()));
    fs::create_dir(&tmp)?;
    let outcome = (|| {
        fs::create_dir(tmp.join("classes"))?;
        fs::create_dir(tmp.join("passives"))?;
        let mut entries = BTreeMap::new();
        for (c, v) in classes {
            let rel = format!("classes/{}.sqlite", c.to_lowercase());
            let path = tmp.join(&rel);
            let db = Connection::open(&path)?;
            db.execute_batch(
                "PRAGMA journal_mode=DELETE;
               CREATE TABLE layout(id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL);",
            )?;
            db.execute("INSERT INTO layout VALUES(1,?1)", [v.to_string()])?;
            db.close().map_err(|(_, e)| e)?;
            entries.insert(rel, super::digest(&path)?);
        }
        for (l, rows) in layers {
            let rel = format!("passives/{l}.sqlite");
            let path = tmp.join(&rel);
            let mut db = Connection::open(&path)?;
            db.execute_batch("PRAGMA journal_mode=DELETE;
               CREATE TABLE nodes(id TEXT PRIMARY KEY, name TEXT NOT NULL, x REAL NOT NULL, y REAL NOT NULL, kind TEXT NOT NULL, raw TEXT NOT NULL);")?;
            let tx = db.transaction()?;
            {
                let mut q = tx.prepare("INSERT INTO nodes VALUES(?1,?2,?3,?4,?5,?6)")?;
                for n in rows {
                    q.execute(params![n.id, n.name, n.x, n.y, n.kind, n.raw])?;
                }
            }
            tx.commit()?;
            db.close().map_err(|(_, e)| e)?;
            entries.insert(rel, super::digest(&path)?);
        }
        fs::write(
            tmp.join("manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "schema":1,"catalog":super::DATASET,"tree_source_sha256":super::TREE_SHA,"files":entries
            }))?,
        )?;
        verify_derived(release, &tmp)?;
        fs::rename(&tmp, to)?;
        Ok(())
    })();
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    outcome
}

pub fn verify_derived(release: &Path, stages: &Path) -> Result<()> {
    let m: Value = serde_json::from_slice(&fs::read(stages.join("manifest.json"))?)?;
    if m["schema"] != 1
        || m["catalog"] != super::DATASET
        || m["tree_source_sha256"] != super::TREE_SHA
    {
        return Err("Wrong layout projection or source tree version.".into());
    }
    let table = m["files"]
        .as_object()
        .filter(|o| o.len() == 17)
        .ok_or("Incomplete layout projection manifest.")?;
    let open = |relative: String| -> Result<Connection> {
        let path = stages.join(&relative);
        if path.is_symlink()
            || table.get(&relative).and_then(|v| v.as_str()) != Some(super::digest(&path)?.as_str())
        {
            return Err("Layout database digest mismatch.".into());
        }
        let db = read_only(&path)?;
        let check: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err("Layout database integrity check failed.".into());
        }
        Ok(db)
    };
    for (class, expected) in all(release)? {
        let db = open(format!("classes/{}.sqlite", class.to_lowercase()))?;
        let raw: String = db.query_row("SELECT body FROM layout WHERE id=1", [], |r| r.get(0))?;
        if serde_json::from_str::<Value>(&raw)? != expected {
            return Err(format!("Layout differs from the verified graph: {class}").into());
        }
    }
    let mut seen = BTreeSet::new();
    for (layer, expected) in partitions(release)? {
        let db = open(format!("passives/{layer}.sqlite"))?;
        let mut stmt = db.prepare("SELECT id,name,x,y,kind,raw FROM nodes ORDER BY id")?;
        let actual = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if actual.len() != expected.len() {
            return Err(format!("Missing or excess nodes in {layer}").into());
        }
        for ((id, name, x, y, kind, raw), e) in actual.into_iter().zip(expected) {
            if id != e.id
                || name != e.name
                || x != e.x
                || y != e.y
                || kind != e.kind
                || raw != e.raw
                || !seen.insert(id)
            {
                return Err(format!("Unexpected passive layer row in {layer}").into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_rejects_rewritten_sidecar_even_with_new_digest() {
        let source = super::super::default_release();
        let path = std::env::temp_dir().join(format!("demon-layout-proof-{}", std::process::id()));
        stage(&source, &path).unwrap();
        let single = path.join("classes/witch.sqlite");
        let db = Connection::open(&single).unwrap();
        let raw: String = db
            .query_row("SELECT body FROM layout WHERE id=1", [], |r| r.get(0))
            .unwrap();
        let mut v: Value = serde_json::from_str(&raw).unwrap();
        v["base_attributes"][1] = 999.into();
        db.execute("UPDATE layout SET body=?1 WHERE id=1", [v.to_string()])
            .unwrap();
        db.close().unwrap();
        let m = path.join("manifest.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&m).unwrap()).unwrap();
        manifest["files"]["classes/witch.sqlite"] = json!(super::super::digest(&single).unwrap());
        fs::write(&m, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        let e = verify_derived(&source, &path).unwrap_err();
        assert!(
            e.to_string()
                .contains("Layout differs from the verified graph: Witch")
        );
        fs::remove_dir_all(&path).unwrap();
    }
    #[test]
    fn exact_classes_share_only_official_starts_and_passive_partitions_cover_the_graph() {
        let release = super::super::default_release();
        let data = all(&release).unwrap();
        assert_eq!(data.len(), 12);
        assert_eq!(data["Witch"]["start"]["id"], "54447");
        assert_eq!(data["Sorceress"]["start"]["id"], "54447");
        assert_ne!(
            data["Witch"]["base_attributes"],
            data["Ranger"]["base_attributes"]
        );
        assert_eq!(data["Witch"]["ascendancies"][0]["id"], "Witch1");
        assert_eq!(data["Druid"]["ascendancies"][0]["start"]["id"], "42761");
        let p = partitions(&release).unwrap();
        assert_eq!(p.len(), 5);
        assert_eq!(
            p.values().map(Vec::len).sum::<usize>(),
            super::super::tree(&release).unwrap().nodes.len()
        );
        assert_eq!(p["attributes"].len(), 305);
    }
}
