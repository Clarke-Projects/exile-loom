//! One exactly owned elemental primary-projectile hit. No inferred rotation,
//! AI uptime, repeated hits, or roster count.
use crate::{
    damage::{Actor, Basis, PartReport, SkillReport, TypedDamage},
    minions, skill_system,
};
use serde_json::Value;
use std::sync::LazyLock;

pub const BIND: &str = "Metadata/Items/Gems/SkillGemBindSpectre";
pub const SUMMON: &str = "Metadata/Items/Gems/SkillGemSummonSpectre";
static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("spectre-projectile-data.json"))
        .expect("pinned Spectre projectile rows")
});

pub fn action_id(monster_id: &str) -> Option<&'static str> {
    DATA["rows"].get(monster_id)?["action"].as_str()
}

pub fn evaluate(
    monster_id: &str,
    action: &str,
    summon: &Value,
    input: &skill_system::Input<'_>,
    options: minions::MinionOptions,
) -> Result<SkillReport, &'static str> {
    let owner = |detail: &Value, id: &str| {
        detail["state"] == "released"
            && detail["effects"].as_array().is_some_and(|effects| {
                matches!(effects.as_slice(), [effect] if effect["id"] == id
                    && effect["types"].as_array().is_some_and(|types| types.iter().any(|t| t == "Minion")))
            })
    };
    if DATA["bind"] != BIND
        || DATA["summon"] != SUMMON
        || !owner(input.detail, "BindSpectrePlayer")
        || !owner(summon, "SummonSpectrePlayer")
        || !(1..=20).contains(&input.base)
        || input.links.is_none()
    {
        return Err("The exact bound Spectre transform, base rank, and link set must be verified.");
    }
    let row = &DATA["rows"][monster_id];
    if row["action"].as_str() != Some(action) {
        return Err("This exact action is not owned by the selected bound monster.");
    }
    let rank = skill_system::rank(input);
    let bounds = rank
        .effective
        .checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| row["ranks"].get(i))
        .ok_or("Effective gem level is outside the pinned Spectre spell curve.")?;
    let actor_level = bounds[3].as_u64().ok_or("Missing source actor level.")?;
    let element = row["element"]
        .as_str()
        .ok_or("Missing exact projectile element.")?;
    let element_label = match element {
        "fire" => "Fire",
        "lightning" => "Lightning",
        _ => return Err("No checked label for this projectile element."),
    };
    let listed_cast_ms = row["listed_cast_ms"]
        .as_u64()
        .ok_or("Missing listed cast time.")?;
    let crit = row["crit"]
        .as_f64()
        .ok_or("Missing exact projectile critical chance.")?;
    let projection = minions::typed_basic_hit_with_inputs(
        bounds,
        Some(crit),
        false,
        None,
        element,
        input,
        options,
    )?;
    let hit = projection.hit;
    let mut sources = rank.sources;
    sources.push(format!("Exact bound actor {monster_id} · {action} · actor level {actor_level}. Pinned PoB2 v0.26.0 mode-3 spell interpolation and hidden Spectre scaling."));
    sources.extend(projection.sources);
    Ok(SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: BIND.into(),
        name: row["name"]
            .as_str()
            .ok_or("Missing exact monster label.")?
            .into(),
        actor: Actor::Minion,
        effective_level: rank.effective,
        count: None,
        repeatable: None,
        sources,
        parts: vec![PartReport {
            name: format!("{element_label} · primary projectile"),
            minimum: hit.minimum,
            maximum: hit.maximum,
            typed_damage: TypedDamage::minion(&hit),
            hit_basis: None,
            average: hit.average,
            dps: None,
            scheduled_hit: None,
            timed_dot: None,
            dps_kind: None,
            rate: None,
            rate_kind: None,
            mana_per_use: None,
            crit_chance: hit.crit_chance,
            crit_bonus: hit.crit_bonus,
            kind: Basis::DraftSubtotal,
            note: Some(format!(
                "One landed primary-projectile hit by one Spectre. Listed unmodified cast time: {:.3} s. No storm, AI cadence, extra targets, roster count, or DPS inferred.",
                listed_cast_ms as f64 / 1000.
            )),
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_modifiers::HitModifiers;
    use serde_json::json;

    const LIGHTNING: &str =
        "Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot01";
    const FIRE: &str = "Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot02";

    #[test]
    fn exact_bound_projectile_owners_rank_and_typed_modifier_scope() {
        let detail = |id| json!({"state":"released","tags":["minion"],"effects":[{"id":id,"types":["Minion"]}]});
        let bound = detail("BindSpectrePlayer");
        let summon = detail("SummonSpectrePlayer");
        let player = [
            json!({"slot":"main","catalog_base_units":true,"craft_exact":true,
            "craft_stats":[["spell_damage_+%",100,"wearer spell"],["base_cast_speed_+%",100,"wearer speed"]]}),
        ];
        let minion = [
            json!({"slot":"off","catalog_base_units":true,"craft_exact":true,
            "craft_stats":[["minion_damage_+%",100,"minion damage"]]}),
        ];
        let p = HitModifiers::default();
        for (actor, wrong, low, high, increased_min, increased_max) in [
            (LIGHTNING, FIRE, 158., 478., 317., 957.),
            (FIRE, LIGHTNING, 272., 408., 543., 815.),
        ] {
            let action = action_id(actor).unwrap();
            let input = |gear, base| skill_system::Input {
                detail: &bound,
                base,
                equipment: skill_system::GearContext::from_recorded(gear),
                links: Some(&[]),
                passives: &p,
            };
            let plain =
                evaluate(actor, action, &summon, &input(&[], 20), Default::default()).unwrap();
            assert_eq!(plain.actor, Actor::Minion);
            let hit = &plain.parts[0];
            assert_eq!(
                (hit.minimum, hit.maximum, hit.rate, hit.dps, plain.count),
                (low, high, None, None, None)
            );
            assert_eq!(plain.effective_level, 20);
            let wearer = evaluate(
                actor,
                action,
                &summon,
                &input(&player, 20),
                Default::default(),
            )
            .unwrap();
            assert_eq!(
                (wearer.parts[0].minimum, wearer.parts[0].maximum),
                (low, high)
            );
            let scaled = evaluate(
                actor,
                action,
                &summon,
                &input(&minion, 20),
                Default::default(),
            )
            .unwrap();
            assert_eq!(
                (scaled.parts[0].minimum, scaled.parts[0].maximum),
                (increased_min, increased_max)
            );
            assert!(evaluate(wrong, action, &summon, &input(&[], 20), Default::default()).is_err());
            assert!(evaluate(actor, action, &bound, &input(&[], 20), Default::default()).is_err());
            assert!(
                evaluate(
                    "Lost Men Zealot",
                    action,
                    &summon,
                    &input(&[], 20),
                    Default::default()
                )
                .is_err()
            );
        }
    }
}
