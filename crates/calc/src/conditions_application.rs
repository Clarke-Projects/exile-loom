//! Typed application math, independent of skill/build identities.
//!
//! Source: PathOfBuildingCommunity/PathOfBuilding-PoE2 v0.26.0,
//! Data/Misc.lua (FreezeDamageScale etc., Base*Duration, chance multipliers,
//! damage/minute constants); Modules/CalcOffence.lua at 5479–5488,
//! 5593–5769, 5900–6014. Inputs must be supplied by a verified actor/action
//! adapter; this module does not reconstruct critical damage from a tooltip's
//! weighted average or choose an enemy threshold. Damaging ailments use
//! unmitigated *ailment-eligible* source damage, shock uses mitigated eligible
//! damage, and flammability uses unmitigated eligible damage. No unknown
//! modifier is substituted with a zero, and no encounter uptime is inferred.
//! Critical and ordinary outcomes may have different modifiers/chances.

use crate::conditions::Condition;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct HitOutcomes {
    pub normal: [f64; 2],
    pub critical: [f64; 2],
    /// Probability conditional on a successful hit (not on an attempted attack).
    pub crit_chance_percent: f64,
}

fn nonnegative(v: f64) -> bool {
    v.is_finite() && v >= 0.
}
fn percent(v: f64) -> bool {
    nonnegative(v) && v <= 100.
}
fn range_valid(r: [f64; 2]) -> bool {
    r.into_iter().all(nonnegative) && r[0] <= r[1]
}
fn average(range: [f64; 2]) -> f64 {
    range[0] / 2. + range[1] / 2.
}
impl HitOutcomes {
    fn valid(self) -> bool {
        range_valid(self.normal) && range_valid(self.critical) && percent(self.crit_chance_percent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Chances {
    pub normal_percent: f64,
    pub critical_percent: f64,
}
impl Chances {
    fn valid(self) -> bool {
        percent(self.normal_percent) && percent(self.critical_percent)
    }
    /// Weighted by independently known critical chance, as in PoB's
    /// calcAilmentDamage. Zero chance is legitimate, unknown is not.
    pub fn per_successful_hit(self, crit_chance_percent: f64) -> Option<f64> {
        if !self.valid() || !percent(crit_chance_percent) {
            return None;
        }
        let p = crit_chance_percent / 100.;
        Some(self.normal_percent * (1. - p) + self.critical_percent * p)
    }
}

/// A verified chance input after all hit/critical-specific modifiers have
/// been resolved. Additive base is in percentage points, multiplier includes
/// increased/more chance, override replaces the entire derived chance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChanceInput {
    pub base_percent: f64,
    pub multiplier: f64,
    pub override_percent: Option<f64>,
}
impl ChanceInput {
    fn calculate(self, scaling_percent: f64) -> Option<f64> {
        if !self.base_percent.is_finite()
            || !nonnegative(self.multiplier)
            || !nonnegative(scaling_percent)
            || self.override_percent.is_some_and(|x| !x.is_finite())
        {
            return None;
        }
        let raw = self
            .override_percent
            .unwrap_or((self.base_percent + scaling_percent) * self.multiplier);
        raw.is_finite().then_some(raw.max(0.))
    }
}
/// Bleeding/poison flat hit chance. Distinct crit inputs prevent accidental
/// application of "on critical hit" chance to every hit.
pub fn flat_chance(normal: ChanceInput, critical: ChanceInput) -> Option<Chances> {
    Some(Chances {
        normal_percent: normal.calculate(0.)?.min(100.),
        critical_percent: critical.calculate(0.)?.min(100.),
    })
}

/// Per-hit Shock chance from post-mitigation eligible hit damage, conditional
/// on enemy threshold and Drenched. Uses source convention of mean hit.
pub fn shock_chance(
    damage: HitOutcomes,
    threshold: f64,
    normal: ChanceInput,
    critical: ChanceInput,
    drenched: bool,
) -> Option<Chances> {
    if !damage.valid() || !nonnegative(threshold) || threshold == 0. {
        return None;
    }
    let drench_multiplier = if drenched { 1.5 } else { 1. };
    let chance = |hit, input: ChanceInput| {
        let v = input.calculate(average(hit) / threshold * 25.)? * drench_multiplier;
        v.is_finite().then_some(v.min(100.))
    };
    Some(Chances {
        normal_percent: chance(damage.normal, normal)?,
        critical_percent: chance(damage.critical, critical)?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Flammability {
    pub normal_added: f64,
    pub critical_added: f64,
    pub ignite_chance: Chances,
}
/// Given explicit surviving prior flammability, calculate new application
/// and total ignite chance. Flammability is not itself capped at 100; the
/// resulting Ignite chance is. No prior applications or uptime are assumed.
pub fn flammability(
    damage: HitOutcomes,
    threshold: f64,
    normal: ChanceInput,
    critical: ChanceInput,
    prior_active_flammability: f64,
) -> Option<Flammability> {
    if !damage.valid()
        || !nonnegative(threshold)
        || threshold == 0.
        || !nonnegative(prior_active_flammability)
    {
        return None;
    }
    let normal_added = normal.calculate(average(damage.normal) / threshold * 20.)?;
    let critical_added = critical.calculate(average(damage.critical) / threshold * 20.)?;
    let normal_total = normal_added + prior_active_flammability;
    let critical_total = critical_added + prior_active_flammability;
    if !normal_total.is_finite() || !critical_total.is_finite() {
        return None;
    }
    Some(Flammability {
        normal_added,
        critical_added,
        ignite_chance: Chances {
            normal_percent: normal_total.min(100.),
            critical_percent: critical_total.min(100.),
        },
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Poise {
    pub normal_percent: [f64; 2],
    pub critical_percent: [f64; 2],
    pub average_percent_per_successful_hit: f64,
}
/// Input is the actor/action-specific poise numerator after source eligibility,
/// mitigation, damage-scale and buildup multipliers. Threshold and conditional
/// Drenched modifier are supplied explicitly. Does not predict successful
/// immobilisation: decay, prior state and temporary threshold changes matter.
pub fn poise(
    condition: Condition,
    numerator: HitOutcomes,
    threshold: f64,
    drenched: bool,
) -> Option<Poise> {
    if !matches!(
        condition,
        Condition::Freeze | Condition::Stun | Condition::Pin | Condition::Electrocute
    ) || !numerator.valid()
        || !nonnegative(threshold)
        || threshold == 0.
    {
        return None;
    }
    let drench = if condition == Condition::Freeze && drenched {
        1.25
    } else {
        1.
    };
    let scale = |r: [f64; 2]| r.map(|v| v / threshold * 100. * drench);
    let normal_percent = scale(numerator.normal);
    let critical_percent = scale(numerator.critical);
    let p = numerator.crit_chance_percent / 100.;
    let average_percent_per_successful_hit =
        average(normal_percent) * (1. - p) + average(critical_percent) * p;
    if !range_valid(normal_percent)
        || !range_valid(critical_percent)
        || !nonnegative(average_percent_per_successful_hit)
    {
        return None;
    }
    Some(Poise {
        normal_percent,
        critical_percent,
        average_percent_per_successful_hit,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DamagingApplication {
    pub normal_dps: [f64; 2],
    pub critical_dps: [f64; 2],
    pub duration_seconds: f64,
    pub chance_per_successful_hit_percent: f64,
    /// Conditional on application, weighting each hit's actual proc chance,
    /// not merely its critical chance. Absent for zero applications.
    pub mean_dps_per_application: Option<f64>,
    pub mean_damage_per_application: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamagingModifiers {
    /// Resolved source magnitude/effect/as-though-damage multiplier. Must not
    /// contain already-applied hit modifiers or duplicate the rate.
    pub magnitude: f64,
    pub duration_multiplier: f64,
    /// Faster damage deals the same total in less time, before duration mods.
    pub rate_multiplier: f64,
    /// Explicit DoT mitigation multiplier (e.g. 1. for unmitigated references).
    pub target_multiplier: f64,
}
pub fn damaging_application(
    condition: Condition,
    damage: HitOutcomes,
    chances: Chances,
    modifiers: DamagingModifiers,
) -> Option<DamagingApplication> {
    let (ratio, duration) = match condition {
        Condition::Poison => (0.2, 4.),
        Condition::Bleeding => (0.3, 8.),
        Condition::Ignite => (0.2, 5.),
        _ => return None,
    };
    if !damage.valid()
        || !chances.valid()
        || ![
            modifiers.magnitude,
            modifiers.duration_multiplier,
            modifiers.rate_multiplier,
            modifiers.target_multiplier,
        ]
        .into_iter()
        .all(nonnegative)
        || modifiers.rate_multiplier == 0.
    {
        return None;
    }
    let scale =
        ratio * modifiers.magnitude * modifiers.rate_multiplier * modifiers.target_multiplier;
    let normal_dps = damage.normal.map(|v| v * scale);
    let critical_dps = damage.critical.map(|v| v * scale);
    let duration_seconds = duration * modifiers.duration_multiplier / modifiers.rate_multiplier;
    let p = damage.crit_chance_percent / 100.;
    let wn = chances.normal_percent * (1. - p);
    let wc = chances.critical_percent * p;
    let chance_per_successful_hit_percent = wn + wc;
    let mean_dps_per_application = (chance_per_successful_hit_percent > 0.).then(|| {
        average(normal_dps) * (wn / chance_per_successful_hit_percent)
            + average(critical_dps) * (wc / chance_per_successful_hit_percent)
    });
    let mean_damage_per_application = mean_dps_per_application.map(|v| v * duration_seconds);
    if !range_valid(normal_dps)
        || !range_valid(critical_dps)
        || !nonnegative(duration_seconds)
        || mean_damage_per_application.is_some_and(|v| !nonnegative(v))
    {
        return None;
    }
    Some(DamagingApplication {
        normal_dps,
        critical_dps,
        duration_seconds,
        chance_per_successful_hit_percent,
        mean_dps_per_application,
        mean_damage_per_application,
    })
}

/// Uncapped application pressure, not simulated active stack count or DPS.
/// This is Little's-law potential from an explicitly specified repeated
/// single-target hit rate and roster count; strongest-/capped-stack behavior
/// cannot be derived solely from this expected value.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct StackPotential {
    pub applications_per_second: f64,
    pub uncapped_average_active_applications: f64,
    pub effective_stack_cap: u32,
}
pub fn stack_potential(
    app: DamagingApplication,
    attempts_per_source_per_second: f64,
    hit_chance_percent: f64,
    active_source_count: u32,
    cap: u32,
) -> Option<StackPotential> {
    if !nonnegative(attempts_per_source_per_second)
        || !percent(hit_chance_percent)
        || !percent(app.chance_per_successful_hit_percent)
        || !nonnegative(app.duration_seconds)
        || cap == 0
    {
        return None;
    }
    let applications_per_second =
        attempts_per_source_per_second * f64::from(active_source_count) * hit_chance_percent / 100.
            * app.chance_per_successful_hit_percent
            / 100.;
    let uncapped_average_active_applications = applications_per_second * app.duration_seconds;
    if !nonnegative(uncapped_average_active_applications) {
        return None;
    }
    Some(StackPotential {
        applications_per_second,
        uncapped_average_active_applications,
        effective_stack_cap: cap,
    })
}

/// Actual known applications may have different damage amounts and durations.
/// Select strongest active applications under an explicitly resolved shared
/// cap; a capped result is never computed by multiplying the weighted mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppliedStack {
    pub applied_at_seconds: f64,
    pub duration_seconds: f64,
    pub damage_per_second: f64,
}
pub fn active_stack_damage(
    applications: &[AppliedStack],
    at_seconds: f64,
    cap: u32,
) -> Option<f64> {
    if !nonnegative(at_seconds) || cap == 0 {
        return None;
    }
    let mut active = Vec::new();
    for app in applications {
        if ![
            app.applied_at_seconds,
            app.duration_seconds,
            app.damage_per_second,
        ]
        .into_iter()
        .all(nonnegative)
        {
            return None;
        }
        let end = app.applied_at_seconds + app.duration_seconds;
        if !end.is_finite() {
            return None;
        }
        if app.applied_at_seconds <= at_seconds && at_seconds < end {
            active.push(app.damage_per_second);
        }
    }
    active.sort_by(|a, b| b.total_cmp(a));
    let total: f64 = active.iter().take(cap as usize).sum();
    nonnegative(total).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HIT: HitOutcomes = HitOutcomes {
        normal: [100., 100.],
        critical: [300., 300.],
        crit_chance_percent: 25.,
    };
    const CHANCE: ChanceInput = ChanceInput {
        base_percent: 0.,
        multiplier: 1.,
        override_percent: None,
    };
    const MODS: DamagingModifiers = DamagingModifiers {
        magnitude: 1.,
        duration_multiplier: 1.,
        rate_multiplier: 1.,
        target_multiplier: 1.,
    };

    #[test]
    fn crit_only_poison_never_uses_ordinary_hit_damage() {
        let chances = flat_chance(
            CHANCE,
            ChanceInput {
                base_percent: 100.,
                ..CHANCE
            },
        )
        .unwrap();
        let a = damaging_application(Condition::Poison, HIT, chances, MODS).unwrap();
        assert_eq!(a.chance_per_successful_hit_percent, 25.);
        assert_eq!(a.mean_dps_per_application, Some(60.));
        assert_eq!(a.mean_damage_per_application, Some(240.));
        let p = stack_potential(a, 2., 80., 5, 2).unwrap();
        assert_eq!(p.applications_per_second, 2.);
        assert_eq!(p.uncapped_average_active_applications, 8.);
        assert_eq!(p.effective_stack_cap, 2);
    }

    #[test]
    fn faster_damage_preserves_integral_and_duration_multiplier_changes_it() {
        let chances = Chances {
            normal_percent: 100.,
            critical_percent: 100.,
        };
        let base = damaging_application(Condition::Bleeding, HIT, chances, MODS).unwrap();
        let faster = damaging_application(
            Condition::Bleeding,
            HIT,
            chances,
            DamagingModifiers {
                rate_multiplier: 2.,
                ..MODS
            },
        )
        .unwrap();
        assert_eq!(faster.duration_seconds, 4.);
        assert_eq!(faster.normal_dps, [60., 60.]);
        assert_eq!(
            faster.mean_damage_per_application,
            base.mean_damage_per_application
        );
        let longer = damaging_application(
            Condition::Bleeding,
            HIT,
            chances,
            DamagingModifiers {
                rate_multiplier: 2.,
                duration_multiplier: 1.5,
                ..MODS
            },
        )
        .unwrap();
        assert_eq!(
            longer.mean_damage_per_application,
            base.mean_damage_per_application.map(|x| x * 1.5)
        );
    }

    #[test]
    fn threshold_crit_and_drench_are_separate() {
        let p = poise(Condition::Freeze, HIT, 1000., true).unwrap();
        assert_eq!(p.normal_percent, [12.5; 2]);
        assert_eq!(p.critical_percent, [37.5; 2]);
        assert_eq!(p.average_percent_per_successful_hit, 18.75);
        let shock = shock_chance(HIT, 1000., CHANCE, CHANCE, true).unwrap();
        assert_eq!(shock.normal_percent, 3.75);
        assert_eq!(shock.critical_percent, 11.25);
        let f = flammability(HIT, 100., CHANCE, CHANCE, 50.).unwrap();
        assert_eq!((f.normal_added, f.critical_added), (20., 60.));
        assert_eq!(
            f.ignite_chance,
            Chances {
                normal_percent: 70.,
                critical_percent: 100.
            }
        );
    }

    #[test]
    fn active_stacks_respect_strength_expiry_and_shared_cap() {
        let applications = [
            AppliedStack {
                applied_at_seconds: 0.,
                duration_seconds: 4.,
                damage_per_second: 80.,
            },
            AppliedStack {
                applied_at_seconds: 1.,
                duration_seconds: 4.,
                damage_per_second: 100.,
            },
            AppliedStack {
                applied_at_seconds: 2.,
                duration_seconds: 4.,
                damage_per_second: 20.,
            },
        ];
        assert_eq!(active_stack_damage(&applications, 2., 1), Some(100.));
        assert_eq!(active_stack_damage(&applications, 2., 2), Some(180.));
        assert_eq!(active_stack_damage(&applications, 4., 2), Some(120.));
        assert_eq!(active_stack_damage(&applications, 6., 2), Some(0.));
    }

    #[test]
    fn malformed_or_unknown_parameters_do_not_become_values() {
        assert!(shock_chance(HIT, 0., CHANCE, CHANCE, false).is_none());
        assert!(poise(Condition::Freeze, HIT, f64::NAN, false).is_none());
        assert!(poise(Condition::Poison, HIT, 100., false).is_none());
        assert!(
            damaging_application(
                Condition::Ignite,
                HIT,
                Chances {
                    normal_percent: 0.,
                    critical_percent: 0.
                },
                MODS
            )
            .unwrap()
            .mean_damage_per_application
            .is_none()
        );
        let inv = HitOutcomes {
            critical: [200., 100.],
            ..HIT
        };
        assert!(flammability(inv, 100., CHANCE, CHANCE, 0.).is_none());
        assert!(active_stack_damage(&[], 10., 0).is_none());
    }
}
