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
}
