//! Saved, explicit ordinary socket plans. The checked fixture projection is
//! not reused as a whole-build model; only individually verified typed rune
//! effects are forwarded to the draft character sheet.
use super::{Catalog, Workspace, equip_scope};
use crate::Result;
use loadout::{GearClass, Slot};
use serde_json::{Value, json};
use sockets::{Item, Socket};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub slot: Slot,
    pub set: u8,
    pub item: String,
    pub sockets: Vec<Socket>,
}
#[derive(Clone)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub lines: Vec<String>,
}
#[derive(Clone)]
pub struct SocketPlan {
    pub name: String,
    pub limit: usize,
    pub sockets: Option<Vec<Socket>>,
    pub choices: Vec<Choice>,
}

fn ordinary_item(c: &Catalog<'_>, slot: Slot, id: &str) -> Option<(Item, String)> {
    let (source, base, kind) = c.gear_info(id)?;
    if kind != loadout::ItemKind::Base {
        return None; // exceptional unique/socket rules are not inferred
    }
    let class = GearClass::from_base_category(&base.category)?;
    let (name, category, limit) = match class {
        GearClass::Helmet => ("ordinary helmet", "Helmet", 1),
        GearClass::Body => ("ordinary body armour", "Body Armour", 2),
        GearClass::Gloves => ("ordinary gloves", "Gloves", 1),
        GearClass::Boots => ("ordinary boots", "Boots", 1),
        GearClass::Focus => ("ordinary focus", "Focus", 1),
        GearClass::Sceptre => ("ordinary sceptre", "Sceptre", 1),
        GearClass::Shield => ("ordinary shield", "Shield", 1),
        GearClass::OneHandWeapon if base.category == "Wands" => {
            ("ordinary wand", "Wand or Staff", 1)
        }
        GearClass::TwoHandWeapon if base.category == "Staves" => {
            ("ordinary staff", "Wand or Staff", 2)
        }
        GearClass::OneHandWeapon => ("ordinary one-handed weapon", "Martial Weapon", 1),
        GearClass::TwoHandWeapon | GearClass::Bow => {
            ("ordinary two-handed weapon", "Martial Weapon", 2)
        }
        _ => return None,
    };
    Some((
        Item {
            slot: slot.key(),
            name,
            category,
            worksheet_limit: limit,
        },
        source.name,
    ))
}

impl Catalog<'_> {
    fn socket_catalog(&self) -> Result<&sockets::Catalog> {
        self.socket_catalog
            .get_or_init(|| sockets::read_catalog(self.root).map_err(|e| e.to_string()))
            .as_ref()
            .map_err(|e| e.clone().into())
    }
}
impl Workspace {
    fn socket_item_id(&self, slot: Slot, set: u8) -> Option<&str> {
        if set == 2 {
            self.swap_gear.as_ref()?.equipped(slot)
        } else {
            self.loadout.equipped(slot)
        }
    }
    pub fn socket_plan(&self, slot: Slot, c: &Catalog<'_>) -> Result<Option<SocketPlan>> {
        let set = equip_scope(slot, self.weapon_view);
        let Some(id) = self.socket_item_id(slot, set) else {
            return Ok(None);
        };
        let Some((item, name)) = ordinary_item(c, slot, id) else {
            return Ok(None);
        };
        let augments = c.socket_catalog()?;
        let choices = augments
            .iter()
            .filter_map(|(id, augment)| {
                sockets::effect(item, augment).map(|lines| Choice {
                    id: id.clone(),
                    name: augment.name.clone(),
                    lines: lines.to_vec(),
                })
            })
            .collect();
        let sockets = self
            .item_sockets
            .iter()
            .find(|r| r.slot == slot && r.set == set)
            .map(|r| r.sockets.clone());
        Ok(Some(SocketPlan {
            name,
            limit: item.worksheet_limit,
            sockets,
            choices,
        }))
    }
    pub fn set_item_sockets(
        &mut self,
        slot: Slot,
        states: Option<Vec<Socket>>,
        c: &Catalog<'_>,
    ) -> Result<()> {
        let set = equip_scope(slot, self.weapon_view);
        let id = self
            .socket_item_id(slot, set)
            .ok_or("Equip a supported ordinary base first.")?
            .to_owned();
        let mut next = self.item_sockets.clone();
        next.retain(|r| r.slot != slot || r.set != set);
        if let Some(sockets) = states {
            next.push(Record {
                slot,
                set,
                item: id,
                sockets,
            });
        }
        next.sort_by_key(|r| (r.set, r.slot));
        self.validate_item_sockets(&next, c)?;
        self.item_sockets = next;
        Ok(())
    }
    pub(super) fn validate_item_sockets(&self, rows: &[Record], c: &Catalog<'_>) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let augments = c.socket_catalog()?;
        let mut slots = BTreeSet::new();
        let mut scoped_limits = [BTreeSet::new(), BTreeSet::new()];
        for r in rows {
            if r.set != equip_scope(r.slot, r.set)
                || !slots.insert((r.set, r.slot))
                || self.socket_item_id(r.slot, r.set) != Some(r.item.as_str())
            {
                return Err(
                    "Saved socket record does not match the equipped item and weapon set.".into(),
                );
            }
            let (item, _) = ordinary_item(c, r.slot, &r.item)
                .ok_or("This item's socket rules are not verified.")?;
            if r.sockets.len() > item.worksheet_limit {
                return Err("Socket count exceeds the checked ordinary capacity.".into());
            }
            for id in r.sockets.iter().filter_map(Socket::id) {
                let aug = augments.get(id).ok_or("Unknown or unsupported augment.")?;
                if sockets::effect(item, aug).is_none() {
                    return Err("This augment is not compatible with the selected item.".into());
                }
                if aug.limited_to_one() {
                    for (i, names) in scoped_limits.iter_mut().enumerate() {
                        if (r.set == 0 || r.set as usize == i + 1) && !names.insert(id) {
                            return Err(
                                "A limited augment would occur twice in this weapon set.".into()
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn project_sockets(&self, slot: Slot, set: u8, c: &Catalog<'_>, view: &mut Value) {
        let set = equip_scope(slot, set);
        let Some(record) = self
            .item_sockets
            .iter()
            .find(|r| r.set == set && r.slot == slot)
        else {
            return;
        };
        let Some((item, _)) = ordinary_item(c, slot, &record.item) else {
            return;
        };
        let Ok(augments) = c.socket_catalog() else {
            return;
        };
        let mut stats = Vec::new();
        let mut notes = Vec::new();
        let mut rows = Vec::new();
        for (i, s) in record.sockets.iter().enumerate() {
            let mut row = s.as_json();
            if let Some(id) = s.id()
                && let Some(a) = augments.get(id)
                && let Some(lines) = sockets::effect(item, a)
            {
                row["name"] = json!(a.name);
                row["effects"] = json!(lines);
                let full_id = row["id"].as_str().unwrap_or_default();
                let rune = &calc::socket_effects::catalog()["runes"][full_id];
                let level = rune["required_level"].as_u64();
                let target = if matches!(
                    item.category,
                    "Body Armour" | "Helmet" | "Gloves" | "Boots" | "Focus" | "Shield"
                ) {
                    "Armour"
                } else {
                    item.category
                };
                let effect = &rune["targets"][target];
                match (effect["stat_id"].as_str(), effect["amount"].as_i64(), level) {
                    (
                        Some(
                            stat @ ("base_fire_damage_resistance_%"
                            | "base_cold_damage_resistance_%"),
                        ),
                        Some(amount),
                        Some(level),
                    ) if self.level.is_some_and(|actual| u64::from(actual) >= level)
                        && effect["local"] == false
                        && lines.iter().any(|line| effect["label"] == *line) =>
                    {
                        stats.push(json!([
                            stat,
                            amount,
                            format!("{} · socket {}", a.name, i + 1)
                        ]));
                    }
                    (_, _, Some(level))
                        if self.level.is_none_or(|actual| u64::from(actual) < level) =>
                    {
                        notes.push(format!(
                            "Socket {}: {} is not counted (requires recorded level {level}).",
                            i + 1,
                            a.name
                        ))
                    }
                    _ => notes.push(format!(
                        "Socket {}: {} effect shown from the catalog; not counted by this sheet.",
                        i + 1,
                        a.name
                    )),
                }
            }
            rows.push(row);
        }
        view["sockets"] = json!(
            record
                .sockets
                .iter()
                .map(Socket::as_json)
                .collect::<Vec<_>>()
        );
        view["socket_details"] = json!(rows);
        view["socket_stats"] = json!(stats);
        view["socket_notes"] = json!(notes);
    }
}

impl Record {
    pub(super) fn to_json(&self) -> Value {
        json!({"slot":self.slot.key(),"set":self.set,"item":self.item,"sockets":self.sockets.iter().map(Socket::as_json).collect::<Vec<_>>()})
    }
    pub(super) fn parse(doc: &Value) -> Result<Self> {
        if doc.as_object().is_none_or(|v| v.len() != 4) {
            return Err("Malformed item socket record.".into());
        }
        let slot = doc["slot"]
            .as_str()
            .ok_or("Missing socket item slot.")?
            .parse()?;
        let set = doc["set"]
            .as_u64()
            .filter(|n| *n <= 2)
            .ok_or("Invalid socket weapon set.")? as u8;
        let item = doc["item"]
            .as_str()
            .filter(|x| (1..=250).contains(&x.len()))
            .ok_or("Missing socket item identity.")?
            .to_owned();
        let sockets = doc["sockets"]
            .as_array()
            .filter(|r| r.len() <= 2)
            .ok_or("Invalid ordinary socket list.")?
            .iter()
            .map(Socket::from_json)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Self {
            slot,
            set,
            item,
            sockets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    const ROBE: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame";
    const BONE: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
    const SIPHON: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand4";

    #[test]
    fn exact_socket_records_round_trip_in_ordinary_workspace_backup() {
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let mut w = Workspace::default();
        w.equip_base(Slot::Body, Some(ROBE), &c).unwrap();
        w.equip_base(Slot::MainHand, Some(BONE), &c).unwrap();
        assert!(
            w.socket_plan(Slot::Body, &c)
                .unwrap()
                .unwrap()
                .sockets
                .is_none()
        );
        assert_eq!(w.socket_plan(Slot::Body, &c).unwrap().unwrap().limit, 2);
        let mixed = vec![Socket::Unknown, Socket::Filled("RuneFireGreater".into())];
        w.set_item_sockets(Slot::Body, Some(mixed.clone()), &c)
            .unwrap();
        assert!(
            w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Empty; 2]), &c)
                .is_err()
        );
        assert!(
            w.set_item_sockets(
                Slot::MainHand,
                Some(vec![Socket::Filled("TalismanSpecial7".into())]),
                &c
            )
            .is_err()
        );
        w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Empty]), &c)
            .unwrap();
        w.weapon_view = 2;
        w.equip_base(Slot::MainHand, Some(SIPHON), &c).unwrap();
        w.set_item_sockets(
            Slot::MainHand,
            Some(vec![Socket::Filled("RuneEnhance".into())]),
            &c,
        )
        .unwrap();
        assert_eq!(
            w.items_for_set(&path, 1)
                .iter()
                .find(|i| i["slot"] == "main")
                .unwrap()["sockets"][0]["state"],
            "empty"
        );
        assert_eq!(
            w.items(&path).iter().find(|i| i["slot"] == "main").unwrap()["sockets"][0]["id"],
            "Metadata/Items/SoulCores/RuneEnhance"
        );
        let fire = |w: &Workspace| {
            calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                class: [7, 7, 15],
                level: w.level,
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[],
                campaign: Default::default(),
                gear: &w.items(&path),
            })
            .unwrap()
            .resistance_contributions[0]
        };
        w.level = Some(29);
        assert_eq!(fire(&w), 0);
        w.level = Some(30);
        assert_eq!(fire(&w), 18);
        let db = Store::memory().unwrap();
        let a = db.create("Sockets QA", "Witch", "", false).unwrap();
        db.save_workspace(a.id, 0, &w, &path).unwrap();
        let bytes = db.export_backup(a.id).unwrap();
        let restored = db.import_backup_at(&bytes, &path).unwrap();
        let (_, found) = db.load_workspace(restored.id, &path).unwrap().unwrap();
        assert_eq!(found, w);
        assert_eq!(
            found.socket_plan(Slot::Body, &c).unwrap().unwrap().sockets,
            Some(mixed)
        );
        let mut tampered: Value = serde_json::from_slice(&bytes).unwrap();
        tampered["profile"]["workspace"]["item_sockets"][0]["item"] = json!("invalid");
        assert!(
            db.import_backup_at(&serde_json::to_vec(&tampered).unwrap(), &path)
                .is_err()
        );
        w.equip_base(Slot::MainHand, Some(BONE), &c).unwrap();
        assert!(
            w.socket_plan(Slot::MainHand, &c)
                .unwrap()
                .unwrap()
                .sockets
                .is_none()
        );
        w.weapon_view = 1;
        assert_eq!(
            w.socket_plan(Slot::MainHand, &c).unwrap().unwrap().sockets,
            Some(vec![Socket::Empty])
        );
        w.equip_base(Slot::MainHand, Some(BONE), &c).unwrap(); // same base does not wipe the socket plan
        assert_eq!(
            w.socket_plan(Slot::MainHand, &c).unwrap().unwrap().sockets,
            Some(vec![Socket::Empty])
        );
    }
}
