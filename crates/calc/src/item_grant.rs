//! Typed utility references for an exact, recorded item skill level.
//! These effects are not hits and never enter direct or repeatable DPS.
use serde_json::Value;
use std::sync::LazyLock;

pub const HEART_OF_ICE: &str = "Metadata/Items/Gem/SkillGemHeartOfIce";
pub const CLASPED_SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
const ACTION: &str = "HeartOfIcePlayer";

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("item-grant-heart-of-ice.json"))
        .expect("pinned item grant data");
    assert_eq!(v["schema"], 1);
    assert_eq!(v["item"], CLASPED_SCEPTRE);
    assert_eq!(v["gem"], HEART_OF_ICE);
    assert_eq!(v["action"], ACTION);
    v
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresenceChill {
    /// Rank at which the reference was requested. No bonus rank is inferred.
    pub recorded_rank: u64,
    pub freeze_threshold_less_percent: u32,
    /// The aura chills as though it dealt this much Cold damage. This is not a hit.
    pub chill_reference_cold: [u32; 2],
}

pub fn heart_of_ice(detail: &Value, rank: u64) -> Option<PresenceChill> {
    if detail["state"] != "released" || !(1..=40).contains(&rank) {
        return None;
    }
    let known = &DATA["ranks"][rank.to_string()];
    let [low, high, threshold] = known.as_array()?.as_slice() else {
        return None;
    };
    let cold = [
        u32::try_from(low.as_u64()?).ok()?,
        u32::try_from(high.as_u64()?).ok()?,
    ];
    let less = u32::try_from(threshold.as_i64()?.checked_neg()?).ok()?;
    let evaluated = crate::catalog_skill::evaluate(detail, rank).ok()?;
    let [action] = evaluated.actions.as_slice() else {
        return None;
    };
    let [part] = action.components.as_slice() else {
        return None;
    };
    if action.id != ACTION
        || !action.has_exact_level
        || !["Aura", "AffectsPresence", "OngoingSkill", "Cold"]
            .into_iter()
            .all(|kind| action.has_type(kind))
        || action.has_type("Hit")
        || !part.damage.is_empty()
        || !part.lines.iter().any(|line| {
            line == &format!("Enemies in your Presence have {less}% less Freeze Threshold")
        })
        || !part.lines.iter().any(|line| {
            line == &format!(
                "Chills enemies in your Presence as though dealing {} to {} Cold damage",
                cold[0], cold[1]
            )
        })
    {
        return None;
    }
    Some(PresenceChill {
        recorded_rank: rank,
        freeze_threshold_less_percent: less,
        chill_reference_cold: cold,
    })
}
