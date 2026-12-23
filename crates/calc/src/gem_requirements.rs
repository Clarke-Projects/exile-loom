//! Base gem equip requirements, independent of character class and build.
//! Source: pinned RePoE 1.0.0.4 and PoB2 v0.26.0 (Data/Gems.lua primary
//! granted effect; its literal levelRequirement; CalcTools.lua stat formula).
use serde_json::Value;
use std::sync::LazyLock;

pub const POB_SOURCE: &str =
    "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/v0.26.0/src";
static ROWS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../assets/preview/gem-requirements.json"
    ))
    .expect("pinned player gem requirements")
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Equip<'a> {
    /// 0 means no character level restriction in the pinned source.
    pub character_level: u8,
    /// Strength, Dexterity, Intelligence. Supports have zero individual
    /// requirements; shared support-gem aggregate limits are a separate rule.
    pub attributes: [u8; 3],
    pub primary_effect: &'a str,
}

fn attribute_requirement(level: u8, weight: u8) -> u8 {
    if weight == 0 {
        return 0;
    }
    let raw = (5.0 + (f64::from(level) - 3.0) * 1.7) * (f64::from(weight) / 100.0).powf(0.9);
    let req = raw.round() as i32 + 4;
    if req < 8 { 0 } else { req as u8 }
}

/// Look up the exact recorded *base* gem level, without interpolation or
/// clamping. Corruption-only gem levels, effective levels, item grants,
/// and ascendancy grants are outside this primitive.
pub fn equip(id: &str, base_gem_level: u8) -> Option<Equip<'static>> {
    let (row, support) = if let Some(row) = ROWS["skills"].get(id) {
        (row, false)
    } else {
        (ROWS["supports"].get(id)?, true)
    };
    let min = row[0].as_u64()?;
    let max = row[1].as_u64()?;
    let level = u64::from(base_gem_level);
    if !(min..=max).contains(&level) {
        return None;
    }
    let curve = ROWS["curves"].get(usize::try_from(row[2].as_u64()?).ok()?)?;
    let character_level = u8::try_from(curve[usize::try_from(level - min).ok()?].as_u64()?).ok()?;
    let mut attributes = [0; 3];
    if !support {
        for (i, attr) in attributes.iter_mut().enumerate() {
            let weight = u8::try_from(row[3][i].as_u64()?).ok()?;
            *attr = attribute_requirement(character_level, weight);
        }
    }
    Some(Equip {
        character_level,
        attributes,
        primary_effect: row[4].as_str()?,
    })
}

/// A versioned catalog row supplies its own exact equip requirement ranks.
/// A missing or malformed current row is not substituted with a legacy rank.
pub fn equip_from_detail<'a>(id: &str, detail: &'a Value, level: u8) -> Option<Equip<'a>> {
    let Some(rows) = detail.get("sourceRequirements") else {
        return equip(id, level);
    };
    if u64::from(level) < detail["tier"].as_u64()?
        || u64::from(level) > detail["sourceMaxLevel"].as_u64()?
    {
        return None;
    }
    let row = rows.get(level.to_string())?;
    let character_level = u8::try_from(row["level"].as_u64()?).ok()?;
    let mut attributes = [0; 3];
    for (out, key) in attributes
        .iter_mut()
        .zip(["strength", "dexterity", "intelligence"])
    {
        if let Some(value) = row.get(key) {
            let raw = u8::try_from(value.as_u64()?).ok()?;
            *out = if raw < 8 { 0 } else { raw };
        }
    }
    Some(Equip {
        character_level,
        attributes,
        primary_effect: detail["effects"].get(0)?["id"].as_str()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_source_requirements_override_pinned_historical_rows() {
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        let d = serde_json::json!({"tier":1,"sourceMaxLevel":20,"sourceRequirements":{"20":{"level":91,"strength":87,"intelligence":89}},"effects":[{"id":"EntanglePlayer"}]});
        let e = equip_from_detail(id, &d, 20).unwrap();
        assert_eq!(e.character_level, 91);
        assert_eq!(e.attributes, [87, 0, 89]);
        assert!(equip_from_detail(id, &d, 19).is_none());
        assert_eq!(
            equip_from_detail(id, &serde_json::json!({}), 20)
                .unwrap()
                .character_level,
            90
        );
    }
    #[test]
    fn exact_player_levels_and_hybrid_weights() {
        let entangle = "Metadata/Items/Gem/SkillGemEntangle";
        assert_eq!(
            equip(entangle, 20),
            Some(Equip {
                character_level: 90,
                attributes: [86, 0, 86],
                primary_effect: "EntanglePlayer"
            })
        );
        assert_eq!(equip(entangle, 1).unwrap().attributes, [0; 3]);
        assert!(equip(entangle, 21).is_none());
        let blade = "Metadata/Items/Gems/SkillGemBladePlunge";
        assert!(equip(blade, 4).is_none());
        assert_eq!(
            equip(blade, 5),
            Some(Equip {
                character_level: 14,
                attributes: [17, 17, 0],
                primary_effect: "BladePlungePlayer"
            })
        );
        let spirits = "Metadata/Items/Gem/SkillGemRagingSpirits";
        assert_eq!(
            equip(spirits, 4),
            Some(Equip {
                character_level: 10,
                attributes: [0, 0, 21],
                primary_effect: "RagingSpiritsPlayer"
            })
        );
    }

    #[test]
    fn support_requirements_do_not_invent_individual_stats_or_missing_records() {
        let pierce = "Metadata/Items/Gems/SupportGemPierceTwo";
        assert_eq!(equip(pierce, 1).unwrap().attributes, [0; 3]);
        assert!(equip(pierce, 2).is_none());
        assert!(equip("Metadata/Items/Gem/SkillGemHeartOfIce", 13).is_none());
        assert!(equip("Metadata/Items/Gems/SkillGemBindSpectre", 20).is_none());
        assert!(equip("not-a-real-gem", 1).is_none());
    }

    #[test]
    fn all_exported_exact_rows_cover_their_natural_levels() {
        for (key, count) in [("skills", 290), ("supports", 660)] {
            let rows = ROWS[key].as_object().unwrap();
            assert_eq!(rows.len(), count);
            for (id, row) in rows {
                let min = row[0].as_u64().unwrap() as u8;
                let max = row[1].as_u64().unwrap() as u8;
                let levels = (min..=max)
                    .map(|lv| equip(id, lv).unwrap().character_level)
                    .collect::<Vec<_>>();
                assert!(levels.windows(2).all(|pair| pair[0] <= pair[1]), "{id}");
                assert!(equip(id, min - 1).is_none(), "{id}");
                assert!(equip(id, max + 1).is_none(), "{id}");
            }
        }
    }
}
