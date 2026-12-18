//! Reviewed current-version unique roll fields. A display range is not a
//! selected value and a matching English line alone does not establish ownership.
use super::{Catalog, Workspace, equip_scope};
use catalog::Module;
use loadout::Slot;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field {
    pub unique: &'static str,
    pub variant: u64,
    pub modifier: &'static str,
    pub stat: &'static str,
    pub line: &'static str,
    pub min: i64,
    pub max: i64,
    pub source: &'static str,
    pub revision: &'static str,
    slot: Slot,
    base: &'static str,
}

const ULLR: Field = Field {
    unique: "unique:110",
    variant: 3,
    modifier: "mod:UniqueUndeadMinionReservation1",
    stat: "reservation_efficiency_+%_of_undead_minion_skills",
    line: "(20-30)% increased Reservation Efficiency of Skills which create Undead Minions",
    min: 20,
    max: 30,
    source: "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Uniques/boots.lua",
    revision: "poe2-1.0.0.4-native-seed-v1/ullr-current-v3",
    slot: Slot::Boots,
    base: "Lattice Sandals",
};

/// Exact family-specific crosswalk, not a catalog-wide textual join. PoB's
/// current variant and RePoE's exact unique modifier ID must both still match.
const FIELDS: &[Field] = &[ULLR];

fn checked(catalog: &Catalog<'_>, id: &str, slot: Slot, field: Field) -> Option<Field> {
    if id != field.unique || slot != field.slot {
        return None;
    }
    let item: Value = serde_json::from_str(&catalog.entry(Module::Uniques, id)?.detail).ok()?;
    let template = &item["currentTemplate"];
    let variant = template["variant"].as_u64()?;
    let lines = template["explicit"].as_array()?;
    if variant != field.variant
        || template["base"] != field.base
        || template["source"] != field.source
        || lines.iter().filter(|l| *l == field.line).count() != 1
        || template["implicit"]
            .as_array()?
            .iter()
            .any(|l| l == field.line)
    {
        return None;
    }
    let raw: Value =
        serde_json::from_str(&catalog.entry(Module::Specials, field.modifier)?.detail).ok()?;
    let [stat] = raw["stats"].as_array()?.as_slice() else {
        return None;
    };
    (raw["generation"] == "unique"
        && raw["domain"] == "item"
        && raw["text"] == field.line
        && stat["id"] == field.stat
        && stat["min"] == field.min
        && stat["max"] == field.max)
        .then_some(field)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub(super) slot: Slot,
    pub(super) set: u8,
    field: Field,
    value: i64,
}
impl Record {
    pub(super) fn json(&self) -> Value {
        json!({"slot":self.slot.key(), "set":self.set, "id":self.field.unique,
            "variant":self.field.variant, "revision":self.field.revision,
            "modifier":self.field.modifier, "value":self.value})
    }

    pub(super) fn parse(
        doc: &Value,
        workspace: &Workspace,
        catalog: &Catalog<'_>,
    ) -> crate::Result<Self> {
        if doc.as_object().is_none_or(|o| o.len() != 7) {
            return Err("Malformed selected unique roll.".into());
        }
        let slot: Slot = doc["slot"]
            .as_str()
            .ok_or("Missing unique item slot.")?
            .parse()?;
        let set = doc["set"]
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&n| n == equip_scope(slot, n))
            .ok_or("Invalid unique item weapon scope.")?;
        let id = doc["id"].as_str().ok_or("Missing unique ID.")?;
        let modifier = doc["modifier"]
            .as_str()
            .ok_or("Missing unique modifier ID.")?;
        let value = doc["value"]
            .as_i64()
            .ok_or("An explicit integer unique roll is required.")?;
        let field = workspace.verified_unique_field(slot, set, id, modifier, value, catalog)?;
        if doc["variant"] != field.variant || doc["revision"] != field.revision {
            return Err("The selected unique variant or revision is not supported.".into());
        }
        Ok(Self {
            slot,
            set,
            field,
            value,
        })
    }
}

impl Workspace {
    fn unique_slot(&self, slot: Slot, set: u8) -> Option<&str> {
        if set == 2 {
            self.swap_gear.as_ref()?.equipped(slot)
        } else {
            self.loadout.equipped(slot)
        }
    }

    fn verified_unique_field(
        &self,
        slot: Slot,
        set: u8,
        id: &str,
        modifier: &str,
        value: i64,
        catalog: &Catalog<'_>,
    ) -> crate::Result<Field> {
        if self.unique_slot(slot, set) != Some(id) {
            return Err("Selected unique roll does not match the equipped item.".into());
        }
        let field = FIELDS
            .iter()
            .copied()
            .find(|f| f.unique == id && f.modifier == modifier)
            .and_then(|f| checked(catalog, id, slot, f))
            .ok_or("This unique roll field or current variant is not verified.")?;
        if !(field.min..=field.max).contains(&value) {
            return Err("Selected unique roll is outside the verified range.".into());
        }
        Ok(field)
    }

    pub fn unique_roll_fields(
        &self,
        slot: Slot,
        catalog: &Catalog<'_>,
    ) -> Vec<(Field, Option<i64>)> {
        let set = equip_scope(slot, self.weapon_view);
        let Some(id) = self.unique_slot(slot, set) else {
            return Vec::new();
        };
        FIELDS
            .iter()
            .copied()
            .filter_map(|f| checked(catalog, id, slot, f))
            .map(|f| {
                let selected = self
                    .unique_rolls
                    .iter()
                    .find(|r| r.slot == slot && r.set == set && r.field == f);
                (f, selected.map(|r| r.value))
            })
            .collect()
    }

    /// The caller explicitly declares a current-version item; a missing
    /// value clears the selection and does not choose a range endpoint.
    pub fn set_unique_roll(
        &mut self,
        slot: Slot,
        variant: u64,
        modifier: &str,
        value: Option<i64>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let set = equip_scope(slot, self.weapon_view);
        let id = self
            .unique_slot(slot, set)
            .ok_or("No item is equipped in this slot.")?;
        let field = match value {
            Some(value) => self.verified_unique_field(slot, set, id, modifier, value, catalog)?,
            None => {
                self.unique_rolls
                    .iter()
                    .find(|r| r.slot == slot && r.set == set && r.field.modifier == modifier)
                    .ok_or("There is no matching selected unique roll to clear.")?
                    .field
            }
        };
        if variant != field.variant {
            return Err(
                "This exact modifier is not verified for the declared item variant.".into(),
            );
        }
        self.unique_rolls
            .retain(|r| r.slot != slot || r.set != set || r.field.modifier != modifier);
        if let Some(value) = value {
            self.unique_rolls.push(Record {
                slot,
                set,
                field,
                value,
            });
            self.unique_rolls
                .sort_by_key(|r| (r.set, r.slot, r.field.modifier));
        }
        Ok(())
    }

    pub(super) fn project_unique_rolls(
        &self,
        slot: Slot,
        set: u8,
        catalog: &Catalog<'_>,
        item: &mut Value,
    ) {
        let Some(id) = item["id"].as_str() else {
            return;
        };
        let matching = self.unique_rolls.iter()
            .filter(|r| r.slot == slot && r.set == set && checked(catalog,id,slot,r.field).is_some())
            .map(|r| json!({"key":r.field.stat,"amount":r.value,"line":r.field.line,"source":r.field.modifier}))
            .collect::<Vec<_>>();
        if !matching.is_empty() {
            item["checked_unique_rolls"] = json!(matching);
        }
    }

    pub(super) fn decode_unique_rolls(
        &mut self,
        doc: &Value,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let rows = doc
            .as_array()
            .filter(|rows| (1..=64).contains(&rows.len()))
            .ok_or("Malformed saved unique rolls.")?;
        let mut selected = std::collections::BTreeSet::new();
        let mut records = Vec::new();
        for row in rows {
            let record = Record::parse(row, self, catalog)?;
            if !selected.insert((record.set, record.slot, record.field.modifier)) {
                return Err("Duplicate selected unique roll field.".into());
            }
            records.push(record);
        }
        records.sort_by_key(|r| (r.set, r.slot, r.field.modifier));
        self.unique_rolls = records;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_current_ullr_rolls_reopen_and_backup_without_promoting_templates() {
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let db = crate::Store::memory().unwrap();
        let saved = db
            .create("Explicit unique roll", "Warrior", "", false)
            .unwrap();
        let mut w = Workspace::default();
        let (slot, id) = (Slot::Boots, ULLR.unique);
        w.equip_base(slot, Some(id), &data).unwrap();
        assert_eq!(w.unique_roll_fields(slot, &data), vec![(ULLR, None)]);
        assert_eq!(w.to_json()["schema"], 1);
        assert!(w.items(&path)[0].get("checked_unique_rolls").is_none());
        for (variant, modifier, value) in [
            (2, ULLR.modifier, 20),
            (3, ULLR.modifier, 31),
            (3, ULLR.modifier, 19),
            (3, "mod:UniqueDomhanWitch6", 20),
        ] {
            assert!(
                w.set_unique_roll(slot, variant, modifier, Some(value), &data)
                    .is_err()
            );
        }
        w.set_unique_roll(slot, 3, ULLR.modifier, Some(23), &data)
            .unwrap();
        let before = w.clone();
        let doc = w.to_json();
        assert_eq!(doc["schema"], 8);
        for (key, bad) in [
            ("id", json!("unique:999")),
            ("modifier", json!("mod:UniqueDomhanWitch6")),
            ("value", json!(31)),
            ("variant", json!(2)),
            ("revision", json!("current")),
            ("slot", json!("helmet")),
            ("set", json!(2)),
        ] {
            let mut forged = doc.clone();
            forged["unique_rolls"][0][key] = bad;
            assert!(Workspace::from_json(&forged, &path).is_err(), "{key}");
        }
        let mut duplicate = doc.clone();
        duplicate["unique_rolls"]
            .as_array_mut()
            .unwrap()
            .push(doc["unique_rolls"][0].clone());
        assert!(Workspace::from_json(&duplicate, &path).is_err());
        assert_eq!(Workspace::from_json(&doc, &path).unwrap(), before);
        db.save_workspace(saved.id, 0, &w, &path).unwrap();
        let backup = db.export_backup(saved.id).unwrap();
        let fresh = crate::Store::memory().unwrap();
        let imported = fresh.import_backup_at(&backup, &path).unwrap();
        assert_eq!(
            fresh.load_workspace(imported.id, &path).unwrap().unwrap().1,
            before
        );
        let mut invalid_backup: Value = serde_json::from_slice(&backup).unwrap();
        invalid_backup["profile"]["workspace"]["unique_rolls"][0]["value"] = json!(9999);
        let count = fresh.list().unwrap().len();
        assert!(
            fresh
                .import_backup_at(&serde_json::to_vec(&invalid_backup).unwrap(), &path)
                .is_err()
        );
        assert_eq!(fresh.list().unwrap().len(), count);
        for set in [1, 2] {
            let items = w.items_for_set(&path, set);
            assert_eq!(items[0]["checked_unique_rolls"][0]["amount"], 23);
            assert_eq!(items[0]["checked_unique_rolls"][0]["key"], ULLR.stat);
            assert!(items[0].get("craft_exact").is_none());
        }
        w.equip_base(slot, None, &data).unwrap();
        assert!(w.to_json().get("unique_rolls").is_none());
        w.equip_base(slot, Some(id), &data).unwrap();
        assert_eq!(w.unique_roll_fields(slot, &data), vec![(ULLR, None)]);
        w.set_unique_roll(slot, 3, ULLR.modifier, Some(20), &data)
            .unwrap();
        w.set_unique_roll(slot, 3, ULLR.modifier, None, &data)
            .unwrap();
        assert_eq!(w.unique_roll_fields(slot, &data), vec![(ULLR, None)]);
    }
}
