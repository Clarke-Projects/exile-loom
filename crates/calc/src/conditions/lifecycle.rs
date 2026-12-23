//! Exact 1.0.0.4.3 game keywords: RePoE export 56a32ad5592b0867e89889d3e572b340333e0482,
//! data/keywords.json, SHA256 3c8119882f203a0a386903b7984d41d13658efb006422e169b9dc833e9185e52.
//! No implicit target rarity or active debuff. Model one explicitly legal
//! consumption event; no automatic encounter cadence or target state mutation.
use super::conditional::Fact;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnemyRarity {
    Normal,
    Magic,
    Rare,
    Unique,
}
impl EnemyRarity {
    pub fn player_armour_break(self) -> f64 {
        match self {
            Self::Normal => 3.,
            Self::Magic => 2.,
            _ => 1.,
        }
    }
    pub fn exposure_effect(self) -> f64 {
        match self {
            Self::Normal => 1.,
            Self::Magic => 0.85,
            Self::Rare => 0.7,
            Self::Unique => 0.5,
        }
    }
    pub fn immobilisation_consumptions(self) -> u32 {
        match self {
            Self::Normal | Self::Magic => 1,
            Self::Rare => 2,
            Self::Unique => 3,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Immobilisation {
    Pin,
    Freeze,
    Electrocute,
}
impl Immobilisation {
    fn fact(self) -> Fact {
        match self {
            Self::Pin => Fact::EnemyPinned,
            Self::Freeze => Fact::EnemyFrozen,
            Self::Electrocute => Fact::EnemyElectrocuted,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consumption {
    pub condition: Immobilisation,
    /// Number already consumed from this particular active application.
    pub consumed_before: u32,
    /// Explicit additional allowed uses from this actual application, zero
    /// if none. Do not copy unrelated player/minion source modifiers.
    pub additional_allowed: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ConsumptionPreview {
    pub allowed_total: u32,
    pub remaining_before: u32,
    pub remaining_after: u32,
    pub removes_debuff: bool,
    pub immunity_seconds: u32,
}
impl Consumption {
    pub fn preview(
        self,
        rarity: Option<EnemyRarity>,
        facts: &[Fact],
    ) -> Result<ConsumptionPreview, &'static str> {
        let rarity = rarity.ok_or("Consumption requires explicit enemy rarity.")?;
        if !facts.contains(&self.condition.fact()) {
            return Err("Consumption requires that exact immobilising debuff to be active.");
        }
        if self.additional_allowed > 1000 {
            return Err("Additional consumptions must be 0 to 1000.");
        }
        let allowed_total = rarity.immobilisation_consumptions() + self.additional_allowed;
        if self.consumed_before >= allowed_total {
            return Err("This application has no consumption remaining.");
        }
        let remaining_before = allowed_total - self.consumed_before;
        let remaining_after = remaining_before - 1;
        Ok(ConsumptionPreview {
            allowed_total,
            remaining_before,
            remaining_after,
            removes_debuff: remaining_after == 0,
            immunity_seconds: u32::from(remaining_after == 0),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_rarity_and_final_only_consumption_immunity() {
        for (r, break_mult, expo, cap) in [
            (EnemyRarity::Normal, 3., 1., 1),
            (EnemyRarity::Magic, 2., 0.85, 1),
            (EnemyRarity::Rare, 1., 0.7, 2),
            (EnemyRarity::Unique, 1., 0.5, 3),
        ] {
            assert_eq!(r.player_armour_break(), break_mult);
            assert_eq!(r.exposure_effect(), expo);
            for (condition, fact) in [
                (Immobilisation::Pin, Fact::EnemyPinned),
                (Immobilisation::Freeze, Fact::EnemyFrozen),
                (Immobilisation::Electrocute, Fact::EnemyElectrocuted),
            ] {
                for consumed_before in 0..cap {
                    let p = Consumption {
                        condition,
                        consumed_before,
                        additional_allowed: 0,
                    }
                    .preview(Some(r), &[fact])
                    .unwrap();
                    assert_eq!(p.remaining_after, cap - consumed_before - 1);
                    assert_eq!(p.immunity_seconds, u32::from(p.remaining_after == 0));
                }
            }
        }
        let c = Consumption {
            condition: Immobilisation::Pin,
            consumed_before: 3,
            additional_allowed: 1,
        };
        assert_eq!(
            c.preview(Some(EnemyRarity::Unique), &[Fact::EnemyPinned])
                .unwrap()
                .immunity_seconds,
            1
        );
        assert!(c.preview(None, &[Fact::EnemyPinned]).is_err());
        assert!(
            c.preview(Some(EnemyRarity::Rare), &[Fact::EnemyFrozen])
                .is_err()
        );
        assert!(
            c.preview(Some(EnemyRarity::Rare), &[Fact::EnemyPinned])
                .is_err()
        );
    }
}
