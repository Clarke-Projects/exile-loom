//! Shared level-only pools. Attribute, equipment, campaign and recovery effects
//! are deliberately applied by their callers, not bundled into these values.
pub(crate) struct BasePools {
    pub life: i64,
    pub mana: i64,
}

pub(crate) fn base_pools(level: u8) -> Option<BasePools> {
    if !(1..=100).contains(&level) {
        return None;
    }
    let level = i64::from(level);
    Some(BasePools {
        life: 16 + 12 * level,
        mana: 30 + 4 * level,
    })
}

/// Maximum resource modifiers after scoped flat item/campaign contributions
/// have been added to the level-only base pools.
pub(crate) struct MaximumInput {
    pub flat_life: f64,
    pub flat_mana: f64,
    pub strength: i64,
    pub intelligence: i64,
    pub increased_life: f64,
    pub increased_mana: f64,
    pub suppress_intelligence_mana: bool,
    pub mana_from_one_sixth_of_life: bool,
}

pub(crate) fn maximum(input: MaximumInput) -> (f64, f64) {
    let factor = |percent: f64| (1.0 + percent / 100.0).max(0.0);
    let floor = |value: f64| (value + 1e-8).floor().max(0.0);
    let life =
        floor((input.flat_life + input.strength as f64 * 2.0) * factor(input.increased_life));
    let from_intelligence = if input.suppress_intelligence_mana {
        0.0
    } else {
        input.intelligence as f64 * 2.0
    };
    let from_life = if input.mana_from_one_sixth_of_life {
        floor(life / 6.0)
    } else {
        0.0
    };
    let mana =
        floor((input.flat_mana + from_intelligence + from_life) * factor(input.increased_mana));
    (life, mana)
}

#[cfg(test)]
mod tests {
    #[test]
    fn level_only_pools_use_the_same_offsets_at_both_boundaries() {
        use super::base_pools;
        let l1 = base_pools(1).unwrap();
        let l100 = base_pools(100).unwrap();
        assert_eq!((l1.life, l1.mana), (28, 34));
        assert_eq!((l100.life, l100.mana), (1216, 430));
        assert!(base_pools(0).is_none());
        assert!(base_pools(101).is_none());
    }

    #[test]
    fn recorded_life_conversion_and_intelligence_suppression_are_explicit() {
        let mut input = super::MaximumInput {
            flat_life: 736.0,
            flat_mana: 270.0,
            strength: 24,
            intelligence: 24,
            increased_life: 0.0,
            increased_mana: 0.0,
            suppress_intelligence_mana: false,
            mana_from_one_sixth_of_life: true,
        };
        assert_eq!(
            super::maximum(super::MaximumInput { ..input }),
            (784.0, 448.0)
        );
        input.suppress_intelligence_mana = true;
        assert_eq!(
            super::maximum(super::MaximumInput { ..input }),
            (784.0, 400.0)
        );
        input.mana_from_one_sixth_of_life = false;
        assert_eq!(super::maximum(input), (784.0, 270.0));
    }
}
