//! Verified native selected-set projection of an ordinary base weapon's
//! automatic attack grant. No separate renderer calculator is needed.

use builds::drafts::{Catalog, Workspace};
use calc::{default_weapon, skill_system::ActiveWeaponSet};
use catalog::Module;
use loadout::Slot;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefaultWeaponHit {
    pub set: ActiveWeaponSet,
    pub weapon_id: String,
    pub action: default_weapon::NaturalAttack,
    /// Exact pre-rounding Physical contribution in ten-thousandths.
    pub physical_bps: [u64; 2],
    pub base_rate: Option<default_weapon::BasePhysicalRate>,
}

fn empty(row: &Value, key: &str) -> bool {
    row[key].as_array().is_some_and(Vec::is_empty)
}

fn absent_or_empty(row: &Value, key: &str) -> bool {
    row[key].is_null() || empty(row, key)
}

fn offhand_does_not_replace_attack(c: &Catalog<'_>, detail: &Value) -> Option<()> {
    let ids = detail["implicits"].as_array()?;
    match ids.as_slice() {
        [] => Some(()),
        [id] if id == "QuiverImplicitPhysicalDamage1" => {
            // Fixed additive arrow damage is not a displayed grant override;
            // it is still outside this main-weapon contribution.
            let entry = c.entry(Module::Specials, "mod:QuiverImplicitPhysicalDamage1")?;
            let proof: Value = serde_json::from_str(&entry.detail).ok()?;
            let [low, high] = proof["stats"].as_array()?.as_slice() else {
                return None;
            };
            (proof["domain"] == "item"
                && low["id"] == "attack_minimum_added_physical_damage"
                && high["id"] == "attack_maximum_added_physical_damage")
                .then_some(())
        }
        _ => None,
    }
}

/// The initial projection supports only checked ordinary base targets with
/// no main-hand implicit, explicit, socket/quality or uncertain display override.
/// A separately checked non-granting Broadhead Quiver may coexist; its
/// granted stats are not in the main-weapon-only contribution.
/// Returns only the base Physical hit and any independently pinned ordinary
/// rate. Nothing about enemy mitigation, crit or sustain is inferred.
pub fn project(workspace: &Workspace, root: &Path) -> Option<DefaultWeaponHit> {
    let set = ActiveWeaponSet::try_from(workspace.weapon_view).ok()?;
    let level = workspace.level?;
    let draft = match set {
        ActiveWeaponSet::I => &workspace.loadout,
        ActiveWeaponSet::II => workspace.swap_gear.as_ref()?,
    };
    let main_id = draft.equipped(Slot::MainHand)?;
    let c = Catalog::new(root);
    let main = c.entry(Module::Bases, main_id)?;
    let detail: Value = serde_json::from_str(&main.detail).ok()?;
    if detail["state"] != "released"
        || !empty(&detail, "implicits")
        || !empty(&detail, "grants")
        || detail["requirements"]["level"].as_u64()? > u64::from(level)
        || workspace
            .equipped_craft(Slot::MainHand, workspace.weapon_view)
            .is_some()
    {
        return None;
    }
    let off_id = draft.equipped(Slot::OffHand);
    let off = off_id.map(|id| c.entry(Module::Bases, id));
    // An unresolved offhand lookup is not an empty slot.
    if off.as_ref().is_some_and(Option::is_none) {
        return None;
    }
    let off = off.flatten();
    let action = default_weapon::natural_attack(
        &main.category,
        off.as_ref().map(|entry| entry.category.as_str()),
        level,
    )?;
    let data = c.skill_detail(action.gem)?;
    let [effect] = data["effects"].as_array()?.as_slice() else {
        return None;
    };
    if data["state"] != "released" || !empty(&data, "cutting") || effect["id"] != action.action {
        return None;
    }
    let projected = workspace.items_for_set(root, workspace.weapon_view);
    let main_row = projected.iter().find(|row| row["slot"] == "main")?;
    if main_row["id"] != main_id
        || main_row["rarity"] != "Base target"
        || main_row["catalog_base_units"] != true
        || main_row["properties"] != detail["properties"]
        || !absent_or_empty(main_row, "sockets")
    {
        return None;
    }
    let off_row = projected.iter().find(|row| row["slot"] == "off");
    if let Some(id) = off_id {
        let row = off_row?;
        let native: Value = serde_json::from_str(&off.as_ref()?.detail).ok()?;
        if row["id"] != id
            || row["rarity"] != "Base target"
            || native["state"] != "released"
            || !empty(&native, "grants")
            || !native["requirements"].as_object().is_some_and(|req| {
                req.is_empty()
                    || req
                        .get("level")
                        .and_then(Value::as_u64)
                        .is_some_and(|needed| needed <= u64::from(level))
            })
            || offhand_does_not_replace_attack(&c, &native).is_none()
            || !absent_or_empty(row, "sockets")
            || workspace
                .equipped_craft(Slot::OffHand, workspace.weapon_view)
                .is_some()
        {
            return None;
        }
    } else if off_row.is_some() {
        return None;
    }
    let stats = &detail["properties"];
    let low = stats["physical_damage_min"].as_u64()?;
    let high = stats["physical_damage_max"].as_u64()?;
    if low > high || high == 0 {
        return None;
    }
    let multiplier = u64::from(action.attack_effectiveness_bps);
    Some(DefaultWeaponHit {
        set,
        weapon_id: main_id.into(),
        action,
        physical_bps: [low.checked_mul(multiplier)?, high.checked_mul(multiplier)?],
        base_rate: default_weapon::base_physical_rate(
            action,
            main_id,
            &main.category,
            stats["attack_time"]
                .as_u64()
                .and_then(|ms| u32::try_from(ms).ok()),
            [low, high],
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOW: &str = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1";
    const CLUB: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1";
    const QUIVER: &str = "Metadata/Items/Quivers/FourQuiver1";
    const TRIBAL: &str = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow10";

    #[test]
    fn actual_active_set_grants_dont_inherit_inactive_or_unverified_gear() {
        let release = catalog::default_release();
        let c = Catalog::new(&release);
        let mut work = Workspace::default();
        work.level = Some(90);
        work.equip_base(Slot::MainHand, Some(BOW), &c).unwrap();
        let bow = project(&work, &release).unwrap();
        assert_eq!(bow.set, ActiveWeaponSet::I);
        assert_eq!(bow.action.action, "MeleeBowPlayer");
        assert_eq!(bow.action.rank, 20);
        assert_eq!(bow.physical_bps, [187_200, 280_800]);
        assert_eq!(bow.base_rate.unwrap().physical_per_second(), 28.08);
        work.equip_base(Slot::OffHand, Some(QUIVER), &c).unwrap();
        assert_eq!(project(&work, &release), Some(bow.clone()));
        let db = builds::Store::memory().unwrap();
        let build = db
            .create("Default weapon grant QA", "Ranger", "", false)
            .unwrap();
        db.save_workspace(build.id, 0, &work, &release).unwrap();
        let (_, saved) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(project(&saved, &release), Some(bow.clone()));
        work.weapon_view = 2;
        assert!(project(&work, &release).is_none());
        work.equip_base(Slot::MainHand, Some(CLUB), &c).unwrap();
        let club = project(&work, &release).unwrap();
        assert_eq!(club.set, ActiveWeaponSet::II);
        assert_eq!(club.action.action, "Melee1HMacePlayer");
        assert_eq!(club.physical_bps, [187_200, 312_000]);
        assert_eq!(club.base_rate.unwrap().physical_per_second(), 36.192);
        work.level = Some(36);
        assert_eq!(project(&work, &release).unwrap().action.rank, 10);
        work.level = Some(90);
        work.equip_base(Slot::MainHand, Some("unique:214"), &c)
            .unwrap();
        assert!(project(&work, &release).is_none());
        work.equip_base(Slot::MainHand, Some(TRIBAL), &c).unwrap();
        assert!(
            project(&work, &release).is_none(),
            "Unsupported implicit is not silently discarded"
        );
        work.weapon_view = 1;
        assert_eq!(project(&work, &release), Some(bow));
        work.weapon_view = 99;
        assert!(project(&work, &release).is_none());
    }
}
