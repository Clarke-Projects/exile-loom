//! Build-independent, level-exact weapon-base contributions. Coefficients and
//! weapon applicability come from pinned PoB2 skill tables selected by exact
//! released RePoE effect IDs. No untested condition, conversion or cadence
//! is used to infer a final hit or encounter DPS.
use super::{Actor, Basis, PHYSICAL_MASTERY, SkillReport, hit, note_sources};
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("weapon-attack-data.json"))
        .expect("pinned weapon attack curves");
    assert_eq!(v["schema"], 1);
    v
});

pub(super) fn curve(id: &str) -> Option<&'static Value> {
    DATA["rows"].get(id).filter(|row| row.is_object())
}

fn active_equip_part(slot: &Value) -> bool {
    matches!(
        slot.as_str(),
        Some(
            "main"
                | "off"
                | "head"
                | "body"
                | "gloves"
                | "boots"
                | "belt"
                | "amulet"
                | "ring1"
                | "ring2"
        )
    )
}

fn equipped_weapon_category(category: &str) -> bool {
    matches!(
        category,
        "Bows"
            | "Crossbows"
            | "Claws"
            | "Daggers"
            | "Flails"
            | "One Hand Axes"
            | "One Hand Maces"
            | "One Hand Swords"
            | "Quarterstaves"
            | "Sceptres"
            | "Spears"
            | "Staves"
            | "Talismans"
            | "Two Hand Axes"
            | "Two Hand Maces"
            | "Two Hand Swords"
            | "Wands"
    )
}

fn attack_level_key(key: &str, types: &[Value]) -> Option<&'static str> {
    let carries = |tag: &str| types.iter().any(|t| t == tag);
    Some(match key {
        "all_skill_gem_level_+" => "all Skills",
        "attack_skill_gem_level_+" => "all Attack Skills",
        "melee_skill_gem_level_+" if carries("Melee") => "all Melee Skills",
        "projectile_skill_gem_level_+" if carries("Projectile") => "all Projectile Skills",
        "physical_skill_gem_level_+" if carries("Physical") => "all Physical Skills",
        _ => return None,
    })
}

pub(super) fn effective_level(
    row: &Value,
    base_level: u64,
    supports: &[String],
    equipment: &[Value],
) -> Result<(u64, Vec<String>, bool), &'static str> {
    let types = row["skill_types"]
        .as_array()
        .ok_or("Missing verified attack skill tags.")?;
    let mut level = base_level;
    let mut notes = Vec::new();
    for item in equipment {
        if item["catalog_base_units"] != true || !active_equip_part(&item["slot"]) {
            continue;
        }
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for (field, label) in [
            ("craft_stats", "checked ordinary roll"),
            ("fixed_implicit_stats", "fixed base implicit"),
        ] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for stat in item[field].as_array().into_iter().flatten() {
                if let (Some(kind), Some(amount)) = (
                    stat[0]
                        .as_str()
                        .and_then(|key| attack_level_key(key, types)),
                    stat[1].as_u64().filter(|n| (1..=20).contains(n)),
                ) {
                    level = level
                        .checked_add(amount)
                        .ok_or("Attack gem level overflow.")?;
                    notes.push(format!("{name}: +{amount} to Level of {kind} · {label}."));
                }
            }
        }
    }
    let mastery = types.iter().any(|t| t == "Physical")
        && supports.iter().any(|support| support == PHYSICAL_MASTERY);
    if mastery {
        level = level.checked_add(1).ok_or("Attack gem level overflow.")?;
        notes.push("Physical Mastery: +1 to the supported Physical skill's level.".into());
    }
    if !(1..=40).contains(&level) {
        return Err("The effective attack level is outside its checked curve (up to level 40).");
    }
    Ok((level, notes, mastery))
}

fn base_physical_range(item: &Value) -> Option<[u64; 2]> {
    let p = &item["properties"];
    let min = p["physical_damage_min"].as_u64()?;
    let max = p["physical_damage_max"].as_u64()?;
    (min <= max && (1..=10_000).contains(&max)).then_some([min, max])
}

/// Independent PoB2 v0.26.0 Item.lua weapon projection: add local flat
/// rolls before local increased Physical Damage, then round the weapon.
fn local_physical_range(
    item: &Value,
    base: [u64; 2],
) -> Result<([f64; 2], Vec<String>), &'static str> {
    let mut flat = [0., 0.];
    let mut increased = 0.;
    let mut sources = Vec::new();
    for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
        if field == "craft_stats" && item["craft_exact"] != true {
            continue;
        }
        for stat in item[field].as_array().into_iter().flatten() {
            let (Some(key), Some(n)) = (stat[0].as_str(), stat[1].as_f64()) else {
                continue;
            };
            if !(-1000. ..=10000.).contains(&n) {
                continue;
            }
            match key {
                "local_minimum_added_physical_damage" => flat[0] += n,
                "local_maximum_added_physical_damage" => flat[1] += n,
                "local_physical_damage_+%" => increased += n,
                _ => continue,
            }
            sources.push(format!(
                "{}: {key} {n} · exact local roll.",
                item["name"].as_str().unwrap_or("Equipped weapon")
            ));
        }
    }
    let factor = (1. + increased / 100.).max(0.);
    let [low, high] = [0, 1].map(|i| ((base[i] as f64 + flat[i]).max(0.) * factor).round());
    if low > high {
        return Err("Checked local weapon rolls produce an invalid Physical range.");
    }
    Ok(([low, high], sources))
}

fn percentage(bps: u64) -> String {
    if bps.is_multiple_of(100) {
        format!("{}%", bps / 100)
    } else {
        format!("{}.{:02}%", bps / 100, bps % 100)
    }
}

pub(super) fn evaluate(
    row: &'static Value,
    base_level: u64,
    supports: &[String],
    main: Option<&Value>,
    equipment: &[Value],
) -> Result<SkillReport, &'static str> {
    evaluate_with_multiplier(row, base_level, supports, main, equipment, 1.0)
}

pub(super) fn evaluate_with_multiplier(
    row: &'static Value,
    base_level: u64,
    supports: &[String],
    main: Option<&Value>,
    equipment: &[Value],
    physical_attack_multiplier: f64,
) -> Result<SkillReport, &'static str> {
    let (level, sources, mastery) = effective_level(row, base_level, supports, equipment)?;
    evaluate_with_rank(
        row,
        level,
        sources,
        supports,
        if mastery { &[PHYSICAL_MASTERY] } else { &[] },
        main,
        equipment,
        1.0,
        physical_attack_multiplier,
    )
}

/// Consume an already projected effective level from shared active-set inputs.
/// Type-specific Physical increases must not scale converted components;
/// only the independent untyped/Attack multiplier applies there.
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_with_rank(
    row: &'static Value,
    level: u64,
    mut sources: Vec<String>,
    supports: &[String],
    modeled_supports: &[&str],
    main: Option<&Value>,
    equipment: &[Value],
    attack_wide_multiplier: f64,
    physical_attack_multiplier: f64,
) -> Result<SkillReport, &'static str> {
    if !(1..=40).contains(&level) {
        return Err("The effective attack level is outside its checked curve (up to level 40).");
    }
    if [attack_wide_multiplier, physical_attack_multiplier]
        .into_iter()
        .any(|m| !(0.0..=100.0).contains(&m))
    {
        return Err("Invalid scoped attack multiplier.");
    }
    if equipment.iter().any(|item| {
        item["slot"] == "off"
            && item["category"]
                .as_str()
                .is_some_and(equipped_weapon_category)
    }) {
        return Err("Dual-wield attack contributions are not modeled for this skill.");
    }
    let weapon_hint = row["weapon_hint"]
        .as_str()
        .ok_or("Missing attack weapon requirements.")?;
    let eligible = row["weapon_categories"]
        .as_array()
        .ok_or("Missing attack weapon categories.")?;
    let weapon = main
        .filter(|item| {
            item["slot"] == "main"
                && item["catalog_base_units"] == true
                && item["category"].is_string()
                && eligible.iter().any(|cat| cat == &item["category"])
        })
        .ok_or(weapon_hint)?;
    let [base_min, base_max] = base_physical_range(weapon)
        .ok_or("The selected weapon has no verified base Physical hit range.")?;
    let weapon_name = weapon["name"].as_str().unwrap_or("Equipped weapon");
    let name = row["name"]
        .as_str()
        .ok_or("Missing verified attack name.")?;
    let effect = row["effect_id"]
        .as_str()
        .ok_or("Missing verified attack effect ID.")?;
    let file = row["file"].as_str().ok_or("Missing attack source file.")?;
    let checksum = DATA["pob_sha256"][file]
        .as_str()
        .ok_or("Missing attack source checksum.")?;
    sources.push(format!(
        "Pinned PoB2 v0.26.0 · {file} · {effect} · SHA-256 {checksum}."
    ));
    sources.push(format!(
        "{weapon_name}: {base_min}–{base_max} verified base Physical weapon damage."
    ));
    let ([weapon_min, weapon_max], local_sources) =
        local_physical_range(weapon, [base_min, base_max])?;
    if !local_sources.is_empty() {
        sources.extend(local_sources);
        sources.push(format!("{weapon_name}: {weapon_min}–{weapon_max} Physical weapon subtotal after checked local rolls (quality not modeled)."));
        sources.push("Local roll ordering: pinned PoB2 v0.26.0, src/Classes/Item.lua, weaponData Physical calculation.".into());
    }
    if attack_wide_multiplier != 1.0 || physical_attack_multiplier != 1.0 {
        sources.push(format!(
            "Reviewed additive modifiers before rounding: converted weapon-base references ×{attack_wide_multiplier:.2}; non-converting Physical components ×{physical_attack_multiplier:.2}."
        ));
    }
    let mut parts = Vec::new();
    let mut omitted = row["omitted_parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    for source in row["parts"].as_array().into_iter().flatten() {
        let Some(label) = source["label"].as_str() else {
            continue;
        };
        let Some(bps) = source["levels_bps"]
            .get((level - 1) as usize)
            .and_then(Value::as_u64)
            .filter(|n| (1..=1_000_000).contains(n))
        else {
            omitted.push(label);
            continue;
        };
        let conversion = source["converts_damage"].as_bool().unwrap_or(true);
        let multiplier = if conversion {
            attack_wide_multiplier
        } else {
            physical_attack_multiplier
        };
        let from_base = |base: f64| {
            let value = base * bps as f64 / 10000. * multiplier;
            (value + 8.0 * f64::EPSILON * value.abs().max(1.0)).round()
        };
        let (low, high) = (from_base(weapon_min), from_base(weapon_max));
        let mut part = hit(
            format!("{label} · weapon-base hit"),
            low,
            high,
            Some((low + high) / 2.),
        );
        part.kind = Basis::DraftSubtotal;
        part.note = Some(format!(
            "{} × verified Physical weapon subtotal{}; unverified rolls, quality, crit and mitigation omitted. This component is separate; its activation or overlap is not assumed.",
            percentage(bps),
            if conversion {
                " before its intrinsic conversion (no Physical-only bonus applied)"
            } else {
                ""
            },
        ));
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("No checked weapon-hit component is available at this effective attack level.");
    }
    if !omitted.is_empty() {
        sources.push(format!(
            "Other catalog components not modeled as weapon hits: {}.",
            omitted.join(", ")
        ));
    }
    let mut r = SkillReport {
        group_id: String::new(),
        name: name.into(),
        actor: Actor::Player,
        effective_level: level,
        count: None,
        parts,
        sources,
    };
    note_sources(&mut r, supports, modeled_supports);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const RAKE: &str = "Metadata/Items/Gem/SkillGemRake";
    #[test]
    fn exact_local_flat_and_percent_rolls_are_ordered_and_slot_scoped() {
        let weapon = json!({"name":"Test spear","craft_exact":true,
            "fixed_implicit_stats":[["local_physical_damage_+%",20]],
            "craft_stats":[["local_minimum_added_physical_damage",5],
                ["local_maximum_added_physical_damage",10],["local_physical_damage_+%",30],
                ["physical_damage_+%",999]]});
        let (range, sources) = local_physical_range(&weapon, [25, 40]).unwrap();
        assert_eq!(range, [45., 75.]);
        assert_eq!(sources.len(), 4);
        let mut unverified = weapon;
        unverified["craft_exact"] = json!(false);
        assert_eq!(
            local_physical_range(&unverified, [25, 40]).unwrap().0,
            [30., 48.]
        );
    }

    #[test]
    fn exact_spear_attack_uses_active_weapon_and_tagged_skill_levels() {
        let spear = json!({"id":"Metadata/Items/Weapons/OneHandWeapons/Spears/FourSpear1",
            "name":"Test spear","slot":"main","category":"Spears","catalog_base_units":true,
            "properties":{"physical_damage_min":12,"physical_damage_max":20},
            "craft_exact":true, "craft_stats":[["attack_skill_gem_level_+",1,"Verified attack level"],
                ["spell_skill_gem_level_+",4,"Ignored: spell levels"],["projectile_skill_gem_level_+",2,"Ignored: projectile levels"]]});
        let support = [PHYSICAL_MASTERY.into()];
        let r = super::super::draft_from_equipment(
            RAKE,
            Some(19),
            &support,
            None,
            std::slice::from_ref(&spear),
        )
        .unwrap();
        assert_eq!(r.effective_level, 21);
        assert!(
            r.sources
                .iter()
                .any(|s| s.contains("Level of all Attack Skills"))
        );
        assert!(r.sources.iter().any(|s| s.contains("Physical Mastery: +1")));
        assert!(r.parts[0].dps.is_none());
        let mut set_ii = spear.clone();
        set_ii["category"] = "One Hand Maces".into();
        assert!(
            super::super::draft_from_equipment(RAKE, Some(19), &support, None, &[set_ii])
                .unwrap_err()
                .contains("Spears")
        );
        let mut off = spear.clone();
        off["slot"] = "off".into();
        assert!(
            super::super::draft_from_equipment(RAKE, Some(19), &[], None, &[spear, off])
                .unwrap_err()
                .contains("Dual-wield")
        );
    }

    #[test]
    fn categories_and_component_provenance_match_pinned_sources() {
        const MOLTEN: &str = "Metadata/Items/Gem/SkillGemMoltenBlast";
        const GAS_ARROW: &str = "Metadata/Items/Gem/SkillGemGasArrow";
        let mace = json!({"name":"Test mace","slot":"main","category":"Two Hand Maces","catalog_base_units":true,
            "properties":{"physical_damage_min":40,"physical_damage_max":70}});
        let molten =
            super::super::draft_from_equipment(MOLTEN, Some(20), &[], None, &[mace]).unwrap();
        assert_eq!(molten.parts.len(), 2);
        for part in &molten.parts {
            assert_eq!((part.minimum, part.maximum, part.dps), (106., 186., None));
            assert!(
                part.note
                    .as_deref()
                    .unwrap()
                    .contains("before its intrinsic conversion")
            );
        }
        let bow = json!({"name":"Test bow","slot":"main","category":"Bows","catalog_base_units":true,
            "properties":{"physical_damage_min":20,"physical_damage_max":30}});
        let gas =
            super::super::draft_from_equipment(GAS_ARROW, Some(20), &[], None, &[bow]).unwrap();
        assert_eq!(gas.parts.len(), 2);
        assert!(
            gas.parts
                .iter()
                .any(|p| p.name.starts_with("Explosion") && p.minimum == 175.)
        );
        assert!(
            gas.parts
                .iter()
                .all(|p| !p.name.contains("Cloud") && p.dps.is_none())
        );
        assert!(
            gas.sources
                .iter()
                .any(|s| s.contains("not modeled as weapon hits: Gas Cloud"))
        );
    }

    #[test]
    fn reviewed_attack_multiplier_applies_before_display_rounding() {
        let spear = json!({"name":"Tiny spear probe","slot":"main","category":"Spears","catalog_base_units":true,
            "properties":{"physical_damage_min":1,"physical_damage_max":20}});
        let rake = curve(RAKE).unwrap();
        let base = evaluate(rake, 20, &[], Some(&spear), &[]).unwrap();
        let adjusted = evaluate_with_multiplier(rake, 20, &[], Some(&spear), &[], 1.3).unwrap();
        assert_eq!((base.parts[0].minimum, base.parts[0].maximum), (2., 36.));
        assert_eq!(
            (adjusted.parts[0].minimum, adjusted.parts[0].maximum),
            (2., 47.)
        );
        assert!(
            adjusted
                .sources
                .iter()
                .any(|s| s.contains("non-converting Physical components ×1.30"))
        );
        assert!(evaluate_with_multiplier(rake, 20, &[], Some(&spear), &[], f64::NAN).is_err());
    }

    #[test]
    fn precomputed_rank_does_not_double_count_levels_and_converted_hits_skip_physical_only() {
        let mace = json!({"name":"Test mace","slot":"main","category":"Two Hand Maces","catalog_base_units":true,
            "properties":{"physical_damage_min":40,"physical_damage_max":70},
            "craft_exact":true, "craft_stats":[["attack_skill_gem_level_+",4,"already considered"]]});
        let molten = curve("Metadata/Items/Gem/SkillGemMoltenBlast").unwrap();
        let plain = evaluate(molten, 20, &[], Some(&mace), &[]).unwrap();
        let adjusted = evaluate_with_rank(
            molten,
            20,
            vec!["caller rank source".into()],
            &[],
            &[],
            Some(&mace),
            std::slice::from_ref(&mace),
            1.2,
            1.5,
        )
        .unwrap();
        assert_eq!(adjusted.effective_level, 20);
        for (reference, supported) in plain.parts.iter().zip(&adjusted.parts) {
            assert_eq!(supported.minimum, 127.); // 40 × 2.65 × 1.2, excludes Physical-only
            assert_eq!(reference.minimum, 106.);
            assert!(
                supported
                    .note
                    .as_deref()
                    .unwrap()
                    .contains("no Physical-only bonus")
            );
        }
        assert!(adjusted.sources.iter().any(|s| s == "caller rank source"));
    }

    #[test]
    fn coverage_conservatively_skips_unsupported_attack_contexts() {
        let rows = DATA["rows"].as_object().unwrap();
        assert!(rows.len() >= 100);
        assert!(
            rows.values()
                .filter(|r| r["parts"].as_array().unwrap().len() > 1)
                .count()
                >= 20
        );
        for unsupported in [
            "Metadata/Items/Gems/SkillGemBleedingConcoction",
            "Metadata/Items/Gems/SkillGemLunarAssault",
        ] {
            assert!(curve(unsupported).is_none());
        }
    }
}
