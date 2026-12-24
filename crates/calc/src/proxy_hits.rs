//! Verified equipment-base hits for separately joined, built-in totem actions.
//! The player places the totem; it owns these hits. No player modifier,
//! additional projectile, target condition, cast rate, or encounter DPS is inferred.
use super::{Actor, Basis, SkillReport, TypedDamage, hit, note_sources, weapon_attacks};
use crate::skill_modifiers::DamageType;
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("proxy-hit-data.json"))
        .expect("pinned proxy action data");
    assert_eq!(v["schema"], 1);
    v
});

pub(super) fn evaluate(
    id: &str,
    rank: u64,
    detail: Option<&Value>,
    supports: &[String],
    main: Option<&Value>,
    equipment: &[Value],
) -> Option<Result<SkillReport, &'static str>> {
    let row = DATA["rows"].get(id)?;
    Some(project(id, row, rank, detail, supports, main, equipment))
}

fn project(
    id: &str,
    row: &Value,
    rank: u64,
    detail: Option<&Value>,
    supports: &[String],
    main: Option<&Value>,
    equipment: &[Value],
) -> Result<SkillReport, &'static str> {
    let index = rank
        .checked_sub(1)
        .filter(|&n| n < 40)
        .ok_or("Totem hit rank must be within its verified table.")? as usize;
    let owner = row["owner"].as_str().ok_or("Missing exact placement ID.")?;
    let child = row["child"]
        .as_str()
        .ok_or("Missing exact totem attack ID.")?;
    let detail = detail.ok_or("The selected totem has no verified active catalog row.")?;
    let actions = crate::catalog_skill::evaluate(detail, rank)?;
    if detail["state"] != "released"
        || actions.actions.len() != 2
        || !actions
            .actions
            .iter()
            .any(|a| a.id == owner && a.has_type("SummonsTotem"))
        || !actions.actions.iter().any(|a| {
            a.id == child
                && ["UsedByTotem", "UsedByProxy", "Attack", "Hit"]
                    .iter()
                    .all(|flag| a.has_type(flag))
        })
    {
        return Err(
            "The selected catalog row does not verify that this totem owns the checked hit.",
        );
    }
    let weapon = main
        .filter(|item| {
            item["slot"] == "main"
                && item["catalog_base_units"] == true
                && row["weapon_categories"]
                    .as_array()
                    .is_some_and(|cats| cats.contains(&item["category"]))
        })
        .ok_or("Select a verified compatible main-hand weapon in the active set for this totem.")?;
    if equipment.iter().any(|item| {
        item["slot"] == "off"
            && (item["category"]
                .as_str()
                .is_some_and(weapon_attacks::equipped_weapon_category)
                || weapon_attacks::base_physical_range(item).is_some())
    }) {
        return Err("Totem dual-wield hand ownership is not verified for this setup.");
    }
    let base = weapon_attacks::base_physical_range(weapon)
        .ok_or("The selected weapon has no verified Physical hit range.")?;
    let ([low, high], local) = weapon_attacks::local_physical_range(weapon, base)?;
    let name = row["name"].as_str().ok_or("Missing totem gem name.")?;
    let parts: Vec<_> = row["parts"].as_array().into_iter().flatten().filter_map(|component| {
        let label = component["label"].as_str()?;
        let coef = component["levels_bps"].get(index)?.as_u64().filter(|n| (1..=2_000_000).contains(n))?;
        let attack = [low, high].map(|base| base * coef as f64 / 10_000.);
        // Show only a verified split. Unknown element-specific/conditional
        // terms are not attached to the untyped weapon contribution.
        let shares = weapon_attacks::conversion_shares(component).or_else(||
            (component["converts_damage"] == false).then_some([10_000, 0, 0, 0, 0]));
        let typed_damage = shares.map_or_else(Vec::new, |shares| {
            shares.into_iter().zip(DamageType::ALL).filter(|(share, _)| *share > 0)
                .map(|(share, kind)| TypedDamage {
                    kind, share_bps: Some(share),
                    bounds: attack.map(|n| (n * share as f64 / 10_000.).round()),
                }).collect()
        });
        let range = if typed_damage.is_empty() { attack.map(f64::round) }
            else { super::total_typed(&typed_damage) };
        let mut p = hit(format!("{label} · totem weapon-base hit"), range[0], range[1], Some((range[0] + range[1]) / 2.));
        p.kind = Basis::DraftSubtotal;
        p.typed_damage = typed_damage;
        p.note = Some(format!(
            "{} × verified local Physical weapon subtotal. One hit by this totem; no wearer damage buffs, conditional damage, overlapping impacts, crit, mitigation, cadence or uptime applied.",
            weapon_attacks::percentage(coef),
        ));
        Some(p)
    }).collect();
    if parts.is_empty() {
        return Err("No verified totem hit component at this exact rank.");
    }
    let file = row["file"]
        .as_str()
        .ok_or("Missing pinned proxy action file.")?;
    let pin = DATA["pob_sha256"][file]
        .as_str()
        .ok_or("Missing pinned proxy action checksum.")?;
    let mut sources = vec![
        format!("Pinned RePoE + PoB2: placement {owner} → child {child}; {file} SHA-256 {pin}."),
        format!(
            "Equipped weapon inheritance: Grinding Gear Games, {}",
            DATA["equipped_weapon_source"].as_str().unwrap_or_default()
        ),
        format!(
            "Local weapon-only contribution: {low}–{high} Physical before the child's coefficient. No player passives, buffs, global stats, or support damage applied."
        ),
    ];
    sources.extend(local);
    if let Some(parts) = row["omitted_parts"]
        .as_array()
        .filter(|parts| !parts.is_empty())
    {
        sources.push(format!(
            "Unmodeled separate components: {}.",
            parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let mut r = SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: id.into(),
        name: name.into(),
        actor: Actor::ProxyAction,
        effective_level: rank,
        repeatable: None,
        count: None,
        parts,
        sources,
    };
    note_sources(&mut r, supports, &[]);
    Ok(r)
}

/// Exact active gem identity for the GGG-documented mace-only meta totem.
pub(super) const ANCESTRAL: &str = "Metadata/Items/Gems/SkillGemAncestralWarriorTotem";

pub(super) fn linked_mace_hit(
    parent: &Value,
    id: &str,
    rank: u64,
    detail: &Value,
    gear: crate::skill_system::GearContext<'_>,
) -> Result<SkillReport, &'static str> {
    let owner = crate::catalog_skill::evaluate(parent, 1)?;
    let parent_ok = parent["state"] == "released"
        && owner.actions.iter().any(|a| {
            a.id == "AncestralWarriorTotemPlayer"
                && a.has_type("Meta")
                && a.has_type("SummonsTotem")
        })
        && parent["effects"].as_array().is_some_and(|effects| {
            effects.iter().any(|e| {
                e["id"] == "SupportAncestralWarriorTotemPlayer"
                    && e["supportRules"]["allowed_types"]
                        == serde_json::json!(["Attack", "Totemable", "AND"])
                    && e["supportRules"]["added_types"]
                        == serde_json::json!([
                            "UsedByTotem",
                            "UsedByProxy",
                            "SupportedByAncestralWarriorTotem"
                        ])
                    && e["supportRules"]["excluded_types"]
                        == serde_json::json!([
                            "Meta",
                            "HasUsageCondition",
                            "Cooldown",
                            "Channel",
                            "Triggered",
                            "Persistent",
                            "UsedByProxy",
                            "SupportedByAncestralWarriorTotem",
                            "NOT",
                            "AND"
                        ])
            })
        });
    if !parent_ok {
        return Err("The active catalog does not verify this mace totem's socketed action rule.");
    }
    let curve = weapon_attacks::curve(id)
        .filter(|c| {
            c["weapon_categories"] == serde_json::json!(["One Hand Maces", "Two Hand Maces"])
        })
        .ok_or("No checked mace-only weapon hit curve for this linked skill.")?;
    let child = crate::catalog_skill::evaluate(detail, rank)?;
    let [action] = child.actions.as_slice() else {
        return Err("The linked skill does not identify a single active attack.");
    };
    if detail["state"] != "released"
        || !action.has_exact_level
        || curve["effect_id"] != action.id
        || !["Attack", "Totemable", "Hit"]
            .iter()
            .all(|t| action.has_type(t))
        || [
            "Meta",
            "HasUsageCondition",
            "Cooldown",
            "Channel",
            "Triggered",
            "Persistent",
            "UsedByProxy",
            "UsedByTotem",
            "SupportedByAncestralWarriorTotem",
            "InbuiltTrigger",
            "HasReservation",
            "DualWieldOnly",
        ]
        .iter()
        .any(|t| action.has_type(t))
    {
        return Err("The active catalog does not verify a usable linked mace attack at this rank.");
    }
    gear.validate_slots()?;
    let rows = gear.wearer_rows();
    if rows.iter().any(|item| {
        item["slot"] == "off"
            && (item["category"]
                .as_str()
                .is_some_and(weapon_attacks::equipped_weapon_category)
                || weapon_attacks::base_physical_range(item).is_some())
    }) {
        return Err("Socketed mace totem dual-wield hand ownership is not verified.");
    }
    let mut report = weapon_attacks::evaluate_with_rank(
        curve, rank,
        vec!["Grinding Gear Games: Ancestral Warrior Totem uses the equipped weapon; only the checked socketed mace attack's base-rank and local Physical weapon contribution are used. https://www.pathofexile.com/forum/view-thread/3826682".into()],
        &[], &[], rows.iter().find(|row| row["slot"] == "main"), rows,
        weapon_attacks::AttackScaling { untyped: 1.0, typed: [1.0; 5], gains:Default::default() },
    )?;
    report.group_id = id.to_owned();
    report.actor = Actor::ProxyAction;
    for part in &mut report.parts {
        part.note = Some("Totem-owned hit subtotal at the socketed gem's base rank. Exact local Physical weapon rolls and the listed intrinsic component only; no wearer bonuses, support effects, rank bonuses, activation, cooldown, counts or encounter rate are assumed.".into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SIEGE: &str = "Metadata/Items/Gems/SkillGemArtilleryBallista";
    #[test]
    fn exact_totem_child_hits_are_not_wearer_damage_or_dps() {
        let weapon = json!({"slot":"main","category":"Crossbows","catalog_base_units":true,
            "properties":{"physical_damage_min":100,"physical_damage_max":200},
            "craft_exact":true, "craft_stats":[["attack_damage_+%",900],["local_physical_damage_+%",100]]});
        let gear = [weapon.clone()];
        let detail = json!({"state":"released", "effects":[
            {"id":"SiegeBallistaPlayer", "types":["SummonsTotem"]},
            {"id":"SiegeBallistaProjectilePlayer", "types":["UsedByTotem","UsedByProxy","Attack","Hit"]}
        ]});
        let r = evaluate(SIEGE, 20, Some(&detail), &[], Some(&weapon), &gear)
            .unwrap()
            .unwrap();
        assert_eq!(r.actor, Actor::ProxyAction);
        assert!(r.count.is_none());
        assert_eq!(r.parts.len(), 2);
        assert!(
            r.parts
                .iter()
                .all(|p| p.dps.is_none() && p.rate.is_none() && p.mana_per_use.is_none())
        );
        assert_eq!(r.parts[0].minimum, 174.);
        assert_eq!(r.parts[0].maximum, 348.);
        assert_eq!(r.parts[1].minimum, 348.);
        assert_eq!(r.parts[1].typed_damage[0].kind, DamageType::Fire);
        assert_eq!(r.parts[1].typed_damage[0].share_bps, Some(10_000));
        assert_eq!(
            evaluate(SIEGE, 20, None, &[], Some(&weapon), &gear)
                .unwrap()
                .unwrap_err(),
            "The selected totem has no verified active catalog row."
        );
        assert!(
            evaluate(SIEGE, 20, Some(&detail), &[], None, &[])
                .unwrap()
                .is_err()
        );
        assert!(evaluate(SIEGE, 20, Some(&json!({"state":"released","effects":[{"id":"Unrelated","types":["Spell","Hit"]}]})), &[], Some(&weapon), &gear).unwrap().is_err());
        let dual = [json!({"slot":"off","category":"One Hand Maces"})];
        assert!(
            evaluate(SIEGE, 20, Some(&detail), &[], Some(&weapon), &dual)
                .unwrap()
                .is_err()
        );
    }
}
