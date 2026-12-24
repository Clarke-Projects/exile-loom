//! Separate equipped companion recipient. A persisted plan does not by itself
//! activate a companion or grant its weapon modifiers to the player. A checked
//! class route is required for every edit and for all active projections.
use super::Catalog;
use catalog::source_equipped_companions::{martial_weapon_eligible, socketed_skill_attributes};
use loadout::{Draft, Resolver, Slot};
use passives::{RouteGraph, RouteState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn identity(v: &Value) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
}
fn rank(v: &Value) -> Option<u8> {
    v.as_u64().filter(|n| (1..=40).contains(n)).map(|n| n as u8)
}
fn fields(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}

const ARMOUR: [Slot; 4] = [Slot::Helmet, Slot::Body, Slot::Gloves, Slot::Boots];

fn inventory_kind(c: &Value, slot: Slot) -> Option<&str> {
    let inv = &c["sourceInventory"];
    if inv["schema"] != 1 {
        return None;
    }
    let mut matching = inv["inventory_slots"]
        .as_array()?
        .iter()
        .filter(|v| v["slot"] == slot.key());
    let row = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    row["kind"].as_str()
}

/// One eligibility predicate for editor, MCP and transaction validation.
fn item_eligible(c: &Value, base: &Value, spec: &loadout::GearSpec, slot: Slot) -> bool {
    if !spec.class.fits(slot) || base["sourceItemSchema"] != 1 || base["state"] != "released" {
        return false;
    }
    match slot {
        Slot::MainHand | Slot::OffHand => {
            if slot == Slot::OffHand && spec.class == loadout::GearClass::Shield {
                return inventory_kind(c, slot) == Some("offhand")
                    && c["sourceInventory"]["shield_classes"]
                        .as_array()
                        .is_some_and(|rows| rows.contains(&base["sourceClass"]));
            }
            if !martial_weapon_eligible(c, base) {
                return false;
            }
            if slot == Slot::OffHand
                && spec.class == loadout::GearClass::PairedMelee(loadout::PairedMelee::Flail)
            {
                return false;
            }
            if c["sourceInventory"]["schema"] == 1 {
                let Some(class) = base["sourceClass"].as_str() else {
                    return false;
                };
                let expected_two = spec.class == loadout::GearClass::TwoHandWeapon;
                if c["sourceInventory"]["wieldable_two_weapon_slots"][class].as_bool()
                    != Some(expected_two)
                {
                    return false;
                }
            }
            true
        }
        _ if ARMOUR.contains(&slot) => {
            inventory_kind(c, slot).is_some_and(|kind| base["sourceClass"] == kind)
        }
        _ => false,
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    owner: String,
    contract: Value,
}
impl Grant {
    // All evidence belongs to the selected, validated class route and same
    // normalized source row. No name search or inferred node identity.
    pub fn checked(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: &RouteState,
        catalog: &Catalog<'_>,
        owner: &str,
    ) -> Option<Self> {
        let graph = RouteGraph::with_ascendancy(tree, class, ascendancy).ok()?;
        graph.validate(route).ok()?;
        let detail = catalog.skill_detail(owner)?;
        let c = &detail["sourceEquippedCompanion"];
        if detail["state"] != "released"
            || c["schema"] != 1
            || c["equipmentScope"] != "separateCompanion"
            || c["ownerGem"] != owner
            || catalog.socketable_skill(owner).is_some()
        {
            return None;
        }
        let node_id = identity(&c["ownerNode"])?;
        if !route.ascendancy.contains(node_id) {
            return None;
        }
        let mut nodes = tree.nodes.iter().filter(|n| n.id == node_id);
        let node = nodes.next()?;
        if nodes.next().is_some() || node.ascendancy.as_deref() != c["ascendancy"].as_str() {
            return None;
        }
        let raw: Value = serde_json::from_str(&node.raw).ok()?;
        let label = catalog.gem_label(owner, false)?;
        let line = format!("Grants Skill: <underline>{{{label}}}");
        if raw["skill"].as_u64()?.to_string() != node_id
            || raw["grantedSkill"]["baseType"] != label
            || !raw["stats"].as_array()?.iter().any(|s| s == &line)
            || !detail["effects"]
                .as_array()?
                .iter()
                .any(|a| a["id"] == c["ownerGrant"])
        {
            return None;
        }
        Some(Self {
            owner: owner.to_owned(),
            contract: c.clone(),
        })
    }

    pub fn allocated(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: &RouteState,
        catalog: &Catalog<'_>,
    ) -> Vec<Self> {
        if route.ascendancy.is_empty() {
            return Vec::new();
        }
        catalog::equipped_companion_gem_ids(catalog.root)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| Self::checked(tree, class, ascendancy, route, catalog, &id))
            .collect()
    }
    pub fn allocated_from_saved_route(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: Option<&Value>,
        catalog: &Catalog<'_>,
    ) -> Result<Vec<Self>, String> {
        let route = route
            .map(RouteState::from_json)
            .transpose()?
            .unwrap_or_default();
        Ok(Self::allocated(tree, class, ascendancy, &route, catalog))
    }
    pub fn weapon_choices(
        &self,
        slot: Slot,
        query: &str,
        catalog: &Catalog<'_>,
    ) -> crate::Result<Vec<Value>> {
        if !matches!(slot, Slot::MainHand | Slot::OffHand) {
            return Err("Only weapon hand targets are supported by this query.".into());
        }
        self.equipment_choices(slot, query, catalog)
    }

    pub fn armour_slots(&self) -> impl Iterator<Item = Slot> + '_ {
        ARMOUR
            .into_iter()
            .filter(|&slot| inventory_kind(&self.contract, slot).is_some())
    }

    pub fn equipment_choices(
        &self,
        slot: Slot,
        query: &str,
        catalog: &Catalog<'_>,
    ) -> crate::Result<Vec<Value>> {
        if !matches!(slot, Slot::MainHand | Slot::OffHand)
            && !self.armour_slots().any(|s| s == slot)
        {
            return Err("This companion inventory is not verified for the selected slot.".into());
        }
        let query = query.to_lowercase();
        let mut rows = Vec::new();
        for module in [catalog::Module::Bases, catalog::Module::Uniques] {
            for item in catalog::equipment_picker_entries(catalog.root, module)? {
                if !item.name.to_lowercase().contains(&query)
                    && !item.id.to_lowercase().contains(&query)
                {
                    continue;
                }
                let Some((_, base, _)) = catalog.gear_info(&item.id) else {
                    continue;
                };
                let Ok(detail) = serde_json::from_str::<Value>(&base.detail) else {
                    continue;
                };
                if catalog
                    .gear(&item.id)
                    .is_some_and(|spec| item_eligible(&self.contract, &detail, &spec, slot))
                {
                    rows.push(json!({"id":item.id,"name":item.name,"category":item.category}));
                }
            }
        }
        rows.sort_by_key(|r| {
            r["id"]
                .as_str()
                .is_none_or(|id| !id.eq_ignore_ascii_case(&query))
        });
        Ok(rows)
    }
    pub fn skill_choices(&self, query: &str, catalog: &Catalog<'_>) -> crate::Result<Vec<Value>> {
        let query = query.to_lowercase();
        let mut rows = Vec::new();
        for item in catalog::search_gems(catalog.root, catalog::Module::Skills, &query)? {
            let Some(min) = catalog.planned_gem_minimum(&item.id) else {
                continue;
            };
            let Some(detail) = catalog.skill_detail(&item.id) else {
                continue;
            };
            if socketed_skill_attributes(&self.contract, &detail, min).is_some() {
                rows.push(json!({"id":item.id,"name":item.name,"minimum_rank":min,"max_rank":detail["sourceMaxLevel"]}));
            }
        }
        rows.sort_by_key(|r| {
            r["id"]
                .as_str()
                .is_none_or(|id| !id.eq_ignore_ascii_case(&query))
        });
        Ok(rows)
    }
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn contract(&self) -> &Value {
        &self.contract
    }
    pub fn actor_level(&self, player_level: u8) -> Option<u8> {
        (self.contract["actorLevelRule"] == "playerMinusOne" && (2..=100).contains(&player_level))
            .then(|| player_level - 1)
    }
}

/// Recorded separate companion equipment identities and selected active gems.
/// The list's storage cap is a defensive document limit, **not** an in-game
/// socket limit. Equipment availability is source-versioned. Gear rolls and
/// support applicability remain separate from player totals.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    owner: String,
    owner_rank: u8,
    weapons: [Option<String>; 2],
    armour: BTreeMap<Slot, String>,
    skills: Vec<(String, u8)>,
}
impl Plan {
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn owner_rank(&self) -> u8 {
        self.owner_rank
    }
    pub fn weapon(&self, slot: Slot) -> Option<&str> {
        match slot {
            Slot::MainHand => self.weapons[0].as_deref(),
            Slot::OffHand => self.weapons[1].as_deref(),
            _ => None,
        }
    }
    pub fn equipment(&self, slot: Slot) -> Option<&str> {
        self.weapon(slot)
            .or_else(|| self.armour.get(&slot).map(String::as_str))
    }
    pub fn skills(&self) -> &[(String, u8)] {
        &self.skills
    }
    pub fn to_json(&self) -> Value {
        let mut v = json!({"owner":self.owner,"owner_rank":self.owner_rank,"main":self.weapon(Slot::MainHand),"off":self.weapon(Slot::OffHand),"skills":self.skills.iter().map(|(id,rank)|json!({"gem_id":id,"rank":rank})).collect::<Vec<_>>()});
        if !self.armour.is_empty() {
            v["armour"] = Value::Object(
                self.armour
                    .iter()
                    .map(|(slot, id)| (slot.key().to_owned(), json!(id)))
                    .collect(),
            );
        }
        v
    }
    /// Structural decoding preserves an old plan on rollback or when a
    /// future patch retires a gem. It is not a proof of eligibility.
    pub(crate) fn decode(v: &Value) -> crate::Result<Self> {
        if !fields(v, &["owner", "owner_rank", "main", "off", "skills"])
            && !fields(
                v,
                &["owner", "owner_rank", "main", "off", "skills", "armour"],
            )
        {
            return Err("Malformed separate companion plan.".into());
        }
        let owner = identity(&v["owner"]).ok_or("Missing companion owner.")?;
        let owner_rank = rank(&v["owner_rank"]).ok_or("Companion rank must be 1–40.")?;
        let read_weapon = |key| -> crate::Result<Option<String>> {
            if v[key].is_null() {
                return Ok(None);
            }
            Ok(Some(
                identity(&v[key])
                    .ok_or("Invalid companion weapon identity.")?
                    .to_owned(),
            ))
        };
        let weapons = [read_weapon("main")?, read_weapon("off")?];
        if weapons[0].is_none() && weapons[1].is_some() {
            return Err("A companion offhand weapon requires its main hand.".into());
        }
        let mut armour = BTreeMap::new();
        if let Some(value) = v.get("armour") {
            let entries = value
                .as_object()
                .filter(|o| !o.is_empty() && o.len() <= ARMOUR.len())
                .ok_or("Malformed companion armour.")?;
            for (key, value) in entries {
                let slot: Slot = key.parse().map_err(|_| "Unknown companion armour slot.")?;
                if !ARMOUR.contains(&slot) {
                    return Err("Unsupported companion armour slot.".into());
                }
                armour.insert(
                    slot,
                    identity(value)
                        .ok_or("Invalid companion armour identity.")?
                        .to_owned(),
                );
            }
        }
        let rows = v["skills"]
            .as_array()
            .filter(|rows| rows.len() <= 16)
            .ok_or("Malformed companion skill list.")?;
        let mut seen = BTreeSet::new();
        let mut skills = Vec::new();
        for row in rows {
            if !fields(row, &["gem_id", "rank"]) {
                return Err("Malformed companion socketed skill.".into());
            }
            let id = identity(&row["gem_id"]).ok_or("Missing exact socketed gem ID.")?;
            let rank = rank(&row["rank"]).ok_or("Invalid socketed skill rank.")?;
            if !seen.insert(id) {
                return Err("Duplicate companion socketed skill.".into());
            }
            skills.push((id.to_owned(), rank));
        }
        Ok(Self {
            owner: owner.to_owned(),
            owner_rank,
            weapons,
            armour,
            skills,
        })
    }

    /// Check every live reference against one current source. For new edits,
    /// callers additionally require a legal allocated Grant. Historic rows
    /// that cannot be revalidated are retained but inactive.
    pub fn parse(v: &Value, catalog: &Catalog<'_>) -> crate::Result<Self> {
        let plan = Self::decode(v)?;
        let detail = catalog
            .skill_detail(plan.owner())
            .ok_or("Unknown companion owner.")?;
        let c = &detail["sourceEquippedCompanion"];
        if c["schema"] != 1
            || c["ownerGem"] != plan.owner()
            || c["equipmentScope"] != "separateCompanion"
            || c["baseAllAttributesByRank"][plan.owner_rank.to_string()]
                .as_u64()
                .is_none()
        {
            return Err("Companion source or rank is unavailable.".into());
        }
        let mut checked_weapons = Draft::default();
        for slot in [Slot::MainHand, Slot::OffHand].into_iter().chain(ARMOUR) {
            let Some(item_id) = plan.equipment(slot) else {
                continue;
            };
            let (_, base, _) = catalog
                .gear_info(item_id)
                .ok_or("Unknown exact companion item base.")?;
            let base_detail: Value = serde_json::from_str(&base.detail)?;
            let spec = catalog
                .gear(item_id)
                .ok_or("Unknown companion item class.")?;
            if !item_eligible(c, &base_detail, &spec, slot) {
                return Err(
                    "This item is not verified as eligible for this companion inventory.".into(),
                );
            }
            checked_weapons = checked_weapons.equip(slot, Some(item_id), catalog)?;
        }
        if let Some(off) = checked_weapons.equipped(Slot::OffHand) {
            let main = checked_weapons
                .equipped(Slot::MainHand)
                .ok_or("A companion offhand weapon requires its main hand.")?;
            let (m, o) = (
                catalog.gear(main).ok_or("Unknown main weapon.")?,
                catalog.gear(off).ok_or("Unknown offhand weapon.")?,
            );
            let policy = |spec: &loadout::GearSpec| {
                let p = catalog.hand_policy(spec);
                if p != loadout::HandPolicy::NoEvidence {
                    return p;
                }
                match spec.class {
                    loadout::GearClass::PairedMelee(loadout::PairedMelee::Flail) => {
                        loadout::HandPolicy::NoDualWield
                    }
                    loadout::GearClass::PairedMelee(loadout::PairedMelee::Claw) => {
                        loadout::HandPolicy::OnlyClaw
                    }
                    _ => loadout::HandPolicy::NoEvidence,
                }
            };
            loadout::check_hand_policy(Some((m.class, policy(&m))), Some((o.class, policy(&o))))?;
        }
        for (id, rank) in plan.skills() {
            let detail = catalog
                .skill_detail(id)
                .ok_or("Unknown socketed active gem.")?;
            let minimum = catalog
                .planned_gem_minimum(id)
                .ok_or("Not a cuttable socketed gem.")?;
            if *rank < minimum
                || detail["sourceMaxLevel"]
                    .as_u64()
                    .is_none_or(|n| u64::from(*rank) > n)
                || socketed_skill_attributes(c, &detail, *rank).is_none()
            {
                return Err("Ineligible or unverified companion socketed skill/rank.".into());
            }
        }
        Ok(plan)
    }

    pub fn intrinsic_reference(
        &self,
        grant: &Grant,
        catalog: &Catalog<'_>,
        player_level: Option<u8>,
    ) -> crate::Result<Value> {
        if self.owner != grant.owner {
            return Err("The companion plan does not belong to this allocated grant.".into());
        }
        // Never trust stored eligibility against a changed source.
        let valid = Self::parse(&self.to_json(), catalog)?;
        let c = grant.contract();
        let base = c["baseAllAttributesByRank"][valid.owner_rank.to_string()]
            .as_u64()
            .ok_or("Unknown exact rank.")?;
        let weapon_base = valid
            .weapon(Slot::MainHand)
            .and_then(|id| catalog.gear_info(id))
            .and_then(|(_, base, _)| serde_json::from_str::<Value>(&base.detail).ok());
        let mut extra = [0u64; 3];
        let mut skills = Vec::new();
        for (id, rank) in valid.skills() {
            let d = catalog.skill_detail(id).ok_or("Unknown socketed gem.")?;
            let a = socketed_skill_attributes(c, &d, *rank)
                .ok_or("Unknown companion attribute source.")?;
            for i in 0..3 {
                extra[i] = extra[i]
                    .checked_add(a[i])
                    .ok_or("Companion attribute overflow.")?;
            }
            let weapon_reference = weapon_base.as_ref().map(|base| {
                calc::separate_actor::weapon_base_reference(
                    &d,
                    *rank,
                    base,
                    valid.weapon(Slot::OffHand).is_some(),
                )
            });
            skills.push(json!({"gem_id":id,"rank":rank,"intrinsic_attribute_contribution":a,"weapon_base_reference":weapon_reference}));
        }
        let subtotal = extra
            .map(|x| base.checked_add(x))
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("Companion attribute overflow.")?;
        let equipment_targets = [Slot::MainHand, Slot::OffHand]
            .into_iter()
            .chain(ARMOUR)
            .filter_map(|slot| {
                valid
                    .equipment(slot)
                    .map(|id| (slot.key().to_owned(), json!(id)))
            })
            .collect::<serde_json::Map<String, Value>>();
        Ok(json!({
            "recipient":"separateCompanion","owner":valid.owner,
            "actor_level":player_level.and_then(|n|grant.actor_level(n)),
            "recorded_owner_rank":valid.owner_rank,"base_all_attributes":base,"socketed_skill_attributes":extra,
            "known_intrinsic_attributes":subtotal,"elemental_resistance_bonus":c["elementalResistanceBonus"],
            "weapon_targets":{"main":valid.weapon(Slot::MainHand),"off":valid.weapon(Slot::OffHand)},
            "equipment_targets":equipment_targets,
            "socketed_skill_references":skills,"socket_capacity":null,"full_attributes":null,"damage":null,
            "scope":"Intrinsic source reference only; gear rolls, skill support effects, actual socket capacity, activation and action damage are not verified."
        }))
    }
}

impl super::Workspace {
    /// A dormant record is kept unchanged when its grant is unallocated or
    /// absent in the current patch. Never merge its gear with player gear.
    /// One shared render/read projection for both GTK and MCP. A refunded
    /// grant leaves the exact saved plan dormant; it never becomes a player
    /// skill or a player equipment modifier.
    pub fn companion_views(&self, grants: &[Grant], catalog: &Catalog<'_>) -> Vec<Value> {
        let mut out = Vec::new();
        for grant in grants {
            let plan = self
                .companion_plans
                .iter()
                .find(|p| p.owner() == grant.owner());
            let reference = plan.map(|p| p.intrinsic_reference(grant, catalog, self.level));
            let (reference, error) = match reference {
                Some(Ok(v)) => (Some(v), None),
                Some(Err(e)) => (None, Some(e.to_string())),
                None => (None, None),
            };
            out.push(
                json!({"owner":grant.owner(),"name":catalog.gem_label(grant.owner(),false),
                "allocated":true,"ordinary_slot":false,"plan":plan.map(Plan::to_json),
                "reference":reference,"error":error,"equipment_scope":"separateCompanion",
                "socket_capacity":null,"verified_armour_slots":grant.armour_slots().map(Slot::key).collect::<Vec<_>>()}),
            );
        }
        for plan in self
            .companion_plans
            .iter()
            .filter(|p| !grants.iter().any(|g| g.owner() == p.owner()))
        {
            out.push(json!({"owner":plan.owner(),"allocated":false,"ordinary_slot":false,"plan":plan.to_json(),"reference":null,"error":"Companion grant not verified in the selected route/source.","equipment_scope":"separateCompanion","socket_capacity":null}));
        }
        out
    }

    pub fn companion_plans(&self) -> &[Plan] {
        &self.companion_plans
    }

    pub fn set_companion_plan(
        &mut self,
        grant: &Grant,
        value: &Value,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let plan = Plan::parse(value, catalog)?;
        if plan.owner() != grant.owner() {
            return Err("The companion plan does not belong to this allocated grant.".into());
        }
        let mut next = self.companion_plans.clone();
        if let Some(index) = next.iter().position(|p| p.owner() == plan.owner()) {
            next[index] = plan;
        } else {
            if next.len() >= 16 {
                return Err("Companion plan document limit reached.".into());
            }
            next.push(plan);
        }
        self.companion_plans = next;
        Ok(())
    }

    pub fn clear_companion_plan(&mut self, owner: &str) -> bool {
        let before = self.companion_plans.len();
        self.companion_plans.retain(|p| p.owner() != owner);
        self.companion_plans.len() != before
    }

    pub(super) fn decode_companion_plans(&mut self, value: &Value) -> crate::Result<()> {
        let rows = value
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 16)
            .ok_or("Malformed companion plans.")?;
        let mut seen = BTreeSet::new();
        let mut plans = Vec::new();
        for row in rows {
            let plan = Plan::decode(row)?;
            if !seen.insert(plan.owner().to_owned()) {
                return Err("Duplicate companion owner plan.".into());
            }
            plans.push(plan);
        }
        self.companion_plans = plans;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OWNER: &str = "Metadata/Items/Gems/SkillGemAscendancySquireCompanion";
    const SUNDER: &str = "Metadata/Items/Gems/SkillGemSunder";
    const FIREBALL: &str = "Metadata/Items/Gem/SkillGemFireball";
    const MACE: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1";
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
    const FLAIL: &str = "Metadata/Items/Weapons/OneHandWeapons/Flails/FourFlail1";
    fn record() -> Value {
        json!({"owner":OWNER,"owner_rank":20,"main":MACE,"off":null,"skills":[{"gem_id":SUNDER,"rank":20}]})
    }

    #[test]
    fn separate_companion_record_dormant_on_older_source_and_strict_shape() {
        let v = record();
        let p = Plan::decode(&v).unwrap();
        assert_eq!(p.to_json(), v);
        let release = catalog::default_release();
        let c = Catalog::new(&release);
        assert!(Plan::parse(&v, &c).is_err());
        let mut duplicate = v.clone();
        duplicate["skills"]
            .as_array_mut()
            .unwrap()
            .push(v["skills"][0].clone());
        assert!(Plan::decode(&duplicate).is_err());
        let mut off = v.clone();
        off["main"] = Value::Null;
        off["off"] = json!(MACE);
        assert!(Plan::decode(&off).is_err());
    }

    #[test]
    #[ignore = "requires independently activated current v18 source"]
    fn current_equipped_companion_plan_legal_route_and_intrinsic_reference() {
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let c = Catalog::new(&release);
        if let Some(old_path) = std::env::var_os("EXILE_QA_HAND_POLICY_PREVIOUS") {
            use super::super::Workspace;
            use loadout::HandPolicy;
            let old_path = std::path::PathBuf::from(old_path);
            let old = Catalog::new(&old_path);
            let mut ids = std::collections::BTreeMap::new();
            let mut counts = std::collections::BTreeMap::new();
            for entry in
                catalog::equipment_picker_entries(&release, catalog::Module::Bases).unwrap()
            {
                let detail: Value = serde_json::from_str(&entry.detail).unwrap();
                if let Some(policy) = detail.get("sourceHandPolicy") {
                    let class = policy["class"].as_str().unwrap().to_owned();
                    let expected = if class == "Claw" {
                        HandPolicy::OnlyClaw
                    } else {
                        HandPolicy::NoDualWield
                    };
                    assert_eq!(c.hand_policy(&c.gear(&entry.id).unwrap()), expected);
                    assert_eq!(
                        old.hand_policy(&old.gear(&entry.id).unwrap()),
                        HandPolicy::NoEvidence
                    );
                    *counts.entry(class.clone()).or_insert(0) += 1;
                    ids.entry(class).or_insert(entry.id);
                } else if c
                    .gear(&entry.id)
                    .is_some_and(|g| g.class == loadout::GearClass::Shield)
                {
                    ids.entry("Shield".to_string()).or_insert(entry.id);
                }
            }
            assert_eq!(
                counts,
                std::collections::BTreeMap::from([
                    ("Claw".to_string(), 13),
                    ("Flail".to_string(), 13),
                    ("Spear".to_string(), 37)
                ])
            );
            let (claw, flail, spear, shield) =
                (&ids["Claw"], &ids["Flail"], &ids["Spear"], &ids["Shield"]);
            for set in [1, 2] {
                for (main, off, legal) in [
                    (claw, claw, true),
                    (claw, shield, false),
                    (flail, flail, false),
                    (flail, shield, true),
                    (spear, shield, true),
                ] {
                    let mut w = Workspace {
                        weapon_view: set,
                        ..Default::default()
                    };
                    w.equip_base(Slot::MainHand, Some(main), &c).unwrap();
                    assert_eq!(w.equip_base(Slot::OffHand, Some(off), &c).is_ok(), legal);
                }
                let mut historic = Workspace {
                    weapon_view: set,
                    ..Default::default()
                };
                historic
                    .equip_base(Slot::MainHand, Some(claw), &old)
                    .unwrap();
                historic
                    .equip_base(Slot::OffHand, Some(shield), &old)
                    .unwrap();
                let serialized = historic.to_json();
                let decoded = Workspace::from_json(&serialized, &release).unwrap();
                assert_eq!(decoded.to_json(), serialized);
                assert!(decoded.validate_hand_policy(set, &c).is_err());
                let db = crate::Store::memory().unwrap();
                let build = db
                    .create("Historic hands", "Duelist", "Knight", false)
                    .unwrap();
                assert!(db.save_workspace(build.id, 0, &decoded, &release).is_err());
                assert!(
                    db.save_build_edit_transactional(build.id, Some((&decoded, 0)), None, &release)
                        .is_err()
                );
                for index in 0..2 {
                    let mut overlay = Workspace::default();
                    overlay.equipment_edits[index] = Some(Box::new(decoded.clone()));
                    assert!(db.save_workspace(build.id, 0, &overlay, &release).is_err());
                    assert!(
                        db.save_build_edit_transactional(
                            build.id,
                            Some((&overlay, 0)),
                            None,
                            &release
                        )
                        .is_err()
                    );
                }
                db.save_workspace(build.id, 0, &historic, &old_path)
                    .unwrap();
                let mut changed = decoded;
                changed.level = Some(90);
                db.save_workspace(build.id, 1, &changed, &release).unwrap();
                let backed = db.export_backup(build.id).unwrap();
                let (_, saved) = db.load_workspace(build.id, &release).unwrap().unwrap();
                assert_eq!(saved.to_json(), changed.to_json());
                assert!(!backed.is_empty());
            }
            eprintln!(
                "Verified 63 selectable actual source hand policies, both sets, both saved overlays and historical preservation"
            );
        }
        if std::env::var_os("EXILE_QA_COMPANION_CAP").is_some() {
            use super::super::Workspace;
            const RHOA: &str = "Metadata/Items/Gems/SkillGemRhoaMount";
            const WOLF: &str = "Metadata/Items/Gems/SkillGemWolfPack";
            let mut w = Workspace::default();
            let r = c.companion_capacity(RHOA).unwrap().unwrap();
            let pack = c.companion_capacity(WOLF).unwrap().unwrap();
            assert!(!r.pack && pack.pack && r.minion_type != pack.minion_type);
            w.place_skill(0, RHOA, &c).unwrap();
            w.place_skill(1, WOLF, &c).unwrap();
            w.record_reservation(1, RHOA, Some(1), &c).unwrap();
            let before = w.to_json();
            assert!(w.record_reservation(1, WOLF, Some(1), &c).is_err());
            assert_eq!(w.to_json(), before);
            w.record_reservation(2, WOLF, Some(1), &c).unwrap();
            assert!(w.companion_roster_conflict(1, &c).is_none());
            assert!(w.companion_roster_conflict(2, &c).is_none());
            assert!(w.record_reservation(2, RHOA, Some(1), &c).is_err());
            w.equip_base(Slot::MainHand, Some(MACE), &c).unwrap();
            w.equip_base(Slot::OffHand, Some("unique:443"), &c).unwrap();
            w.record_reservation(1, WOLF, Some(1), &c).unwrap();
            assert!(w.companion_roster_conflict(1, &c).is_none());
            assert!(w.record_reservation(1, WOLF, Some(2), &c).is_err());
            // Equipping the item does not record Azmerian Wolf as active.
            assert_eq!(
                w.reservation_count(1, "Metadata/Items/Gems/SkillGemAzmerianWolf"),
                None
            );
            // Removal preserves the saved plan, but no longer validates the roster.
            w.equip_base(Slot::OffHand, None, &c).unwrap();
            assert!(w.companion_roster_conflict(1, &c).is_some());
            assert!(w.companion_roster_conflict(2, &c).is_none());
            let historical = w.to_json();
            assert_eq!(
                Workspace::from_json(&historical, &release)
                    .unwrap()
                    .to_json(),
                historical
            );
            w.record_reservation(1, WOLF, Some(0), &c).unwrap();
            assert!(w.companion_roster_conflict(1, &c).is_none());
            eprintln!(
                "Verified ordinary Companion activation, pack vs member, exact selected-set exemption and dormant saved roster"
            );
        }
        let (class, asc) = ("Duelist", "Duelist2");
        let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
        let route = RouteState::default();
        assert!(Grant::checked(&tree, class, asc, &route, &c, OWNER).is_none());
        let path = graph.shortest_route(&route, "52006").unwrap().unwrap();
        let route = graph.apply_route(&route, &path).unwrap();
        let grant = Grant::checked(&tree, class, asc, &route, &c, OWNER).unwrap();
        assert!(Grant::checked(&tree, "Witch", "Infernalist", &route, &c, OWNER).is_none());
        let plan = Plan::parse(&record(), &c).unwrap();
        let mut workspace = super::super::Workspace::default();
        workspace.set_companion_plan(&grant, &record(), &c).unwrap();
        assert_eq!(workspace.companion_plans(), std::slice::from_ref(&plan));
        assert_eq!(workspace.skill_slots(&c).used, 0);
        assert!(workspace.loadout.equipped(Slot::MainHand).is_none());
        let serialized = workspace.to_json();
        assert_eq!(serialized["schema"], 11);
        assert_eq!(
            super::super::Workspace::from_json(&serialized, &release).unwrap(),
            workspace
        );
        // Rollback must preserve the record byte-for-byte but the old source
        // cannot activate it. A route refund also makes it dormant.
        let old = catalog::default_release();
        let dormant = super::super::Workspace::from_json(&serialized, &old).unwrap();
        assert_eq!(dormant.to_json(), serialized);
        assert!(Grant::checked(&tree, class, asc, &RouteState::default(), &c, OWNER).is_none());
        // A decoded document can't create a companion through a stale UI
        // route or forge a new record in another build's Store transaction.
        let db = crate::Store::memory().unwrap();
        let build = db
            .create("Companion fixture", class, "Knight", false)
            .unwrap();
        assert!(
            db.save_workspace(build.id, 0, &workspace, &release)
                .is_err()
        );
        assert!(db.load_workspace(build.id, &release).unwrap().is_none());
        db.save_route_at(build.id, 0, &route.to_json(), &release)
            .unwrap();
        db.save_workspace(build.id, 0, &workspace, &release)
            .unwrap();
        let backup = db.export_backup(build.id).unwrap();
        let duplicate = db
            .duplicate_at(&build, "Companion duplicate", &release)
            .unwrap();
        let imported = db.import_backup_at(&backup, &release).unwrap();
        for other in [duplicate, imported] {
            let (_, saved) = db.load_workspace(other.id, &release).unwrap().unwrap();
            assert_eq!(saved.to_json(), serialized);
            assert!(saved.loadout.equipped(Slot::MainHand).is_none());
        }
        db.save_route_at(build.id, 1, &RouteState::default().to_json(), &release)
            .unwrap();
        let mut stale = Plan::decode(&record()).unwrap();
        stale.owner_rank = 19;
        let mut stale_workspace = workspace.clone();
        stale_workspace.companion_plans[0] = stale;
        assert!(
            db.save_workspace(build.id, 1, &stale_workspace, &release)
                .is_err()
        );
        // Unchanged dormant history still saves with a normal edit.
        let mut dormant = workspace.clone();
        dormant.level = Some(90);
        db.save_workspace(build.id, 1, &dormant, &release).unwrap();
        // Wrapper schema11 must not bypass the ordinary route/weapon scope
        // transaction guard. Root-only weapon_scope is still authoritative.
        let mut scoped = workspace.clone();
        let mut route_state = route.clone();
        crate::proposal_route::replay(
            &json!({"op":"set_scoped_budget","shared_pool":5,"per_set_cap":2}),
            &mut route_state,
            &mut scoped,
            &tree,
            class,
            asc,
            &release,
        )
        .unwrap();
        let scoped_build = db
            .create("Scoped companion fixture", class, "Knight", false)
            .unwrap();
        db.save_route_at(scoped_build.id, 0, &route.to_json(), &release)
            .unwrap();
        db.save_workspace(scoped_build.id, 0, &scoped, &release)
            .unwrap();
        assert_eq!(scoped.to_json()["schema"], 11);
        assert!(
            db.save_route_at(scoped_build.id, 1, &route.to_json(), &release)
                .is_err()
        );
        assert!(
            db.save_build_edit_transactional(
                scoped_build.id,
                None,
                Some((&route.to_json(), 1)),
                &release
            )
            .is_err()
        );
        assert!(workspace.clear_companion_plan(OWNER));
        assert_eq!(workspace.to_json()["schema"], 1);
        assert_eq!(plan.to_json(), record());
        let result = plan.intrinsic_reference(&grant, &c, Some(90)).unwrap();
        assert_eq!(result["actor_level"], 89);
        assert_eq!(result["known_intrinsic_attributes"], json!([170, 120, 120]));
        assert_eq!(result["elemental_resistance_bonus"], 30);
        assert!(result["socket_capacity"].is_null());
        assert!(result["full_attributes"].is_null());
        assert!(result["damage"].is_null());
        let weapon = &result["socketed_skill_references"][0]["weapon_base_reference"];
        assert_eq!(weapon["status"], "verified_base_reference", "{weapon}");
        let parts = weapon["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2, "{weapon}");
        let range = &parts[0]["physical_weapon_base_contribution"];
        assert!((range[0].as_f64().unwrap() - 39.18).abs() < 1e-8);
        assert!((range[1].as_f64().unwrap() - 65.3).abs() < 1e-8);
        assert!(weapon["dps"].is_null());
        let mut wrong = record();
        wrong["main"] = json!(WAND);
        assert!(Plan::parse(&wrong, &c).is_err());
        let mut low = record();
        low["skills"][0]["rank"] = json!(1);
        assert!(Plan::parse(&low, &c).is_err());
        let mut bad_spell = record();
        bad_spell["skills"][0]["gem_id"] = json!(FIREBALL);
        assert!(Plan::parse(&bad_spell, &c).is_err());
        let mut flail = record();
        flail["main"] = json!(FLAIL);
        flail["off"] = json!(FLAIL);
        assert!(Plan::parse(&flail, &c).is_err());
        if grant.contract()["sourceInventory"]["schema"] == 1 {
            assert_eq!(grant.armour_slots().collect::<Vec<_>>(), ARMOUR);
            let mut equipped = record();
            let mut armour = serde_json::Map::new();
            for slot in ARMOUR {
                let choices = grant.equipment_choices(slot, "", &c).unwrap();
                assert!(!choices.is_empty(), "{slot:?}");
                let id = choices[0]["id"].as_str().unwrap();
                assert_eq!(grant.equipment_choices(slot, id, &c).unwrap()[0]["id"], id);
                armour.insert(slot.key().to_owned(), json!(id));
            }
            equipped["armour"] = Value::Object(armour);
            let off = grant
                .equipment_choices(Slot::OffHand, "", &c)
                .unwrap()
                .into_iter()
                .find(|r| {
                    r["id"]
                        .as_str()
                        .and_then(|id| c.gear(id))
                        .is_some_and(|s| s.class == loadout::GearClass::Shield)
                })
                .expect("exact shield choice");
            equipped["off"] = off["id"].clone();
            let plan = Plan::parse(&equipped, &c).unwrap();
            assert_eq!(plan.to_json(), equipped);
            let reference = plan.intrinsic_reference(&grant, &c, Some(90)).unwrap();
            assert_eq!(reference["equipment_targets"].as_object().unwrap().len(), 6);
            assert!(reference["damage"].is_null());
            assert_ne!(
                reference["socketed_skill_references"][0]["weapon_base_reference"]["status"],
                "verified_base_reference"
            );
            assert!(grant.equipment_choices(Slot::Amulet, "", &c).is_err());
            let mut illegal = equipped.clone();
            illegal["armour"]["helmet"] = json!(MACE);
            assert!(Plan::parse(&illegal, &c).is_err());
            let mut illegal = equipped.clone();
            illegal["armour"]["amulet"] = json!(MACE);
            assert!(Plan::decode(&illegal).is_err());
            let mut illegal = equipped.clone();
            let claw = grant
                .weapon_choices(Slot::MainHand, "", &c)
                .unwrap()
                .into_iter()
                .find(|r| {
                    r["id"].as_str().and_then(|id| c.gear(id)).is_some_and(|s| {
                        s.class == loadout::GearClass::PairedMelee(loadout::PairedMelee::Claw)
                    })
                })
                .unwrap();
            illegal["main"] = claw["id"].clone();
            assert!(Plan::parse(&illegal, &c).is_err());
            let mut separate = super::super::Workspace::default();
            separate.set_companion_plan(&grant, &equipped, &c).unwrap();
            assert_eq!(separate.to_json()["schema"], 11);
            let saved = separate.to_json();
            let dormant = super::super::Workspace::from_json(&saved, &old).unwrap();
            assert_eq!(dormant.to_json(), saved);
            assert!(Plan::parse(&equipped, &Catalog::new(&old)).is_err());
            let build = db
                .create("Six-slot companion fixture", class, "Knight", false)
                .unwrap();
            db.save_route_at(build.id, 0, &route.to_json(), &release)
                .unwrap();
            db.save_workspace(build.id, 0, &separate, &release).unwrap();
            let backup = db.export_backup(build.id).unwrap();
            let imported = db.import_backup_at(&backup, &release).unwrap();
            let (_, restored) = db.load_workspace(imported.id, &release).unwrap().unwrap();
            assert_eq!(restored.to_json(), saved);
            for slot in Slot::ALL {
                assert!(restored.loadout.equipped(slot).is_none());
            }
        }
    }
}
