//! Explicit hypothetical target. Normal and critical outcomes are separate;
//! baseline tooltip damage is never reinterpreted as a post-mitigation hit.
use super::{
    Condition, Effects, Metric,
    conditional::{Fact, validate_facts},
    hit_references,
};
use crate::{conditions_application as math, damage::TypedDamage, skill_modifiers::DamageType};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct HitInput {
    pub parts: Vec<TypedDamage>,
    pub effects: Effects,
    pub action_facts: Vec<Fact>,
    pub minion: bool,
    pub melee: bool,
    pub crit_chance: Option<f64>,
    pub crit_bonus: Option<f64>,
}
impl HitInput {
    pub fn preview(&self, user: &[Fact], threshold: Option<f64>) -> Result<Value, &'static str> {
        validate_facts(user)?;
        if user.iter().any(|f| !Fact::USER.contains(f)) {
            return Err("Action and critical facts come from the verified action, not the target.");
        }
        let mut facts = self.action_facts.clone();
        facts.extend_from_slice(user);
        let normal = self.effects.scenario(&facts)?;
        facts.push(Fact::CriticalHit);
        let critical = self.effects.scenario(&facts)?;
        let nrefs = hit_references(&normal, &self.parts, self.minion, self.melee);
        // If a conditional hit/crit modifier changes damage itself, the baseline
        // typed bounds are not enough to reconstruct exact modified damage.
        let hit_changes = |e: &Effects| {
            e.modifiers().any(|m| {
                matches!(
                    m.metric,
                    Metric::HitDamage
                        | Metric::Damage
                        | Metric::PhysicalHitDamage
                        | Metric::CriticalChance
                        | Metric::CriticalDamageBonus
                )
            })
        };
        let crit = self.crit_chance.zip(self.crit_bonus).filter(|(p, b)| {
            p.is_finite()
                && (0. ..=100.).contains(p)
                && b.is_finite()
                && *b >= 0.
                && !hit_changes(&normal)
                && !hit_changes(&critical)
        });
        let crit_parts = crit.map(|(_, b)| {
            self.parts
                .iter()
                .map(|p| TypedDamage {
                    bounds: p.bounds.map(|v| v * (1. + b / 100.)),
                    ..*p
                })
                .collect::<Vec<_>>()
        });
        let crefs = crit_parts
            .as_ref()
            .map(|p| hit_references(&critical, p, self.minion, self.melee));
        let mut poise = Vec::new();
        if let (Some(t), Some((p, _)), Some(c)) = (threshold, crit, &crefs) {
            for n in nrefs.iter().filter(|n| n.quantity == "poise_numerator") {
                if let Some(z) = c
                    .iter()
                    .find(|r| r.condition == n.condition && r.quantity == n.quantity)
                    && let Some(v) = math::poise(
                        n.condition,
                        math::HitOutcomes {
                            normal: n.range,
                            critical: z.range,
                            crit_chance_percent: p,
                        },
                        t,
                        user.contains(&Fact::EnemyDrenched),
                    )
                {
                    poise.push(json!({"condition":n.condition,"buildup":v}));
                }
            }
        }
        let mut chance_refs = Vec::new();
        let mut damaging = Vec::new();
        let sum = |parts: &[TypedDamage], types: &[DamageType]| {
            parts
                .iter()
                .filter(|x| types.contains(&x.kind))
                .fold([0., 0.], |[a, b], x| [a + x.bounds[0], b + x.bounds[1]])
        };
        let chance = |e: &Effects, c| {
            let m = e.modifier(c, Metric::Chance);
            math::ChanceInput {
                base_percent: m.map_or(0., |m| m.added),
                multiplier: m.map_or(1., |m| m.multiplier()),
                override_percent: None,
            }
        };
        if let (Some((p, _)), Some(cp)) = (crit, &crit_parts) {
            for (c, types) in [
                (
                    Condition::Poison,
                    &[DamageType::Physical, DamageType::Chaos][..],
                ),
                (Condition::Bleeding, &[DamageType::Physical][..]),
            ] {
                if normal.disabled.contains(&c) || critical.disabled.contains(&c) {
                    continue;
                }
                let Some(chances) = math::flat_chance(chance(&normal, c), chance(&critical, c))
                else {
                    continue;
                };
                if chances.normal_percent == 0. && chances.critical_percent == 0. {
                    continue;
                }
                let mult = |e: &Effects, m| e.modifier(c, m).map_or(1., |m| m.multiplier());
                let duration = mult(&normal, Metric::Duration);
                let rate = mult(&normal, Metric::FasterDamage);
                if duration != mult(&critical, Metric::Duration)
                    || rate != mult(&critical, Metric::FasterDamage)
                    || normal.modifier(c, Metric::BaseDuration).is_some()
                    || critical.modifier(c, Metric::BaseDuration).is_some()
                {
                    continue;
                }
                let n = sum(&self.parts, types).map(|v| v * mult(&normal, Metric::Magnitude));
                let z = sum(cp, types).map(|v| v * mult(&critical, Metric::Magnitude));
                if let Some(v) = math::damaging_application(
                    c,
                    math::HitOutcomes {
                        normal: n,
                        critical: z,
                        crit_chance_percent: p,
                    },
                    chances,
                    math::DamagingModifiers {
                        magnitude: 1.,
                        duration_multiplier: duration,
                        rate_multiplier: rate,
                        target_multiplier: 1.,
                    },
                ) {
                    damaging.push(json!({"condition":c,"application":v}));
                }
            }
            if let Some(t) = threshold {
                let outcomes = |kind| math::HitOutcomes {
                    normal: sum(&self.parts, &[kind]),
                    critical: sum(cp, &[kind]),
                    crit_chance_percent: p,
                };
                if !normal.disabled.contains(&Condition::Shock)
                    && !critical.disabled.contains(&Condition::Shock)
                    && let Some(v) = math::shock_chance(
                        outcomes(DamageType::Lightning),
                        t,
                        chance(&normal, Condition::Shock),
                        chance(&critical, Condition::Shock),
                        user.contains(&Fact::EnemyDrenched),
                    )
                {
                    chance_refs.push(json!({"condition":"shock","reference_no_mitigation":v}));
                }
                if !normal.disabled.contains(&Condition::Ignite)
                    && !critical.disabled.contains(&Condition::Ignite)
                {
                    let flammability = |e: &Effects| math::ChanceInput {
                        base_percent: 0.,
                        multiplier: e
                            .modifier(Condition::Flammability, Metric::Magnitude)
                            .map_or(1., |m| m.multiplier()),
                        override_percent: None,
                    };
                    if let Some(v) = math::flammability(
                        outcomes(DamageType::Fire),
                        t,
                        flammability(&normal),
                        flammability(&critical),
                        0.,
                    ) {
                        chance_refs.push(json!({"condition":"flammability","reference_zero_prior_flammability":v}));
                    }
                }
            }
        }
        Ok(
            json!({"scope":"Hypothetical unmitigated reference only; condition modifiers applied to verified baseline damage, not recomputed conditional hit damage. No proc uptime or target mitigation inferred.","facts":user,"action_facts":self.action_facts,"normal_modifiers":normal.json(),"critical_modifiers":critical.json(),"normal_hit_references":nrefs,"critical_hit_references":crefs,"poise_by_outcome":poise,"damaging_applications":damaging,"chance_references":chance_refs,"crit_chance":crit.map(|(p,_)|p),"conditional_hit_damage_requires_recalculation":hit_changes(&normal)||hit_changes(&critical)}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crit_only_stun_does_not_scale_normal_and_target_is_explicit() {
        let mut a = super::super::ActorEffects::default();
        super::super::passive(&mut a, "crit", "30% more Stun Buildup with Critical Hits");
        let h = HitInput {
            parts: vec![TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            }],
            effects: a.player,
            action_facts: vec![Fact::Attack],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
        };
        let v = h.preview(&[], Some(1000.)).unwrap();
        let row = &v["poise_by_outcome"][0]["buildup"];
        assert!((row["normal_percent"][0].as_f64().unwrap() - 8.7).abs() < 1e-8);
        assert!((row["critical_percent"][0].as_f64().unwrap() - 22.62).abs() < 1e-8);
        assert!(h.preview(&[Fact::CriticalHit], None).is_err());
    }
}
