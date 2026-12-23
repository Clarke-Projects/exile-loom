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
    pub repeatable: Option<(f64, u32)>,
}
impl HitInput {
    pub fn preview(&self, user: &[Fact], threshold: Option<f64>) -> Result<Value, &'static str> {
        validate_facts(user)?;
        if user.iter().any(|f| !Fact::USER.contains(f)) {
            return Err("Action and critical facts come from the verified action, not the target.");
        }
        let mut facts = self.action_facts.clone();
        facts.extend_from_slice(user);
        let normal_facts = facts.clone();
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
                override_percent: e
                    .applications
                    .iter()
                    .find(|a| {
                        a.condition == c
                            && a.event == super::application::Event::Hit
                            && a.chance_percent == Some(100.)
                            && a.requires.iter().all(|f| {
                                if std::ptr::eq(e, &normal) {
                                    normal_facts.contains(f)
                                } else {
                                    facts.contains(f)
                                }
                            })
                    })
                    .map(|_| 100.),
            }
        };
        if let (Some((p, _)), Some(cp)) = (crit, &crit_parts) {
            for c in [Condition::Poison, Condition::Bleeding, Condition::Ignite] {
                if normal.disabled.contains(&c) || critical.disabled.contains(&c) {
                    continue;
                }
                let ntypes = super::eligibility::types(&normal, c);
                let ctypes = super::eligibility::types(&critical, c);
                let outcomes = math::HitOutcomes {
                    normal: sum(&self.parts, &ntypes),
                    critical: sum(cp, &ctypes),
                    crit_chance_percent: p,
                };
                if outcomes.normal[1] <= 0. && outcomes.critical[1] <= 0. {
                    continue;
                }
                let flammability = |e: &Effects| {
                    let mut ch = chance(e, Condition::Ignite);
                    ch.multiplier *= e
                        .modifier(Condition::Flammability, Metric::Magnitude)
                        .map_or(1., |m| m.multiplier());
                    ch
                };
                let chances = if c == Condition::Ignite {
                    threshold
                        .and_then(|t| {
                            math::flammability(
                                outcomes,
                                t,
                                flammability(&normal),
                                flammability(&critical),
                                0.,
                            )
                        })
                        .map(|v| v.ignite_chance)
                } else {
                    math::flat_chance(chance(&normal, c), chance(&critical, c))
                };
                let Some(chances) = chances else {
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
                let n = outcomes
                    .normal
                    .map(|v| v * mult(&normal, Metric::Magnitude));
                let z = outcomes
                    .critical
                    .map(|v| v * mult(&critical, Metric::Magnitude));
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
                    let cap_for = |e: &Effects| {
                        let m = e.modifier(c, Metric::MaxStacks);
                        let cap =
                            (1. + m.map_or(0., |m| m.added)) * m.map_or(1., |m| m.multiplier());
                        (cap.is_finite() && (1. ..=10000.).contains(&cap))
                            .then_some(cap.floor() as u32)
                    };
                    let cap = cap_for(&normal).filter(|cap| Some(*cap) == cap_for(&critical));
                    let pressure = self.repeatable.zip(cap).and_then(|((rate, count), cap)| {
                        math::stack_potential(v, rate, 100., count, cap)
                    });
                    damaging.push(json!({"condition":c,"application":v,"stack_cap_reference":cap,"assuming_every_repeatable_action_hits":pressure}));
                }
            }
            if let Some(t) = threshold {
                let outcomes = |c| math::HitOutcomes {
                    normal: sum(&self.parts, &super::eligibility::types(&normal, c)),
                    critical: sum(cp, &super::eligibility::types(&critical, c)),
                    crit_chance_percent: p,
                };
                if !normal.disabled.contains(&Condition::Shock)
                    && !critical.disabled.contains(&Condition::Shock)
                    && let Some(v) = math::shock_chance(
                        outcomes(Condition::Shock),
                        t,
                        chance(&normal, Condition::Shock),
                        chance(&critical, Condition::Shock),
                        user.contains(&Fact::EnemyDrenched),
                    )
                {
                    chance_refs.push(json!({"condition":"shock","reference_no_mitigation":v}));
                }
                if !normal.disabled.contains(&Condition::Chill)
                    && !critical.disabled.contains(&Condition::Chill)
                    && t > 0.
                {
                    let d = outcomes(Condition::Chill);
                    let magnitude = |e: &Effects, b: [f64; 2]| {
                        b.map(|x| {
                            (100. * x / t
                                * e.modifier(Condition::Chill, Metric::Magnitude)
                                    .map_or(1., |m| m.multiplier()))
                            .min(50.)
                        })
                    };
                    if d.normal[1] > 0. || d.critical[1] > 0. {
                        chance_refs.push(json!({"condition":"chill","normal_magnitude_percent_if_applied":magnitude(&normal,d.normal),"critical_magnitude_percent_if_applied":magnitude(&critical,d.critical),"minimum_eligible_source_damage_reference":t/100.}));
                    }
                }
                if !normal.disabled.contains(&Condition::Ignite)
                    && !critical.disabled.contains(&Condition::Ignite)
                {
                    let flammability = |e: &Effects| {
                        let mut ch = chance(e, Condition::Ignite);
                        ch.multiplier *= e
                            .modifier(Condition::Flammability, Metric::Magnitude)
                            .map_or(1., |m| m.multiplier());
                        ch
                    };
                    if let Some(v) = math::flammability(
                        outcomes(Condition::Flammability),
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
            repeatable: None,
        };
        let v = h.preview(&[], Some(1000.)).unwrap();
        let row = &v["poise_by_outcome"][0]["buildup"];
        assert!((row["normal_percent"][0].as_f64().unwrap() - 8.7).abs() < 1e-8);
        assert!((row["critical_percent"][0].as_f64().unwrap() - 22.62).abs() < 1e-8);
        assert!(h.preview(&[Fact::CriticalHit], None).is_err());
    }
}
