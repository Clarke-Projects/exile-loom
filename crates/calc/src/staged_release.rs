//! An explicitly chosen staged spell hit, distinct from repeatable DPS.
//! No default release stage, total cycle, projectile overlap or ailment.
use crate::catalog_skill::{self, DamageType, IntrinsicDamage};
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("staged-release-data.json"))
        .expect("pinned staged release evidence");
    assert_eq!(v["schema"], 1);
    v
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageOrigin {
    IncludesFirst,
    AfterFirst,
}

#[derive(Clone, Debug)]
pub struct Reference {
    pub exact_action: &'static str,
    pub name: &'static str,
    pub part: &'static str,
    pub rank: u64,
    pub base: [f64; 2],
    pub origin: StageOrigin,
    pub per_stage_more_percent: u8,
    pub max_stages: u8,
    /// Listed action timing unit, not inter-hit or entire release-cycle time.
    pub listed_unit_ms: f64,
    /// Intrinsic critical chance, not applied to the pre-crit range.
    pub base_crit_percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OneRelease {
    pub damage: [f64; 2],
    pub multiplier: f64,
    pub stage: u8,
}

impl Reference {
    pub fn at_stage(&self, stage: u8) -> Option<OneRelease> {
        if !(1..=self.max_stages).contains(&stage) {
            return None;
        }
        let count = match self.origin {
            StageOrigin::IncludesFirst => stage,
            StageOrigin::AfterFirst => stage - 1,
        };
        let multiplier =
            f64::from(100 + u16::from(count) * u16::from(self.per_stage_more_percent)) / 100.;
        Some(OneRelease {
            damage: self.base.map(|n| n * multiplier),
            multiplier,
            stage,
        })
    }
}

pub fn name(gem: &str) -> Option<&'static str> {
    DATA["rows"][gem]["name"].as_str()
}

pub fn reference(gem: &str, detail: &Value, rank: u64) -> Option<Reference> {
    let row = &DATA["rows"][gem];
    let exact_action = row["action"].as_str()?;
    if detail["state"] != "released" || !(1..=40).contains(&rank) {
        return None;
    }
    let skill = catalog_skill::evaluate(detail, rank).ok()?;
    let [action] = skill.actions.as_slice() else {
        return None;
    };
    let cast = row["listed_unit_ms"].as_f64()?;
    if action.id != exact_action
        || !action.has_exact_level
        || !["Channel", "Spell", "Hit", "Area", "Fire"]
            .into_iter()
            .all(|t| action.has_type(t))
        || action.listed_cast_ms != Some(cast)
        || !action
            .always
            .iter()
            .any(|s| Some(s.as_str()) == row["coefficient_line"].as_str())
        || !action
            .always
            .iter()
            .any(|s| Some(s.as_str()) == row["cap_line"].as_str())
    {
        return None;
    }
    let mut parts = action
        .components
        .iter()
        .filter(|part| Some(part.label.as_str()) == row["native_component"].as_str());
    let part = parts.next()?;
    let [
        IntrinsicDamage::Hit {
            element: DamageType::Fire,
            low,
            high,
        },
    ] = part.damage.as_slice()
    else {
        return None;
    };
    let [a, b] = row["ranks"][rank.to_string()].as_array()?.as_slice() else {
        return None;
    };
    if parts.next().is_some() || a.as_f64() != Some(*low) || b.as_f64() != Some(*high) {
        return None;
    }
    Some(Reference {
        exact_action,
        name: row["name"].as_str()?,
        part: row["part"].as_str()?,
        rank,
        base: [*low, *high],
        origin: match row["basis"].as_str()? {
            "including_first" => StageOrigin::IncludesFirst,
            "after_first" => StageOrigin::AfterFirst,
            _ => return None,
        },
        per_stage_more_percent: u8::try_from(row["more_per_stage_pct"].as_u64()?).ok()?,
        max_stages: u8::try_from(row["maximum_stages"].as_u64()?).ok()?,
        listed_unit_ms: cast,
        base_crit_percent: row["crit_hundredths"].as_f64()? / 100.,
    })
}
