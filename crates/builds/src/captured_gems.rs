//! User-maintained in-game notes. These overrides never enter a planned
//! build's calculator inputs or rewrite the observed screenshot fixture.
use super::{Result, Store, drafts::rules, gem_picker};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WeaponSet {
    I,
    II,
}
impl WeaponSet {
    pub const ALL: [Self; 2] = [Self::I, Self::II];
    pub fn label(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::II => "II",
        }
    }
    pub fn from_label(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|set| set.label() == s)
    }
}
static CAPTURE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/skills-observed.json"))
        .expect("pinned skill capture")
});
fn baseline(set: WeaponSet) -> &'static [Value] {
    CAPTURE["views"][set.label()]["groups"]
        .as_array()
        .expect("pinned weapon-set groups")
}
fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap_or("")
}
fn exact(v: &Value) -> bool {
    v["unknown"] != true && !id(v).is_empty()
}
/// Give the normal catalog picker a role-aware copy of the captured rows.
/// Unknown support names are not guessed or passed to type checks. This
/// transient model is NEVER routed through the damage or Spirit calculators.
pub fn picker_model(groups: &[Value]) -> Value {
    let gems: Vec<_> = groups
        .iter()
        .cloned()
        .map(|mut row| {
            if let Some(links) = row["links"].as_array_mut() {
                for link in links {
                    let key = id(link);
                    if exact(link)
                        && let Some(r) = gem_picker::record(key)
                    {
                        // A visible ID and kind are independent of its level.
                        link["mult"] = r["mult"].clone();
                    }
                }
            }
            row
        })
        .collect();
    json!({"gems":gems})
}
fn level(v: &Value) -> Result<u64> {
    v["lv"]
        .as_u64()
        .filter(|l| (1..=100).contains(l))
        .ok_or_else(|| "Record a displayed gem level from 1 to 100.".into())
}
fn object_keys(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
fn index(key: &str) -> Result<usize> {
    key.parse::<usize>()
        .ok()
        .filter(|n| n.to_string() == key)
        .ok_or("Malformed captured gem position.".into())
}
fn render(set: WeaponSet, edits: &Value) -> Result<Vec<Value>> {
    let mut groups = baseline(set).to_vec();
    let changes = edits
        .as_object()
        .filter(|m| m.len() <= groups.len())
        .ok_or("Malformed captured gem edits.")?;
    for (group, edit) in changes {
        let row = groups
            .get_mut(index(group)?)
            .ok_or("Unknown captured skill group.")?;
        if !object_keys(edit, &["source", "active", "sockets"]) || edit["source"] != row["id"] {
            return Err("The capture revision has changed for this gem edit.".into());
        }
        let source = row.clone();
        let sockets = edit["sockets"]
            .as_object()
            .ok_or("Missing captured socket edits.")?;
        if !edit["active"].is_null() {
            let new = id(&edit["active"]);
            if !object_keys(&edit["active"], &["id", "lv"])
                || !gem_picker::active(id(&source))
                || !gem_picker::active(new)
            {
                return Err("That displayed skill comes from its item or ascendancy.".into());
            }
            if new != id(&source) {
                let mut next = gem_picker::record(new)
                    .ok_or("Missing exact active gem.")?
                    .clone();
                // Reusing the visible rows only as user-edit positions never
                // declares that a replacement had those sockets in the capture.
                next["links"] = json!(vec![
                    Value::Null;
                    source["cap"].as_u64().unwrap_or_default() as usize
                ]);
                next["cap"] = source["cap"].clone();
                next["capacityKnown"] = source["capacityKnown"].clone();
                next["origin"] = json!("gem");
                *row = next;
            }
            row["lv"] = json!(level(&edit["active"])?);
            row["levelKind"] = json!("user_entered_displayed");
        }
        let parent = id(row).to_owned();
        let mixed = parent == "Metadata/Items/Gems/SkillGemDemonMagus";
        let cap = row["cap"].as_u64().unwrap_or_default() as usize;
        let links = row["links"]
            .as_array_mut()
            .ok_or("Missing captured link grid.")?;
        for (position, choice) in sockets {
            let pos = index(position)?;
            if pos >= cap || pos >= links.len() {
                return Err("This socket was not visible in the capture.".into());
            }
            if choice.is_null() {
                links[pos] = Value::Null;
                continue;
            }
            let key = id(choice);
            let support = gem_picker::support(key);
            if !object_keys(choice, &["id", "lv"])
                || (!support && !(mixed && gem_picker::magus_spell(key)))
                || (support && !choice["lv"].is_null())
            {
                return Err("Choose an exact eligible support or Demon Magus spell.".into());
            }
            let mut selected = gem_picker::record(key)
                .ok_or("Missing pinned gem record.")?
                .clone();
            if support {
                selected["kind"] = json!("support");
            } else {
                selected["kind"] = json!("socketed_spell");
                selected["lv"] = json!(level(choice)?);
                selected["levelKind"] = json!("user_entered_displayed");
            }
            selected["evidence"] = json!("User-entered in-game socket. Not a screenshot reading.");
            links[pos] = selected;
        }
        let mut used = BTreeSet::new();
        let mut families = BTreeSet::new();
        let mut spells = BTreeSet::new();
        for (i, link) in links.iter().enumerate() {
            if !exact(link) {
                continue;
            }
            let chosen = id(link);
            if (link["kind"] == "support" || link["mult"].is_u64())
                && (!used.insert(chosen)
                    || rules::families(chosen)
                        .into_iter()
                        .any(|f| !families.insert(f)))
            {
                return Err("Two known supports in this skill belong to the same family.".into());
            }
            if mixed && link["kind"] == "socketed_spell" && !spells.insert(chosen) {
                return Err("Demon Magus socketed spells must be distinct.".into());
            }
            if sockets.contains_key(&i.to_string()) && gem_picker::support(chosen) {
                let context: Vec<_> = links
                    .iter()
                    .enumerate()
                    .filter(|(j, l)| *j != i && exact(l))
                    .map(|(_, l)| l.clone())
                    .collect();
                if !gem_picker::compatible_slot(&parent, &context, chosen) {
                    return Err("The support is not verified for this recorded skill setup.".into());
                }
            }
        }
        row["userEditedCapture"] = json!(true);
        row["evidence"] = json!(
            "User-edited in-game record. The original screenshot is kept separately; its damage reading does not apply to this row."
        );
        row["socketEvidence"] = Value::Null;
        row["inheritedSockets"] = json!(false);
        row["recordedOutsideSet"] = json!(false);
        row["captureSet"] = json!(set.label());
    }
    Ok(groups)
}
fn stored(db: &Connection, build: i64, set: WeaponSet) -> Result<Value> {
    let value: Option<String> = db
        .query_row(
            "SELECT payload FROM captured_gem_edits WHERE build_id=?1 AND weapon_set=?2",
            params![build, set.label()],
            |row| row.get(0),
        )
        .optional()?;
    match value {
        Some(s) if s.len() <= 64_000 => Ok(serde_json::from_str(&s)?),
        Some(_) => Err("Captured gem edits exceed the storage limit.".into()),
        None => Ok(json!({})),
    }
}
impl Store {
    /// This version has observed skill data only for its bundled character.
    /// No historical screenshots are silently attributed to another build.
    pub fn captured_gem_groups(&self, build: i64, set: WeaponSet) -> Result<Vec<Value>> {
        if build != 0 {
            return Err("This build has no in-game gem record.".into());
        }
        render(set, &stored(&self.db, build, set)?)
    }
    pub fn edit_captured_gem(
        &self,
        build: i64,
        set: WeaponSet,
        expected_rows: &[Value],
        target: gem_picker::Target,
        selected: Option<&str>,
        displayed_level: u8,
    ) -> Result<()> {
        if build != 0 {
            return Err("This build has no editable in-game gem record.".into());
        }
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        if !self.example_visible()? {
            return Err("The Demon Magus example was removed.".into());
        }
        let mut edits = stored(&tx, build, set)?;
        let current = render(set, &edits)?;
        if current != expected_rows {
            return Err(
                "The in-game record changed in another window. Reopen this view to edit.".into(),
            );
        }
        let base = baseline(set)
            .get(target.group)
            .ok_or("Unknown captured skill group.")?;
        let row = current
            .get(target.group)
            .ok_or("Unknown captured skill group.")?;
        let mode = gem_picker::kind(&picker_model(&current), target)
            .ok_or("This captured position isn't editable.")?;
        let edit_key = target.group.to_string();
        let entry = edits
            .as_object_mut()
            .unwrap()
            .entry(edit_key)
            .or_insert_with(|| json!({"source":base["id"],"active":null,"sockets":{}}));
        match target.socket {
            Some(i) => {
                let old = &row["links"][i];
                let key = selected.unwrap_or("");
                if (selected.is_none() && old.is_null())
                    || (key == id(old)
                        && (gem_picker::support(key)
                            || old["lv"].as_u64() == Some(displayed_level as u64)))
                {
                    return Err("This captured socket is unchanged.".into());
                }
                entry["sockets"][i.to_string()]=selected.map_or(Value::Null, |k|
                    json!({"id":k,"lv": if gem_picker::support(k) {Value::Null} else {json!(displayed_level)}}));
            }
            None => {
                if mode != gem_picker::SlotKind::Active {
                    return Err("This active skill isn't directly socketed.".into());
                }
                let chosen = selected.ok_or("Choose a skill gem.")?;
                if chosen == id(row) && row["lv"] == displayed_level {
                    return Err("This captured skill is unchanged.".into());
                }
                if chosen != id(row) {
                    if chosen == id(base) {
                        // Returning to the original skill still clears the
                        // replaced layout; it does not fabricate old links.
                        let positions = base["links"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .map(|(i, _)| (i.to_string(), Value::Null))
                            .collect::<serde_json::Map<String, Value>>();
                        entry["sockets"] = Value::Object(positions);
                    } else {
                        entry["sockets"] = json!({});
                    }
                }
                entry["active"] = json!({"id":chosen,"lv":displayed_level});
            }
        }
        render(set, &edits)?;
        tx.execute(
            "INSERT INTO captured_gem_edits(build_id,weapon_set,payload) VALUES(?1,?2,?3)
             ON CONFLICT(build_id,weapon_set) DO UPDATE SET payload=excluded.payload",
            params![build, set.label(), edits.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gem_picker::Target;

    #[test]
    fn captured_edits_are_exact_set_scoped_and_never_calc_inputs() {
        let s = Store::memory().unwrap();
        let seed = s.builtin_plan().unwrap().model(calc::planned());
        let set_i = s.captured_gem_groups(0, WeaponSet::I).unwrap();
        let set_ii = s.captured_gem_groups(0, WeaponSet::II).unwrap();
        let hound = Target {
            group: 0,
            socket: Some(0),
        };
        assert!(gem_picker::editable(&picker_model(&set_i), hound));
        let support = gem_picker::candidates(&picker_model(&set_i), hound, "Rapid Attacks II")
            .into_iter()
            .find(|r| r.name == "Rapid Attacks II")
            .unwrap();
        s.edit_captured_gem(0, WeaponSet::I, &set_i, hound, Some(&support.id), 1)
            .unwrap();
        let edited = s.captured_gem_groups(0, WeaponSet::I).unwrap();
        assert_eq!(edited[0]["links"][0]["id"], support.id);
        assert!(edited[0]["userEditedCapture"] == true);
        assert_eq!(edited[0]["links"][1], set_i[0]["links"][1]);
        assert_eq!(s.captured_gem_groups(0, WeaponSet::II).unwrap(), set_ii);
        assert_eq!(s.builtin_plan().unwrap().model(calc::planned()), seed);
        assert_eq!(baseline(WeaponSet::I), set_i);
        assert!(
            s.edit_captured_gem(0, WeaponSet::I, &set_i, hound, None, 1)
                .is_err()
        );
        let obscured = Target {
            group: 11,
            socket: Some(0),
        };
        assert!(
            s.edit_captured_gem(0, WeaponSet::II, &set_ii, obscured, None, 1)
                .is_err()
        );
        assert!(
            s.edit_captured_gem(42, WeaponSet::II, &set_ii, hound, None, 1)
                .is_err()
        );
        let active = Target {
            group: 8,
            socket: None,
        };
        let spark = gem_picker::candidates(&picker_model(&set_ii), active, "Spark")
            .into_iter()
            .find(|r| r.name == "Spark")
            .unwrap();
        s.edit_captured_gem(0, WeaponSet::II, &set_ii, active, Some(&spark.id), 24)
            .unwrap();
        let row = s.captured_gem_groups(0, WeaponSet::II).unwrap();
        assert_eq!(row[8]["lv"], 24);
        assert!(
            row[8]["links"]
                .as_array()
                .unwrap()
                .iter()
                .all(Value::is_null)
        );
        assert_eq!(row[7], set_ii[7]);
        let original = set_ii[8]["id"].as_str().unwrap();
        s.edit_captured_gem(0, WeaponSet::II, &row, active, Some(original), 17)
            .unwrap();
        assert!(
            s.captured_gem_groups(0, WeaponSet::II).unwrap()[8]["links"]
                .as_array()
                .unwrap()
                .iter()
                .all(Value::is_null)
        );
        let unknown = Target {
            group: 0,
            socket: Some(1),
        };
        s.edit_captured_gem(0, WeaponSet::I, &edited, unknown, None, 1)
            .unwrap();
        assert!(s.captured_gem_groups(0, WeaponSet::I).unwrap()[0]["links"][1].is_null());
        assert_eq!(s.list().unwrap().len(), 1);
    }
}
