//! An explicit target scenario for a single pre-critical typed hit. Not the
//! character sheet, a monster database, or an expectation over hit rolls.
use crate::{damage::TypedDamage, skill_modifiers::DamageType};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Defences {
    pub armour: Option<u32>,
    pub fire: Option<i16>,
    pub cold: Option<i16>,
    pub lightning: Option<i16>,
    pub chaos: Option<i16>,
}

impl Defences {
    pub fn resistance(&self, kind: DamageType) -> Option<i16> {
        match kind {
            DamageType::Physical => None,
            DamageType::Fire => self.fire,
            DamageType::Cold => self.cold,
            DamageType::Lightning => self.lightning,
            DamageType::Chaos => self.chaos,
        }
    }

    pub fn validate(self) -> Result<Self, &'static str> {
        if self.armour.is_some_and(|n| n > 10_000_000) {
            return Err("Enter target Armour between 0 and 10,000,000.");
        }
        if [self.fire, self.cold, self.lightning, self.chaos]
            .into_iter()
            .flatten()
            .any(|r| !(-200..=100).contains(&r))
        {
            return Err("Enter effective resistance from −200% to 100%.");
        }
        Ok(self)
    }
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub bounds: [f64; 2],
    pub components: Vec<(DamageType, [f64; 2])>,
}

/// PoB2 v0.26.0 CalcDefence.armourReductionF and Data.lua ArmourRatio (10).
/// Use each input endpoint independently, not PoB's average-hit estimate.
pub fn preview(
    parts: &[TypedDamage],
    before: [f64; 2],
    target: Defences,
) -> Result<Preview, &'static str> {
    let target = target.validate()?;
    if parts.is_empty() || before.iter().any(|n| !n.is_finite() || *n < 0.) || before[0] > before[1]
    {
        return Err("No verified pre-critical typed hit to preview.");
    }
    let mut baseline = [0., 0.];
    let mut seen = [false; 5];
    let mut output = Preview {
        bounds: [0., 0.],
        components: Vec::new(),
    };
    for part in parts {
        let [lo, hi] = part.bounds;
        if !lo.is_finite() || !hi.is_finite() || lo < 0. || lo > hi || seen[part.kind as usize] {
            return Err("Unverified damage type breakdown.");
        }
        seen[part.kind as usize] = true;
        baseline[0] += lo;
        baseline[1] += hi;
        if hi == 0. {
            continue;
        }
        let bounds = if part.kind == DamageType::Physical {
            let armour = f64::from(
                target
                    .armour
                    .ok_or("Enter target Armour to include the Physical portion.")?,
            );
            part.bounds.map(|hit| {
                if hit == 0. {
                    return 0.;
                }
                // Misc.lua monster maximum Physical mitigation is 75%.
                let reduction = (armour / (armour + hit * 10.)).min(0.75);
                hit * (1. - reduction)
            })
        } else {
            let resist = target
                .resistance(part.kind)
                .ok_or("Enter effective resistance for each damage type in the hit.")?;
            part.bounds.map(|hit| hit * (1. - f64::from(resist) / 100.))
        };
        output.bounds[0] += bounds[0];
        output.bounds[1] += bounds[1];
        output.components.push((part.kind, bounds));
    }
    if baseline
        .into_iter()
        .zip(before)
        .any(|(a, b)| (a - b).abs() > 1e-8 * b.abs().max(1.))
    {
        return Err("Damage type breakdown does not cover the whole reported hit.");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(kind: DamageType, bounds: [f64; 2]) -> TypedDamage {
        TypedDamage {
            kind,
            share_bps: None,
            bounds,
        }
    }

    #[test]
    fn exact_armour_endpoints_cap_and_signed_resistance_remain_type_local() {
        let parts = [
            part(DamageType::Physical, [40., 200.]),
            part(DamageType::Cold, [20., 80.]),
            part(DamageType::Chaos, [20., 100.]),
        ];
        let before = [80., 380.];
        let target = Defences {
            armour: Some(2000),
            cold: Some(25),
            chaos: Some(-20),
            ..Default::default()
        };
        let report = preview(&parts, before, target).unwrap();
        assert_eq!(report.bounds, [49., 280.]);
        assert_eq!(report.components[0].1, [10., 100.]);
        assert_eq!(report.components[1].1, [15., 60.]);
        assert_eq!(report.components[2].1, [24., 120.]);
        assert_eq!(parts[0].bounds, [40., 200.]);
    }

    #[test]
    fn missing_defence_or_partial_breakdown_never_becomes_zero() {
        let parts = [
            part(DamageType::Physical, [1., 2.]),
            part(DamageType::Lightning, [100., 200.]),
        ];
        assert!(preview(&parts, [101., 202.], Defences::default()).is_err());
        let target = Defences {
            armour: Some(0),
            lightning: Some(0),
            ..Default::default()
        };
        assert_eq!(
            preview(&parts, [101., 202.], target).unwrap().bounds,
            [101., 202.]
        );
        assert!(preview(&parts, [101., 203.], target).is_err());
        assert!(preview(&[parts[0], parts[0]], [2., 4.], target).is_err());
        assert!(
            Defences {
                cold: Some(101),
                ..target
            }
            .validate()
            .is_err()
        );
    }
}
