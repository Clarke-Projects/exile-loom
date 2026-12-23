//! Native evaluator for the documented planned Entangle fixture. No imported damage totals.
use serde_json::Value;
pub mod campaign;
pub mod catalog_skill;
mod character_level;
mod character_stats;
pub mod curse_preview;
pub mod damage;
pub mod default_weapon;
pub mod defences;
mod gear_projection;
pub mod gem_requirements;
pub mod heralds;
mod hit_rules;
pub mod item_grant;
pub mod life_recoup;
mod mana_recovery;
pub mod minion_commands;
pub mod minions;
pub mod passive_coverage;
pub mod recovery;
pub mod remnant_evidence;
pub mod repeatable_player;
pub mod requirements;
pub mod scheduled_hit;
pub mod secondary_trigger;
pub mod skill_modifiers;
pub mod skill_resources;
pub mod skill_system;
pub mod socket_effects;
pub mod socket_resource_rules;
pub mod spectre_basic;
pub mod spectre_projectile;
pub mod spell_parts;
mod spell_supports;
pub mod spirit;
pub mod staged_release;
pub mod timed_dot;

/// Verified passive granting maximum Mana based on maximum Life.
pub const BEIDATS_GAZE_PASSIVE: &str = "36564";

pub fn planned() -> Value {
    serde_json::from_str(include_str!("../../../assets/preview/planned-input.json"))
        .expect("bundled input fixture")
}

/// Equivalent reviewed gear for the legacy snapshot input format. The full
/// row/roll/socket evidence is rebuilt before the adapter consumes any stats.
pub fn checked_snapshot_equipment(snapshot: &Value) -> Result<Vec<Value>, &'static str> {
    gear_projection::verify(snapshot, &planned()).map(|g| g.items)
}

#[derive(Debug)]
pub struct Report {
    pub effective: u64,
    pub dps: f64,
    pub mana_per_cast: f64,
    pub mana_per_second: f64,
    pub spirit: f64,
    pub low: f64,
    pub high: f64,
    pub typed_damage: Vec<damage::TypedDamage>,
    pub crit: f64,
    pub crit_bonus: f64,
    pub average: f64,
    pub cast_rate: f64,
    pub sources: Vec<String>,
}

/// Tooltip convention uses the displayed two-decimal action rate.
fn tooltip_damage(low: f64, high: f64, rate: f64, crit: f64, crit_bonus: f64) -> (f64, f64) {
    let average = (low + high) * 0.5 * (1. + crit * crit_bonus / 10000.);
    let dps = average * (rate * 100.).round() / 100.;
    (average, dps)
}

fn increase(line: &str, suffix: &str) -> Option<f64> {
    let v = line.strip_suffix(suffix)?;
    if let Some(pct) = v.strip_suffix("% increased ") {
        pct.parse::<f64>().ok()
    } else if let Some(pct) = v.strip_suffix("% reduced ") {
        pct.parse::<f64>().ok().map(|x| -x)
    } else {
        None
    }
}

/// The native editor does not infer a roster count for a new active gem.
pub(crate) fn new_gem_without_roster_count(model: &Value, index: usize, gem: &Value) -> bool {
    model["gem_editor_base"]
        .get(index)
        .is_some_and(|source| source["id"].is_string() && source["id"] != gem["id"])
        && gem["count"].as_u64().is_none()
}

pub fn evaluate(b: &Value) -> Result<Report, &'static str> {
    evaluate_entangle(b, true)
}

pub(crate) fn evaluate_entangle(b: &Value, fissure: bool) -> Result<Report, &'static str> {
    if b["schema"] != 1
        || b["catalog"] != "1.0.0.4"
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Calculator only accepts the reviewed Witch/Infernalist fixture");
    }
    let equipment = crate::skill_system::GearContext::from_snapshot(b)?;
    let items = equipment.wearer_rows();
    let tree = b["tree"].as_array().ok_or("Missing passive tree")?;
    let mut groups = b["gems"]
        .as_array()
        .ok_or("Missing skills")?
        .iter()
        .filter(|g| g["id"] == "Metadata/Items/Gem/SkillGemEntangle");
    let g = groups.next().ok_or("Missing Entangle")?;
    if groups.next().is_some() {
        return Err("Entangle group is ambiguous.");
    }
    let mut inc = 0.;
    let mut phys = 0.;
    let mut cold = 0.;
    let mut cold_inc = 0.;
    let mut phys_gain = 0.;
    let mut gains = skill_modifiers::GainMatrix::default();
    let mut fire_inc = 0.;
    let mut lightning_inc = 0.;
    let mut chaos_inc = 0.;
    let mut cast = 0.;
    let mut crit = 0.;
    let mut crit_bonus = 100.;
    let mut more = 1.;
    let mut cast_more = 1.;
    let mut levels = 0.;
    let mut sources = Vec::new();
    let mut spirit = 0.;
    let mut mana_eff = 0.;
    let mut mana_less = 1.;
    for item in items {
        let name = item["name"].as_str().ok_or("Missing item name")?;
        let mut local = 0.;
        let base = item["properties"]["spirit"].as_f64().unwrap_or(0.);
        for s in item["stats"].as_array().ok_or("Missing item stats")? {
            let code = s[0].as_str().ok_or("No stat ID")?;
            let n = s[1].as_f64().ok_or("No stat roll")?;
            let applied = match code {
                "spell_damage_+%" | "damage_+%" => {
                    inc += n;
                    true
                }
                "spell_physical_damage_+%" | "physical_damage_+%" => {
                    phys += n;
                    true
                }
                "cold_damage_+%" => {
                    cold_inc += n;
                    true
                }
                "fire_damage_+%" => {
                    fire_inc += n;
                    true
                }
                "lightning_damage_+%" => {
                    lightning_inc += n;
                    true
                }
                "chaos_damage_+%" => {
                    chaos_inc += n;
                    true
                }

                "base_cast_speed_+%" | "attack_and_cast_speed_+%" => {
                    cast += n;
                    true
                }
                "spell_critical_strike_chance_+%" | "critical_strike_chance_+%" => {
                    crit += n;
                    true
                }
                "base_spell_critical_strike_multiplier_+" | "base_critical_strike_multiplier_+" => {
                    crit_bonus += n;
                    true
                }
                "wand_mod_all_spell_damage_+%_final" => {
                    more *= 1. + n / 100.;
                    true
                }
                "non_skill_base_all_damage_%_to_gain_as_cold" => {
                    cold += n;
                    true
                }
                "non_skill_base_all_damage_%_to_gain_as_physical" => {
                    phys_gain += n;
                    true
                }
                key if crate::skill_system::stat_applies(key, |tag| {
                    matches!(tag, "spell" | "physical" | "plant")
                }) && (1. ..=20.).contains(&n)
                    && n.fract() == 0. =>
                {
                    levels += n;
                    true
                }
                "base_spirit_from_equipment" => {
                    spirit += n;
                    true
                }
                "local_spirit_+%" => {
                    local += n;
                    true
                }
                _ => false,
            };
            if applied {
                sources.push(format!("{name}: {}", s[2].as_str().unwrap_or(code)));
            }
        }
        spirit += (base * (1. + local / 100.) + 1e-8).floor();
    }
    for node in tree {
        for stat in node["stats"].as_array().ok_or("Missing node stats")? {
            let l = stat.as_str().ok_or("Invalid node stat")?;
            let mut used = false;
            if let Some(n) = ["Spell Damage", "Damage", "Damage with Plant Skills"]
                .iter()
                .find_map(|s| increase(l, s))
                .or_else(|| fissure.then(|| increase(l, "Area Damage")).flatten())
            {
                inc += n;
                used = true;
            }
            for (suffix, bucket) in [
                ("Physical Damage", &mut phys),
                ("Cold Damage", &mut cold_inc),
                ("Fire Damage", &mut fire_inc),
                ("Lightning Damage", &mut lightning_inc),
                ("Chaos Damage", &mut chaos_inc),
                ("Cast Speed", &mut cast),
                ("Mana Cost Efficiency", &mut mana_eff),
            ] {
                if let Some(n) = increase(l, suffix) {
                    *bucket += n;
                    used = true;
                    break;
                }
            }
            if let Some((source, destination, pct)) = skill_modifiers::gain_line(l) {
                gains.add(source, destination, pct);
                used = true;
            }
            if node["id"] == "49363"
                && l.contains("deal 50% more damage")
                && l.contains("cost 50% less")
            {
                more *= 1.5;
                mana_less *= 0.5;
                used = true;
            }
            if used {
                sources.push(format!(
                    "{}: {}",
                    node["name"].as_str().unwrap_or("Passive"),
                    l.replace('\n', " ")
                ));
            }
        }
    }
    let mut support_cost = 1.;
    for support in g["links"]
        .as_array()
        .ok_or("Missing support links")?
        .iter()
        .filter(|s| !s.is_null())
    {
        let n = support["name"].as_str().ok_or("Unnamed support")?;
        let effects = support["stat"].as_array().ok_or("Missing support text")?;
        let exact = |s: &str| effects.iter().any(|v| v == s);
        match n {
            "Cold Attunement"
                if exact("Supported Skills Gain 25% of Damage as Extra Cold Damage") =>
            {
                cold += 25.
            }
            "Physical Mastery" if exact("+1 to Level of Supported Physical Skills") => levels += 1.,
            "Considered Casting"
                if exact("Supported Spell Skills have 15% less Cast Speed")
                    && exact("Supported Spells deal 35% more Damage") =>
            {
                more *= 1.35;
                cast_more *= 0.85;
            }
            "Efficiency II" if exact("Supported Skills have 40% less Cost") => {
                mana_less *= 0.6;
            }
            "Freeze" | "Accelerated Growth" => {}
            _ => return Err("Support differs from the verified native Entangle model"),
        }
        support_cost *= support["mult"]
            .as_f64()
            .ok_or("Missing support cost multiplier")?
            / 100.;
        sources.extend(
            effects
                .iter()
                .filter_map(Value::as_str)
                .map(|fx| format!("{n}: {fx}")),
        );
    }
    let effective = g["lv"].as_u64().ok_or("Missing skill level")? + levels as u64;
    let key = effective.to_string();
    let part = &b["entangle"];
    let pinned_vine = (!fissure)
        .then(|| {
            damage::pinned_base_range("Metadata/Items/Gem/SkillGemEntangle", "Vine", effective)
        })
        .flatten();
    let range = &part["levels"][&key];
    let base = if fissure {
        [
            range[0].as_f64().ok_or("Missing skill damage level")?,
            range[1].as_f64().ok_or("Missing skill damage level")?,
        ]
    } else {
        pinned_vine.ok_or("Missing skill damage level")?
    };
    let component = |share, increased| {
        hit_rules::Component {
            share,
            increased_multiplier: 1. + increased / 100.,
            more,
            maximum_only: 1.,
        }
        .hit(base)
    };
    use skill_modifiers::DamageType;
    gains.add(None, DamageType::Physical, phys_gain);
    gains.add(None, DamageType::Cold, cold);
    let shares = gains.after_conversion([1., 0., 0., 0., 0.]);
    let increased = [phys, fire_inc, cold_inc, lightning_inc, chaos_inc];
    let typed_damage = DamageType::ALL
        .into_iter()
        .filter(|ty| shares[*ty as usize] > 0.)
        .map(|ty| damage::TypedDamage {
            kind: ty,
            share_bps: None,
            bounds: component(shares[ty as usize], inc + increased[ty as usize]),
        })
        .collect::<Vec<_>>();
    let [low, high] = damage::total_typed(&typed_damage);
    let rate = (1000.
        / part["tooltip"]["castMs"]
            .as_f64()
            .ok_or("Missing cast time")?)
        * (1. + cast / 100.)
        * cast_more;
    let crit = (part["tooltip"]["critChance"]
        .as_f64()
        .ok_or("Missing crit chance")?
        * (1. + crit / 100.))
        .clamp(0., 100.);
    let (average, dps) = tooltip_damage(low, high, rate, crit, crit_bonus);
    let base_cost = b["entangle_mana"][&key]
        .as_f64()
        .ok_or("Missing mana by level")?;
    let mana_per_cast = hit_rules::flat_mana(base_cost, support_cost, mana_less, mana_eff);
    Ok(Report {
        effective,
        dps,
        mana_per_cast,
        mana_per_second: mana_per_cast * rate,
        spirit,
        low,
        high,
        typed_damage,
        crit,
        crit_bonus,
        average,
        cast_rate: rate,
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_snapshot_gear_is_rejected_by_all_migrated_actor_projections() {
        let mut fixture = planned();
        let amulet = fixture["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["slot"] == "amulet")
            .unwrap()
            .clone();
        fixture["items"].as_array_mut().unwrap().push(amulet);
        let expected = "Duplicate recorded equipment slot.";
        assert_eq!(evaluate(&fixture).err(), Some(expected));
        assert_eq!(
            recovery::evaluate(&fixture, Default::default()).err(),
            Some(expected)
        );
        assert_eq!(
            requirements::evaluate(&fixture, Default::default()).err(),
            Some(expected)
        );
        assert_eq!(
            defences::evaluate(&fixture, Default::default()).err(),
            Some(expected)
        );
        assert_eq!(
            minions::inspect(&fixture, Default::default()).err(),
            Some(expected)
        );
        assert!(spell_parts::evaluate(&fixture, spell_parts::PlayerSpell::ThrashingVines).is_err());
    }

    #[test]
    fn planned_entangle_and_resources_match() {
        let r = evaluate(&planned()).unwrap();
        assert_eq!(r.effective, 28);
        assert_eq!(format!("{:.2}", r.dps), "25195.15");
        assert_eq!(r.mana_per_cast, 77.);
        assert_eq!(format!("{:.2}", r.mana_per_second), "149.08");
        assert_eq!(r.spirit, 249.);
    }
    #[test]
    fn effect_depends_on_actual_inputs() {
        let mut b = planned();
        let a = evaluate(&b).unwrap();
        let wand = b["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|i| i["slot"] == "main")
            .unwrap();
        let roll = wand["stats"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|x| x[0] == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        roll[1] = Value::from(52);
        let other = evaluate(&b).unwrap();
        assert!(other.dps < a.dps);
        assert_eq!(other.spirit, a.spirit);
    }
}

pub mod ailments;

pub mod draft_sheet;
pub mod energy_shield;
pub mod equipment_effects;
pub mod ownership_redirect;

pub mod target_hit;

pub mod meta_energy;

pub mod ward_cost;

pub mod conditions;
pub mod conditions_application;
pub mod minion_conditions;
