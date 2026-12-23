//! PoE2 1.0.0.4.3 keyword CorruptedBlood, RePoE export
//! 56a32ad5592b0867e89889d3e572b340333e0482.
//! Stored Life-loss amplification, never damage over time.
use super::{Condition, Effects, Metric};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub max_life: Option<f64>,
    pub stored: Option<f64>,
    /// Independent, explicitly non-inflicting damage event; not inferred from hit damage.
    pub non_inflicting_life_loss: Option<f64>,
    pub excess_life_recovery: Option<f64>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Removal {
    pub removed: f64,
    pub remaining: f64,
    pub additional_life_loss: f64,
    pub total_life_loss: Option<f64>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Application {
    pub requested: Option<[f64; 2]>,
    pub deposited: Option<[f64; 2]>,
    pub resulting_pool: Option<[f64; 2]>,
    pub cannot_remove_on_this_hit: bool,
}

impl State {
    pub fn validate(self) -> Result<(), &'static str> {
        if self
            .max_life
            .is_some_and(|v| !v.is_finite() || v <= 0. || v > 1e12)
            || [
                self.stored,
                self.non_inflicting_life_loss,
                self.excess_life_recovery,
            ]
            .into_iter()
            .flatten()
            .any(|v| !v.is_finite() || !(0. ..=1e12).contains(&v))
        {
            return Err(
                "Corrupted Blood requires finite nonnegative event inputs and positive maximum Life.",
            );
        }
        if self
            .max_life
            .zip(self.stored)
            .is_some_and(|(life, pool)| pool > life * 0.5)
        {
            return Err("Existing Corrupted Blood exceeds the standard half-maximum-Life cap.");
        }
        if self.non_inflicting_life_loss.is_some() && self.excess_life_recovery.is_some() {
            return Err("Preview one independent Life-loss or excess-recovery event at a time.");
        }
        Ok(())
    }

    pub fn removal(self) -> Option<Removal> {
        let pool = self.stored?;
        let (amount, loss) = if let Some(v) = self.non_inflicting_life_loss {
            (v, true)
        } else {
            (self.excess_life_recovery?, false)
        };
        let removed = pool.min(amount);
        Some(Removal {
            removed,
            remaining: pool - removed,
            additional_life_loss: if loss { removed } else { 0. },
            total_life_loss: loss.then_some(amount + removed),
        })
    }

    pub fn apply(self, effects: &Effects, damage_dealt: Option<[f64; 2]>) -> Option<Application> {
        let m = effects.modifier(Condition::CorruptedBlood, Metric::CorruptedBloodDamageDealt)?;
        // Multiple application sources are not assumed additive. Exact single
        // source only; never let a missing damage or pool become zero.
        let requested = damage_dealt
            .filter(|_| {
                m.sources.len() == 1
                    && !effects
                        .unresolved
                        .iter()
                        .any(|line| line.to_ascii_lowercase().contains("corrupted blood"))
            })
            .map(|damage| damage.map(|v| v * m.added / 100.));
        let deposited = requested
            .zip(self.max_life.zip(self.stored))
            .map(|(range, (life, pool))| range.map(|v| v.min((life * 0.5 - pool).max(0.))));
        let resulting_pool = deposited.zip(self.stored).map(|(r, p)| r.map(|v| v + p));
        Some(Application {
            requested,
            deposited,
            resulting_pool,
            cannot_remove_on_this_hit: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_storage_and_independent_life_loss_recovery() {
        let mut effects = Effects::default();
        super::super::intrinsic(
            &mut effects,
            "Exsanguinate",
            "Inflicts Corrupted Blood on Hit equal to 200% of Damage Dealt",
        );
        let s = State {
            max_life: Some(1000.),
            stored: Some(200.),
            ..Default::default()
        };
        s.validate().unwrap();
        let a = s.apply(&effects, Some([100., 250.])).unwrap();
        assert_eq!(a.requested, Some([200., 500.]));
        assert_eq!(a.deposited, Some([200., 300.]));
        assert_eq!(a.resulting_pool, Some([400., 500.]));
        assert!(a.cannot_remove_on_this_hit);
        assert!(s.apply(&effects, None).unwrap().deposited.is_none());
        let loss = State {
            non_inflicting_life_loss: Some(350.),
            ..s
        }
        .removal()
        .unwrap();
        assert_eq!(loss.total_life_loss, Some(550.));
        assert_eq!(loss.remaining, 0.);
        let recovery = State {
            excess_life_recovery: Some(150.),
            ..s
        }
        .removal()
        .unwrap();
        assert_eq!(recovery.remaining, 50.);
        assert_eq!(recovery.additional_life_loss, 0.);
        assert_eq!(recovery.total_life_loss, None);
        assert!(
            State {
                stored: Some(501.),
                ..s
            }
            .validate()
            .is_err()
        );
        assert!(
            State {
                non_inflicting_life_loss: Some(1.),
                excess_life_recovery: Some(1.),
                ..s
            }
            .validate()
            .is_err()
        );
        assert!(
            State::default()
                .apply(&effects, Some([100., 250.]))
                .unwrap()
                .deposited
                .is_none()
        );
        super::super::support(
            &mut effects,
            "Greatwolf's Bane",
            "Inflicts Corrupted Blood on Hit equal to 100% of Damage Dealt",
        );
        assert!(
            s.apply(&effects, Some([100., 250.]))
                .unwrap()
                .requested
                .is_none()
        );
    }
}
