//! Build-independent, level-exact weapon-base contributions. Coefficients and
//! weapon applicability come from pinned PoB2 skill tables selected by exact
//! released RePoE effect IDs. No untested condition, conversion or cadence
//! is used to infer a final hit or encounter DPS.
use super::{Actor, Basis, PHYSICAL_MASTERY, SkillReport, hit, note_sources};
use crate::skill_modifiers::DamageType;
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

pub(super) fn equipped_weapon_category(category: &str) -> bool {
    use loadout::GearClass;
    matches!(
        GearClass::from_base_category(category),
        Some(
            GearClass::OneHandWeapon
                | GearClass::PairedMelee(_)
                | GearClass::TwoHandWeapon
                | GearClass::Bow
        )
    )
}

fn attack_level_key(key: &str, types: &[Value]) -> Option<String> {
    // These are exact attack skill types from the pinned curve. No match on
    // prose or on a weapon merely looking like a tagged skill.
    let carries = |tag: &str| {
        tag == "attack"
            || types.iter().any(|t| {
                t.as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(tag))
            })
    };
    if !crate::skill_system::stat_applies(key, carries) {
        return None;
    }
    let label = match key {
        "all_skill_gem_level_+" => "all Skills".to_owned(),
        "attack_skill_gem_level_+" => "all Attack Skills".to_owned(),
        "melee_skill_gem_level_+" => "all Melee Skills".to_owned(),
        "projectile_skill_gem_level_+" => "all Projectile Skills".to_owned(),
        "physical_skill_gem_level_+" => "all Physical Skills".to_owned(),
        _ => format!(
            "{} skill gems",
            key.strip_suffix("_skill_gem_level_+")
                .unwrap_or(key)
                .replace('_', " ")
        ),
    };
    Some(label)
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
            ("socket_stats", "checked socket"),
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

pub(super) fn base_physical_range(item: &Value) -> Option<[u64; 2]> {
    let p = &item["properties"];
    let min = p["physical_damage_min"].as_u64()?;
    let max = p["physical_damage_max"].as_u64()?;
    (min <= max && (1..=10_000).contains(&max)).then_some([min, max])
}

/// Independent PoB2 v0.26.0 Item.lua weapon projection: add local flat
/// rolls before local increased Physical Damage, then round the weapon.
pub(super) fn local_physical_range(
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

pub(super) fn percentage(bps: u64) -> String {
    if bps.is_multiple_of(100) {
        format!("{}%", bps / 100)
    } else {
        format!("{}.{:02}%", bps / 100, bps % 100)
    }
}

#[derive(Clone, Copy)]
pub(super) struct AttackScaling {
    pub untyped: f64,
    pub typed: [f64; 5],
    pub gains: crate::skill_modifiers::GainMatrix,
}

impl AttackScaling {
    pub(super) fn from_inputs(
        passives: &crate::skill_modifiers::HitModifiers,
        equipment: &[Value],
        verified_melee_area: bool,
    ) -> (Self, Vec<String>) {
        use DamageType::{Chaos, Cold, Fire, Lightning, Physical};
        let (mut wide, scoped_sources) = if verified_melee_area {
            passives.primary_melee_area_attack_effects()
        } else {
            (0., &[][..])
        };
        let mut elemental = 0.;
        let mut typed = [0.; 5];
        let mut notes = scoped_sources.to_vec();
        let mut gains = passives.gains();
        for item in equipment
            .iter()
            .filter(|item| item["catalog_base_units"] == true && active_equip_part(&item["slot"]))
        {
            for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
                if field == "craft_stats" && item["craft_exact"] != true {
                    continue;
                }
                for stat in item[field].as_array().into_iter().flatten() {
                    let (Some(key), Some(n)) = (
                        stat[0].as_str(),
                        stat[1].as_f64().filter(|n| (-1000. ..=10000.).contains(n)),
                    ) else {
                        continue;
                    };
                    let gain_destination = match key {
                        "non_skill_base_all_damage_%_to_gain_as_cold" => Some(Cold),
                        "non_skill_base_all_damage_%_to_gain_as_physical" => Some(Physical),
                        _ => None,
                    };
                    if let Some(destination) = gain_destination {
                        if n >= 0. {
                            gains.add(None, destination, n);
                            notes.push(format!(
                                "{}: {key} {n} · exact global extra-damage input.",
                                item["name"].as_str().unwrap_or("Equipment")
                            ));
                        }
                        continue;
                    }
                    let dest = match key {
                        "attack_damage_+%" | "damage_+%" => &mut wide,
                        "elemental_damage_+%" | "elemental_damage_with_attack_skills_+%" => {
                            &mut elemental
                        }
                        "physical_damage_+%" => &mut typed[Physical as usize],
                        "fire_damage_+%" => &mut typed[Fire as usize],
                        "cold_damage_+%" => &mut typed[Cold as usize],
                        "lightning_damage_+%" => &mut typed[Lightning as usize],
                        "chaos_damage_+%" => &mut typed[Chaos as usize],
                        _ => continue,
                    };
                    *dest += n;
                    notes.push(format!(
                        "{}: {key} {n} · exact equipped attack modifier.",
                        item["name"].as_str().unwrap_or("Equipped item")
                    ));
                }
            }
        }
        let typed = DamageType::ALL.map(|ty| {
            let elemental = if matches!(ty, Fire | Cold | Lightning) {
                elemental
            } else {
                0.
            };
            passives.typed_attack_multiplier(ty, wide + typed[ty as usize] + elemental)
        });
        (
            Self {
                untyped: passives.attack_wide_multiplier_with(wide),
                typed,
                gains,
            },
            notes,
        )
    }

    fn legacy(untyped: f64, physical: f64) -> Self {
        Self {
            untyped,
            typed: [physical, untyped, untyped, untyped, untyped],
            gains: Default::default(),
        }
    }

    pub(super) fn modified(self) -> bool {
        self.untyped != 1. || self.typed.into_iter().any(|n| n != 1.) || self.gains.nonzero()
    }
}

pub(super) fn conversion_shares(source: &Value) -> Option<[u64; 5]> {
    let source = source["physical_conversion_bps"].as_object()?;
    let elements = ["fire", "cold", "lightning", "chaos"];
    let mut shares = [10_000u64, 0, 0, 0, 0];
    for (name, value) in source {
        let index = elements.iter().position(|element| element == name)?;
        let bps = value.as_u64().filter(|n| *n > 0)?;
        shares[0] = shares[0].checked_sub(bps)?;
        shares[index + 1] = bps;
    }
    Some(shares)
}

/// Current-source physical weapon contribution. Each stat set's exact
/// damage multiplier and intrinsic conversion are used at the recorded
/// effective rank. No compiled legacy attack curve or other skill ID is
/// consulted. Dual-wield, proxy and unsupported converted weapon bases are
/// outside this initial verified contribution.
pub(crate) fn evaluate_versioned(
    skill_id: &str,
    input: &crate::skill_system::Input<'_>,
    rank: &crate::skill_system::SkillRank,
) -> Result<SkillReport, &'static str> {
    use crate::catalog_skill::{self, Activity};
    let catalog = catalog_skill::evaluate(input.detail, rank.effective)?;
    let mut actions = catalog.actions.iter().filter(|a| {
        a.activity == Activity::Attack
            && a.has_type("Hit")
            && a.has_exact_level
            && !a.has_type("Minion")
            && !a.has_type("MinionSkill")
    });
    let action = actions
        .next()
        .ok_or("No exact direct current-source weapon action.")?;
    if actions.next().is_some() {
        return Err("Multiple direct attacks must be evaluated separately.");
    }
    let gear = input.equipment.wearer_rows();
    let main = gear
        .iter()
        .find(|r| r["slot"] == "main" && r["catalog_base_units"] == true)
        .ok_or("Select a verified main-hand weapon in the active set.")?;
    if gear
        .iter()
        .any(|r| r["slot"] == "off" && r["category"].as_str().is_some_and(equipped_weapon_category))
    {
        return Err("Current-source dual-wield contribution requires separate hand ownership.");
    }
    let class = main["source_item_class"]
        .as_str()
        .ok_or("Current source weapon class is not verified.")?;
    if !action.weapon_restrictions.iter().any(|r| r == class) {
        return Err("The selected weapon is outside the current action restrictions.");
    }
    let range =
        base_physical_range(main).ok_or("Selected weapon has no verified Physical hit range.")?;
    let (base, local_sources) = local_physical_range(main, range)?;
    let (scaling, gear_sources) = AttackScaling::from_inputs(
        input.passives,
        gear,
        action.has_type("Melee") && action.has_type("Area"),
    );
    if scaling.typed.iter().any(|n| !(0. ..=100.).contains(n)) {
        return Err("Invalid current attack multiplier.");
    }
    let mut parts = vec![];
    let mut omitted = vec![];
    for component in &action.components {
        let Some(coefficient) = component
            .source_weapon_damage_percent
            .filter(|n| *n > 0 && *n <= 100_000)
        else {
            continue;
        };
        if component.source_stat_set_id.is_none() {
            continue;
        }
        let mut shares = [10_000u64, 0, 0, 0, 0];
        let mut unknown = false;
        for (id, value) in &component.source_stats {
            if let Some(element) =
                id.strip_prefix("active_skill_base_physical_damage_%_to_convert_to_")
            {
                let Some(i) = ["fire", "cold", "lightning", "chaos"]
                    .iter()
                    .position(|v| *v == element)
                else {
                    unknown = true;
                    break;
                };
                let Ok(percent) = u64::try_from(*value) else {
                    unknown = true;
                    break;
                };
                let Some(bps) = percent.checked_mul(100).filter(|v| *v <= 10_000) else {
                    unknown = true;
                    break;
                };
                let Some(left) = shares[0].checked_sub(bps) else {
                    unknown = true;
                    break;
                };
                shares[0] = left;
                shares[i + 1] = bps;
            }
        }
        if unknown {
            omitted.push(component.label.clone());
            continue;
        }
        let basis = super::PlayerHitBasis {
            base: base.map(|v| v * coefficient as f64 / 100.),
            converted: shares.map(|v| v as f64 / 10_000.),
            gains: scaling.gains,
            increased: scaling.typed,
            more: [1.; 5],
            maximum_only: [1.; 5],
            attack_shares: Some(shares),
            crit_increase_from_base100: None,
        };
        let damage = basis.project(0.);
        let [lo, hi] = super::total_typed(&damage);
        if !lo.is_finite() || !hi.is_finite() || lo < 0. || hi < lo {
            return Err("Invalid current weapon hit.");
        }
        let mut part = hit(
            format!("{} · weapon-base hit", component.label),
            lo,
            hi,
            Some((lo + hi) / 2.),
        );
        part.kind = Basis::DraftSubtotal;
        part.hit_basis = Some(basis);
        part.typed_damage = damage;
        part.note = Some(format!(
            "{coefficient}% of exact Physical weapon contribution at selected source rank. Intrinsic conversion, checked local rolls and scoped gear/passive scaling; extra weapon elements, unsupported support effects, crit, conditions and mitigation excluded. Distinct actions are not summed."
        ));
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("No exact current-source weapon coefficient is available.");
    }
    let mut sources = rank.sources.clone();
    sources.extend(local_sources);
    sources.extend(gear_sources);
    sources.push(format!(
        "Exact current source stat sets for {} at effective level {}.",
        action.id, rank.effective
    ));
    for label in omitted {
        sources.push(format!("Unmodeled intrinsic conversion in {label}."));
    }
    for l in input.links.into_iter().flatten() {
        if !rank.applied_supports.iter().any(|id| id == l.id) {
            sources.push(format!(
                "Linked support {}: hit effects not included in this weapon-base subtotal.",
                l.name
            ));
        }
    }
    Ok(SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: skill_id.into(),
        name: action.name.clone(),
        actor: Actor::Player,
        effective_level: rank.effective,
        count: None,
        repeatable: None,
        parts,
        sources,
    })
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
        AttackScaling::legacy(1.0, physical_attack_multiplier),
    )
}

/// Consume an already projected effective level from shared active-set inputs.
/// Intrinsic conversion precedes destination-type scaling: the retained
/// Physical share still uses Physical increases; converted shares use their own type.
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_with_rank(
    row: &'static Value,
    level: u64,
    sources: Vec<String>,
    supports: &[String],
    modeled_supports: &[&str],
    main: Option<&Value>,
    equipment: &[Value],
    scaling: AttackScaling,
) -> Result<SkillReport, &'static str> {
    evaluate_with_rank_and_stage(
        row,
        level,
        sources,
        supports,
        modeled_supports,
        main,
        equipment,
        scaling,
        1.,
    )
}

/// Explicit stage applies to the unrounded skill hit, not the rounded weapon-local result or a displayed subtotal.
#[allow(clippy::too_many_arguments)]
fn evaluate_with_rank_and_stage(
    row: &'static Value,
    level: u64,
    mut sources: Vec<String>,
    supports: &[String],
    modeled_supports: &[&str],
    main: Option<&Value>,
    equipment: &[Value],
    scaling: AttackScaling,
    stage_multiplier: f64,
) -> Result<SkillReport, &'static str> {
    if !(1..=40).contains(&level) {
        return Err("The effective attack level is outside its checked curve (up to level 40).");
    }
    if std::iter::once(scaling.untyped)
        .chain(scaling.typed)
        .any(|m| !(0.0..=100.0).contains(&m))
    {
        return Err("Invalid scoped attack multiplier.");
    }
    let mut offhands = equipment.iter().filter(|item| {
        item["slot"] == "off"
            && item["category"]
                .as_str()
                .is_some_and(equipped_weapon_category)
    });
    let offhand = offhands.next();
    if offhands.next().is_some() {
        return Err("Duplicate off-hand weapon in the active set.");
    }
    let weapon_hint = row["weapon_hint"]
        .as_str()
        .ok_or("Missing attack weapon requirements.")?;
    if row["requires_dual_wield"] == true && offhand.is_none() {
        return Err(weapon_hint);
    }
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
    let ammunition = row["ammunition_load_effect_id"].as_str();
    if let Some(loader) = ammunition {
        sources.push(format!(
            "Loaded Crossbow shot ({effect}), not the ammo action ({loader}). Each hit component is shown separately. Reloads, clip size, shot timing, conditions and impacts are not combined into DPS."
        ));
    }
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
    let offhand_range = if let Some(off) = offhand {
        let category = |row: &Value| {
            row["category"]
                .as_str()
                .and_then(loadout::GearClass::from_base_category)
        };
        let off_class = category(off);
        if off["catalog_base_units"] != true
            || !matches!(off_class, Some(loadout::GearClass::PairedMelee(_)))
            || off_class != category(weapon)
            || !eligible.contains(&off["category"])
        {
            return Err(
                "Dual-wield attack requires two verified eligible weapons of the same one-handed melee class.",
            );
        }
        let base = base_physical_range(off)
            .ok_or("The off hand has no verified base Physical hit range.")?;
        let (range, notes) = local_physical_range(off, base)?;
        sources.push(format!(
            "Off hand · {}: {}–{} Physical weapon subtotal.",
            off["name"].as_str().unwrap_or("Equipped weapon"),
            range[0],
            range[1]
        ));
        sources.extend(notes);
        Some(range)
    } else {
        None
    };
    if scaling.modified() {
        sources.push(format!(
            "Reviewed attack increases: untyped ×{:.2}; non-converting Physical components ×{:.2}; Fire ×{:.2}; Cold ×{:.2}; Lightning ×{:.2}; Chaos ×{:.2}. Type-specific modifiers are applied only after a verified conversion.",
            scaling.untyped, scaling.typed[0], scaling.typed[1], scaling.typed[2], scaling.typed[3], scaling.typed[4],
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
            .filter(|n| {
                (1..=if ammunition.is_some() {
                    2_000_000
                } else {
                    1_000_000
                })
                    .contains(n)
            })
        else {
            omitted.push(label);
            continue;
        };
        if source["client_verified_ranks"]
            .as_array()
            .is_some_and(|ranks| ranks.iter().any(|rank| rank.as_u64() == Some(level)))
        {
            sources.push(format!("{effect} · {label} · rank {level}: exact client build 27491293 neutral BaseMultiplier 0, 100% weapon damage; full 40-rank vector independently checked."));
        }
        let conversion = source["converts_damage"].as_bool().unwrap_or(true);
        let split = conversion_shares(source)
            .or_else(|| (!conversion && scaling.gains.nonzero()).then_some([10_000, 0, 0, 0, 0]));
        let multiplier = if conversion {
            scaling.untyped
        } else {
            scaling.typed[0]
        };
        let penalty_bps = if offhand_range.is_some() {
            let Some(bps) = source["dual_each_hand_bps"]
                .as_u64()
                .filter(|bps| *bps <= 20_000)
            else {
                omitted.push(label);
                continue;
            };
            bps
        } else {
            10_000
        };
        let round = |value: f64| (value + 8.0 * f64::EPSILON * value.abs().max(1.0)).round();
        let base_hit =
            |base: f64| base * bps as f64 / 10000. * penalty_bps as f64 / 10000. * stage_multiplier;
        let mut add_part = |hand, [lo, hi]: [f64; 2]| {
            let scored = split.map(|shares| {
                let converted = shares.map(|n| n as f64 / 10000.);
                let fractions = scaling.gains.after_conversion(converted);
                std::array::from_fn::<_, 5, _>(|i| {
                    [lo, hi].map(|base| round(base_hit(base) * fractions[i] * scaling.typed[i]))
                })
            });
            let [low, high] = scored.map_or_else(
                || [lo, hi].map(|base| round(base_hit(base) * multiplier)),
                |ranges| {
                    ranges
                        .into_iter()
                        .fold([0., 0.], |[lo, hi], [a, b]| [lo + a, hi + b])
                },
            );
            let mut part = hit(
                format!("{label}{hand} · weapon-base hit"),
                low,
                high,
                Some((low + high) / 2.),
            );
            part.kind = Basis::DraftSubtotal;
            let behaviour = if offhand_range.is_some() {
                format!(
                    " Both-hand stat set: {} of each weapon's contribution; shown per hand, not a combined total.",
                    percentage(penalty_bps)
                )
            } else {
                String::new()
            };
            let scope = if let Some((shares, ranges)) = split.zip(scored) {
                part.typed_damage = (0..5)
                    .filter(|i| shares[*i] > 0 || ranges[*i][1] > 0.)
                    .map(|i| super::TypedDamage {
                        kind: DamageType::ALL[i],
                        share_bps: (shares[i] > 0).then_some(shares[i]),
                        bounds: ranges[i],
                    })
                    .collect();
                part.hit_basis = Some(super::PlayerHitBasis {
                    base: [lo, hi].map(base_hit),
                    converted: shares.map(|n| n as f64 / 10000.),
                    gains: scaling.gains,
                    increased: scaling.typed,
                    more: [1.; 5],
                    maximum_only: [1.; 5],
                    attack_shares: Some(shares),
                    crit_increase_from_base100: None,
                });
                let contributions = part
                    .typed_damage
                    .iter()
                    .map(|d| {
                        format!(
                            "{} {} ({}–{})",
                            d.share_bps
                                .map(percentage)
                                .unwrap_or_else(|| "gained".into()),
                            d.kind.label(),
                            d.bounds[0],
                            d.bounds[1]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if scaling.gains.nonzero() {
                    format!(
                        "; intrinsic base shares and hit ranges including verified gains from converted base: {contributions}"
                    )
                } else {
                    format!("; verified intrinsic type split: {contributions}")
                }
            } else if conversion {
                if scaling.gains.nonzero() {
                    " before unverified conversion; only untyped/Attack increases applied; gain-as-extra unresolved without converted base shares".into()
                } else {
                    " before any unverified type conversion; only untyped/Attack increases applied"
                        .into()
                }
            } else {
                part.typed_damage = vec![super::TypedDamage {
                    kind: DamageType::Physical,
                    share_bps: Some(10_000),
                    bounds: [low, high],
                }];
                String::new()
            };
            part.note = Some(format!(
                "{} × verified Physical weapon subtotal{scope}; unverified rolls, quality, crit and mitigation omitted. This component is separate; its activation or overlap is not assumed.{behaviour}",
                percentage(bps),
            ));
            parts.push(part);
        };
        if let Some(off) = offhand_range {
            add_part(" · Main hand", [weapon_min, weapon_max]);
            add_part(" · Off hand", off);
        } else {
            add_part("", [weapon_min, weapon_max]);
        }
    }
    if parts.is_empty() {
        return Err(if offhand_range.is_some() {
            "Dual-wield attack contributions are not modeled for this skill and level."
        } else {
            "No checked weapon-hit component is available at this effective attack level."
        });
    }
    if !omitted.is_empty() {
        sources.push(format!(
            "Other catalog components not modeled as weapon hits: {}.",
            omitted.join(", ")
        ));
    }
    let mut r = SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: String::new(),
        name: name.into(),
        actor: Actor::Player,
        effective_level: level,
        repeatable: None,
        count: None,
        parts,
        sources,
    };
    note_sources(&mut r, supports, modeled_supports);
    Ok(r)
}

pub(super) fn worldcutter_stage(
    level: u64,
    equipment: &[Value],
    stage: u8,
) -> Result<SkillReport, &'static str> {
    let factor = match stage {
        1..=3 => 1. + 1.5 * f64::from(stage - 1),
        _ => return Err("Choose an exact Worldcutter release stage (1–3)."),
    };
    let row = curve(super::WORLDCUTTER).ok_or("Missing verified Worldcutter curve.")?;
    if row["effect_id"] != "WorldcutterPlayer"
        || row["parts"].as_array().is_none_or(|parts| parts.len() != 1)
        || row["parts"][0]["label"] != "Strike"
        || row["parts"][0]["converts_damage"] != false
        || row["weapon_categories"]
            .as_array()
            .is_none_or(|categories| categories.len() != 1 || categories[0] != "Two Hand Swords")
    {
        return Err("Unverified Worldcutter Strike source.");
    }
    let main = equipment.iter().find(|row| row["slot"] == "main");
    evaluate_with_rank_and_stage(
        row,
        level,
        vec![format!(
            "Worldcutter unenhanced Strike · stage {stage} ×{factor:.2} · pinned 150% more per additional stage."
        )],
        &[],
        &[],
        main,
        equipment,
        AttackScaling::legacy(1., 1.),
        factor,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const RAKE: &str = "Metadata/Items/Gem/SkillGemRake";
    #[test]
    fn verified_dual_only_strike_requires_eligible_pair_in_selected_set() {
        use crate::skill_system::{ActiveWeaponSet, GearContext, Input, evaluate_group};
        const ID: &str = "Metadata/Items/Gems/SkillGemGladiatorsProwess";
        let row = curve(ID).unwrap();
        let detail = json!({
            "state": "released",
            "tags": ["attack", "melee", "physical", "sword"],
            "effects": [{"id": row["effect_id"], "types": row["skill_types"]}],
        });
        let passive = crate::skill_modifiers::HitModifiers::default();
        let skill = |set, items: &[Value]| {
            evaluate_group(
                ID,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_selected_set(set, items),
                    links: Some(&[]),
                    passives: &passive,
                },
            )
            .damage
        };
        assert_eq!(row["requires_dual_wield"], true);
        assert_eq!(row["parts"].as_array().unwrap().len(), 1);
        assert_eq!(row["parts"][0]["levels_bps"][0], 5000);
        assert_eq!(row["parts"][0]["levels_bps"][19], 15600);
        assert_eq!(row["parts"][0]["levels_bps"][39], 41400);
        assert_eq!(row["parts"][0]["dual_each_hand_bps"], 10000);
        assert_eq!(row["omitted_parts"], json!(["Explosion", "Sand Disks"]));

        let main = json!({"slot":"main","name":"Main Sword","catalog_base_units":true,
            "category":"One Hand Swords","properties":{"physical_damage_min":20,"physical_damage_max":40}});
        let off = json!({"slot":"off","name":"Off Sword","catalog_base_units":true,
            "category":"One Hand Swords","properties":{"physical_damage_min":10,"physical_damage_max":15},
            "craft_exact":true,"craft_stats":[["local_physical_damage_+%", 100]]});
        let shield = json!({"slot":"off", "catalog_base_units":true,"category":"Shields"});
        let set_i = [main.clone(), off.clone()];
        let set_ii = [main.clone(), shield];
        let report = skill(ActiveWeaponSet::I, &set_i).unwrap();
        assert_eq!(report.parts.len(), 2);
        for (part, (hand, range)) in report
            .parts
            .iter()
            .zip([("Main hand", [31.0, 62.0]), ("Off hand", [31.0, 47.0])])
        {
            assert!(part.name.contains("Strike") && part.name.contains(hand));
            assert_eq!([part.minimum, part.maximum], range);
            assert!(part.rate.is_none() && part.dps.is_none());
            assert!(
                part.note
                    .as_deref()
                    .unwrap()
                    .contains("not a combined total")
            );
        }
        assert!(
            skill(ActiveWeaponSet::II, &set_ii)
                .unwrap_err()
                .contains("active set")
        );
        assert!(skill(ActiveWeaponSet::II, std::slice::from_ref(&main)).is_err());
        let mut wrong_off = off.clone();
        wrong_off["category"] = json!("One Hand Maces");
        assert!(skill(ActiveWeaponSet::II, &[main.clone(), wrong_off]).is_err());
        let mut unknown_off = off;
        unknown_off["catalog_base_units"] = json!(false);
        assert!(skill(ActiveWeaponSet::II, &[main, unknown_off]).is_err());
    }

    #[test]
    fn exact_dual_weapon_components_keep_local_rolls_and_hands_separate() {
        let id = "Metadata/Items/Gems/SkillGemSunder";
        let row = DATA["rows"]
            .as_object()
            .unwrap()
            .values()
            .find(|r| r["effect_id"] == "SunderPlayer")
            .unwrap();
        let main = json!({"slot":"main","name":"Main Mace","catalog_base_units":true,
            "category":"One Hand Maces","properties":{"physical_damage_min":20,"physical_damage_max":40}});
        let off = json!({"slot":"off","name":"Off Mace","catalog_base_units":true,
            "category":"One Hand Maces","properties":{"physical_damage_min":10,"physical_damage_max":15},
            "craft_exact":true,"craft_stats":[["local_physical_damage_+%", 100]]});
        let gear = [main.clone(), off.clone()];
        let skill = evaluate(row, 20, &[], Some(&main), &gear).unwrap();
        let component = &row["parts"][0];
        let coef = component["levels_bps"][19].as_f64().unwrap() / 10000.;
        assert_eq!(component["dual_each_hand_bps"], 7000);
        let matching: Vec<_> = skill
            .parts
            .iter()
            .filter(|p| p.name.starts_with("Wave"))
            .collect();
        assert_eq!(matching.len(), 2, "{id}");
        assert!(matching[0].name.contains("Main hand"));
        assert_eq!(matching[0].maximum, (40. * coef * 0.7).round());
        assert!(matching[1].name.contains("Off hand"));
        assert_eq!(matching[1].maximum, (30. * coef * 0.7).round());
        assert!(matching.iter().all(|p| p.dps.is_none() && p.rate.is_none()));
        let sceptre = json!({"slot":"off","category":"Sceptres","catalog_base_units":true});
        let single = evaluate(row, 20, &[], Some(&main), &[main.clone(), sceptre]).unwrap();
        assert_eq!(single.parts[0].maximum, (40. * coef).round());
        assert!(!single.parts.iter().any(|p| p.name.contains("Off hand")));
        let mut wrong = off;
        wrong["category"] = json!("One Hand Swords");
        assert!(evaluate(row, 20, &[], Some(&main), &[main.clone(), wrong]).is_err());
    }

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
        let projectile = &molten.parts[0];
        let shrapnel = &molten.parts[1];
        // The two independently rounded type ranges sum to 185, not the
        // old raw Physical-only scalar rounded once to 186.
        assert_eq!(
            (projectile.minimum, projectile.maximum, projectile.dps),
            (106., 185., None)
        );
        assert!(
            projectile
                .note
                .as_deref()
                .unwrap()
                .contains("verified intrinsic type split")
        );
        assert_eq!(
            (shrapnel.minimum, shrapnel.maximum, shrapnel.dps),
            (106., 186., None)
        );
        assert!(
            shrapnel
                .note
                .as_deref()
                .unwrap()
                .contains("unverified type conversion")
        );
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
    fn precomputed_rank_does_not_double_count_and_converted_hits_use_destination_types() {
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
            AttackScaling::legacy(1.2, 1.5),
        )
        .unwrap();
        assert_eq!(adjusted.effective_level, 20);
        let projectile = &adjusted.parts[0];
        // 40 × 2.65: retain 40% Physical ×1.5 and convert 60% to Fire ×1.2.
        assert_eq!(projectile.minimum, 140.);
        assert_eq!(plain.parts[0].minimum, 106.);
        assert!(projectile.note.as_deref().unwrap().contains("60% Fire (76"));
        assert_eq!(adjusted.parts[1].minimum, 127.);
        assert!(
            adjusted.parts[1]
                .note
                .as_deref()
                .unwrap()
                .contains("unverified type conversion")
        );
        assert!(adjusted.sources.iter().any(|s| s == "caller rank source"));
    }

    #[test]
    fn exact_two_destination_conversion_scales_global_and_final_types_without_leakage() {
        let p = crate::skill_modifiers::HitModifiers::from_passives(&[(
            "typed fixture".into(),
            vec![
                "10% increased Attack Damage".into(),
                "50% increased Physical Damage".into(),
                "25% increased Fire Damage".into(),
                "20% increased Elemental Damage".into(),
                "100% increased Spell Damage".into(),
            ],
        )]);
        let gear = [
            json!({"name":"Exact ring","slot":"ring1","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["attack_damage_+%",5],
                ["elemental_damage_with_attack_skills_+%",5], ["cold_damage_+%",10],
                ["spell_damage_+%",999], ["attack_damage_+%_when_on_low_life",999]]}),
        ];
        let (scaling, notes) = AttackScaling::from_inputs(&p, &gear, false);
        assert_eq!(scaling.typed, [1.65, 1.65, 1.5, 1.4, 1.15]);
        assert_eq!(notes.len(), 3);
        let row = DATA["rows"]
            .as_object()
            .unwrap()
            .values()
            .find(|r| r["name"] == "Shattering Spite")
            .unwrap();
        let shares = conversion_shares(&row["parts"][0]).unwrap();
        assert_eq!(shares, [2000, 4000, 0, 4000, 0]);
        let category = row["weapon_categories"][0].as_str().unwrap();
        let main = json!({"slot":"main","category":category,"catalog_base_units":true,
            "properties":{"physical_damage_min":100,"physical_damage_max":100}});
        let report =
            evaluate_with_rank(row, 20, vec![], &[], &[], Some(&main), &[], scaling).unwrap();
        let unconverted = row["parts"][0]["levels_bps"][19].as_f64().unwrap() / 100.;
        let expected = (unconverted * 0.2 * 1.65).round()
            + (unconverted * 0.4 * 1.65).round()
            + (unconverted * 0.4 * 1.4).round();
        assert_eq!(report.parts[0].minimum, expected);
        let note = report.parts[0].note.as_deref().unwrap();
        assert!(
            note.contains("20% Physical")
                && note.contains("40% Fire")
                && note.contains("40% Lightning")
        );
        let breakdown = &report.parts[0].typed_damage;
        assert_eq!(breakdown.len(), 3);
        assert_eq!(
            breakdown.iter().filter_map(|d| d.share_bps).sum::<u64>(),
            10_000
        );
        assert_eq!(breakdown.iter().map(|d| d.bounds[0]).sum::<f64>(), expected);
        assert!(!note.contains("Cold"));
    }

    #[test]
    fn gained_chaos_reads_only_retained_physical_and_scales_destination() {
        let p = crate::skill_modifiers::HitModifiers::from_passives(&[(
            "Madness in the Bones".into(),
            vec![
                "Gain 8% of Physical Damage as extra Chaos Damage".into(),
                "100% increased Physical Damage".into(),
                "50% increased Chaos Damage".into(),
            ],
        )]);
        let (scaling, _) = AttackScaling::from_inputs(&p, &[], false);
        let row = DATA["rows"]
            .as_object()
            .unwrap()
            .values()
            .find(|r| r["name"] == "Shattering Spite")
            .unwrap();
        let main = serde_json::json!({"slot":"main","category":row["weapon_categories"][0],"catalog_base_units":true,"properties":{"physical_damage_min":100,"physical_damage_max":100}});
        let report =
            evaluate_with_rank(row, 20, vec![], &[], &[], Some(&main), &[], scaling).unwrap();
        let unconverted = row["parts"][0]["levels_bps"][19].as_f64().unwrap() / 100.;
        let part = &report.parts[0];
        let chaos = part
            .typed_damage
            .iter()
            .find(|d| d.kind == DamageType::Chaos)
            .unwrap();
        assert_eq!(chaos.bounds, [(unconverted * 0.2 * 0.08 * 1.5).round(); 2]);
        let physical = part
            .typed_damage
            .iter()
            .find(|d| d.kind == DamageType::Physical)
            .unwrap();
        assert_eq!(physical.bounds, [(unconverted * 0.2 * 2.).round(); 2]);
        assert_eq!(chaos.share_bps, None);
        assert!(
            part.note
                .as_ref()
                .unwrap()
                .contains("verified gains from converted base")
        );
    }

    #[test]
    fn loaded_crossbow_components_are_ranked_but_never_counted_as_reload_dps() {
        let id = |suffix| format!("Metadata/Items/Gem/SkillGem{suffix}");
        let weapon = json!({
            "name": "Crossbow test", "slot": "main", "category": "Crossbows",
            "catalog_base_units": true,
            "properties": {"physical_damage_min": 100, "physical_damage_max": 200}
        });
        let indexed = DATA["rows"].as_object().unwrap();
        let families = indexed
            .values()
            .filter(|row| row["ammunition_load_effect_id"].is_string());
        assert_eq!(families.clone().count(), 15);
        assert!(
            families
                .clone()
                .all(|row| row["weapon_categories"] == json!(["Crossbows"]))
        );
        assert_eq!(
            families
                .map(|row| row["parts"].as_array().unwrap().len())
                .sum::<usize>(),
            23
        );
        let rapid = curve(&id("RapidShot")).unwrap();
        assert_eq!(rapid["ammunition_load_effect_id"], "RapidShotAmmoPlayer");
        assert_eq!(rapid["effect_id"], "RapidShotPlayer");
        assert!(curve("RapidShotAmmoPlayer").is_none());
        let exact_neutral = evaluate(rapid, 21, &[], Some(&weapon), &[]).unwrap();
        assert_eq!(
            (
                exact_neutral.parts[0].minimum,
                exact_neutral.parts[0].maximum
            ),
            (100., 200.)
        );
        assert!(
            exact_neutral
                .sources
                .iter()
                .any(|line| line.contains("exact client build 27491293"))
        );
        let ordinary = evaluate(rapid, 22, &[], Some(&weapon), &[]).unwrap();
        assert!(
            ordinary
                .sources
                .iter()
                .any(|s| s.contains("not the ammo action"))
        );
        assert!(
            ordinary
                .parts
                .iter()
                .all(|p| p.dps.is_none() && p.rate.is_none())
        );
        let mut bow = weapon.clone();
        bow["category"] = json!("Bows");
        assert!(evaluate(rapid, 22, &[], Some(&bow), &[]).is_err());
        let fragment = curve(&id("FragmentationRounds")).unwrap();
        let exact = evaluate(fragment, 20, &[], Some(&weapon), &[]).unwrap();
        assert_eq!(exact.parts.len(), 2);
        assert_eq!(
            (exact.parts[0].minimum, exact.parts[0].maximum),
            (72., 144.)
        );
        assert_eq!(
            (exact.parts[1].minimum, exact.parts[1].maximum),
            (1429., 2858.)
        );
        assert!(exact.parts[1].name.contains("Vs Frozen"));
        assert!(exact.parts[1].dps.is_none());
        let sparse = evaluate(fragment, 25, &[], Some(&weapon), &[]).unwrap();
        assert_eq!(sparse.parts.len(), 2);
        assert_eq!(
            (sparse.parts[0].minimum, sparse.parts[0].maximum),
            (100., 200.)
        );
        assert!(sparse.parts[1].name.contains("Vs Frozen"));
        for (gem, rank, label) in [
            ("GlacialBolt", 14, "Projectile"),
            ("SiegeCascade", 14, "Impact"),
            ("StormblastBolts", 25, "Impact"),
        ] {
            let r = evaluate(curve(&id(gem)).unwrap(), rank, &[], Some(&weapon), &[]).unwrap();
            let part = r
                .parts
                .iter()
                .find(|p| p.name == format!("{label} · weapon-base hit"))
                .expect("exact attested component");
            assert_eq!((part.minimum, part.maximum), (100., 200.));
            assert!(part.dps.is_none());
            assert!(
                r.sources
                    .iter()
                    .any(|line| line.contains("exact client build 27491293"))
            );
        }
        let plasma = evaluate(
            curve(&id("PlasmaBlast")).unwrap(),
            40,
            &[],
            Some(&weapon),
            &[],
        )
        .unwrap();
        assert_eq!(plasma.parts.len(), 2);
        assert_eq!(
            (plasma.parts[0].minimum, plasma.parts[0].maximum),
            (15022., 30044.)
        );
        assert_eq!(plasma.parts[1].typed_damage.len(), 1);
        assert_eq!(plasma.parts[1].typed_damage[0].kind, DamageType::Lightning);
        for omitted in [
            "CrossbowRequiem",
            "GravenStakes",
            "PlayerDefaultCrossbow",
            "EmergencyReload",
        ] {
            assert!(curve(&id(omitted)).is_none());
        }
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

#[cfg(test)]
mod staged_weapon_tests {
    use serde_json::json;

    #[test]
    fn worldcutter_stages_scale_before_rounding_and_only_apply_checked_local_rolls() {
        let sword = json!({
            "slot": "main", "category": "Two Hand Swords", "catalog_base_units": true,
            "properties": {"physical_damage_min": 1, "physical_damage_max": 20},
            "craft_stats": [["local_minimum_added_physical_damage", 100]]
        });
        let strike = |stage, equipment: &[serde_json::Value]| {
            let report = super::worldcutter_stage(20, equipment, stage).unwrap();
            let [hit] = report.parts.as_slice() else {
                panic!("expected exactly one unenhanced Strike");
            };
            assert!(hit.dps.is_none());
            [hit.minimum, hit.maximum]
        };
        let row = [sword.clone()];
        assert_eq!(strike(1, &row), [3., 58.]);
        assert_eq!(strike(2, &row), [7., 145.]);
        assert_eq!(strike(3, &row), [12., 232.]);
        assert!(super::worldcutter_stage(20, &row, 0).is_err());
        assert!(super::worldcutter_stage(20, &row, 4).is_err());
        assert!(super::worldcutter_stage(20, &[], 2).is_err());
        let mut wrong = sword.clone();
        wrong["category"] = json!("Two Hand Maces");
        assert!(super::worldcutter_stage(20, &[wrong], 2).is_err());
        let mut exact = sword;
        exact["craft_exact"] = json!(true);
        exact["craft_stats"] = json!([
            ["local_minimum_added_physical_damage", 1],
            ["unknown_weapon_effect", 999]
        ]);
        assert_eq!(strike(2, &[exact]), [15., 145.]);
    }
}
