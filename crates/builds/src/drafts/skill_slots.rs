//! Equipped top-level skill gem limits. This does not count support links,
//! nested skills, hotbar bindings, or skills granted by items/ascendancy.
use super::{Catalog, Workspace};
use loadout::Slot;
use std::collections::BTreeSet;

pub const BASE_SKILL_SLOTS: usize = 9;
pub const UNSET_RING: &str = "Metadata/Items/Rings/FourRing11";
const BURSTING_DECAY: &str = "unique:362";
pub(super) const ITEM_TRIGGERED_SPARK: &str =
    "Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotState {
    Equipped,
    Overflow,
    Duplicate,
    GrantedSkill,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillSlots {
    pub capacity: usize,
    pub used: usize,
    pub rows: Vec<SlotState>,
}

impl Catalog<'_> {
    /// Start a new planned gem at its pinned cutting tier, not the
    /// character's level. A raw level table alone can include levels below
    /// the first cuttable gem and is not sufficient evidence for the tier.
    pub fn planned_gem_minimum(&self, id: &str) -> Option<u8> {
        self.socketable_skill(id)?;
        let detail = self.skill_detail(id)?;
        let tier = u8::try_from(detail["tier"].as_u64()?).ok()?;
        if detail["cutting"].as_array()?.is_empty() {
            return None;
        }
        let key = tier.to_string();
        ((1..=20).contains(&tier)
            && detail["effects"]
                .as_array()?
                .iter()
                .any(|e| e["levels"][&key].is_object()))
        .then_some(tier)
    }
}

impl Workspace {
    pub fn skill_slots(&self, catalog: &Catalog<'_>) -> SkillSlots {
        // Both IDs have a verified +1 implicit. Ordinary workbench rolls
        // change explicit affixes only. Do not assume other unique/corrupted
        // Unset bases retain this implicit or double-count their base.
        let ring_slots = [Slot::RingLeft, Slot::RingRight]
            .into_iter()
            .filter(|&s| matches!(self.loadout.equipped(s), Some(UNSET_RING | BURSTING_DECAY)))
            .count();
        let capacity = BASE_SKILL_SLOTS + ring_slots;
        let mut used = 0;
        let mut seen = BTreeSet::new();
        let rows = self
            .loadout
            .groups()
            .iter()
            .map(|g| {
                if catalog.socketable_skill(g.gem()).is_none() {
                    SlotState::GrantedSkill
                } else if !seen.insert(g.gem()) {
                    SlotState::Duplicate
                } else if used == capacity {
                    SlotState::Overflow
                } else {
                    used += 1;
                    SlotState::Equipped
                }
            })
            .collect();
        SkillSlots {
            capacity,
            used,
            rows,
        }
    }

    /// Enforce current placement rules for edits, not for loading old saves.
    /// Unequipping a slot-granting ring retains every saved row and its links.
    pub fn place_skill(
        &mut self,
        index: usize,
        id: &str,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let groups = self.loadout.groups();
        if groups.get(index).is_some_and(|g| g.gem() == id) {
            return Ok(());
        }
        let Some(gem) = catalog.socketable_skill(id) else {
            return Err("This skill cannot be placed in a main skill gem slot.".into());
        };
        if groups
            .iter()
            .enumerate()
            .any(|(i, g)| i != index && g.gem() == gem.id)
        {
            return Err("This skill gem already occupies a main skill slot.".into());
        }
        let slots = self.skill_slots(catalog);
        if index == groups.len() && slots.used >= slots.capacity {
            return Err(format!(
                "All {} skill gem slots are in use. Remove a group or equip a slot-granting ring.",
                slots.capacity
            )
            .into());
        }
        let next = self.loadout.set_skill_group(index, &gem.id, catalog)?;
        self.loadout = next.set_gem_level(index, catalog.planned_gem_minimum(&gem.id), catalog)?;
        Ok(())
    }

    /// Check new level edits without rewriting any pre-existing save.
    pub fn set_planned_gem_level(
        &mut self,
        index: usize,
        level: Option<u8>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let group = self
            .loadout
            .groups()
            .get(index)
            .ok_or("Select a gem first.")?;
        if let (Some(level), Some(min)) = (level, catalog.planned_gem_minimum(group.gem()))
            && level < min
        {
            return Err(format!("This gem's minimum base level is {min}.").into());
        }
        self.loadout = self.loadout.set_gem_level(index, level, catalog)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loadout::Draft;

    #[test]
    fn new_gems_record_the_pinned_cutting_level() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        for (index, id, expected) in [
            (0, "Metadata/Items/Gem/SkillGemEntangle", 1),
            (1, "Metadata/Items/Gems/SkillGemBladePlunge", 5),
        ] {
            w.place_skill(index, id, &c).unwrap();
            assert_eq!(w.loadout.groups()[index].level(), Some(expected), "{id}");
        }
    }

    #[test]
    fn exact_ring_capacity_and_legacy_rows_survive_reload() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        let ids = [
            "Entangle",
            "Spark",
            "Fireball",
            "Frostbolt",
            "Arc",
            "Flameblast",
            "Comet",
            "Incinerate",
            "Frost Wall",
            "Orb of Storms",
            "Volcano",
        ]
        .map(|name| {
            catalog::search(&root, catalog::Module::Skills, name)
                .unwrap()
                .into_iter()
                .find(|e| e.name == name && c.socketable_skill(&e.id).is_some())
                .unwrap_or_else(|| panic!("missing socketable {name}"))
                .id
        });
        for (i, id) in ids[..9].iter().enumerate() {
            w.place_skill(i, id, &c).unwrap();
        }
        assert_eq!(w.skill_slots(&c).capacity, 9);
        assert!(w.place_skill(9, &ids[9], &c).is_err());
        assert!(w.place_skill(1, &ids[0], &c).is_err());
        assert!(w.place_skill(0, ITEM_TRIGGERED_SPARK, &c).is_err());
        assert!(
            c.socketable_skill("Metadata/Items/Gems/SkillGemSpark")
                .is_some()
        );
        w.equip_base(Slot::RingLeft, Some(UNSET_RING), &c).unwrap();
        w.place_skill(9, &ids[9], &c).unwrap();
        assert_eq!(w.skill_slots(&c).capacity, 10);
        w.equip_base(Slot::RingRight, Some(UNSET_RING), &c).unwrap();
        w.place_skill(10, &ids[10], &c).unwrap();
        assert_eq!(w.skill_slots(&c).capacity, 11);
        w.equip_base(Slot::RingLeft, None, &c).unwrap();
        assert_eq!(w.skill_slots(&c).rows[10], SlotState::Overflow);
        assert_eq!(Workspace::from_json(&w.to_json(), &root).unwrap(), w);
        w.equip_base(Slot::RingLeft, Some(BURSTING_DECAY), &c)
            .unwrap();
        assert_eq!(w.skill_slots(&c).used, 11);

        let legacy = Draft::default()
            .set_skill_group(0, &ids[0], &c)
            .unwrap()
            .set_skill_group(1, &ids[0], &c)
            .unwrap()
            .set_skill_group(2, ITEM_TRIGGERED_SPARK, &c)
            .unwrap();
        let w = Workspace {
            loadout: legacy,
            ..Default::default()
        };
        let w = Workspace::from_json(&w.to_json(), &root).unwrap();
        assert_eq!(
            w.skill_slots(&c).rows,
            [
                SlotState::Equipped,
                SlotState::Duplicate,
                SlotState::GrantedSkill
            ]
        );
    }
}
