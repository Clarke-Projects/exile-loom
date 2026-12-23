//! Explicit hypothetical target. Normal and critical outcomes are separate;
//! baseline tooltip damage is never reinterpreted as a post-mitigation hit.
//! Pinned PoB2 v0.26.0 CalcOffence.lua 4290–4302, 5193–5253 and
//! 5697–5759: unmitigated typed stored damage is the source for damaging
//! ailments and flammability; effective damage drives poise and shock.
//! Type-specific overrides remain separate mechanics, not a division by a
//! guessed hit multiplier. This module reuses native typed mitigation.
use super::{
    Condition, Effects, Metric,
    conditional::{Fact, validate_facts},
    hit_references,
};
use crate::{conditions_application as math, damage::TypedDamage, skill_modifiers::DamageType};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Explicit effective defence/threshold inputs, after any external curse,
/// mark, exposure or armour-break changes. The sheet never applies those
/// debuffs to the same effective values a second time.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub defences: Option<crate::target_hit::Defences>,
    pub ailment_threshold: Option<f64>,
    pub freeze_threshold: Option<f64>,
    pub stun_threshold: Option<f64>,
    pub pin_threshold: Option<f64>,
    pub electrocute_threshold: Option<f64>,
    /// Surviving Flammability from prior applications, across all actors.
    pub prior_flammability: Option<f64>,
    /// Personally pinned by the player during the previous eight seconds.
    /// Missing is unknown; zero is an explicit scenario.
    pub player_recently_pinned_count: Option<u32>,
    /// A selected verified active Pin source from the current build report.
    pub breaking_pin_source: Option<u32>,
    /// Explicit standard surviving Critical Weakness stacks on the target.
    pub critical_weakness_stacks: Option<u32>,
    /// Existing stored Impales across actors on this hypothetical target.
    pub prior_impales: Option<super::impale::Pool>,
    pub enemy_rarity: Option<super::lifecycle::EnemyRarity>,
    /// Preview a single explicitly legal consumption, not automatic triggers.
    pub consumption: Option<super::lifecycle::Consumption>,
    pub corrupted_blood: Option<super::corrupted_blood::State>,
    /// Surviving target stacks across actors, not per-skill inferred proc counts.
    pub incision_stacks: Option<u32>,
    pub festering_wounds: Option<u32>,
    /// Explicit assumption for this individual newly modeled Bleeding application.
    pub preview_aggravated_bleed: Option<bool>,
    pub active_poisons: Option<super::poison_pool::Pool>,
    pub regular_poison_capacity: Option<u32>,
}
impl Target {
    pub fn validate(self) -> Result<Self, &'static str> {
        if let Some(d) = self.defences {
            d.validate()?;
        }
        if [
            self.ailment_threshold,
            self.freeze_threshold,
            self.stun_threshold,
            self.pin_threshold,
            self.electrocute_threshold,
        ]
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite() || v <= 0. || v > 1e9)
        {
            return Err("Effective thresholds must be positive and at most one billion.");
        }
        if self
            .prior_flammability
            .is_some_and(|v| !v.is_finite() || !(0. ..=1e9).contains(&v))
        {
            return Err("Prior active Flammability must be nonnegative and at most one billion.");
        }
        if self.player_recently_pinned_count.is_some_and(|n| n > 1000) {
            return Err("Personally pinned enemy count must be between zero and 1000.");
        }
        if self.critical_weakness_stacks.is_some_and(|n| n > 10) {
            return Err("Critical Weakness stack count must be between zero and ten.");
        }
        if self.incision_stacks.is_some_and(|n| n > 10) {
            return Err("Incision stack count must be between zero and ten.");
        }
        if self.festering_wounds.is_some_and(|n| n > 20) {
            return Err("Festering Wounds stack count must be between zero and twenty.");
        }
        if self.regular_poison_capacity.is_some_and(|n| n > 10000) {
            return Err("Regular Poison capacity must be between zero and 10000.");
        }
        if let Some(pool) = self.active_poisons {
            pool.preview(self.regular_poison_capacity, self.festering_wounds)?;
        }
        if let Some(state) = self.corrupted_blood {
            state.validate()?;
        }
        Ok(self)
    }
    fn threshold(self, c: Condition, common: Option<f64>) -> Option<f64> {
        match c {
            Condition::Freeze => self.freeze_threshold,
            Condition::Stun => self.stun_threshold,
            Condition::Pin => self.pin_threshold,
            Condition::Electrocute => self.electrocute_threshold,
            _ => self.ailment_threshold,
        }
        .or(common)
    }
}
fn defended(
    parts: &[TypedDamage],
    d: crate::target_hit::Defences,
    physical_taken_multiplier: f64,
) -> Result<Vec<TypedDamage>, &'static str> {
    let before = crate::damage::total_typed(parts);
    let p = crate::target_hit::preview(parts, before, d)?;
    Ok(p.components
        .into_iter()
        .map(|(kind, bounds)| TypedDamage {
            kind,
            bounds: if kind == DamageType::Physical {
                bounds.map(|v| v * physical_taken_multiplier)
            } else {
                bounds
            },
            share_bps: None,
        })
        .collect())
}

/// Resolved only from an exact, linked, Pin-capable action in the active
/// build/weapon-set report, not from a caller-supplied armour value.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ActiveBreakingPin {
    pub source: u32,
    pub flat_armour: f64,
}

#[derive(Clone, Debug)]
pub struct HitInput {
    pub parts: Vec<TypedDamage>,
    pub hit_basis: Option<crate::damage::PlayerHitBasis>,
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
        self.preview_target(user, threshold, Target::default())
    }
    pub fn preview_target(
        &self,
        user: &[Fact],
        threshold: Option<f64>,
        target: Target,
    ) -> Result<Value, &'static str> {
        self.preview_target_with_pin(user, threshold, target, None)
    }
    pub fn preview_target_with_pin(
        &self,
        user: &[Fact],
        threshold: Option<f64>,
        target: Target,
        pin: Option<ActiveBreakingPin>,
    ) -> Result<Value, &'static str> {
        let target = target.validate()?;
        if target.breaking_pin_source != pin.map(|p| p.source)
            || pin.is_some_and(|p| {
                !p.flat_armour.is_finite()
                    || !(0. ..=10000.).contains(&p.flat_armour)
                    || p.flat_armour == 0.
            })
        {
            return Err("Breaking Pin source is not resolved against this build.");
        }
        let mut selected_facts = user.to_vec();
        if pin.is_some() && !selected_facts.contains(&Fact::EnemyPinned) {
            selected_facts.push(Fact::EnemyPinned);
        }
        let user = selected_facts.as_slice();

        if threshold.is_some_and(|v| !v.is_finite() || v <= 0. || v > 1e9) {
            return Err("Reference threshold must be positive and at most one billion.");
        }
        validate_facts(user)?;
        let consumption = target
            .consumption
            .map(|c| c.preview(target.enemy_rarity, user))
            .transpose()?;

        // GGG 1.0.0: fully broken armour +25% increased Physical taken;
        // Sundered adds another 25 percentage points, not another 1.25x.
        // Defences already include armour/resistance effects, but do not
        // include taken modifiers. Refuse contradictory armour input.
        let physical_taken = if user.contains(&Fact::EnemyFullyArmourBroken) {
            if target
                .defences
                .and_then(|d| d.armour)
                .is_some_and(|a| a != 0)
            {
                return Err("Fully Broken Armour requires zero remaining effective Armour.");
            }
            if user.contains(&Fact::EnemySunderedArmour) {
                1.5
            } else {
                1.25
            }
        } else {
            1.
        };

        if user.iter().any(|f| !Fact::USER.contains(f)) {
            return Err("Action and critical facts come from the verified action, not the target.");
        }
        let mut facts = self.action_facts.clone();
        facts.extend_from_slice(user);
        let normal_facts = facts.clone();
        let normal = self.effects.scenario(&facts)?;
        facts.push(Fact::CriticalHit);
        let critical = self.effects.scenario(&facts)?;
        let gain = normal
            .modifier(Condition::Pin, Metric::DamageGainAsPhysical)
            .map(|m| m.added);
        let crit_gain = critical
            .modifier(Condition::Pin, Metric::DamageGainAsPhysical)
            .map(|m| m.added);
        let gained = gain
            .filter(|_| !self.minion && gain == crit_gain)
            .and_then(|pct| {
                self.hit_basis
                    .as_ref()?
                    .with_extra_physical(&self.parts, pct)
            });
        let gain_unresolved = (gain.is_some() || crit_gain.is_some()) && gained.is_none();
        // Unsupported conditional changes must never be treated as a fully
        // recalculated hit. Baseline references remain distinct.
        let hit_changes = |e: &Effects| {
            gain_unresolved
                || e.modifiers().any(|m| {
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
        let ordinary_parts = gained.as_deref().unwrap_or(&self.parts);
        let mut impale_normal =
            super::impale::preview(&normal, &normal_facts, ordinary_parts, target.prior_impales);
        if hit_changes(&normal) && impale_normal.deposit.is_some() {
            impale_normal.deposit = None;
            impale_normal.unresolved = true;
        }
        // A distribution is not an averaged hit. Expose each premitigation
        // and independently mitigated outcome; do not use an expected hit as
        // input to nonlinear threshold/ailment formulas.
        let branch_damage = |parts: &[TypedDamage],
                             event: &super::impale::EventPreview,
                             source_known: bool| {
            event.extraction_outcomes.iter().map(|branch| {
                let p=super::impale::with_extraction(parts,Some(&branch.extraction));
                let pre=source_known.then(||crate::damage::total_typed(&p));
                let effective=source_known.then_some(()).and(target.defences).and_then(|d|defended(&p,d,physical_taken).ok()).map(|r|crate::damage::total_typed(&r));
                json!({"probability_percent":branch.probability_percent,"extraction":branch.extraction,"premitigation_hit":pre,"effective_hit":effective})
            }).collect::<Vec<_>>()
        };
        let normal_branches = branch_damage(ordinary_parts, &impale_normal, !hit_changes(&normal));
        let normal_variable = !normal_branches.is_empty();
        let normal_with_extracted = super::impale::with_extracted(ordinary_parts, &impale_normal);
        let normal_parts = normal_with_extracted.as_slice();
        let nrefs = hit_references(&normal, normal_parts, self.minion, self.melee);
        let defended_normal = target
            .defences
            .map(|d| defended(normal_parts, d, physical_taken));
        let effective_normal = if normal_variable {
            None
        } else {
            match &defended_normal {
                Some(Ok(parts)) => Some(parts.as_slice()),
                Some(Err(_)) => None,
                None => Some(normal_parts),
            }
        };
        let per_pin = normal
            .modifier(
                Condition::Pin,
                Metric::CriticalDamageBonusPerPersonallyPinned,
            )
            .map(|m| m.added);
        let pin_bonus = per_pin
            .filter(|_| !self.minion)
            .zip(target.player_recently_pinned_count)
            .and_then(|(pct, count)| {
                let base_inc = self.hit_basis.as_ref()?.crit_increase_from_base100?;
                let baseline = self.crit_bonus?;
                // PoB2 CalcOffence: BASE * (1 + sum INC/100) * MORE,
                // clamped at zero. With proven BASE=100 and MORE=1,
                // the added increase is percentage points of bonus.
                if (100. + base_inc).max(0.) != baseline || !base_inc.is_finite() {
                    return None;
                }
                // The current stat description fixes this contribution at +50%.
                let bonus = (100. + base_inc + (pct * f64::from(count)).min(50.)).max(0.);
                bonus.is_finite().then_some(bonus)
            });
        let count_unresolved = per_pin.is_some() && pin_bonus.is_none();
        // GGG 1.0.0: each surviving Critical Weakness stack adds one
        // percentage point to total chance, never to its base before modifiers.
        // Unknown/zero chance cannot prove a hit is eligible to critically hit.
        let adjusted_chance = target.critical_weakness_stacks.and_then(|count| {
            self.crit_chance
                .filter(|p| p.is_finite() && (0. ..=100.).contains(p) && (*p > 0. || count == 0))
                .filter(|_| !hit_changes(&normal) && !hit_changes(&critical))
                .map(|p| (p + f64::from(count)).min(100.))
        });
        let weakness_unresolved =
            target.critical_weakness_stacks.is_some() && adjusted_chance.is_none();
        let crit = adjusted_chance
            .or(self.crit_chance)
            .zip(pin_bonus.or(self.crit_bonus))
            .filter(|(p, b)| {
                p.is_finite()
                    && (0. ..=100.).contains(p)
                    && b.is_finite()
                    && *b >= 0.
                    && !count_unresolved
                    && !weakness_unresolved
                    && !hit_changes(&normal)
                    && !hit_changes(&critical)
            });
        let ordinary_crit = crit.map(|(_, b)| {
            ordinary_parts
                .iter()
                .map(|p| TypedDamage {
                    bounds: p.bounds.map(|v| v * (1. + b / 100.)),
                    ..*p
                })
                .collect::<Vec<_>>()
        });
        let impale_critical = ordinary_crit
            .as_ref()
            .map(|parts| super::impale::preview(&critical, &facts, parts, target.prior_impales));
        let critical_branches = ordinary_crit
            .as_ref()
            .zip(impale_critical.as_ref())
            .map(|(parts, event)| branch_damage(parts, event, !hit_changes(&critical)))
            .unwrap_or_default();
        let critical_variable = !critical_branches.is_empty();
        let crit_parts = ordinary_crit
            .as_ref()
            .zip(impale_critical.as_ref())
            .map(|(parts, event)| super::impale::with_extracted(parts, event));
        let crefs = crit_parts
            .as_ref()
            .map(|p| hit_references(&critical, p, self.minion, self.melee));
        let defended_critical = target
            .defences
            .zip(crit_parts.as_ref())
            .map(|(d, p)| defended(p, d, physical_taken));
        let effective_critical = if critical_variable {
            None
        } else {
            match &defended_critical {
                Some(Ok(parts)) => Some(parts.as_slice()),
                Some(Err(_)) => None,
                None if target.defences.is_none() => crit_parts.as_deref(),
                None => None,
            }
        };
        let blood = target.corrupted_blood.unwrap_or_default();
        // An extraction-capable hit with an unknown existing Impale pool
        // cannot prove full Damage Dealt for a percentage-of-damage effect.
        let impale_known = |e: &Effects, action_facts: &[Fact]| {
            target.prior_impales.is_some()
                || (!action_facts.contains(&Fact::Attack)
                    && e.modifier(Condition::Impale, Metric::ImpaleCanExtract)
                        .is_none())
                || e.modifier(Condition::Impale, Metric::ImpaleCannotExtract)
                    .is_some()
        };
        let blood_normal = blood.apply(
            &normal,
            (!hit_changes(&normal)
                && !impale_normal.unresolved
                && impale_known(&normal, &normal_facts))
            .then_some(())
            .and(target.defences)
            .and(effective_normal)
            .map(crate::damage::total_typed),
        );
        let blood_critical = blood.apply(
            &critical,
            (!hit_changes(&critical)
                && impale_critical.as_ref().is_some_and(|v| !v.unresolved)
                && impale_known(&critical, &facts))
            .then_some(())
            .and(target.defences)
            .and(effective_critical)
            .map(crate::damage::total_typed),
        );
        let effective_nrefs =
            effective_normal.map(|p| hit_references(&normal, p, self.minion, self.melee));
        let effective_crefs =
            effective_critical.map(|p| hit_references(&critical, p, self.minion, self.melee));
        let mut poise = Vec::new();
        let mut armour_break = None;
        if let (Some((p, _)), Some(nrs), Some(crs)) = (crit, &effective_nrefs, &effective_crefs) {
            for condition in [
                Condition::Freeze,
                Condition::Pin,
                Condition::Electrocute,
                Condition::Stun,
            ] {
                let Some(t) = target.threshold(condition, threshold) else {
                    continue;
                };
                let range = |rows: &[super::HitCondition]| {
                    rows.iter()
                        .find(|r| r.condition == condition && r.quantity == "poise_numerator")
                        .map_or([0., 0.], |r| r.range)
                };
                // Daze is a victim-side buildup multiplier, not an outgoing
                // skill or damage bonus. Pinned 1.0.0.4.3 keyword duration 8s.
                let daze = if condition == Condition::Stun && user.contains(&Fact::EnemyDazed) {
                    1.5
                } else {
                    1.
                };
                let normal_range = range(nrs).map(|v| v * daze);
                let critical_range = range(crs).map(|v| v * daze);
                if normal_range[1] == 0. && critical_range[1] == 0. {
                    continue;
                }
                if let Some(v) = math::poise(
                    condition,
                    math::HitOutcomes {
                        normal: normal_range,
                        critical: critical_range,
                        crit_chance_percent: p,
                    },
                    t,
                    user.contains(&Fact::EnemyDrenched),
                ) {
                    poise.push(json!({"condition":condition,"effective_threshold":t,"mitigated":target.defences.is_some(),"target_daze_multiplier":daze,"buildup":v}));
                }
            }
        }
        // The active Pin is a target debuff, not a local hit multiplier.
        // Apply its flat amount once per subsequent eligible landed hit, even
        // from another actor. Do not infer this amount from generic Pinned.
        let flat = pin
            .filter(|_| {
                !normal.disabled.contains(&Condition::ArmourBreak)
                    && normal_parts.iter().any(|d| d.bounds[1] > 0.)
            })
            .map(|p| p.flat_armour);
        let break_range = |rows: &[super::HitCondition], flat: Option<f64>| {
            rows.iter()
                .find(|r| r.condition == Condition::ArmourBreak)
                .map_or([0., 0.], |r| r.range)
                .map(|v| v + flat.unwrap_or(0.))
        };
        let base_normal = effective_nrefs.as_ref().map(|r| break_range(r, flat));
        let base_critical = effective_crefs.as_ref().map(|r| {
            break_range(
                r,
                flat.filter(|_| !critical.disabled.contains(&Condition::ArmourBreak)),
            )
        });
        let rarity_multiplier = if self.minion {
            Some(1.)
        } else {
            target
                .enemy_rarity
                .map(super::lifecycle::EnemyRarity::player_armour_break)
        };
        let blocked = user.contains(&Fact::EnemySunderedArmour);
        let scaled = |range: Option<[f64; 2]>| {
            range.map(|r| {
                r.map(|n| {
                    if blocked {
                        0.
                    } else {
                        n * rarity_multiplier.unwrap_or(1.)
                    }
                })
            })
        };
        let normal_break = scaled(base_normal);
        let critical_break = scaled(base_critical);
        if flat.is_some()
            || base_normal.is_some_and(|r| r[1] > 0.)
            || base_critical.is_some_and(|r| r[1] > 0.)
        {
            let cap = target.defences.and_then(|d| d.armour).map(f64::from);
            let resolved_cap = cap.filter(|_| rarity_multiplier.is_some() || blocked);
            armour_break = Some(json!({
                "normal":normal_break,"critical":critical_break,"base_normal":base_normal,"base_critical":base_critical,
                "active_breaking_pin_flat":flat.filter(|_|!blocked),"mitigated":target.defences.is_some(),
                "player_rarity_multiplier":rarity_multiplier,"blocked_by_sundered":blocked,
                "remaining_effective_armour":cap,"standard_armour_break_base_duration_seconds":15,
                "normal_reduction_to_zero":resolved_cap.zip(normal_break).map(|(a,r)|r.map(|v|v.min(a))),
                "critical_reduction_to_zero":resolved_cap.zip(critical_break).map(|(a,r)|r.map(|v|v.min(a))),
                "scope":"Sum of modeled hit-based break coefficients and selected active Pin per landed hit. With unknown player target rarity shown values are unscaled base references, not final break. Sundered Armour cannot be further Broken. No below-zero or uptime assumed."
            }));
        }
        let exposure_reference = target
            .enemy_rarity
            .map(|r| super::target::exposure_for_rarity(&normal, r));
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
        if !normal_variable
            && !critical_variable
            && let (Some((p, _)), Some(cp)) = (crit, &crit_parts)
        {
            for c in [Condition::Poison, Condition::Bleeding, Condition::Ignite] {
                if normal.disabled.contains(&c) || critical.disabled.contains(&c) {
                    continue;
                }
                let ntypes = super::eligibility::types(&normal, c);
                let ctypes = super::eligibility::types(&critical, c);
                let outcomes = math::HitOutcomes {
                    normal: sum(normal_parts, &ntypes),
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
                    target
                        .threshold(c, threshold)
                        .and_then(|t| {
                            math::flammability(
                                outcomes,
                                t,
                                flammability(&normal),
                                flammability(&critical),
                                target.prior_flammability.unwrap_or(0.),
                            )
                        })
                        .map(|v| v.ignite_chance)
                } else {
                    math::flat_chance(chance(&normal, c), chance(&critical, c))
                };
                let Some(mut chances) = chances else {
                    continue;
                };
                // Incision is an independent target-side chance to receive
                // Bleeding, after outgoing chance. Existing stacks cannot
                // create eligible physical damage or override Cannot Bleed.
                let incision = (c == Condition::Bleeding)
                    .then_some(target.incision_stacks)
                    .flatten();
                let source_chances = chances;
                if let Some(stacks) = incision {
                    let additional = f64::from(stacks) * 10.;
                    chances.normal_percent = (chances.normal_percent + additional).min(100.);
                    chances.critical_percent = (chances.critical_percent + additional).min(100.);
                }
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
                    let pressure = self
                        .repeatable
                        .filter(|_| incision.is_none_or(|n| n == 0))
                        .zip(cap)
                        .and_then(|((rate, count), cap)| {
                            math::stack_potential(v, rate, 100., count, cap)
                        });
                    let poison_break = if c == Condition::Poison {
                        let amount = |e: &Effects| {
                            e.modifier(Condition::ArmourBreak, Metric::PoisonDamageAsArmourBreak)
                                .map(|m| m.added / 100.)
                        };
                        let n = amount(&normal);
                        let z = amount(&critical);
                        if n.is_some() || z.is_some() {
                            Some(
                                json!({"normal_per_second":v.normal_dps.map(|d| d*n.unwrap_or(0.)),
                                "critical_per_second":v.critical_dps.map(|d| d*z.unwrap_or(0.)),
                                "duration_seconds":v.duration_seconds,
                                "scope":"Before target chaos resistance; if poison applied. Does not add to hit-based break or assume active stacks."}),
                            )
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    // Per-application target effect: moving OR explicitly
                    // aggravated this very application, never both. An already
                    // aggravated enemy's older Bleed is not evidence for a new one.
                    let multiplier = match c {
                        Condition::Bleeding
                            if user.contains(&Fact::EnemyMoving)
                                || target.preview_aggravated_bleed == Some(true) =>
                        {
                            2.
                        }
                        Condition::Poison => {
                            1. + f64::from(target.festering_wounds.unwrap_or(0)) * 0.02
                        }
                        _ => 1.,
                    };
                    let target_application = (multiplier != 1.)
                        .then(|| {
                            math::damaging_application(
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
                                    target_multiplier: multiplier,
                                },
                            )
                        })
                        .flatten();
                    // Every successful Bleeding application consumes all prior
                    // Incision at once; no automatic stacks or repeated DPS.
                    let incision_reference = incision.map(|stacks| json!({"prior_stacks":stacks,"source_chance":source_chances,"chance_with_stacks":chances,"remaining_on_success":0,"remaining_on_failure":stacks}));
                    damaging.push(json!({"condition":c,"application":v,"target_application":target_application,"target_application_multiplier":multiplier,"incision_reference":incision_reference,"stack_cap_reference":cap,"assuming_every_repeatable_action_hits":pressure,"poison_armour_break_reference":poison_break}));
                }
            }
            if let Some(t) = target.threshold(Condition::Ignite, threshold) {
                let outcomes = |c| math::HitOutcomes {
                    normal: sum(normal_parts, &super::eligibility::types(&normal, c)),
                    critical: sum(cp, &super::eligibility::types(&critical, c)),
                    crit_chance_percent: p,
                };
                let mitigated_outcomes = |c| {
                    Some(math::HitOutcomes {
                        normal: sum(effective_normal?, &super::eligibility::types(&normal, c)),
                        critical: sum(
                            effective_critical?,
                            &super::eligibility::types(&critical, c),
                        ),
                        crit_chance_percent: p,
                    })
                };
                if !normal.disabled.contains(&Condition::Shock)
                    && !critical.disabled.contains(&Condition::Shock)
                    && let Some(o) = mitigated_outcomes(Condition::Shock)
                    && let Some(v) = math::shock_chance(
                        o,
                        t,
                        chance(&normal, Condition::Shock),
                        chance(&critical, Condition::Shock),
                        user.contains(&Fact::EnemyDrenched),
                    )
                {
                    chance_refs.push(if target.defences.is_some() {
                        json!({"condition":"shock","effective_target_chance":v})
                    } else {
                        json!({"condition":"shock","reference_no_mitigation":v})
                    });
                }
                if !normal.disabled.contains(&Condition::Chill)
                    && !critical.disabled.contains(&Condition::Chill)
                    && t > 0.
                    && let Some(d) = mitigated_outcomes(Condition::Chill)
                {
                    let magnitude = |e: &Effects, b: [f64; 2]| {
                        b.map(|x| {
                            (100. * x / t
                                * e.modifier(Condition::Chill, Metric::Magnitude)
                                    .map_or(1., |m| m.multiplier()))
                            .min(50.)
                        })
                    };
                    if d.normal[1] > 0. || d.critical[1] > 0. {
                        chance_refs.push(json!({"condition":"chill","normal_magnitude_percent_if_applied":magnitude(&normal,d.normal),"critical_magnitude_percent_if_applied":magnitude(&critical,d.critical),"minimum_eligible_source_damage_reference":t/100.,"mitigated":target.defences.is_some()}));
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
                        target.prior_flammability.unwrap_or(0.),
                    ) {
                        chance_refs.push(if let Some(prior) = target.prior_flammability {
                            json!({"condition":"flammability","prior_flammability":prior,"explicit_prior_flammability":v})
                        } else { json!({"condition":"flammability","reference_zero_prior_flammability":v}) });
                    }
                }
            }
        }
        Ok(
            json!({"scope":"Hypothetical reference from verified baseline damage; explicit effective target defences apply to poise/shock/chill, hit-based armour break and verified Corrupted Blood application. Damaging ailments use pre-mitigation source damage and are unmitigated application references. Verified gain-as-extra damage and counted personal-Pin critical bonus are recomputed; other conditional hit changes remain unresolved. No monster defaults, proc uptime or automatic enemy debuffs.","target":target,"active_poison_pool":target.active_poisons.map(|p|p.preview(target.regular_poison_capacity,target.festering_wounds)).transpose()?,"consumption_reference":consumption,"exposure_for_rarity":exposure_reference,"corrupted_blood_normal":blood_normal,"corrupted_blood_critical":blood_critical,"corrupted_blood_independent_removal":blood.removal(),"impale_normal":impale_normal,"impale_critical":impale_critical,"impale_normal_branches":normal_branches,"impale_critical_branches":critical_branches,"impale_branch_dependent_conditions_unresolved":normal_variable||critical_variable,"critical_weakness_adjusted_chance":adjusted_chance,"critical_weakness_unresolved":weakness_unresolved,"standard_physical_taken_multiplier":physical_taken,"active_breaking_pin":pin,"conditional_gain_hit":gained.as_ref().map(|p| crate::damage::total_typed(p)),"personally_pinned_crit_bonus":pin_bonus,"personally_pinned_count_unresolved":count_unresolved,"effective_normal_hit":target.defences.and(effective_normal).map(crate::damage::total_typed),"effective_critical_hit":target.defences.and(effective_critical).map(crate::damage::total_typed),"mitigation_unavailable":defended_normal.as_ref().and_then(|v|v.as_ref().err()).or_else(||defended_critical.as_ref().and_then(|v|v.as_ref().err())),"armour_break_per_hit":armour_break,"facts":user,"action_facts":self.action_facts,"normal_modifiers":normal.json(),"critical_modifiers":critical.json(),"normal_hit_references":nrefs,"critical_hit_references":crefs,"poise_by_outcome":poise,"damaging_applications":damaging,"chance_references":chance_refs,"crit_chance":crit.map(|(p,_)|p),"conditional_hit_damage_requires_recalculation":weakness_unresolved||count_unresolved||hit_changes(&normal)||hit_changes(&critical)}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn victim_daze_incision_festering_and_bleed_do_not_double_count() {
        use super::super::{ActorEffects, support};
        let mut a = ActorEffects::default();
        support(
            &mut a.player,
            "Bleed I",
            "Supported Skills have 50% chance to inflict Bleeding",
        );
        support(
            &mut a.player,
            "Poison I",
            "Supported Skills have 40% chance to Poison on Hit",
        );
        let hit = HitInput {
            parts: vec![TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            }],
            hit_basis: None,
            effects: a.player,
            action_facts: vec![Fact::Spell],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: Some((2., 1)),
        };
        let baseline = hit.preview(&[], Some(1000.)).unwrap();
        let find = |v: &Value, key: &str, name: &str| {
            v[key]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["condition"] == name)
                .unwrap()
                .clone()
        };
        let target = Target {
            incision_stacks: Some(3),
            festering_wounds: Some(20),
            preview_aggravated_bleed: Some(true),
            ..Default::default()
        };
        let r = hit
            .preview_target(&[Fact::EnemyMoving, Fact::EnemyDazed], Some(1000.), target)
            .unwrap();
        let n = find(&baseline, "poise_by_outcome", "stun");
        let z = find(&r, "poise_by_outcome", "stun");
        assert!(
            (z["buildup"]["normal_percent"][0].as_f64().unwrap()
                - 1.5 * n["buildup"]["normal_percent"][0].as_f64().unwrap())
            .abs()
                < 1e-10
        );
        let bleed = find(&r, "damaging_applications", "bleeding");
        assert_eq!(bleed["application"]["normal_dps"], json!([30., 30.]));
        assert_eq!(bleed["target_application"]["normal_dps"], json!([60., 60.]));
        assert_eq!(
            bleed["incision_reference"]["chance_with_stacks"]["normal_percent"],
            80.
        );
        assert_eq!(bleed["incision_reference"]["remaining_on_success"], 0);
        assert!(bleed["assuming_every_repeatable_action_hits"].is_null());
        let poison = find(&r, "damaging_applications", "poison");
        assert!(
            poison["target_application"]["normal_dps"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| (v.as_f64().unwrap() - 28.).abs() < 1e-10)
        );
        let prior = hit
            .preview(&[Fact::EnemyBleedingAggravated], Some(1000.))
            .unwrap();
        assert_eq!(
            find(&prior, "damaging_applications", "bleeding")["target_application_multiplier"],
            1.
        );
        assert!(
            hit.preview_target(
                &[],
                None,
                Target {
                    incision_stacks: Some(11),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn rarity_scales_player_break_but_not_minion_and_sunder_blocks_further_break() {
        use super::super::lifecycle::EnemyRarity;
        let mut a = super::super::ActorEffects::default();
        super::super::passive(
            &mut a,
            "break",
            "Break Armour equal to 20% of Physical Damage dealt",
        );
        let p = TypedDamage {
            kind: DamageType::Physical,
            bounds: [100., 100.],
            share_bps: None,
        };
        let mut h = HitInput {
            parts: vec![p],
            hit_basis: None,
            effects: a.player,
            action_facts: vec![Fact::Attack],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        for (r, m) in [
            (EnemyRarity::Normal, 3.),
            (EnemyRarity::Magic, 2.),
            (EnemyRarity::Rare, 1.),
            (EnemyRarity::Unique, 1.),
        ] {
            let target = Target {
                enemy_rarity: Some(r),
                defences: Some(crate::target_hit::Defences {
                    armour: Some(0),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let v = h.preview_target(&[], None, target).unwrap();
            assert_eq!(
                v["armour_break_per_hit"]["normal"],
                json!([20. * m, 20. * m])
            );
            let v = h
                .preview_target(
                    &[Fact::EnemyFullyArmourBroken, Fact::EnemySunderedArmour],
                    None,
                    target,
                )
                .unwrap();
            assert_eq!(v["armour_break_per_hit"]["normal"], json!([0., 0.]));
            assert_eq!(v["armour_break_per_hit"]["blocked_by_sundered"], true);
        }
        h.minion = true;
        let v = h
            .preview_target(
                &[],
                None,
                Target {
                    enemy_rarity: Some(EnemyRarity::Normal),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(v["armour_break_per_hit"]["normal"], json!([20., 20.]));
    }
    #[test]
    fn surpassing_impale_branches_resolve_separate_mitigation_and_crit() {
        let mut a = super::super::ActorEffects::default();
        super::super::passive(
            &mut a,
            "verified Surpassing source",
            "215% Surpassing chance to extract an additional Impale",
        );
        let hit = HitInput {
            parts: vec![TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            }],
            hit_basis: None,
            effects: a.player,
            action_facts: vec![Fact::Attack],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        let target = Target {
            defences: Some(crate::target_hit::Defences {
                armour: Some(1000),
                chaos: Some(0),
                ..Default::default()
            }),
            prior_impales: super::super::impale::Pool::parse_user(
                "physical:300,spectral:200,physical:100,physical:50",
            )
            .unwrap(),
            ..Default::default()
        };
        let r = hit.preview_target(&[], Some(1000.), target).unwrap();
        let n = r["impale_normal_branches"].as_array().unwrap();
        let c = r["impale_critical_branches"].as_array().unwrap();
        assert_eq!(n[0]["probability_percent"], 85.);
        assert_eq!(n[1]["probability_percent"], 15.);
        assert_eq!(n[0]["extraction"]["consumed"].as_array().unwrap().len(), 3);
        assert_eq!(n[1]["extraction"]["consumed"].as_array().unwrap().len(), 4);
        assert_eq!(n[0]["premitigation_hit"], json!([700., 700.]));
        assert_eq!(n[1]["premitigation_hit"], json!([750., 750.]));
        assert_eq!(c[0]["premitigation_hit"], json!([800., 800.]));
        assert_eq!(c[1]["premitigation_hit"], json!([850., 850.]));
        assert!(
            (n[0]["effective_hit"][0].as_f64().unwrap() - (500. * 5000. / 6000. + 200.)).abs()
                < 1e-10
        );
        assert!(
            (n[1]["effective_hit"][0].as_f64().unwrap() - (550. * 5500. / 6500. + 200.)).abs()
                < 1e-10
        );
        assert!(r["effective_normal_hit"].is_null());
        assert!(r["effective_critical_hit"].is_null());
        assert!(r["impale_branch_dependent_conditions_unresolved"] == true);
        assert!(r["poise_by_outcome"].as_array().unwrap().is_empty());
        let cap = Target {
            prior_impales: super::super::impale::Pool::parse_user("physical:300").unwrap(),
            ..target
        };
        let v = hit.preview_target(&[], None, cap).unwrap();
        assert_eq!(
            v["impale_normal"]["extraction"]["consumed"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(v["impale_normal_branches"].as_array().unwrap().is_empty());
    }

    #[test]
    fn impale_extraction_is_unscalable_and_not_multiplied_by_extracting_crit() {
        let h = HitInput {
            parts: vec![TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            }],
            hit_basis: None,
            effects: Effects::default(),
            action_facts: vec![Fact::Attack],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        let target = Target {
            defences: Some(crate::target_hit::Defences {
                armour: Some(0),
                ..Default::default()
            }),
            prior_impales: super::super::impale::Pool::parse_user("physical:300,physical:100")
                .unwrap(),
            ..Default::default()
        };
        let r = h
            .preview_target(&[Fact::EnemyPoisoned], None, target)
            .unwrap();
        assert_eq!(r["effective_normal_hit"], json!([400., 400.]));
        assert_eq!(r["effective_critical_hit"], json!([500., 500.]));
        assert_eq!(
            r["impale_normal"]["extraction"]["poisoned_secondary_physical"],
            60.
        );
        assert_eq!(
            r["impale_normal"]["extraction"]["remaining"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn release_one_critical_weakness_and_broken_armour_are_explicit_target_inputs() {
        let h = HitInput {
            parts: vec![
                TypedDamage {
                    kind: DamageType::Physical,
                    bounds: [100., 100.],
                    share_bps: None,
                },
                TypedDamage {
                    kind: DamageType::Cold,
                    bounds: [100., 100.],
                    share_bps: None,
                },
            ],
            hit_basis: None,
            effects: Effects::default(),
            action_facts: vec![Fact::Spell],
            minion: false,
            melee: false,
            crit_chance: Some(20.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        let base = Target {
            defences: Some(crate::target_hit::Defences {
                armour: Some(0),
                cold: Some(50),
                ..Default::default()
            }),
            critical_weakness_stacks: Some(3),
            ..Default::default()
        };
        let ordinary = h.preview_target(&[], None, base).unwrap();
        assert_eq!(ordinary["effective_normal_hit"], json!([150., 150.]));
        assert_eq!(ordinary["crit_chance"], 23.);
        let broken = h
            .preview_target(&[Fact::EnemyFullyArmourBroken], None, base)
            .unwrap();
        assert_eq!(broken["effective_normal_hit"], json!([175., 175.]));
        assert_eq!(broken["effective_critical_hit"], json!([350., 350.]));
        let sundered = h
            .preview_target(
                &[Fact::EnemyFullyArmourBroken, Fact::EnemySunderedArmour],
                None,
                base,
            )
            .unwrap();
        assert_eq!(sundered["effective_normal_hit"], json!([200., 200.]));
        assert!(
            h.preview_target(&[Fact::EnemySunderedArmour], None, base)
                .is_err()
        );
        assert!(
            h.preview_target(
                &[Fact::EnemyFullyArmourBroken],
                None,
                Target {
                    defences: Some(crate::target_hit::Defences {
                        armour: Some(100),
                        cold: Some(50),
                        ..Default::default()
                    }),
                    ..base
                }
            )
            .is_err()
        );
        assert!(
            h.preview_target(
                &[],
                None,
                Target {
                    critical_weakness_stacks: Some(11),
                    ..base
                }
            )
            .is_err()
        );
        let mut no_crit = h.clone();
        no_crit.crit_chance = Some(0.);
        let v = no_crit.preview_target(&[], None, base).unwrap();
        assert_eq!(v["critical_weakness_unresolved"], true);
        assert!(v["crit_chance"].is_null());
    }
    #[test]
    fn selected_breaking_pin_is_target_wide_and_capped_once() {
        let mut a = super::super::ActorEffects::default();
        super::super::passive(
            &mut a,
            "break",
            "Break Armour equal to 20% of Physical Damage dealt",
        );
        let h = HitInput {
            parts: vec![TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            }],
            hit_basis: None,
            effects: a.player,
            action_facts: vec![Fact::Spell],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        let generic = h.preview(&[Fact::EnemyPinned], None).unwrap();
        assert_eq!(generic["armour_break_per_hit"]["normal"], json!([20., 20.]));
        let target = Target {
            breaking_pin_source: Some(0),
            ..Default::default()
        };
        assert!(h.preview_target(&[], None, target).is_err());
        let pin = ActiveBreakingPin {
            source: 0,
            flat_armour: 1639.,
        };
        let r = h
            .preview_target_with_pin(&[], None, target, Some(pin))
            .unwrap();
        assert_eq!(r["armour_break_per_hit"]["normal"], json!([1659., 1659.]));
        assert_eq!(r["armour_break_per_hit"]["critical"], json!([1679., 1679.]));
        assert_eq!(r["facts"], json!(["enemy_pinned"]));
        let target = Target {
            defences: Some(crate::target_hit::Defences {
                armour: Some(1000),
                ..Default::default()
            }),
            enemy_rarity: Some(super::super::lifecycle::EnemyRarity::Rare),
            ..target
        };
        let r = h
            .preview_target_with_pin(&[], None, target, Some(pin))
            .unwrap();
        assert_eq!(
            r["armour_break_per_hit"]["normal_reduction_to_zero"],
            json!([1000., 1000.])
        );
        let mut minion = h.clone();
        minion.minion = true;
        minion.effects = Effects::default();
        minion.crit_chance = None;
        let r = minion
            .preview_target_with_pin(
                &[],
                None,
                Target {
                    breaking_pin_source: Some(0),
                    ..Default::default()
                },
                Some(pin),
            )
            .unwrap();
        assert_eq!(r["armour_break_per_hit"]["normal"], json!([1639., 1639.]));
        assert!(r["armour_break_per_hit"]["critical"].is_null());
    }
    #[test]
    fn personally_pinned_count_is_explicit_and_adds_to_the_increase_bucket() {
        let mut a = super::super::ActorEffects::default();
        super::super::passive(
            &mut a,
            "Shredding Force",
            "10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds",
        );
        assert!(a.minion.is_empty());
        let mut current = super::super::ActorEffects::default();
        super::super::passive(
            &mut current,
            "Shredding Force",
            "10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds, up to 50%",
        );
        assert_eq!(
            current
                .player
                .modifier(
                    Condition::Pin,
                    Metric::CriticalDamageBonusPerPersonallyPinned
                )
                .unwrap()
                .added,
            10.
        );
        let basis = crate::damage::PlayerHitBasis {
            base: [100., 100.],
            converted: [1., 0., 0., 0., 0.],
            gains: Default::default(),
            increased: [1.; 5],
            more: [1.; 5],
            maximum_only: [1.; 5],
            attack_shares: None,
            crit_increase_from_base100: Some(50.),
        };
        let h = HitInput {
            parts: basis.project(0.),
            hit_basis: Some(basis),
            effects: a.player,
            action_facts: vec![Fact::Spell],
            minion: false,
            melee: false,
            crit_chance: Some(20.),
            crit_bonus: Some(150.),
            repeatable: None,
        };
        let missing = h.preview(&[Fact::EnemyPinned], None).unwrap();
        assert_eq!(missing["personally_pinned_count_unresolved"], true);
        assert!(missing["crit_chance"].is_null());
        for (count, bonus) in [(0, 150.), (3, 180.), (5, 200.), (6, 200.), (1000, 200.)] {
            let v = h
                .preview_target(
                    &[],
                    None,
                    Target {
                        player_recently_pinned_count: Some(count),
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(v["personally_pinned_crit_bonus"], bonus);
            assert_eq!(v["conditional_hit_damage_requires_recalculation"], false);
        }
        assert!(
            h.preview_target(
                &[],
                None,
                Target {
                    player_recently_pinned_count: Some(1001),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }
    #[test]
    fn pinned_gain_replays_verified_converted_base_without_chaining() {
        let mut a = super::super::ActorEffects::default();
        super::super::passive(
            &mut a,
            "Ossification",
            "Gain 15% of Damage as Extra Physical Damage against Pinned Enemies",
        );
        assert!(a.minion.conditional.is_empty());
        let mut gains = crate::skill_modifiers::GainMatrix::default();
        gains.add(Some(DamageType::Physical), DamageType::Chaos, 8.);
        let basis = crate::damage::PlayerHitBasis {
            base: [100., 200.],
            converted: [0.2, 0.8, 0., 0., 0.],
            gains,
            increased: [2., 1., 1., 1., 3.],
            more: [1.; 5],
            maximum_only: [1.; 5],
            attack_shares: None,
            crit_increase_from_base100: Some(0.),
        };
        let mut h = HitInput {
            parts: basis.project(0.),
            hit_basis: Some(basis),
            effects: a.player,
            action_facts: vec![Fact::Spell],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: None,
        };
        let baseline = h.preview(&[], None).unwrap();
        assert!(baseline["conditional_gain_hit"].is_null());
        let pinned = h.preview(&[Fact::EnemyPinned], None).unwrap();
        assert_eq!(pinned["conditional_gain_hit"], json!([155., 310.]));
        assert_eq!(
            pinned["conditional_hit_damage_requires_recalculation"],
            false
        );
        // A checked converted weapon hit keeps its intrinsic shares distinct
        // from the gained portion and receives the same post-conversion rule.
        let mut weapon_basis = h.hit_basis.clone().unwrap();
        weapon_basis.attack_shares = Some([2000, 8000, 0, 0, 0]);
        h.parts = weapon_basis.project(0.);
        h.hit_basis = Some(weapon_basis);
        h.action_facts = vec![Fact::Attack];
        assert_eq!(
            h.preview(&[Fact::EnemyPinned], None).unwrap()["conditional_gain_hit"],
            json!([155., 310.])
        );
        h.parts[0].bounds[0] += 1.;
        let missing = h.preview(&[Fact::EnemyPinned], None).unwrap();
        assert!(missing["conditional_gain_hit"].is_null());
        assert_eq!(
            missing["conditional_hit_damage_requires_recalculation"],
            true
        );
    }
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
            hit_basis: None,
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
    #[test]
    fn effective_target_separates_poise_ailment_mitigation_and_prior_flammability() {
        use crate::target_hit::Defences;
        let mut a = super::super::ActorEffects::default();
        super::super::support(
            &mut a.player,
            "Poison II",
            "Supported Skills have 60% chance to Poison on Hit",
        );
        super::super::support(
            &mut a.player,
            "Corrosion",
            "Poison applied by supported Skills also\nBreaks Armour equal to 30% of Poison damage",
        );
        super::super::passive(
            &mut a,
            "break",
            "Break Armour equal to 20% of Physical Damage dealt",
        );
        let h = HitInput {
            parts: [
                DamageType::Physical,
                DamageType::Cold,
                DamageType::Fire,
                DamageType::Lightning,
            ]
            .into_iter()
            .map(|kind| TypedDamage {
                kind,
                bounds: [100., 100.],
                share_bps: None,
            })
            .collect(),
            hit_basis: None,
            effects: a.player,
            action_facts: vec![Fact::Attack],
            minion: false,
            melee: false,
            crit_chance: Some(10.),
            crit_bonus: Some(100.),
            repeatable: Some((2., 1)),
        };
        let target = Target {
            defences: Some(Defences {
                armour: Some(1000),
                cold: Some(50),
                fire: Some(50),
                lightning: Some(50),
                chaos: None,
            }),
            freeze_threshold: Some(1000.),
            stun_threshold: Some(2000.),
            ailment_threshold: Some(1000.),
            prior_flammability: Some(20.),
            enemy_rarity: Some(super::super::lifecycle::EnemyRarity::Rare),
            ..Default::default()
        };
        let r = h.preview_target(&[], None, target).unwrap();
        assert_eq!(r["effective_normal_hit"], json!([200., 200.]));
        let freeze = r["poise_by_outcome"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["condition"] == "freeze")
            .unwrap();
        assert!((freeze["buildup"]["normal_percent"][0].as_f64().unwrap() - 10.5).abs() < 1e-8);
        let shock = r["chance_references"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["condition"] == "shock")
            .unwrap();
        assert_eq!(shock["effective_target_chance"]["normal_percent"], 1.25);
        let flammability = r["chance_references"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["condition"] == "flammability")
            .unwrap();
        assert_eq!(
            flammability["explicit_prior_flammability"]["normal_added"],
            2.
        );
        assert_eq!(
            flammability["explicit_prior_flammability"]["ignite_chance"]["normal_percent"],
            22.
        );
        let poison = r["damaging_applications"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["condition"] == "poison")
            .unwrap();
        assert_eq!(poison["application"]["normal_dps"], json!([20., 20.]));
        assert_eq!(
            poison["poison_armour_break_reference"]["normal_per_second"],
            json!([6., 6.])
        );
        assert_eq!(r["armour_break_per_hit"]["normal"], json!([10., 10.]));
        let bad = Target {
            defences: Some(Defences {
                armour: Some(1000),
                ..Default::default()
            }),
            ..target
        };
        let r = h.preview_target(&[], None, bad).unwrap();
        assert!(r["mitigation_unavailable"].is_string());
        assert!(r["poise_by_outcome"].as_array().unwrap().is_empty());
        assert!(r["effective_normal_hit"].is_null());
        assert!(r["armour_break_per_hit"].is_null());
        assert!(
            h.preview_target(
                &[],
                None,
                Target {
                    freeze_threshold: Some(0.),
                    ..target
                }
            )
            .is_err()
        );
    }
}
