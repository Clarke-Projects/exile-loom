//! Source-verified Reaver Rage and Enrage. The skill's explicit Rage
//! circumstance is separate from its ordinary basic attack and never
//! infers Enrage uptime, life drain escalation, or a damaging command hit.
use crate::{source_actors::Inputs, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const ACTOR: &str = "RaisedSkeletonReaver";
const NATIVE: &str = "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonReaverPlayerSummoned";
const GRANT: &str = "SummonSkeletalReaversPlayer";
const BASIC: &str = "MinionMeleeStep";
const COMMAND: &str = "CommandSkeletalReaversPlayer";
const ACTION: &str = "EnrageSkeletonReaverMinion";

fn exact_stat(raw: &Value, export: &Value, id: &str) -> Option<i64> {
    let mut rs = raw["stats"].as_array()?.iter().filter(|x| x["id"] == id);
    let r = rs.next()?;
    if rs.next().is_some() || r["type"] != "constant" {
        return None;
    }
    let val = r["value"].as_i64()?;
    let mut es = export["constantStats"]
        .as_array()?
        .iter()
        .filter(|x| x[0] == id);
    if es.next()?[1].as_i64()? != val || es.next().is_some() {
        return None;
    }
    Some(val)
}
fn exact_flag(raw: &Value, export: &Value, id: &str) -> bool {
    raw["stats"].as_array().is_some_and(|rows| {
        let matches = rows.iter().filter(|x| x["id"] == id).collect::<Vec<_>>();
        matches.len() == 1 && matches[0]["type"] == "implicit" && matches[0]["value"] == 1
    }) && export["stats"]
        .as_array()
        .is_some_and(|rows| rows.iter().filter(|x| *x == id).count() == 1)
}
fn has(row: &Value, tag: &str) -> bool {
    row.as_array().is_some_and(|a| a.iter().any(|v| v == tag))
}
fn checked(
    i: Inputs<'_>,
    monsters: &Value,
    wrappers: &Value,
    game: &Value,
    character: &Value,
    detail: &Value,
) -> Option<Value> {
    if detail["state"] != "released" {
        return None;
    }
    let effects = detail["effects"].as_array()?;
    if [GRANT, COMMAND]
        .iter()
        .any(|id| effects.iter().filter(|e| e["id"] == *id).count() != 1)
    {
        return None;
    }
    let basic = &detail["sourceMinionBasic"];
    if basic["grant"] != GRANT
        || basic["actor"] != ACTOR
        || basic["action"] != BASIC
        || basic["attack"] != true
    {
        return None;
    }
    let owner = &detail["sourceMinionActors"]["actors"][ACTOR];
    if owner["grant"] != GRANT || owner["source"]["nativeId"] != NATIVE {
        return None;
    }
    let weapon = crate::source_minion_weapon::checked_weapon(i, monsters, NATIVE, ACTOR)?;
    if weapon["actionIds"] != json!([BASIC, ACTION]) {
        return None;
    }
    let stored = owner["source"]["actions"].as_array()?;
    if stored.iter().filter(|x| x["id"] == ACTION).count() != 1 {
        return None;
    }
    let raw = &i.raw_skills[GRANT];
    if !has(&raw["active_skill"]["types"], "CreatesMinion") {
        return None;
    }
    let [rs] = raw["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [es] = wrappers[GRANT]["statSets"].as_array()?.as_slice() else {
        return None;
    };
    let speed = exact_stat(&rs["static"], es, "attack_speed_+%_per_rage")?;
    if !(0..=100).contains(&speed) {
        return None;
    }
    // Preserve quality as an independently checked coefficient, not as an
    // assumed current gem quality or guessed fractional-rounding rule.
    let [q] = rs["static"]["quality_stats"].as_array()?.as_slice() else {
        return None;
    };
    let quality = q["stats"]["minion_rage_effect_+%"].as_i64()?;
    let [eq] = wrappers[GRANT]["qualityStats"].as_array()?.as_slice() else {
        return None;
    };
    if eq[0] != "minion_rage_effect_+%"
        || !(0..=100000).contains(&quality)
        || eq[1].as_f64()? * 1000. != quality as f64
    {
        return None;
    }
    let damage =
        character["player_minion_intrinsic"]["attack_damage_final_permyriad_per_rage"].as_i64()?;
    if i.misc["playerMinionIntrinsicStats"]["attack_damage_final_permyriad_per_rage"].as_i64()?
        != damage
        || !(0..=10000).contains(&damage)
    {
        return None;
    }
    let constant = |id: &str| {
        let v = game[id].as_u64()?;
        (i.misc["gameConstants"][id].as_u64()? == v).then_some(v)
    };
    let cap = constant("BaseMaximumRage")?;
    let loss = constant("BaseRageLossPerMinute")?;
    let delay = constant("BaseRageLossDelayMs")?;
    if cap == 0 || cap > 10000 || loss > 100000 || delay > 1000000 {
        return None;
    }

    let wrapper = &i.raw_skills[COMMAND];
    if !has(&wrapper["active_skill"]["types"], "CommandsMinions") {
        return None;
    }
    let [wr] = wrapper["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [we] = wrappers[COMMAND]["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if !["base_deal_no_damage", "skill_is_command"]
        .iter()
        .all(|id| exact_flag(&wr["static"], we, id))
    {
        return None;
    }
    let action = &i.raw_skills[ACTION];
    let exp = &i.actor_actions[ACTION];
    if !has(&action["active_skill"]["types"], "Buff")
        || has(&action["active_skill"]["types"], "Hit")
    {
        return None;
    }
    let [ar] = action["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [ae] = exp["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if ![
        "is_commandable_skill",
        "infinite_skill_effect_duration",
        "base_deal_no_damage",
    ]
    .iter()
    .all(|id| exact_flag(&ar["static"], ae, id))
    {
        return None;
    }
    let gain = exact_stat(&ar["static"], ae, "gain_x_rage_on_attack_hit")?;
    let drain = exact_stat(
        &ar["static"],
        ae,
        "reaver_enrage_base_life_%_degen_per_minute",
    )?;
    let escalation = exact_stat(
        &ar["static"],
        ae,
        "reaver_enrage_decay_rate_increase_+%_final",
    )?;
    if [gain, drain, escalation]
        .iter()
        .any(|v| !(0..=100000).contains(v))
    {
        return None;
    }
    let cooldown = action["static"]["cooldown"].as_u64()?;
    let uses = action["static"]["stored_uses"].as_u64()?;
    let action_ms = action["cast_time"].as_u64()?;
    if cooldown == 0 || uses == 0 || exp["castTime"].as_f64()? * 1000. != action_ms as f64 {
        return None;
    }
    let levels = exp["levels"].as_array()?;
    if levels.is_empty()
        || !levels.iter().all(|r| {
            r["cooldown"]
                .as_f64()
                .is_some_and(|v| v * 1000. == cooldown as f64)
                && r["storedUses"] == uses
        })
    {
        return None;
    }
    Some(
        json!({"schema":1,"actor":ACTOR,"grant":GRANT,"basic":BASIC,"command":COMMAND,"action":ACTION,
        "maxBaseRage":cap,"lossPerMinute":loss,"lossDelayMs":delay,"attackDamageFinalPermyriadPerRage":damage,
        "attackSpeedIncreasedPerRage":speed,"qualityRageEffectPerPointMilliPct":quality,
        "gainRageOnAttackHit":gain,"initialLifeDrainPctPerMinute":drain,"drainEscalationPct":escalation,
        "actionMs":action_ms,"cooldownMs":cooldown,"storedUses":uses,"name":action["active_skill"]["display_name"],
        "description":action["active_skill"]["description"]}),
    )
}

pub fn apply(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    monsters: &Value,
    wrappers: &Value,
    game: &Value,
    character: &Value,
) -> usize {
    let mut count = 0;
    for gem in gems.values_mut() {
        if let Some(obj) = gem.detail.as_object_mut() {
            obj.remove("sourceMinionRage");
        }
        if let Some(row) = checked(i, monsters, wrappers, game, character, &gem.detail) {
            gem.detail["sourceMinionRage"] = row;
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires verified current raw and calculator archive"]
    fn actual_reaver_rage_owner_and_utility_are_source_verified() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_RAGE_SOURCE").unwrap());
        let read = |name: &str| -> Value {
            serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap()
        };
        let raw = read("skills.min.json");
        let actors = read("Minions.min.json");
        let actions = read("minion.min.json");
        let misc = read("Misc.min.json");
        let levels = read("level_scaling.min.json");
        let defaults = read("default_monster_stats.min.json");
        let game = read("game_constants.min.json");
        let character = read("character_constants.min.json");
        let monsters = read("monsters.min.json");
        let wrappers = read("act_int.min.json");
        let i = Inputs {
            raw_skills: &raw,
            actors: &actors,
            actor_actions: &actions,
            misc: &misc,
            level_scaling: &levels,
            default_monster_stats: &defaults,
        };
        let mut gems =
            crate::source_skills::normalize_gems(&read("skill_gems.min.json"), &raw).unwrap();
        crate::source_commands::apply_scaled_contract(&mut gems, i, &game, &monsters, &character)
            .unwrap();
        let id = "Metadata/Items/Gems/SkillGemSkeletalReaver";
        assert_eq!(
            apply(&mut gems, i, &monsters, &wrappers, &game, &character),
            1
        );
        let d = &gems[id].detail;
        let r = &d["sourceMinionRage"];
        assert_eq!(r["maxBaseRage"], 30);
        assert_eq!(r["attackDamageFinalPermyriadPerRage"], 100);
        assert_eq!(r["attackSpeedIncreasedPerRage"], 3);
        assert_eq!(r["qualityRageEffectPerPointMilliPct"], 1000);
        assert_eq!(r["gainRageOnAttackHit"], 2);
        assert_eq!(r["initialLifeDrainPctPerMinute"], 60);
        assert_eq!(r["drainEscalationPct"], 20);
        assert_eq!(r["cooldownMs"], 4000);
        assert_eq!(r["storedUses"], 1);
        assert_eq!(
            d["sourceMinionBasic"]["levels"]["20"],
            json!([65., 121., 1])
        );
        assert!(d.get("sourceMinionCommands").is_none());
        let mut forged = game.clone();
        forged["BaseMaximumRage"] = json!(31);
        assert!(checked(i, &monsters, &wrappers, &forged, &character, d).is_none());
        let mut forged = character.clone();
        forged["player_minion_intrinsic"]["attack_damage_final_permyriad_per_rage"] = json!(101);
        assert!(checked(i, &monsters, &wrappers, &game, &forged, d).is_none());
        let mut forged = wrappers.clone();
        forged[GRANT]["qualityStats"][0][1] = json!(2);
        assert!(checked(i, &monsters, &forged, &game, &character, d).is_none());
        let mut forged = d.clone();
        forged["sourceMinionBasic"]["actor"] = json!("RaisedSkeletonBrute");
        assert!(checked(i, &monsters, &wrappers, &game, &character, &forged).is_none());
    }
}
