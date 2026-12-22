//! Saved, explicit ordinary socket plans. The checked fixture projection is
//! not reused as a whole-build model; only individually verified typed rune
//! effects are forwarded to the draft character sheet.
mod resource_effects;
use super::{Catalog, Workspace, equip_scope};
use crate::Result;
use loadout::{GearClass, Slot};
use serde_json::{Value, json};
use sockets::Socket;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

const AUGMENT_PREFIX: &str = "Metadata/Items/SoulCores/";
const RUNEFORGED_RINGMAIL_GAUNTLETS: &str =
    "Metadata/Items/Armours/Gloves/FourGlovesStrDex1Verisium";
const MAX_SOCKETS: usize = 6;
static CAPS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../assets/preview/item-socket-caps.json"
    ))
    .expect("pinned item socket ceilings")
});
pub(super) type Augments = BTreeMap<String, catalog::Entry>;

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
    pub bonded: Vec<String>,
    pub art: Option<String>,
    pub required_level: Option<u64>,
    pub kind: Option<String>,
    pub existing_only: bool,
    limit: Option<String>,
    resource_effect: Option<resource_effects::Effect>,
}
#[derive(Clone)]
pub struct SocketPlan {
    pub name: String,
    pub item_id: String,
    pub limit: usize,
    pub sockets: Option<Vec<Socket>>,
    pub choices: Vec<Choice>,
}

struct Item {
    name: String,
    category: String,
    limit: usize,
    modeled_limit: usize,
    runeforged: bool,
}
fn ordinary_item(c: &Catalog<'_>, id: &str) -> Option<Item> {
    let (source, base, kind) = c.gear_info(id)?;
    if kind != loadout::ItemKind::Base {
        return None; // exceptional unique/socket rules are not inferred
    }
    let class = GearClass::from_base_category(&base.category)?;
    let modeled_limit = match class {
        GearClass::Body | GearClass::TwoHandWeapon | GearClass::Bow => 2,
        _ => 1,
    };
    let limit = CAPS["caps"][id]
        .as_u64()
        .map(|n| n as usize)
        .filter(|n| (1..=MAX_SOCKETS).contains(n))?;
    let detail: Value = serde_json::from_str(&base.detail).ok()?;
    let runeforged = detail["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|tag| tag == "runeforged");
    Some(Item {
        name: source.name,
        category: base.category,
        limit,
        modeled_limit,
        runeforged,
    })
}
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        out.push_str(before);
        if let Some((token, tail)) = after.split_once(']') {
            out.push_str(token.rsplit('|').next().unwrap_or(token));
            rest = tail;
        } else {
            out.push('[');
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}
fn rating(target: &str, category: &str) -> i8 {
    if target == category {
        return 4;
    }
    let shield_a = matches!(category, "Bucklers" | "Targes");
    let shield_b = matches!(category, "Shields" | "Tower Shields" | "Crest Shields");
    let armour = shield_a
        || shield_b
        || matches!(
            category,
            "Body Armours" | "Helmets" | "Gloves" | "Boots" | "Foci" | "Focus"
        );
    let wand_staff = matches!(category, "Wands" | "Staves");
    let caster = wand_staff || category == "Sceptres";
    let martial = matches!(
        category,
        "Bows"
            | "Bow"
            | "Crossbows"
            | "Quarterstaves"
            | "Spears"
            | "Talismans"
            | "Traps"
            | "One Hand Axes"
            | "Two Hand Axes"
            | "One Hand Maces"
            | "Two Hand Maces"
            | "One Hand Swords"
            | "Two Hand Swords"
            | "Claws"
            | "Daggers"
            | "Flails"
    );
    match target {
        "One Hand Mace or Quarterstaff"
            if matches!(category, "One Hand Maces" | "Quarterstaves") =>
        {
            3
        }
        "Crossbow, Bow or Spear" if matches!(category, "Crossbows" | "Bows" | "Bow" | "Spears") => {
            3
        }
        "One Hand Mace, Two Hand Mace or Talisman"
            if matches!(category, "One Hand Maces" | "Two Hand Maces" | "Talismans") =>
        {
            3
        }
        "Quarterstaff or Spear" if matches!(category, "Quarterstaves" | "Spears") => 3,
        "Sword" if matches!(category, "One Hand Swords" | "Two Hand Swords") => 3,
        "Parrying Shields" if shield_a => 3,
        "Other Shields" if shield_b => 3,
        "Shields" if shield_a || shield_b => 3,
        "Armour" if armour => 2,
        "Martial Weapon" if martial => 2,
        "Wand or Staff" if wand_staff => 2,
        "Caster Weapon" if caster => 2,
        "Martial Weapon, Wand or Staff" if martial || wand_staff => 1,
        "Weapon" if martial || caster => 1,
        "All Equipment" => 0,
        _ => -1,
    }
}
fn compatible(item: &Item, entry: &catalog::Entry) -> Option<Choice> {
    let record: Value = serde_json::from_str(&entry.detail).ok()?;
    let augment = &record["augment"];
    let groups = augment["categories"].as_object()?;
    let mut choices = groups
        .values()
        .filter_map(|v| {
            let rank = if let Some(targets) = v["target"].as_array() {
                targets
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|t| rating(&plain(t), &item.category))
                    .max()?
            } else {
                rating(&plain(v["target"].as_str()?), &item.category)
            };
            (rank >= 0).then_some((rank, v))
        })
        .collect::<Vec<_>>();
    choices.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    let (rank, effect) = choices.first()?;
    if choices.get(1).is_some_and(|(next, _)| rank == next) {
        return None;
    }
    let lines = |key| {
        effect[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(plain)
            .collect::<Vec<_>>()
    };
    let limit = augment["limit"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s == "1" {
                entry.id.clone()
            } else if s.contains("Ancient") {
                "@ancient".into()
            } else if s.contains("Aldur") {
                "@aldur".into()
            } else {
                "@unverified".into()
            }
        });
    if limit.as_deref() == Some("@unverified") {
        return None;
    }
    let lines_main = lines("stat_text");
    let bonded = lines("bonded_stat_text");
    if lines_main.is_empty() && bonded.is_empty() {
        return None;
    }
    Some(Choice {
        id: entry.id.strip_prefix(AUGMENT_PREFIX)?.into(),
        name: entry.name.clone(),
        lines: lines_main,
        bonded,
        art: record["art"].as_str().map(str::to_owned),
        required_level: augment["required_level"].as_u64(),
        kind: augment["type_id"].as_str().map(str::to_owned),
        existing_only: record["state"] != "released",
        resource_effect: resource_effects::checked(entry, &record, effect),
        limit,
    })
}

fn augment_is_retired(entry: Option<&catalog::Entry>) -> bool {
    entry
        .and_then(|entry| serde_json::from_str::<Value>(&entry.detail).ok())
        .is_some_and(|record| record["state"] != "released")
}

impl Catalog<'_> {
    fn socket_catalog(&self) -> Result<&Augments> {
        self.socket_catalog
            .get_or_init(|| {
                catalog::recorded_augments(self.root)
                    .map(|rows| {
                        rows.into_iter()
                            .filter_map(|row| {
                                row.id
                                    .strip_prefix(AUGMENT_PREFIX)
                                    .map(str::to_owned)
                                    .map(|id| (id, row))
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string())
            })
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
        let Some(item) = ordinary_item(c, id) else {
            return Ok(None);
        };
        let augments = c.socket_catalog()?;
        let sockets = self
            .item_sockets
            .iter()
            .find(|r| r.slot == slot && r.set == set)
            .map(|r| r.sockets.clone());
        let mut choices = augments
            .values()
            .filter_map(|augment| compatible(&item, augment))
            .filter(|choice| {
                !choice.existing_only
                    || sockets
                        .iter()
                        .flatten()
                        .any(|socket| socket.id() == Some(choice.id.as_str()))
            })
            .collect::<Vec<_>>();
        choices.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(Some(SocketPlan {
            name: item.name,
            item_id: id.into(),
            limit: item.limit,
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
            let previous = self
                .item_sockets
                .iter()
                .find(|r| r.slot == slot && r.set == set && r.item == id);
            let augments = c.socket_catalog()?;
            for (i, socket) in sockets.iter().enumerate() {
                let Some(augment_id) = socket.id() else {
                    continue;
                };
                if augment_is_retired(augments.get(augment_id))
                    && previous.and_then(|r| r.sockets.get(i)) != Some(socket)
                {
                    return Err(
                        "This retired augment can only remain in its original saved socket.".into(),
                    );
                }
            }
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
            let item =
                ordinary_item(c, &r.item).ok_or("This item's socket rules are not verified.")?;
            if r.sockets.len() > item.limit {
                return Err("Socket count exceeds the pinned ceiling for this item.".into());
            }
            for id in r.sockets.iter().filter_map(Socket::id) {
                let choice = augments.get(id).and_then(|aug| compatible(&item, aug))
                    .ok_or("This augment is not compatible with the selected item, or its target is unverified.")?;
                if let Some(limit) = choice.limit {
                    for (i, names) in scoped_limits.iter_mut().enumerate() {
                        if (r.set == 0 || r.set as usize == i + 1) && !names.insert(limit.clone()) {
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
        let Some(item) = ordinary_item(c, &record.item) else {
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
                && let Some(a) = augments.get(id).and_then(|e| compatible(&item, e))
            {
                row["name"] = json!(a.name);
                row["effects"] = json!(a.lines);
                row["bonded_effects"] = json!(a.bonded);
                row["art"] = json!(a.art);
                let full_id = row["id"].as_str().unwrap_or_default();
                let rune = &calc::socket_effects::catalog()["runes"][full_id];
                let level = a.required_level;
                let chosen = rune["targets"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(target, _)| rating(target, &item.category) >= 0)
                    .max_by_key(|(target, _)| rating(target, &item.category));
                let effect = chosen.map(|(_, effect)| effect).unwrap_or(&Value::Null);
                if let Some(resource) = a.resource_effect
                    && !item.runeforged
                    && i < item.modeled_limit
                    && let Some(level) = self.level
                {
                    if level >= resource.required_level {
                        stats.push(json!([
                            resource.key,
                            resource.amount,
                            format!("{} · socket {}", a.name, i + 1)
                        ]));
                        row["checked_resource_effect"] = json!({"key":resource.key,"line":resource.label,"amount":resource.amount,"local":resource.local});
                        rows.push(row);
                        continue;
                    }
                    row["ineligible_resource_effect"] = json!(resource.label);
                }
                match (effect["stat_id"].as_str(), effect["amount"].as_i64(), level) {
                    (Some(stat), Some(amount), Some(level))
                        if self.level.is_some_and(|actual| u64::from(actual) >= level)
                            && (!item.runeforged
                            // Independently replayed in the offline planner:
                            // only this ordinary first-slot effect is verified.
                            || (record.item == RUNEFORGED_RINGMAIL_GAUNTLETS
                                && i == 0
                                && id == "RuneFireGreater"))
                            && i < item.modeled_limit
                            && rune["required_level"].as_u64() == Some(level)
                            && effect["local"].is_boolean()
                            && a.lines.iter().any(|line| effect["label"] == *line) =>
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
            .filter(|r| r.len() <= MAX_SOCKETS)
            .ok_or("Invalid item socket list.")?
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
    fn runeforged_exact_base_ceiling_and_exact_augment_filter() {
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let mut w = Workspace::default();
        const RUNEFORGED: &str = "Metadata/Items/Armours/Gloves/FourGlovesStrDex1Verisium";
        w.equip_base(Slot::Gloves, Some(RUNEFORGED), &c).unwrap();
        let plan = w.socket_plan(Slot::Gloves, &c).unwrap().unwrap();
        assert_eq!(plan.name, "Runeforged Ringmail Gauntlets");
        assert_eq!(plan.limit, 3);
        assert!(plan.sockets.is_none());
        let frost = plan
            .choices
            .iter()
            .find(|r| r.id == "RuneColdGreater")
            .unwrap();
        assert_eq!(frost.lines, ["+18% to Cold Resistance"]);
        assert!(
            frost
                .art
                .as_deref()
                .is_some_and(|path| path.starts_with("assets/"))
        );
        assert!(!frost.bonded.is_empty());
        assert!(!plan.choices.iter().any(|r| r.id == "TalismanSpecial7"));
        w.level = Some(75);
        w.set_item_sockets(
            Slot::Gloves,
            Some(vec![
                Socket::Unknown,
                Socket::Empty,
                Socket::Filled("RuneColdGreater".into()),
            ]),
            &c,
        )
        .unwrap();
        assert!(
            w.set_item_sockets(Slot::Gloves, Some(vec![Socket::Empty; 4]), &c)
                .is_err()
        );
        let restored = Workspace::from_json(&w.to_json(), &path).unwrap();
        let item = &restored.items(&path)[0];
        assert_eq!(
            item["sockets"][2]["id"],
            "Metadata/Items/SoulCores/RuneColdGreater"
        );
        assert_eq!(
            item["socket_details"][2]["effects"][0],
            "+18% to Cold Resistance"
        );
        assert_eq!(item["socket_stats"], json!([])); // bonded state has not been verified
    }

    #[test]
    fn runeforged_desert_rune_counts_only_verified_first_socket() {
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let mut w = Workspace::default();
        w.equip_base(Slot::Gloves, Some(RUNEFORGED_RINGMAIL_GAUNTLETS), &c)
            .unwrap();
        let fire = Socket::Filled("RuneFireGreater".into());
        w.set_item_sockets(
            Slot::Gloves,
            Some(vec![fire.clone(), Socket::Empty, fire]),
            &c,
        )
        .unwrap();
        w.level = Some(29);
        assert_eq!(w.items(&path)[0]["socket_stats"], json!([]));
        w.level = Some(30);
        let items = w.items(&path);
        assert_eq!(
            items[0]["socket_stats"],
            json!([[
                "base_fire_damage_resistance_%",
                18,
                "Greater Desert Rune · socket 1"
            ]])
        );
        assert_eq!(
            items[0]["socket_details"][2]["effects"][0],
            "+18% to Fire Resistance"
        );
        assert!(
            !items[0]["socket_details"][0]["bonded_effects"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            items[0]["socket_notes"][0]
                .as_str()
                .unwrap()
                .contains("Socket 3")
        );
    }

    #[test]
    fn exact_rabbit_spirit_is_local_and_single_set_in_a_fresh_huntress() {
        use crafting::workbench::{self as bench, Item as Crafted, Pool, Rarity, RecordedAffix};
        const CLASPED: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
        const RABBIT: &str = "TalismanRabbit";
        let rabbit = || Some(vec![Socket::Filled(RABBIT.into())]);
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let class = catalog::class_attributes(&path, "Huntress").unwrap();
        let mut w = Workspace {
            level: Some(90),
            ..Default::default()
        };
        let pool = Pool::load(&path, CLASPED).unwrap();
        let item = Crafted::ordinary(
            CLASPED,
            82,
            Rarity::Rare,
            vec![RecordedAffix {
                id: "mod:LocalIncreasedSpiritPercent8".into(),
                rolls: vec![65],
            }],
        );
        let exact = bench::portable::encode(&item, &pool).unwrap();
        w.equip_craft(Slot::OffHand, &exact, &c).unwrap();
        w.equip_base(Slot::Body, Some(ROBE), &c).unwrap();
        let view = |w: &Workspace, set: u8| {
            let items = w.items_for_set(&path, set);
            calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                class,
                level: w.level,
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[calc::draft_sheet::PassiveInput {
                    id: "54814".into(),
                    name: "Profane Commander".into(),
                    stats: vec!["4% increased Spirit".into()],
                }],
                campaign: calc::campaign::Totals {
                    spirit: 30,
                    ..Default::default()
                },
                mana_from_one_sixth_of_life: false,
                gear: calc::skill_system::GearContext::from_selected_set(
                    calc::skill_system::ActiveWeaponSet::try_from(set).unwrap(),
                    &items,
                ),
            })
            .unwrap()
        };
        assert_eq!(view(&w, 1).spirit_pool, Some(202.)); // (165 + 30) × 1.04
        w.set_item_sockets(Slot::Body, rabbit(), &c).unwrap();
        assert_eq!(view(&w, 1).spirit_pool, Some(202.)); // Body Armour is rarity only
        assert!(w.set_item_sockets(Slot::OffHand, rabbit(), &c).is_err()); // one per active set
        w.set_item_sockets(Slot::Body, None, &c).unwrap();
        w.set_item_sockets(Slot::OffHand, rabbit(), &c).unwrap();
        w.weapon_view = 2;
        w.equip_base(Slot::OffHand, Some(CLASPED), &c).unwrap();
        assert_eq!(view(&w, 2).spirit_pool, Some(135.)); // no Set I leakage
        w.set_item_sockets(Slot::OffHand, rabbit(), &c).unwrap();
        let a = view(&w, 1);
        let b = view(&w, 2);
        assert!(a.spirit_efficiency_verified && b.spirit_efficiency_verified);
        assert_eq!(a.spirit_pool, Some(218.)); // (180 + 30) × 1.04
        assert_eq!(b.spirit_pool, Some(150.)); // (115 + 30) × 1.04
        assert!(
            a.sources
                .iter()
                .any(|source| source.contains("+15% local Spirit · Rabbit Idol · socket 1"))
        );
        assert!(
            a.sources
                .iter()
                .any(|source| source.contains("+180 Spirit (100 base, +80% local)"))
        );
        assert!(
            b.sources
                .iter()
                .any(|source| source.contains("+115 Spirit (100 base, +15% local)"))
        );
        let db = Store::memory().unwrap();
        let profile = db.create("Rabbit QA", "Huntress", "", false).unwrap();
        db.save_workspace(profile.id, 0, &w, &path).unwrap();
        let backup = db.export_backup(profile.id).unwrap();
        let other = Store::memory().unwrap();
        let restored = other.import_backup_at(&backup, &path).unwrap();
        let (_, found) = other.load_workspace(restored.id, &path).unwrap().unwrap();
        assert_eq!(view(&found, 1).spirit_pool, Some(218.));
        assert_eq!(view(&found, 2).spirit_pool, Some(150.));
        let valid = found.to_json();
        let amend = |edit: fn(&mut Value)| {
            let mut mutated = valid.clone();
            edit(&mut mutated["item_sockets"]);
            assert!(Workspace::from_json(&mutated, &path).is_err());
        };
        amend(|rows| {
            rows[0]["item"] = json!("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre3")
        });
        amend(|rows| rows[0]["set"] = json!(2)); // collides with existing Set II record
        amend(|rows| rows[0]["socket_stats"] = json!([["local_spirit_+%", 99, "not native"]]));
    }

    #[test]
    fn exact_resource_augments_scope_to_selected_gear_level_and_reservation_mode() {
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let mut w = Workspace::default();
        const HELMET: &str = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
        let filled = |id: &str| Socket::Filled(id.into());
        let stats = |w: &Workspace, set: u8| {
            let items = w.items_for_set(&path, set);
            calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                class: [7, 7, 15],
                level: w.level,
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[],
                campaign: Default::default(),
                mana_from_one_sixth_of_life: false,
                gear: calc::skill_system::GearContext::from_selected_set(
                    calc::skill_system::ActiveWeaponSet::try_from(set).unwrap(),
                    &items,
                ),
            })
            .unwrap()
        };
        w.equip_base(Slot::Body, Some(ROBE), &c).unwrap();
        w.equip_base(Slot::Helmet, Some(HELMET), &c).unwrap();
        w.equip_base(Slot::MainHand, Some(BONE), &c).unwrap();
        w.equip_base(Slot::OffHand, Some(SCEPTRE), &c).unwrap();
        let regen = |sheet: &calc::draft_sheet::Sheet, factor: f64| {
            Some(((sheet.known_mana.unwrap() as f64 * 0.04 * factor + 1e-8) * 10.).round() / 10.)
        };
        w.set_item_sockets(
            Slot::Body,
            Some(vec![
                filled("RuneManaRecoveryGreater"),
                filled("RuneManaRecoveryGreater"),
                filled("RuneManaRecoveryGreater"),
            ]),
            &c,
        )
        .unwrap();
        w.set_item_sockets(Slot::Helmet, Some(vec![filled("TalismanSpecial7")]), &c)
            .unwrap();
        assert!(
            w.set_item_sockets(Slot::OffHand, Some(vec![filled("TalismanSpecial7")]), &c)
                .is_err()
        );
        w.set_item_sockets(
            Slot::MainHand,
            Some(vec![filled("RuneManaRecoveryPerfect")]),
            &c,
        )
        .unwrap();
        w.weapon_view = 2;
        w.equip_base(Slot::OffHand, Some(SCEPTRE), &c).unwrap();
        assert!(
            w.set_item_sockets(Slot::OffHand, Some(vec![filled("TalismanSpecial7")]), &c)
                .is_err()
        );
        w.level = Some(29);
        assert_eq!(stats(&w, 1).known_mana_regen, regen(&stats(&w, 1), 1.));
        w.level = Some(49);
        let below = stats(&w, 1);
        assert!(below.spirit_efficiency_verified);
        assert_eq!(below.spirit_efficiency.applied(true, true), 0.);
        assert_eq!(below.known_mana_regen, regen(&below, 1.36));
        w.level = Some(50);
        let set_i = stats(&w, 1);
        let set_ii = stats(&w, 2);
        for sheet in [&set_i, &set_ii] {
            assert!(sheet.spirit_efficiency_verified, "{:?}", sheet.omitted);
            assert_eq!(sheet.spirit_efficiency.applied(false, false), 0.);
            assert_eq!(sheet.spirit_efficiency.applied(true, false), 8.);
            assert_eq!(sheet.spirit_efficiency.applied(true, true), 8.);
            assert_eq!(sheet.spirit_pool, Some(100.));
        }
        assert_eq!(set_i.known_mana_regen, regen(&set_i, 1.71));
        assert_eq!(set_ii.known_mana_regen, regen(&set_ii, 1.36));
        assert!(set_i.sources.iter().any(|r| {
            r.contains("+35 Mana Regeneration Rate (%) · Perfect Inspiration Rune · socket 1")
        }));
        assert!(
            set_i
                .omitted
                .iter()
                .any(|r| r.contains("Socket 3: Greater Inspiration Rune"))
        );
        let found = Workspace::from_json(&w.to_json(), &path).unwrap();
        assert_eq!(found, w);
        assert_eq!(stats(&found, 1).known_mana_regen, set_i.known_mana_regen);
        let mut no_helm = w.clone();
        no_helm
            .set_item_sockets(Slot::Helmet, Some(vec![Socket::Empty]), &c)
            .unwrap();
        no_helm
            .set_item_sockets(Slot::OffHand, Some(vec![filled("TalismanSpecial7")]), &c)
            .unwrap();
        let sceptre_effect = stats(&no_helm, 2);
        assert!(sceptre_effect.spirit_efficiency_verified);
        assert_eq!(sceptre_effect.spirit_efficiency.applied(true, true), 0.);
        no_helm
            .set_item_sockets(Slot::Helmet, Some(vec![Socket::Unknown]), &c)
            .unwrap();
        assert!(!stats(&no_helm, 2).spirit_efficiency_verified);
    }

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
        assert_eq!(w.socket_plan(Slot::Body, &c).unwrap().unwrap().limit, 4);
        let mixed = vec![Socket::Unknown, Socket::Filled("RuneFireGreater".into())];
        w.set_item_sockets(Slot::Body, Some(mixed.clone()), &c)
            .unwrap();
        assert!(
            w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Empty; 4]), &c)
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
                mana_from_one_sixth_of_life: false,
                gear: calc::skill_system::GearContext::from_selected_set(
                    calc::skill_system::ActiveWeaponSet::try_from(w.weapon_view).unwrap(),
                    &w.items(&path),
                ),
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
