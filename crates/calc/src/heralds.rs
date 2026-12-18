//! Verified ordinary Herald stat sets. A reservation is not a trigger, and
//! no inferred trigger rates or unobserved enemy data enters the build total.
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("herald-data.json")).expect("pinned Herald data")
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Ash {
        overkill_pct: u32,
    },
    Blood {
        physical: [u32; 2],
        bleed_magnitude_pct: u32,
    },
    Ice {
        effectiveness_pct: u32,
    },
    Plague {
        radius_decimetres: u32,
        hinder_pct: u32,
    },
    Thunder {
        effectiveness_pct: u32,
        attacks: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Observation {
    /// Player's non-Herald attack killed and shattered an enemy while active.
    Shatter,
    /// Player's attack hit with a bolt remaining from an eligible prior kill.
    ChargedAttack,
    /// Player's non-Herald attack killed the enemy while the Herald was active.
    Overkill { excess: f64, enemy_max_life: f64 },
    /// A player kill with Blood Loss while the Herald was active.
    BloodLoss { accumulated: f64 },
    /// A player kill with existing Poison while the Herald was active.
    PoisonedKill,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResultStage {
    /// A coefficient only: the active martial weapon/hand calculation is not assumed.
    WeaponAttack {
        effectiveness_pct: u32,
        stage: Stage,
    },
    /// This is the damage basis used for Ignite, never a hit or final Ignite DPS.
    IgniteFireBasis(f64),
    /// Fixed base and unscalable contribution remain separate.
    BloodExplosion {
        physical: [u32; 2],
        unscalable_physical: f64,
    },
    PoisonSpread {
        radius_decimetres: u32,
        hinder_pct: u32,
    },
}

fn profiles() -> impl Iterator<Item = &'static Value> {
    DATA["profiles"].as_array().into_iter().flatten()
}

pub fn supported(gem: &str) -> bool {
    profiles().any(|p| p["gem"] == gem)
}

pub(crate) fn scenario_only(action_id: &str, detail: &Value, rank: u64) -> bool {
    profiles()
        .filter(|p| p["owner"] == action_id)
        .filter_map(|p| p["gem"].as_str())
        .any(|gem| record(gem, detail, rank).is_some())
}

pub fn record(gem: &str, detail: &Value, rank: u64) -> Option<Stage> {
    let entry = profiles().find(|p| p["gem"] == gem)?;
    let index = usize::try_from(rank.checked_sub(1)?).ok()?;
    let row = entry["rows"].get(index)?;
    let [action] = detail["effects"].as_array()?.as_slice() else {
        return None;
    };
    let flags = action["types"].as_array()?;
    if detail["state"] != "released"
        || detail["tier"] != entry["tier"]
        || detail["cutting"] != entry["cutting"]
        || action["id"] != entry["owner"]
        || !["Herald", "HasReservation", "Persistent"]
            .iter()
            .all(|flag| flags.iter().any(|v| v == *flag))
        || action["static"]["reservations"]["spirit"] != 30
        || action["always"].as_array().unwrap_or(&Vec::new()) != entry["always"].as_array()?
        || action["levels"][rank.to_string()]["effects"]
            .as_array()
            .unwrap_or(&Vec::new())
            != row["native"].as_array()?
    {
        return None;
    }
    let v = |i| u32::try_from(row["values"].get(i)?.as_u64()?).ok();
    Some(match entry["kind"].as_str()? {
        "Ash" => Stage::Ash {
            overkill_pct: v(0)?,
        },
        "Blood" => Stage::Blood {
            physical: [v(0)?, v(1)?],
            bleed_magnitude_pct: v(2)?,
        },
        "Ice" => Stage::Ice {
            effectiveness_pct: v(0)?,
        },
        "Plague" => Stage::Plague {
            radius_decimetres: v(0)?,
            hinder_pct: v(1)?,
        },
        "Thunder" => Stage::Thunder {
            effectiveness_pct: v(0)?,
            attacks: v(1)?,
        },
        _ => return None,
    })
}

pub fn observed(stage: Stage, observation: Observation) -> Option<ResultStage> {
    Some(match (stage, observation) {
        (Stage::Ice { effectiveness_pct }, Observation::Shatter)
        | (
            Stage::Thunder {
                effectiveness_pct, ..
            },
            Observation::ChargedAttack,
        ) => ResultStage::WeaponAttack {
            effectiveness_pct,
            stage,
        },
        (
            Stage::Ash { overkill_pct },
            Observation::Overkill {
                excess,
                enemy_max_life,
            },
        ) if enemy_max_life.is_finite()
            && enemy_max_life > 0.
            && excess.is_finite()
            && excess / enemy_max_life >= 0.20 =>
        {
            let amount = excess * (f64::from(overkill_pct) / 100.);
            ResultStage::IgniteFireBasis(amount.is_finite().then_some(amount)?)
        }
        (Stage::Blood { physical, .. }, Observation::BloodLoss { accumulated })
            if accumulated.is_finite() && accumulated > 0. =>
        {
            ResultStage::BloodExplosion {
                physical,
                unscalable_physical: accumulated * 0.15,
            }
        }
        (
            Stage::Plague {
                radius_decimetres,
                hinder_pct,
            },
            Observation::PoisonedKill,
        ) => ResultStage::PoisonSpread {
            radius_decimetres,
            hinder_pct,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_rank_twenty_five_families_require_correct_observation() {
        let expected = [
            (
                Stage::Ash { overkill_pct: 49 },
                Observation::Overkill {
                    excess: 20.,
                    enemy_max_life: 100.,
                },
                ResultStage::IgniteFireBasis(9.8),
            ),
            (
                Stage::Blood {
                    physical: [107, 160],
                    bleed_magnitude_pct: 26,
                },
                Observation::BloodLoss { accumulated: 200. },
                ResultStage::BloodExplosion {
                    physical: [107, 160],
                    unscalable_physical: 30.,
                },
            ),
            (
                Stage::Ice {
                    effectiveness_pct: 286,
                },
                Observation::Shatter,
                ResultStage::WeaponAttack {
                    effectiveness_pct: 286,
                    stage: Stage::Ice {
                        effectiveness_pct: 286,
                    },
                },
            ),
            (
                Stage::Plague {
                    radius_decimetres: 18,
                    hinder_pct: 29,
                },
                Observation::PoisonedKill,
                ResultStage::PoisonSpread {
                    radius_decimetres: 18,
                    hinder_pct: 29,
                },
            ),
            (
                Stage::Thunder {
                    effectiveness_pct: 122,
                    attacks: 3,
                },
                Observation::ChargedAttack,
                ResultStage::WeaponAttack {
                    effectiveness_pct: 122,
                    stage: Stage::Thunder {
                        effectiveness_pct: 122,
                        attacks: 3,
                    },
                },
            ),
        ];
        for (profile, (stage, observation, result)) in profiles().zip(expected) {
            let gem = profile["gem"].as_str().unwrap();
            let detail = json!({"state":"released","tier":profile["tier"],"cutting":profile["cutting"],"effects":[{"id":profile["owner"],"types":["Herald","HasReservation","Persistent"],"static":{"reservations":{"spirit":30}},
                "always":profile["always"],"levels":{"20":{"effects":profile["rows"][19]["native"]}}}]});
            assert_eq!(record(gem, &detail, 20), Some(stage));
            let owner = profile["owner"].as_str().unwrap();
            assert!(scenario_only(owner, &detail, 20));
            let mut item_variant = detail.clone();
            item_variant["tier"] = json!(0);
            item_variant["cutting"] = json!([]);
            assert!(!scenario_only(owner, &item_variant, 20));
            assert!(!scenario_only("different-owner", &detail, 20));

            assert_eq!(record(gem, &detail, 41), None);
            assert_eq!(record(gem, &json!({}), 20), None);
            assert_eq!(observed(stage, observation), Some(result));
            let bad_event = if observation == Observation::Shatter {
                Observation::ChargedAttack
            } else {
                Observation::Shatter
            };
            assert_eq!(observed(stage, bad_event), None);
        }
        assert_eq!(
            observed(
                Stage::Ash { overkill_pct: 49 },
                Observation::Overkill {
                    excess: 19.,
                    enemy_max_life: 100.
                }
            ),
            None
        );
        assert_eq!(
            observed(
                Stage::Blood {
                    physical: [107, 160],
                    bleed_magnitude_pct: 26
                },
                Observation::BloodLoss {
                    accumulated: f64::NAN
                }
            ),
            None
        );
    }
}
