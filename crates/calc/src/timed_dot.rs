//! Single-application duration projection, separate from hit/cast cadence and
//! repeated application. Pinned RePoE 1.0.0.4 + PoB2 v0.26.0 stat sets.
use crate::{
    catalog_skill::{Action, Component, DamageType as CatalogDamageType, IntrinsicDamage},
    skill_resources::support_effect,
    skill_system::Input,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Application {
    ProjectileHit,
    ChosenEnemy,
    EnemyWithinRitual,
}
impl Application {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProjectileHit => "One landed projectile debuff",
            Self::ChosenEnemy => "One directly applied debuff",
            Self::EnemyWithinRitual => "One ritual through full in-range duration",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    pub action_id: &'static str,
    pub application: Application,
    pub base_seconds: f64,
    pub modeled_seconds: f64,
    pub damage_per_second: f64,
    pub damage_per_application: f64,
}

struct Rule {
    gem: &'static str,
    action: &'static str,
    component: &'static str,
    duration_line: &'static str,
    duration_ms: f64,
    application: Application,
}
const RULES: &[Rule] = &[
    Rule {
        gem: "Metadata/Items/Gems/SkillGemEssenceDrain",
        action: "EssenceDrainPlayer",
        component: "DamageOverTime",
        duration_line: "Debuff duration is 4 seconds",
        duration_ms: 4000.,
        application: Application::ProjectileHit,
    },
    Rule {
        gem: "Metadata/Items/Gems/SkillGemContagion",
        action: "ContagionPlayer",
        component: "ContagionPlayer",
        duration_line: "Debuff duration is 5 seconds",
        duration_ms: 5000.,
        application: Application::ChosenEnemy,
    },
    Rule {
        gem: "Metadata/Items/Gems/SkillGemSoulrend",
        action: "SoulrendPlayer",
        component: "DamageOverTime",
        duration_line: "Debuff duration is 0.8 seconds",
        duration_ms: 800.,
        application: Application::ProjectileHit,
    },
    Rule {
        gem: "Metadata/Items/Gem/SkillGemProfaneRitual",
        action: "ProfaneRitualPlayer",
        component: "ProfaneRitualPlayer",
        duration_line: "Ritual duration is 2 seconds",
        duration_ms: 2000.,
        application: Application::EnemyWithinRitual,
    },
];

pub(crate) fn evaluate(
    gem: &str,
    input: &Input<'_>,
    action: &Action,
    component: &Component,
    modeled: f64,
) -> Option<Output> {
    let rule = RULES
        .iter()
        .find(|r| r.gem == gem && r.action == action.id && r.component == component.label)?;
    if input.detail["state"] != "released"
        || !action.is_direct_player_spell()
        || !action.has_exact_level
        || !action.always.iter().any(|a| a == rule.duration_line)
        || !matches!(
            component.damage.as_slice(),
            [IntrinsicDamage::DamageOverTime {
                element: CatalogDamageType::Chaos,
                ..
            }]
        )
    {
        return None;
    }
    let links = input.links?;
    let mut support_duration = None;
    for link in links {
        let effect = support_effect(link)?;
        let more = match link.id {
            "Metadata/Items/Gems/SupportGemPersistence" => Some((
                30.,
                "ProlongedDurationSupportPlayer",
                "Supported Skills have 30% more Skill Effect Duration",
            )),
            "Metadata/Items/Gems/SupportGemPersistenceTwo" => Some((
                35.,
                "ProlongedDurationSupportPlayerTwo",
                "Supported Skills have 35% more Skill Effect Duration",
            )),
            // These do not modify DoT magnitude, its duration, or its application.
            "Metadata/Items/Gems/SupportGemArcaneTempo"
            | "Metadata/Items/Gems/SupportGemArcaneTempoTwo"
            | "Metadata/Items/Gems/SupportGemInspiration"
            | "Metadata/Items/Gems/SupportGemInspirationTwo"
            | "Metadata/Items/Gems/SupportGemChaosMastery" => None,
            _ => return None,
        };
        if let Some((n, id, line)) = more {
            if effect["id"] != id
                || !effect["always"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|v| v == line))
                || support_duration.replace(n).is_some()
            {
                return None;
            }
        }
    }
    let mut increased = input.passives.effect_duration();
    for row in input
        .equipment
        .wearer_rows()
        .iter()
        .filter(|row| row["catalog_base_units"] == true)
    {
        for field in ["craft_stats", "fixed_implicit_stats", "socket_stats"] {
            if field == "craft_stats" && row["craft_exact"] != true {
                continue;
            }
            for stat in row[field].as_array().into_iter().flatten() {
                if stat[0] == "skill_effect_duration_+%" {
                    increased += stat[1].as_f64().filter(|v| (-100. ..=1000.).contains(v))?;
                }
            }
        }
    }
    let base_seconds = rule.duration_ms / 1000.;
    let modeled_seconds =
        base_seconds * (1. + increased / 100.) * (1. + support_duration.unwrap_or(0.) / 100.);
    let damage_per_application = modeled * modeled_seconds;
    (modeled.is_finite()
        && modeled > 0.
        && modeled_seconds.is_finite()
        && modeled_seconds > 0.
        && damage_per_application.is_finite())
    .then_some(Output {
        action_id: rule.action,
        application: rule.application,
        base_seconds,
        modeled_seconds,
        damage_per_second: modeled,
        damage_per_application,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        skill_modifiers::HitModifiers,
        skill_resources::Support,
        skill_system::{GearContext, evaluate_group},
    };
    use serde_json::json;

    #[test]
    fn one_application_uses_linked_and_global_duration_not_cast_frequency_or_decay() {
        let id = "Metadata/Items/Gems/SkillGemEssenceDrain";
        let detail = json!({"state":"released","tags":["spell","chaos","duration"],"effects":[{
            "id":"EssenceDrainPlayer","name":"Essence Drain","castMs":800,
            "types":["Spell","Projectile","Duration","DamageOverTime","Chaos","Hit"],
            "always":["Debuff duration is 4 seconds"],
            "levels":{"20":{"effects":[
                {"set":"Projectile","lines":["Deals 138 to 257 Chaos Damage"]},
                {"set":"DamageOverTime","lines":["Deals 454.8 Chaos Damage per second","Inflicts 227.4 Decay per second"]}
            ]}}
        }]});
        let support = json!({"state":"released","effects":[{"id":"ProlongedDurationSupportPlayerTwo","supportRules":{},
            "always":["Supported Skills have 35% more Skill Effect Duration"]}]});
        let links = [Support {
            id: "Metadata/Items/Gems/SupportGemPersistenceTwo",
            name: "Prolonged Duration II",
            detail: Some(&support),
        }];
        let gear = [
            json!({"slot":"amulet","catalog_base_units":true,"craft_exact":true,
                "craft_stats":[["skill_effect_duration_+%",10],["base_cast_speed_+%",50]]}),
        ];
        let passives = HitModifiers::from_passives(&[(
            "Passive".into(),
            vec![
                "20% increased Skill Effect Duration".into(),
                "25% increased Spell Damage".into(),
            ],
        )]);
        let run = |links| {
            evaluate_group(
                id,
                crate::skill_system::Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&gear),
                    links,
                    passives: &passives,
                },
            )
            .catalog
        };
        let result = run(Some(&links));
        assert_eq!(
            result
                .parts
                .iter()
                .filter(|p| p.timed_dot.is_some())
                .count(),
            1
        );
        let one = result.parts.iter().find_map(|p| p.timed_dot).unwrap();
        assert_eq!(one.base_seconds, 4.);
        assert!((one.modeled_seconds - 7.02).abs() < 1e-8);
        assert!((one.damage_per_second - 568.5).abs() < 1e-8);
        assert!((one.damage_per_application - 3990.87).abs() < 1e-8);
        assert!(run(None).parts.iter().all(|p| p.timed_dot.is_none()));
    }
}
