//! Native saved plan socket projection; item/roll edits retain independent inputs.
use super::{Build, Result, Store, rolls};
use calc::socket_effects::{self, Report};
use rusqlite::params;
use serde_json::{Value, json};
use std::path::Path;

pub const KEY: &str = "socket_projection";
fn plain(v: &Value) -> Value {
    let mut raw = v.clone();
    if let Some(o) = raw.as_object_mut() {
        o.remove(KEY);
    }
    raw
}
/// Merge the checked native per-item socket rows into the snapshot calculator's
/// typed roll representation exactly once. Native draft rows retain their own
/// typed fields; existing snapshot cards preserve all original rolls in the UI.
fn normalize_native_sockets(base: &Value) -> Value {
    let mut fixture = base.clone();
    if let Some(items) = fixture["items"].as_array_mut() {
        for item in items {
            if item["stats"].is_array()
                && let Some(rows) = item["socket_stats"].as_array().cloned()
            {
                if let Some(stats) = item["stats"].as_array_mut() {
                    stats.extend(rows);
                }
                if let Some(fields) = item.as_object_mut() {
                    fields.remove("socket_stats");
                }
            }
        }
    }
    fixture
}
/// Retain only still-applicable legacy placements, without synthesizing a
/// malformed object or persisting an empty legacy projection.
pub fn retain_placements(model: &mut Value, keep: impl FnMut(&Value) -> bool) {
    let empty = if let Some(rows) = model
        .get_mut(KEY)
        .and_then(|v| v.get_mut("placements"))
        .and_then(Value::as_array_mut)
    {
        rows.retain(keep);
        rows.is_empty()
    } else {
        false
    };
    if empty && let Some(obj) = model.as_object_mut() {
        obj.remove(KEY);
    }
}
pub fn evaluate(base: &Value) -> Result<Report> {
    let placements = socket_effects::decode_projection(&base[KEY])?;
    if placements.is_empty() {
        return Ok(Report {
            fixture: normalize_native_sockets(base),
            effects: vec![],
            notes: vec![],
        });
    }
    let mut report = socket_effects::apply(&plain(base), &placements)?;
    report.fixture = normalize_native_sockets(&report.fixture);
    Ok(report)
}
pub(super) fn rebuild_into(source: &Value, baseline: &mut Value) -> Result<()> {
    if source.get(KEY).is_some() {
        if source[KEY].is_null() {
            return Err("Use an absent field for an empty socket projection.".into());
        }
        evaluate(source)?;
        baseline[KEY] = source[KEY].clone();
    }
    Ok(())
}
pub fn slot_record(v: &Value, slot: &str) -> Option<Value> {
    v[KEY]["placements"]
        .as_array()?
        .iter()
        .find(|r| r["slot"] == slot)
        .cloned()
}
/// Stable augment IDs only. Use socket_states when presence matters.
pub fn slot_augments(record: &Value) -> Vec<Option<&str>> {
    if let Some(rows) = record["sockets"].as_array() {
        rows.iter()
            .map(|v| v.as_str().filter(|s| *s != "unknown"))
            .collect()
    } else {
        vec![record["augment"].as_str()]
    }
}
pub fn socket_states(record: &Value) -> Vec<sockets::Socket> {
    let parse = |v: &Value| match v.as_str() {
        Some("unknown") => sockets::Socket::Unknown,
        Some(id) => sockets::Socket::Filled(
            id.strip_prefix("Metadata/Items/SoulCores/")
                .unwrap_or(id)
                .to_owned(),
        ),
        None => sockets::Socket::Empty,
    };
    if let Some(rows) = record["sockets"].as_array() {
        rows.iter().map(parse).collect()
    } else {
        vec![parse(&record["augment"])]
    }
}
pub fn swap_slot_overlay(v: &mut Value, target: &Value, slot: &str) {
    let mut placements = v[KEY]["placements"].as_array().cloned().unwrap_or_default();
    placements.retain(|r| r["slot"] != slot);
    if let Some(row) = slot_record(target, slot) {
        placements.push(row);
    }
    if placements.is_empty() {
        if let Some(o) = v.as_object_mut() {
            o.remove(KEY);
        }
    } else {
        v[KEY] = json!({"schema":1,"placements":placements});
    }
}
impl Store {
    /// Apply a copy of the exact *current* worksheet records, after the UI
    /// explicitly confirms they are ordinary planned sockets. No mutation to
    /// the in-game capture, class progression, or worksheet.
    pub fn set_socket_projection(&self, b: &Build, release: &Path, apply: bool) -> Result<Build> {
        if b.id == 0 || b.archived || b.is_reference() {
            return Err("Only an editable native copy accepts socket effects.".into());
        }
        let old = b.payload.as_ref().ok_or("No verified planned items.")?;
        rolls::validate(old)?;
        let tx = self.db.unchecked_transaction()?;
        let mut next = plain(old);
        if apply {
            let (_, raw) = self
                .load_worksheet(b.id)?
                .ok_or("Record and save the worksheet first.")?;
            let catalog = sockets::read_catalog(release)?;
            let plan = sockets::decode(&raw, &catalog)?;
            let mut rows = Vec::new();
            for (slot, list) in plan {
                if list.iter().all(|socket| socket.id().is_none()) {
                    continue;
                }
                if list.len() > if slot == "body" { 2 } else { 1 } {
                    return Err(format!(
                        "{slot}: socket count exceeds the checked ordinary limit."
                    )
                    .into());
                }
                let item = next["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|e| e["slot"] == slot)
                    .and_then(|e| e["id"].as_str())
                    .ok_or("Worksheet equipment slot is no longer present.")?;
                let ids = list
                    .iter()
                    .map(|s| match s {
                        sockets::Socket::Unknown => Some("unknown".to_owned()),
                        sockets::Socket::Empty => None,
                        sockets::Socket::Filled(id) => {
                            Some(format!("Metadata/Items/SoulCores/{id}"))
                        }
                    })
                    .collect::<Vec<_>>();
                rows.push(if ids.len() == 1 {
                    json!({"slot":slot,"item":item,"augment":ids[0]})
                } else {
                    json!({"slot":slot,"item":item,"sockets":ids})
                });
            }
            if rows.is_empty() {
                return Err("No recorded filled sockets to apply.".into());
            }
            next[KEY] = json!({"schema":1,"placements":rows});
            let applied = evaluate(&next)?;
            if applied.effects.is_empty() {
                return Err("No supported effects were recorded.".into());
            }
        }
        let persisted = if next == *old {
            return Err("The selected socket effects are already saved.".into());
        } else {
            next.to_string()
        };
        rolls::validate(&next)?;
        if tx.execute(
            "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
            params![persisted, b.id, old.to_string()],
        )? != 1
        {
            return Err("This plan changed in another window. Reopen before editing.".into());
        }
        tx.commit()?;
        let mut build = b.clone();
        build.payload = Some(next);
        Ok(build)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn body_fire_runes_stack_and_roundtrip_without_changing_the_other_slots() {
        let dir = std::env::temp_dir().join(format!("loom-body-runes-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let db_path = dir.join("builds.sqlite");
        let db = Store::open(&db_path).unwrap();
        let data = catalog::default_release();
        let b = db
            .create("Two ordinary robe sockets", "Witch", "Infernalist", true)
            .unwrap();
        let fire = |b: &Build| {
            let model = b.model(calc::planned());
            let checked = evaluate(&model).unwrap();
            assert!(
                calc::evaluate(&checked.fixture).is_ok(),
                "shared evaluator must accept independently verified stacked runes"
            );
            calc::requirements::evaluate(&checked.fixture, Default::default())
                .unwrap()
                .resistances[0]
                .uncapped[0]
        };
        let start = fire(&b);
        let rune = json!({"state":"filled","id":"Metadata/Items/SoulCores/RuneFireGreater"});
        let one = json!({"schema":1,"slots":{"body":[{"state":"empty"},rune.clone()]}});
        let rev = db.save_worksheet(b.id, 0, &one, &data).unwrap();
        let one = db.set_socket_projection(&b, &data, true).unwrap();
        assert_eq!(fire(&one), start + 18);
        let two = json!({"schema":1,"slots":{"body":[rune.clone(),rune]}});
        db.save_worksheet(b.id, rev, &two, &data).unwrap();
        let two = db.set_socket_projection(&one, &data, true).unwrap();
        assert_eq!(fire(&two), start + 36);
        let mut candidate = b.model(calc::planned());
        swap_slot_overlay(&mut candidate, &two.model(calc::planned()), "body");
        assert_eq!(evaluate(&candidate).unwrap().effects.len(), 2);
        drop(db);
        let db = Store::open(&db_path).unwrap();
        let reopened = db
            .list()
            .unwrap()
            .into_iter()
            .find(|it| it.id == b.id)
            .unwrap();
        assert_eq!(fire(&reopened), start + 36);
        let cleared = db.set_socket_projection(&reopened, &data, false).unwrap();
        assert_eq!(fire(&cleared), start);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn exact_saved_rune_changes_only_the_copy_and_roundtrips() {
        let db = Store::memory().unwrap();
        let data = catalog::default_release();
        let b = db
            .create("Rune test", "Witch", "Infernalist", true)
            .unwrap();
        let original = b.model(calc::planned());
        let before = calc::evaluate(&original).unwrap();
        let sheet = json!({"schema":1,"slots":{"main":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]}});
        db.save_worksheet(b.id, 0, &sheet, &data).unwrap();
        let added = db.set_socket_projection(&b, &data, true).unwrap();
        let model = added.model(calc::planned());
        let out = evaluate(&model).unwrap();
        assert_eq!(out.effects[0].amount, 50);
        assert!(calc::evaluate(&out.fixture).unwrap().dps > before.dps);
        assert_eq!(
            calc::evaluate(&out.fixture).unwrap().mana_per_second,
            before.mana_per_second
        );
        assert_eq!(db.load_worksheet(b.id).unwrap().unwrap().1, sheet);
        let reopened = db.import_backup(&db.export_backup(b.id).unwrap()).unwrap();
        assert_eq!(reopened.model(calc::planned())[KEY], model[KEY]);
        let cleared = db.set_socket_projection(&added, &data, false).unwrap();
        assert!(cleared.model(calc::planned())[KEY].is_null());
        let mut bad = model.clone();
        bad[KEY]["placements"][0]["augment"] = json!("fake");
        assert!(evaluate(&bad).is_err());
    }
}
