//! Native saved plan socket projection; item/roll edits retain independent inputs.
use super::{Build, Result, Store, rolls};
use calc::socket_effects::{self, ConfirmedSockets, Report, SocketState};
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
fn decode(v: &Value) -> Result<Vec<ConfirmedSockets>> {
    if v.is_null() {
        return Ok(vec![]);
    }
    if v.as_object().is_none_or(|o| o.len() != 2) || v["schema"] != 1 {
        return Err("Malformed planned socket projection.".into());
    }
    let rows = v["placements"]
        .as_array()
        .filter(|a| (1..=6).contains(&a.len()))
        .ok_or("Malformed socket placement list.")?;
    let out = rows
        .iter()
        .map(|r| {
            let object = r.as_object().ok_or("Malformed planned socket placement.")?;
            if object.len() != 3 {
                return Err("Unexpected socket placement field.".into());
            }
            let slot = r["slot"]
                .as_str()
                .filter(|s| matches!(*s, "main" | "off" | "head" | "body" | "gloves" | "boots"))
                .ok_or("Unknown planned socket slot.")?;
            let item_id = r["item"]
                .as_str()
                .filter(|s| s.len() <= 250)
                .ok_or("Missing planned item ID.")?;
            let id = r["augment"]
                .as_str()
                .filter(|s| s.len() <= 250)
                .ok_or("Missing augment ID.")?;
            Ok(ConfirmedSockets {
                slot: slot.to_owned(),
                item_id: item_id.to_owned(),
                capacity: 1,
                sockets: vec![SocketState::Filled(id.to_owned())],
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(out)
}
pub fn evaluate(base: &Value) -> Result<Report> {
    let placements = decode(&base[KEY])?;
    if placements.is_empty() {
        return Ok(Report {
            fixture: base.clone(),
            effects: vec![],
            notes: vec![],
        });
    }
    Ok(socket_effects::apply(&plain(base), &placements)?)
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
                let stored = list
                    .iter()
                    .filter_map(sockets::Socket::id)
                    .collect::<Vec<_>>();
                if stored.is_empty() {
                    continue;
                }
                let ([id], 1) = (stored.as_slice(), list.len()) else {
                    return Err(format!("{slot}: supported scope is one explicitly confirmed ordinary socket per item.").into());
                };
                let item = next["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|e| e["slot"] == slot)
                    .and_then(|e| e["id"].as_str())
                    .ok_or("Worksheet equipment slot is no longer present.")?;
                rows.push(json!({"slot":slot,"item":item,"augment":format!("Metadata/Items/SoulCores/{id}")}));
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
