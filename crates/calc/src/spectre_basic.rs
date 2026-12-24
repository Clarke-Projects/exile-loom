//! Verified player-bound Spectre per-hit projection. No cadence or fallback.
use crate::damage::{Actor, Basis, PartReport, SkillReport, TypedDamage};
use crate::{minions, skill_system};
use serde_json::Value;
use std::sync::LazyLock;
const BIND: &str = "Metadata/Items/Gems/SkillGemBindSpectre";
static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("spectre-basic-data.json"))
        .expect("pinned Spectre basic action data");
    assert_eq!(v["schema"], 1);
    v
});
pub fn action_id(monster_id: &str) -> Option<&'static str> {
    DATA["rows"][monster_id]["action"].as_str()
}
pub fn evaluate(
    monster_id: &str,
    action_id: &str,
    input: &skill_system::Input<'_>,
    options: minions::MinionOptions,
) -> Result<SkillReport, &'static str> {
    if input.detail["state"] != "released"
        || input.base == 0
        || input.base > 20
        || !input.detail["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == "minion"))
    {
        return Err("A released Bind Spectre group with an exact base gem level is required.");
    }
    let row = &DATA["rows"][monster_id];
    if row["action"].as_str() != Some(action_id) {
        return Err("No checked basic-action damage for this exact bound monster and action.");
    }
    let rank = skill_system::rank(input);
    let bounds = row["hits"]
        .as_array()
        .and_then(|a| {
            rank.effective
                .checked_sub(1)
                .and_then(|r| a.get(r as usize))
        })
        .ok_or("Effective gem level is outside the pinned Spectre hit curve.")?;
    let projection =
        minions::basic_hit_with_inputs(bounds, row["crit"].as_f64(), true, None, input, options)?;
    let hit = projection.hit;
    let mut sources = rank.sources;
    sources.push(format!("Exact native monster {monster_id} · action {action_id}. Pinned PoB2 v0.26.0 monster weapon roll, hidden damage scaling, and rank curve."));
    if input.links.is_none() {
        sources.push("Unverified support links omitted from this subtotal.".into());
    }
    sources.extend(projection.sources);
    Ok(SkillReport{
        minion_defences: None,
        minion_command: None,
        group_id:BIND.into(),name:row["name"].as_str().expect("pinned monster name").into(),
        actor:Actor::Minion,effective_level:rank.effective,count:None,repeatable:None,sources,
        parts:vec![PartReport{
            name:"Basic Attack".into(),minimum:hit.minimum,maximum:hit.maximum,
            typed_damage:TypedDamage::minion(&hit),hit_basis:None,average:hit.average,
            dps:None,dps_kind:None,timed_dot:None,scheduled_hit:None,rate:None,rate_kind:None,mana_per_use:None,
            crit_chance:hit.crit_chance,crit_bonus:hit.crit_bonus,kind:Basis::DraftSubtotal,
            note:Some("One hit from the checked basic action. Other attacks, overlap, roster count, animation/AI cadence and DPS are not inferred.".into()),
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_modifiers::HitModifiers;
    use serde_json::json;
    const HARVESTER: &str = "Metadata/Monsters/PlagueBringer/PlagueBringer";
    #[test]
    fn exact_rank_pin_is_for_one_action_not_ai_or_player_damage() {
        let detail = json!({"state":"released","tags":["minion"]});
        let p = HitModifiers::default();
        let base = skill_system::Input {
            detail: &detail,
            base: 17,
            equipment: skill_system::GearContext::from_recorded(&[]),
            links: Some(&[]),
            passives: &p,
        };
        let action = action_id(HARVESTER).unwrap();
        let r = evaluate(HARVESTER, action, &base, Default::default()).unwrap();
        assert_eq!(r.actor, Actor::Minion);
        assert_eq!(r.effective_level, 17);
        let hit = &r.parts[0];
        assert_eq!(
            (hit.minimum, hit.maximum, hit.average),
            (276., 413., Some(361.725))
        );
        assert_eq!((hit.rate, hit.dps, r.count), (None, None, None));
        let player = [
            json!({"slot":"main","catalog_base_units":true,"craft_exact":true,
            "craft_stats":[["spell_damage_+%",900,"player spell"],["base_cast_speed_+%",900,"player cast"],
                ["spell_skill_gem_level_+",3,"player spells"]]}),
        ];
        let r = evaluate(
            HARVESTER,
            action,
            &skill_system::Input {
                equipment: skill_system::GearContext::from_recorded(&player),
                ..base
            },
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            (r.effective_level, r.parts[0].minimum, r.parts[0].maximum),
            (17, 276., 413.)
        );
        let minion = [
            json!({"slot":"off","catalog_base_units":true,"craft_exact":true,
            "craft_stats":[["minion_skill_gem_level_+",3,"minion gem levels"]]}),
        ];
        let r = evaluate(
            HARVESTER,
            action,
            &skill_system::Input {
                equipment: skill_system::GearContext::from_recorded(&minion),
                ..base
            },
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            (r.effective_level, r.parts[0].minimum, r.parts[0].maximum),
            (20, 408., 611.)
        );
        assert!(
            evaluate(
                HARVESTER,
                "MeleeAtAnimationSpeedComboTEMP2",
                &base,
                Default::default()
            )
            .is_err()
        );
        assert!(evaluate("Plague Harvester", action, &base, Default::default()).is_err());
        assert_eq!(DATA["rows"].as_object().unwrap().len(), 9);
        for id in DATA["rows"].as_object().unwrap().keys() {
            let r = evaluate(id, action, &base, Default::default()).unwrap();
            assert!(r.parts[0].maximum > 0.);
            assert!(r.parts[0].rate.is_none() && r.parts[0].dps.is_none());
        }
    }
}
