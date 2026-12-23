//! Single-event, pre-mitigation player hit DPS. Exact source-reviewed action
//! contracts; a catalog timing field alone does not establish repeatability.
use crate::{
    catalog_skill::{self, Activity, IntrinsicDamage},
    damage::{Actor, Basis, IntrinsicSpellScale, SkillReport, total_typed},
    skill_resources::support_effect,
    skill_system::{Input, Report},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub average: f64,
    pub per_second: f64,
    pub dps: f64,
    pub scope: Option<&'static str>,
    pub action_id: String,
    pub source: &'static str,
    pub attack: bool,
}

/// Native weapon attack time is stored in integer milliseconds. Share
/// PoB's two-decimal base APS handling across ordinary attack projections.
pub(crate) fn weapon_base_aps_hundredths(ms: f64) -> Option<u32> {
    (100. ..=5000.)
        .contains(&ms)
        .then(|| (100_000. / ms).round() as u32)
}

enum Timing {
    Spell {
        component: &'static str,
        ms: f64,
        crit: f64,
    },
    Attack {
        speed: f64,
        extra_seconds: f64,
    },
}

// RePoE 1.0.0.4 selected effect/stat-set; PoB2 v0.26.0 matching
// castTime/critical chances and ranked skillAttackSpeedMultiplier/additionalAttackTime.
const RULES: &[(&str, &str, Timing)] = &[
    (
        "Metadata/Items/Gems/SkillGemComet",
        "CometPlayer",
        Timing::Spell {
            component: "CometPlayer",
            ms: 2400.,
            crit: 13.,
        },
    ),
    (
        "Metadata/Items/Gems/SkillGemEssenceDrain",
        "EssenceDrainPlayer",
        Timing::Spell {
            component: "Projectile",
            ms: 800.,
            crit: 7.,
        },
    ),
    (
        "Metadata/Items/Gems/SkillGemArmourBreaker",
        "ArmourBreakerPlayer",
        Timing::Attack {
            speed: 1.,
            extra_seconds: 0.15,
        },
    ),
    (
        "Metadata/Items/Gems/SkillGemWindBlast",
        "GaleStrikePlayer",
        Timing::Attack {
            speed: 0.75,
            extra_seconds: 0.,
        },
    ),
    (
        "Metadata/Items/Gem/SkillGemStormWave",
        "StormWavePlayer",
        Timing::Attack {
            speed: 0.75,
            extra_seconds: 0.,
        },
    ),
];

static VERIFIED_PROJECTILES: std::sync::LazyLock<serde_json::Value> =
    std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("repeatable-projectile-data.json"))
            .expect("pinned repeatable projectile contracts")
    });

fn pinned_projectile(gem: &str, rank: u64) -> Option<(&'static str, Timing, [f64; 2])> {
    let contract = VERIFIED_PROJECTILES["contracts"]
        .as_array()?
        .iter()
        .find(|row| row["gem"] == gem && row["first_target_only"] == true)?;
    let index = usize::try_from(rank.checked_sub(1)?).ok()?;
    let range = contract["cold_range"].get(index)?;
    Some((
        contract["action"].as_str()?,
        Timing::Spell {
            component: contract["component"].as_str()?,
            ms: contract["cast_ms"].as_f64()?,
            crit: contract["base_crit_pct"].as_f64()?,
        },
        [range.get(0)?.as_f64()?, range.get(1)?.as_f64()?],
    ))
}

static VERIFIED_UNINFUSED: std::sync::LazyLock<serde_json::Value> =
    std::sync::LazyLock::new(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("uninfused-hit-data.json"))
            .expect("pinned ordinary uninfused hit contracts");
        assert_eq!(v["schema"], 1);
        v
    });

struct Uninfused {
    action: &'static str,
    timing: Timing,
    bounds: [f64; 2],
    element: crate::catalog_skill::DamageType,
    scope: &'static str,
}

fn pinned_uninfused(gem: &str, rank: u64) -> Option<Uninfused> {
    use crate::catalog_skill::DamageType;
    let row = VERIFIED_UNINFUSED["contracts"].get(gem)?;
    let index = usize::try_from(rank.checked_sub(1)?).ok()?;
    let range = row["ranks"].get(index)?;
    Some(Uninfused {
        action: row["action"].as_str()?,
        timing: Timing::Spell {
            component: row["component"].as_str()?,
            ms: row["cast_ms"].as_f64()?,
            crit: row["crit"].as_f64()?,
        },
        bounds: [range.get(0)?.as_f64()?, range.get(1)?.as_f64()?],
        scope: row["scope"].as_str()?,
        element: match row["element"].as_str()? {
            "Cold" => DamageType::Cold,
            "Fire" => DamageType::Fire,
            "Lightning" => DamageType::Lightning,
            _ => return None,
        },
    })
}

fn hit_only_or_ordinary_cast_link(name: &str) -> bool {
    matches!(
        name,
        "SupportGemArcaneTempo"
            | "SupportGemArcaneTempoTwo"
            | "SupportGemInspiration"
            | "SupportGemInspirationTwo"
            | "SupportGemColdInfusion"
            | "SupportGemColdMastery"
            | "SupportGemZenithTwo"
            | "SupportGemPhysicalMastery"
            | "SupportGemGlaciation"
            | "SupportGemHeft"
            | "SupportGemConsideredCasting"
    )
}

/// A patch-sourced one-event direct spell calculation. Scope is deliberately
/// one landed hit per use, not a claim about multi-hit or encounter cadence.
fn versioned_spell(input: &Input<'_>, report: &Report) -> Option<Output> {
    let catalog = catalog_skill::evaluate(input.detail, report.rank.effective).ok()?;
    // Use only direct, repeatable casts; channelled, persistent, triggered and
    // cooldown-based actions have their own distinct rate ownership.
    let mut candidates = catalog.actions.iter().filter(|a| {
        a.is_direct_player_spell()
            && a.has_type("Hit")
            && a.has_exact_level
            && a.cooldown_ms.is_none()
            && a.stored_uses.is_none()
            // Fissure creation has an explicit initial direct hit; any
            // subsequent vines or other sustained components stay excluded.
            && (!a.has_type("Sustained") || a.has_type("CreatesFissure"))
            && ![
                "Channel",
                "Channelling",
                "Persistent",
                "InbuiltTrigger",
                "Triggered",
                "CreatesMinion",
                "CommandsMinions",
                "OngoingSkill",
            ]
            .iter()
            .any(|tag| a.has_type(tag))
    });
    let action = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    let cast_ms = action.listed_cast_ms?;
    let mut primary = action
        .components
        .iter()
        .filter(|p| p.source_stat_set_id.as_deref() == Some(action.id.as_str()));
    let component = primary.next()?;
    if primary.next().is_some() {
        return None;
    }
    let [IntrinsicDamage::Hit { element, low, high }] = component.damage.as_slice() else {
        return None;
    };
    let (label, ty) = match element {
        catalog_skill::DamageType::Physical => {
            ("physical", crate::skill_modifiers::DamageType::Physical)
        }
        catalog_skill::DamageType::Fire => ("fire", crate::skill_modifiers::DamageType::Fire),
        catalog_skill::DamageType::Cold => ("cold", crate::skill_modifiers::DamageType::Cold),
        catalog_skill::DamageType::Lightning => {
            ("lightning", crate::skill_modifiers::DamageType::Lightning)
        }
        catalog_skill::DamageType::Chaos => ("chaos", crate::skill_modifiers::DamageType::Chaos),
    };
    let lo = *component
        .source_stats
        .get(&format!("spell_minimum_base_{label}_damage"))? as f64;
    let hi = *component
        .source_stats
        .get(&format!("spell_maximum_base_{label}_damage"))? as f64;
    if lo != *low || hi != *high || lo < 0. || hi < lo {
        return None;
    }
    let crit = component.source_crit_pct?;
    // Verified catalog link identities only. Current source lines drive
    // ordinary support scaling, not pre-patch hardcoded damage/crit curves.
    let mut seen = std::collections::BTreeSet::new();
    for link in input.links? {
        if !seen.insert(link.id)
            || support_effect(link).is_none()
            || !link
                .detail
                .is_some_and(|d| d.get("sourceRequirements").is_some())
        {
            return None;
        }
    }
    let scale = IntrinsicSpellScale::from_inputs(input);
    let bounds = scale
        .basis([lo, hi], ty, action, input.passives)
        .project(0.);
    let [low, high] = total_typed(&bounds);
    let (speed, crit_weight) = scale.repeatable_inputs(crit, input.passives)?;
    let average = (low + high) / 2. * crit_weight;
    let per_second = 1000. / cast_ms * speed;
    let dps = average * per_second;
    (average.is_finite() && average>0. && per_second.is_finite() && per_second>0. && dps.is_finite()).then(||Output{
        average,per_second,dps,scope:None,
        action_id:action.id.clone(),source:"Exact selected-version action, stat-set identity, rank hit range, cast time and critical chance. One landed primary hit per use; alternate hits and encounter effects excluded.",attack:false
    })
}

/// One shared weapon cadence calculation for both historical and versioned
/// source actions. Local weapon speed is rounded before global scaling.
fn single_weapon_rate(
    input: &Input<'_>,
    speed: f64,
    extra_seconds: f64,
    support_speed: f64,
) -> Option<f64> {
    let gear = input.equipment.wearer_rows();
    let weapon = gear.iter().find(|item| item["slot"] == "main")?;
    if weapon["catalog_base_units"] != true
        || gear.iter().any(|item| {
            item["slot"] == "off"
                && !matches!(
                    item["category"].as_str(),
                    Some("Shields" | "Foci" | "Sceptres")
                )
        })
    {
        return None;
    }
    let ms = weapon["properties"]["attack_time"].as_f64()?;
    let base_aps = f64::from(weapon_base_aps_hundredths(ms)?) / 100.;
    let mut local = 0.;
    let mut global = support_speed + input.passives.attack_speed();
    for item in gear {
        if item["catalog_base_units"] != true {
            continue;
        }
        for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for row in item[field].as_array().into_iter().flatten() {
                match row[0].as_str() {
                    Some("local_attack_speed_+%") if item["slot"] == "main" => {
                        local += row[1].as_f64()?
                    }
                    Some("attack_speed_+%" | "attack_and_cast_speed_+%") => {
                        global += row[1].as_f64()?
                    }
                    _ => (),
                }
            }
        }
    }
    let weapon_aps = (base_aps * (1. + local / 100.) * 100.).round() / 100.;
    if weapon_aps <= 0.
        || !weapon_aps.is_finite()
        || !(speed > 0. && speed.is_finite() && extra_seconds >= 0. && extra_seconds.is_finite())
    {
        return None;
    }
    let rate = speed * (1. + global / 100.) / (1. / weapon_aps + extra_seconds);
    (rate > 0. && rate.is_finite()).then_some(rate)
}

/// The exact source action's explicit speed percentage and a single verified
/// weapon-hit stat set. Animation-dependent, simultaneous and alternate-hit
/// actions remain distinct; no legacy skill-name timing table is consulted.
fn versioned_attack(input: &Input<'_>, report: &Report, damage: &SkillReport) -> Option<Output> {
    if !input.links?.is_empty()
        || damage.actor != Actor::Player
        || damage.effective_level != report.rank.effective
    {
        return None;
    }
    let [part] = damage.parts.as_slice() else {
        return None;
    };
    if part.kind != Basis::DraftSubtotal || part.hit_basis.is_none() {
        return None;
    }
    let catalog = catalog_skill::evaluate(input.detail, report.rank.effective).ok()?;
    let mut actions = catalog.actions.iter().filter(|a| {
        a.activity == Activity::Attack
            && a.has_type("Hit")
            && a.has_exact_level
            && a.cooldown_ms.is_none()
            && a.stored_uses.is_none()
            && ![
                "Minion",
                "MinionSkill",
                "Triggered",
                "InbuiltTrigger",
                "Proxy",
                "Channel",
                "Channelling",
                "Persistent",
                "OngoingSkill",
                "ConsumesFullyBrokenArmour",
            ]
            .iter()
            .any(|tag| a.has_type(tag))
    });
    let action = actions.next()?;
    if actions.next().is_some() {
        return None;
    }
    let mut components = action
        .components
        .iter()
        .filter(|c| c.source_weapon_damage_percent.is_some());
    let c = components.next()?;
    if components.next().is_some()
        || c.source_stat_set_id.as_deref() != Some(action.id.as_str())
        || [
            "base_skill_show_average_damage_instead_of_dps",
            "action_attack_or_cast_time_uses_animation_length",
            "display_skill_hits_with_both_weapons_when_dual_wielding",
        ]
        .iter()
        .any(|id| c.source_stats.get(*id).is_some_and(|n| *n != 0))
    {
        return None;
    }
    let raw = input.detail["effects"]
        .as_array()?
        .iter()
        .find(|e| e["id"].as_str() == Some(action.id.as_str()))?;
    let rank = &raw["levels"][report.rank.effective.to_string()];
    let exact = |key: &str| rank.get(key).or_else(|| raw["static"].get(key));
    // The verified exporter omits neutral zero time. Do not invent how a
    // nonneutral action-time override composes with the weapon animation.
    if exact("attack_time").is_some_and(|v| v.as_f64() != Some(0.)) {
        return None;
    }
    let speed = 1. + exact("attack_speed_multiplier")?.as_f64()? / 100.;
    let per_second = single_weapon_rate(input, speed, 0., 0.)?;
    let average = (part.minimum + part.maximum) / 2.;
    let dps = average * per_second;
    (average>0. && average.is_finite() && dps.is_finite()).then(||Output{average,per_second,dps,scope:Some("Noncritical repeatable weapon-hit subtotal"),action_id:action.id.clone(),source:"Exact selected-version weapon attack time and explicit rank action speed, checked local and global attack speed; one landed noncritical hit per use, no alternate hits, unknown support effects or mitigation.",attack:true})
}

pub(crate) fn evaluate(
    gem_id: &str,
    input: &Input<'_>,
    report: &Report,
    damage: Option<&SkillReport>,
) -> Option<Output> {
    if input.detail["state"] != "released" {
        return None;
    }
    if input.detail.get("sourceRequirements").is_some() {
        return versioned_spell(input, report).or_else(|| versioned_attack(input, report, damage?));
    }
    let projectile = pinned_projectile(gem_id, report.rank.effective);
    let uninfused = pinned_uninfused(gem_id, report.rank.effective);
    let (action_id, timing) = if let Some(uninfused) = &uninfused {
        (uninfused.action, &uninfused.timing)
    } else if let Some((action, timing, _)) = &projectile {
        (*action, timing)
    } else {
        let (_, action, timing) = RULES.iter().find(|(gem, _, _)| *gem == gem_id)?;
        (*action, timing)
    };
    let catalog = catalog_skill::evaluate(input.detail, report.rank.effective).ok()?;
    let action = catalog.actions.iter().find(|a| a.id == action_id)?;
    if !action.has_exact_level || action.cooldown_ms.is_some() || action.stored_uses.is_some() {
        return None;
    }
    let links = input.links?;
    let mut seen = std::collections::BTreeSet::new();
    let mut attack_support_speed = 0.;
    let is_attack = matches!(timing, Timing::Attack { .. });
    for link in links {
        let (prefix, slug) = link.id.rsplit_once('/')?;
        if !matches!(prefix, "Metadata/Items/Gems" | "Metadata/Items/Gem") {
            return None;
        }
        if support_effect(link).is_none() || !seen.insert(slug) {
            return None;
        }
        if is_attack {
            attack_support_speed += match slug {
                "SupportGemMartialTempo" => 15.,
                "SupportGemMartialTempoTwo" => 20.,
                "SupportGemPhysicalMastery"
                | "SupportGemColdInfusion"
                | "SupportGemGlaciation"
                | "SupportGemHeft" => 0.,
                _ => return None,
            };
        } else if !hit_only_or_ordinary_cast_link(slug) {
            return None;
        }
    }
    let (average, per_second, source) = match timing {
        Timing::Spell {
            component,
            ms,
            crit,
        } => {
            if !action.is_direct_player_spell() || action.listed_cast_ms != Some(*ms) {
                return None;
            }
            let mut matching = report.parts.iter().filter(|part| {
                part.action == action.name
                    && part.component == *component
                    && part.scope == Actor::Player
                    && matches!(part.amount, IntrinsicDamage::Hit { .. })
            });
            let part = matching
                .next()
                .filter(|part| !part.typed_damage.is_empty())?;
            if matching.next().is_some() {
                return None;
            }
            if let Some((_, _, bounds)) = projectile.as_ref()
                && !matches!(
                    part.amount,
                    IntrinsicDamage::Hit { element: crate::catalog_skill::DamageType::Cold, low, high }
                        if [low, high] == *bounds
                )
            {
                return None;
            }
            if let Some(rule) = &uninfused
                && (!action.has_type("ConsumesInfusion")
                    || !matches!(part.amount, IntrinsicDamage::Hit { element, low, high }
                        if element == rule.element && [low, high] == rule.bounds))
            {
                return None;
            }
            let [low, high] = total_typed(&part.typed_damage);
            let scale = IntrinsicSpellScale::from_inputs(input);
            let (speed, crit_weight) = scale.repeatable_inputs(*crit, input.passives)?;
            (
                (low + high) / 2. * crit_weight,
                1000. / ms * speed,
                if uninfused.is_some() {
                    "RePoE 1.0.0.4 / PoB2 v0.26.0: normal uninfused source. Infusions, secondary hits, chains, radius overlap and alternate origins excluded."
                } else if projectile.is_some() {
                    "RePoE 1.0.0.4 / PoB2 v0.26.0: first target hit by the primary projectile only; terrain explosions and later pierced targets excluded."
                } else {
                    "RePoE 1.0.0.4 / PoB2 v0.26.0: verified cast time and normal direct-hit stat set."
                },
            )
        }
        Timing::Attack {
            speed,
            extra_seconds,
        } => {
            let damage = damage?;
            let [part] = damage.parts.as_slice() else {
                return None;
            };
            if action.activity != Activity::Attack
                || damage.actor != Actor::Player
                || damage.effective_level != report.rank.effective
                || part.kind != Basis::DraftSubtotal
            {
                return None;
            }
            let per_second =
                single_weapon_rate(input, *speed, *extra_seconds, attack_support_speed)?;
            (
                (part.minimum + part.maximum) / 2.,
                per_second,
                "RePoE 1.0.0.4 / PoB2 v0.26.0: single weapon time, local and global attack speed, ranked action timing.",
            )
        }
    };
    (average.is_finite()
        && average > 0.
        && per_second.is_finite()
        && per_second > 0.
        && (average * per_second).is_finite())
    .then_some(Output {
        average,
        per_second,
        dps: average * per_second,
        action_id: action_id.into(),
        scope: uninfused.map(|u| u.scope),
        source,
        attack: is_attack,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        skill_modifiers::HitModifiers,
        skill_system::{GearContext, Input, evaluate_group},
    };
    use serde_json::json;

    #[test]
    fn exact_source_direct_hit_uses_current_version_values_without_skill_id_whitelist() {
        let detail = json!({"state":"released","sourceRequirements":{"20":{"level":90}},
            "tags":["spell","cold"],"effects":[{"id":"NewPatchSpell","name":"New Spell","types":["Spell","Hit","Cold"],"castMs":500,"levels":{"20":{"effects":[{"set":"Main","lines":["Deals 100 to 200 Cold Damage"],"sourceStatSetId":"NewPatchSpell","sourceStats":{"spell_minimum_base_cold_damage":100,"spell_maximum_base_cold_damage":200},"sourceCritPct":10.0}]}}}]});
        let run = |d: &serde_json::Value| {
            evaluate_group(
                "unlisted",
                Input {
                    detail: d,
                    base: 20,
                    equipment: GearContext::from_recorded(&[]),
                    links: Some(&[]),
                    passives: &HitModifiers::default(),
                },
            )
            .catalog
            .repeatable
        };
        let r = run(&detail).unwrap();
        assert_eq!(r.action_id, "NewPatchSpell");
        assert!((r.dps - 330.).abs() < 1e-8);
        let mut changed = detail.clone();
        changed["effects"][0]["castMs"] = json!(1000);
        assert!((run(&changed).unwrap().dps - 165.).abs() < 1e-8);
        changed["effects"][0]["levels"]["20"]["effects"][0]["sourceStats"]["spell_minimum_base_cold_damage"] =
            json!(101);
        assert!(run(&changed).is_none());
    }
    #[test]
    fn pinned_primary_projectile_ignores_terrain_and_refuses_changed_damage_data() {
        let mut detail = json!({"state":"released","tags":["spell","cold","projectile"],"effects":[{
            "id":"FrostboltPlayer","name":"Frostbolt","types":["Spell","Hit","Projectile","Cold"],
            "castMs":800,"levels":{"20":{"effects":[
                {"set":"Projectile","lines":["Deals 144 to 216 Cold Damage"]},
                {"set":"Explosion","lines":["Deals 230 to 344 Cold Damage"]}
            ]}}
        }]});
        let calculate = |detail: &serde_json::Value| {
            evaluate_group(
                "Metadata/Items/Gems/SkillGemFrostbolt",
                Input {
                    detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&[]),
                    links: Some(&[]),
                    passives: &HitModifiers::default(),
                },
            )
            .catalog
            .repeatable
        };
        let result = calculate(&detail).unwrap();
        assert!((result.dps - 252.).abs() < 1e-8);
        assert!(result.source.contains("first target"));
        detail["effects"][0]["levels"]["20"]["effects"][0]["lines"][0] =
            json!("Deals 145 to 216 Cold Damage");
        assert!(calculate(&detail).is_none());
    }

    #[test]
    fn exact_repeatable_spell_uses_crit_and_rate_without_secondary_hits() {
        let detail = json!({"state":"released","tags":["spell","cold"],"effects":[{
            "id":"CometPlayer","name":"Comet","types":["Spell","Hit","Area","Cold"],
            "castMs":2400, "levels":{"20":{"effects":[
                {"set":"CometPlayer","lines":["Deals 787 to 1181 Cold Damage"]},
                {"set":"FireInfused","lines":["Deals 787 to 1181 Cold Damage","Deals 787 to 1181 Fire Damage"]}
            ]}}
        }]});
        let gear = [json!({"slot":"main","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["base_cast_speed_+%",20]]})];
        let passives = HitModifiers::from_passives(&[(
            "Passive".into(),
            vec!["10% increased Cast Speed".into()],
        )]);
        let run = |gear, links| {
            evaluate_group(
                "Metadata/Items/Gems/SkillGemComet",
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_recorded(gear),
                    links,
                    passives: &passives,
                },
            )
        };
        let result = run(&gear, Some(&[])).catalog.repeatable.unwrap();
        assert!((result.average - 1111.92).abs() < 1e-8);
        assert!((result.dps - 602.29).abs() < 1e-8);
        assert!((run(&[], Some(&[])).catalog.repeatable.unwrap().dps - 509.63).abs() < 1e-8);
        assert!(run(&gear, None).catalog.repeatable.is_none());
    }

    #[test]
    fn exact_reduced_staff_actions_use_only_the_pinned_weapon_hit() {
        let gear = [
            json!({"name":"Wrapped Quarterstaff","slot":"main","category":"Quarterstaves",
            "catalog_base_units":true,
            "properties":{"physical_damage_min":7,"physical_damage_max":12,"attack_time":714}}),
        ];
        let passives = HitModifiers::default();
        for (gem, effect, name, expected) in [
            (
                "Metadata/Items/Gems/SkillGemWindBlast",
                "GaleStrikePlayer",
                "Wind Blast",
                29.925,
            ),
            (
                "Metadata/Items/Gem/SkillGemStormWave",
                "StormWavePlayer",
                "Storm Wave",
                34.125,
            ),
        ] {
            let detail = json!({"state":"released","tags":["attack","melee"],"effects":[{
                "id": effect, "name": name, "types": ["Attack","Hit","Melee","Area"],
                "castMs": 1000, "levels": {"20":{"costs":{"Mana":54}}}
            },{
                "id": "OtherTrigger", "name": "Unrelated proc", "types": ["Spell","Hit","Triggered"],
                "castMs": 120, "levels": {"20":{"effects":[
                    {"set":"OtherTrigger","lines":["Deals 900 to 1200 Fire Damage"]}
                ]}}
            }]});
            let run = |detail| {
                evaluate_group(
                    gem,
                    Input {
                        detail,
                        base: 20,
                        equipment: GearContext::from_recorded(&gear),
                        links: Some(&[]),
                        passives: &passives,
                    },
                )
            };
            let baseline = run(&detail).catalog.repeatable.unwrap();
            assert!(baseline.attack && (baseline.per_second - 1.05).abs() < 1e-8);
            assert!(
                (baseline.dps - expected).abs() < 1e-8,
                "{name}: {baseline:?}"
            );
            let mut cooldown = detail.clone();
            cooldown["effects"][0]["levels"]["20"]["cooldown"] = json!(5000);
            assert!(run(&cooldown).catalog.repeatable.is_none());
            let mut alternate = detail.clone();
            alternate["effects"][0]["id"] = json!("AlternateAction");
            assert!(run(&alternate).catalog.repeatable.is_none());
        }
    }

    #[test]
    fn exact_repeatable_attack_respects_weapon_and_requires_listed_base_rate() {
        let detail = json!({"state":"released","tags":["attack","melee","physical"],"effects":[{
            "id":"ArmourBreakerPlayer","name":"Armour Breaker","types":["Attack","Hit","Strike","Melee","Area","Physical"],
            "castMs":1000, "levels":{"20":{"effects":[
                {"set":"ArmourBreakerPlayer","lines":["Hits Break 4918 Armour"]}
            ]}}
        }]});
        let passives = HitModifiers::from_passives(&[(
            "Passive".into(),
            vec!["10% increased Attack Speed".into()],
        )]);
        let gear = [
            json!({"name":"Oak Greathammer","slot":"main","category":"Two Hand Maces",
            "catalog_base_units":true,"craft_exact":true,"craft_stats":[["local_attack_speed_+%",20]],
            "properties":{"physical_damage_min":14,"physical_damage_max":25,"attack_time":952}}),
        ];
        let run = |gear| {
            evaluate_group(
                "Metadata/Items/Gems/SkillGemArmourBreaker",
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_recorded(gear),
                    links: Some(&[]),
                    passives: &passives,
                },
            )
        };
        let result = run(&gear).catalog.repeatable.unwrap();
        assert!(result.attack);
        assert!((result.per_second - 1.1 / (1. / 1.26 + 0.15)).abs() < 1e-8);
        let hit = run(&gear).damage.unwrap().parts.remove(0);
        assert!((result.dps - (hit.minimum + hit.maximum) / 2. * result.per_second).abs() < 1e-8);
        let mut no_time = gear.clone();
        no_time[0]["properties"]["attack_time"] = json!(null);
        assert!(run(&no_time).catalog.repeatable.is_none());
        assert!(run(&no_time).damage.is_ok());
        let mut incompatible = gear.clone();
        incompatible[0]["category"] = json!("Wands");
        assert!(run(&incompatible).catalog.repeatable.is_none());
    }
}
