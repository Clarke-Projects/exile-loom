//! Exact selected base grants retain their own planned recorded rank and
//! validated supports without occupying a normal gem slot.
use super::{Catalog, Workspace, equip_scope};
use loadout::{Compatibility, Draft, Slot};
use serde_json::{Value, json};
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Owner {
    pub slot: Slot,
    pub set: u8,
    pub item_id: String,
    pub skill_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub owner: Owner,
    pub item_name: String,
    pub skill_name: String,
    pub rank: Option<u8>,
    pub supports: Vec<String>,
    pub unique_action: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub(crate) owner: Owner,
    pub(crate) rank: Option<u8>,
    pub(crate) supports: Vec<String>,
}
impl Record {
    pub(crate) fn json(&self) -> Value {
        json!({"slot":self.owner.slot.key(),"set":self.owner.set,"item_id":self.owner.item_id,"skill_id":self.owner.skill_id,"rank":self.rank,"supports":self.supports})
    }
    fn parse(v: &Value) -> crate::Result<Self> {
        if v.as_object().is_none_or(|o| {
            o.len() != 6
                || ["slot", "set", "item_id", "skill_id", "rank", "supports"]
                    .iter()
                    .any(|k| !o.contains_key(*k))
        }) {
            return Err("Malformed recorded item grant.".into());
        }
        let string = |key| {
            v[key]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
                .map(str::to_owned)
                .ok_or("Malformed exact grant identity.")
        };
        let slot = string("slot")?.parse::<Slot>()?;
        let set = v["set"]
            .as_u64()
            .filter(|n| *n <= 2)
            .ok_or("Invalid item grant scope.")? as u8;
        if set != equip_scope(slot, set) {
            return Err("Invalid item grant scope for equipment slot.".into());
        }
        let rank = if v["rank"].is_null() {
            None
        } else {
            Some(
                v["rank"]
                    .as_u64()
                    .filter(|n| (1..=40).contains(n))
                    .ok_or("Recorded item-granted skill rank must be 1–40.")? as u8,
            )
        };
        let supports = v["supports"]
            .as_array()
            .filter(|v| v.len() <= loadout::MAX_LINKS_PER_GROUP)
            .ok_or("Malformed item grant supports.")?
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
                    .map(str::to_owned)
                    .ok_or("Malformed support ID.")
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            owner: Owner {
                slot,
                set,
                item_id: string("item_id")?,
                skill_id: string("skill_id")?,
            },
            rank,
            supports,
        })
    }
}
impl Workspace {
    fn item_grant_owners(&self, set: u8, c: &Catalog<'_>) -> Vec<(Owner, String, String)> {
        if !matches!(set, 1 | 2) {
            return vec![];
        }
        let mut rows = vec![];
        for slot in Slot::ALL {
            let scope = equip_scope(slot, set);
            let d = if scope == 2 {
                self.swap_gear.as_ref()
            } else {
                Some(&self.loadout)
            };
            let Some(id) = d.and_then(|d| d.equipped(slot)) else {
                continue;
            };
            let (item, _, _) = match c.gear_info(id) {
                Some(item) => item,
                None => continue,
            };
            for skill in &c.item_grant_ids(id).0 {
                let Some(name) = c.gem_label(skill, false) else {
                    continue;
                };
                if c.skill_detail(skill)
                    .is_none_or(|d| d["state"] != "released")
                {
                    continue;
                }
                rows.push((
                    Owner {
                        slot,
                        set: scope,
                        item_id: id.into(),
                        skill_id: skill.into(),
                    },
                    item.name.clone(),
                    name,
                ));
            }
        }
        rows
    }
    pub fn item_grant_views(&self, set: u8, c: &Catalog<'_>) -> Vec<View> {
        let rows = self.item_grant_owners(set, c);
        rows.iter()
            .map(|(owner, item_name, skill_name)| {
                let record = self.item_grants.iter().find(|r| r.owner == *owner);
                // Shared report IDs cannot distinguish duplicate instances yet.
                // Retain every editor row; withhold merged damage for ambiguity.
                let unique_action = rows
                    .iter()
                    .filter(|(o, _, _)| o.skill_id == owner.skill_id)
                    .count()
                    == 1
                    && !self
                        .loadout
                        .groups()
                        .iter()
                        .any(|g| g.gem() == owner.skill_id);
                View {
                    owner: owner.clone(),
                    item_name: item_name.clone(),
                    skill_name: skill_name.clone(),
                    rank: record.and_then(|r| r.rank),
                    supports: record.map_or_else(Vec::new, |r| r.supports.clone()),
                    unique_action,
                }
            })
            .collect()
    }
    fn check_grant(&self, r: &Record, c: &Catalog<'_>) -> crate::Result<()> {
        let selected = if r.owner.set == 2 { 2 } else { 1 };
        if !self
            .item_grant_owners(selected, c)
            .iter()
            .any(|(o, _, _)| o == &r.owner)
        {
            return Err("The exact granting item is no longer equipped in this slot/set.".into());
        }
        if let Some(rank) = r.rank {
            let d = c
                .skill_detail(&r.owner.skill_id)
                .ok_or("Missing grant catalogue skill.")?;
            if !calc::catalog_skill::evaluate(&d, u64::from(rank))
                .is_ok_and(|d| d.actions.iter().any(|a| a.has_exact_level))
            {
                return Err("No exact recorded rank data for this item-granted skill.".into());
            }
        }
        if !r.supports.is_empty() {
            let d = Draft::from_json(
                &json!({"schema":1,"gear":{},"skills":[{"gem":r.owner.skill_id,"supports":r.supports}]}),
                c,
            )?;
            if d.validate(c)?
                .iter()
                .any(|d| d.compatibility != Compatibility::Verified)
            {
                return Err("Item-granted support compatibility is not verified.".into());
            }
        }
        Ok(())
    }
    fn update_grant(&mut self, r: Record, c: &Catalog<'_>) -> crate::Result<()> {
        self.check_grant(&r, c)?;
        self.item_grants.retain(|v| v.owner != r.owner);
        if r.rank.is_some() || !r.supports.is_empty() {
            self.item_grants.push(r);
        }
        self.item_grants.sort_by(|a, b| {
            (
                a.owner.set,
                a.owner.slot,
                &a.owner.item_id,
                &a.owner.skill_id,
            )
                .cmp(&(
                    b.owner.set,
                    b.owner.slot,
                    &b.owner.item_id,
                    &b.owner.skill_id,
                ))
        });
        Ok(())
    }
    fn grant_record(&self, owner: &Owner, c: &Catalog<'_>) -> crate::Result<Record> {
        if !self
            .item_grant_owners(self.weapon_view, c)
            .iter()
            .any(|(o, _, _)| o == owner)
        {
            return Err("The selected weapon set or exact granting item changed.".into());
        }
        Ok(self
            .item_grants
            .iter()
            .find(|r| r.owner == *owner)
            .cloned()
            .unwrap_or(Record {
                owner: owner.clone(),
                rank: None,
                supports: vec![],
            }))
    }
    pub fn record_item_grant_rank(
        &mut self,
        owner: &Owner,
        rank: Option<u8>,
        c: &Catalog<'_>,
    ) -> crate::Result<()> {
        if rank.is_some_and(|n| !(1..=40).contains(&n)) {
            return Err("Rank must be 1–40 or unknown.".into());
        }
        let mut r = self.grant_record(owner, c)?;
        r.rank = rank;
        self.update_grant(r, c)
    }
    pub fn set_item_grant_support(
        &mut self,
        owner: &Owner,
        index: usize,
        support: Option<&str>,
        c: &Catalog<'_>,
    ) -> crate::Result<()> {
        let mut r = self.grant_record(owner, c)?;
        if index >= loadout::MAX_LINKS_PER_GROUP || index > r.supports.len() {
            return Err("Select the next available support socket.".into());
        }
        match support {
            Some(id) if index == r.supports.len() => r.supports.push(id.into()),
            Some(id) => r.supports[index] = id.into(),
            None if index < r.supports.len() => {
                r.supports.remove(index);
            }
            None => return Err("No support is in this socket.".into()),
        }
        self.update_grant(r, c)
    }
    pub(crate) fn decode_item_grants(&mut self, v: &Value, c: &Catalog<'_>) -> crate::Result<()> {
        let entries = v
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 64)
            .ok_or("Invalid saved item grant records.")?;
        for entry in entries {
            let r = Record::parse(entry)?;
            if (r.rank.is_none() && r.supports.is_empty())
                || self.item_grants.iter().any(|old| old.owner == r.owner)
            {
                return Err("Empty or duplicate item-granted skill record.".into());
            }
            self.update_grant(r, c)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires actual current source catalog"]
    fn current_unique_item_grants_do_not_borrow_base_identity() {
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let c = Catalog::new(&release);
        let mut w = Workspace::default();
        let id = "unique:407";
        let mist = "Metadata/Items/Gems/SkillGemMistRaven";
        w.equip_base(Slot::Body, Some(id), &c).unwrap();
        let r = w.item_grant_views(1, &c);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].owner.skill_id, mist);
        assert_eq!(r[0].owner.item_id, id);
        assert_eq!(r[0].owner.set, 0);
        assert_eq!(w.item_grant_views(2, &c), r);
        assert_eq!(r[0].rank, None); // The source base rank is not a recorded effective rank.
        assert_eq!(w.skill_slots(&c).used, 0);
        let gear = c.gear_record(Slot::Body, id).unwrap();
        assert_eq!(gear["granted_skill_ids"], json!([mist]));
        assert_eq!(gear["unresolved_item_grants"], json!([]));
        w.record_item_grant_rank(&r[0].owner, Some(14), &c).unwrap();
        assert_eq!(w.item_grant_views(2, &c)[0].rank, Some(14));
        assert_eq!(Workspace::from_json(&w.to_json(), &release).unwrap(), w);
        w.equip_base(Slot::Body, None, &c).unwrap();
        assert!(w.item_grant_views(1, &c).is_empty());
        assert!(w.record_item_grant_rank(&r[0].owner, Some(14), &c).is_err());
        let (known, unknown) = c.item_grant_ids("unique:285"); // duplicate Herald names
        assert!(known.is_empty(), "{known:?}");
        assert_eq!(unknown.len(), 3);
    }

    #[test]
    fn pinned_historical_unique_grant_identity_not_effective_rank() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        w.equip_base(Slot::Body, Some("unique:407"), &c).unwrap();
        let rows = w.item_grant_views(1, &c);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].owner.skill_id,
            "Metadata/Items/Gems/SkillGemMistRaven"
        );
        assert_eq!(rows[0].rank, None);
        assert_eq!(w.item_grant_views(2, &c), rows);
        let (ids, unknown) = c.item_grant_ids("unique:285");
        assert!(ids.is_empty());
        assert!(!unknown.is_empty());
    }
    #[test]
    fn exact_item_grant_owner_rank_support_roundtrip_and_scope() {
        let release = catalog::default_release();
        let c = Catalog::new(&release);
        let mut w = Workspace::default();
        let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand8";
        w.equip_base(Slot::MainHand, Some(base), &c).unwrap();
        let row = w.item_grant_views(1, &c).pop().unwrap();
        assert_eq!(
            row.owner.skill_id,
            "Metadata/Items/Gems/SkillGemExsanguinate"
        );
        assert!(row.rank.is_none() && row.unique_action);
        let owner = row.owner;
        w.record_item_grant_rank(&owner, Some(20), &c).unwrap();
        w.set_item_grant_support(
            &owner,
            0,
            Some("Metadata/Items/Gems/SupportGemLacerate"),
            &c,
        )
        .unwrap();
        assert_eq!(w.skill_slots(&c).used, 0);
        let saved = Workspace::from_json(&w.to_json(), &release).unwrap();
        assert_eq!(saved, w);
        w.weapon_view = 2;
        assert!(w.item_grant_views(2, &c).is_empty());
        assert!(w.record_item_grant_rank(&owner, Some(19), &c).is_err());
        w.equip_base(Slot::MainHand, Some(base), &c).unwrap();
        let owner2 = w.item_grant_views(2, &c).pop().unwrap().owner;
        assert_ne!(owner, owner2);
        assert_eq!(w.item_grant_views(2, &c)[0].rank, None);
        w.record_item_grant_rank(&owner2, Some(17), &c).unwrap();
        w.equip_base(Slot::MainHand, None, &c).unwrap();
        assert!(w.item_grant_views(2, &c).is_empty());
        assert_eq!(w.item_grant_views(1, &c)[0].rank, Some(20));
    }
}
