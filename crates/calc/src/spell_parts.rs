//! Audited player-only primary hit and Mana/use estimates for the pinned profile.
//! No Magus contribution, overlap, recast DPS, Drench assumptions, or duration.
use crate::gear_projection;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlayerSpell {
    ThrashingVines,
    Thunderstorm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub low: f64,
    pub high: f64,
}

#[derive(Clone, Debug)]
pub struct Hit {
    /// Individually rounded display-style endpoints, before crit or mitigation.
    pub physical: Range,
    pub hit_basis: crate::damage::PlayerHitBasis,
    pub fire: Range,
    pub chaos: Range,
    pub cold: Range,
    pub lightning: Range,
    pub total: Range,
    pub crit_free_average: f64,
    pub expected_average: f64,
}

#[derive(Debug)]
pub struct SpellReport {
    pub spell: PlayerSpell,
    pub part: &'static str,
    pub effective_level: u64,
    pub base: Range,
    pub normal: Hit,
    pub overgrown: Option<Hit>,
    /// Actual ordinary chance and bonus in percentage points; no conditional rerolls.
    pub crit_chance: f64,
    pub crit_damage_bonus: f64,
    pub mana_per_use: u64,
    pub base_mana_per_use: u64,
    pub sources: Vec<String>,
}

#[derive(Default)]
struct Mods {
    inc: f64,
    physical: f64,
    cold: f64,
    lightning: f64,
    extra_physical: f64,
    extra_cold: f64,
    gains: crate::skill_modifiers::GainMatrix,
    fire: f64,
    chaos: f64,
    levels: u64,
    crit_inc: f64,
    crit_bonus: f64,
    mana_eff: f64,
    more: Vec<f64>,
    less_cost: Vec<f64>,
    sources: Vec<String>,
}

fn increase(line: &str, suffix: &str) -> Option<f64> {
    let v = line.strip_suffix(suffix)?;
    if let Some(p) = v.strip_suffix("% increased ") {
        p.parse().ok()
    } else {
        v.strip_suffix("% reduced ")?
            .parse::<f64>()
            .ok()
            .map(|p| -p)
    }
}

/// Evaluates the pinned planned gear/tree/instill with the requested top-level
/// player gem's base level and an exact subset of its audited support links.
/// Accepts the native copied-plan gear editor's pinned roll ranges and
/// independently rebuilt ordinary rune projections. Other gear, passive, and
/// support changes fail closed. No inferred combat rate is returned.
pub fn evaluate(b: &Value, spell: PlayerSpell) -> Result<SpellReport, &'static str> {
    let seed = super::planned();
    for key in [
        "schema",
        "catalog",
        "tree_revision",
        "character_class",
        "ascendancy",
        "tree",
        "instill",
    ] {
        if b[key] != seed[key] {
            return Err("Gear, tree or profile differs from the audited player spell fixture");
        }
    }
    let gear = gear_projection::verify(b, &seed)?;
    let is_vines = spell == PlayerSpell::ThrashingVines;
    let (skill_id, part, table, base_crit) = if is_vines {
        (
            "Metadata/Items/Gem/SkillGemThrashingVines",
            "Vine hit",
            &VINES,
            10.0,
        )
    } else {
        (
            "Metadata/Items/Gems/SkillGemThunderstorm",
            "Lightning impact",
            &STORM,
            9.0,
        )
    };
    let skill = |v: &Value| v["id"].as_str() == Some(skill_id);
    let known = seed["gems"]
        .as_array()
        .and_then(|a| a.iter().find(|g| skill(g)))
        .ok_or("Missing pinned spell definition")?;
    let mut groups = b["gems"]
        .as_array()
        .ok_or("Missing player skill groups")?
        .iter()
        .filter(|g| skill(g));
    let g = groups
        .next()
        .ok_or("Missing top-level player spell group")?;
    if groups.next().is_some() {
        return Err("Player spell group is ambiguous");
    }
    for k in ["name", "tags", "stat"] {
        if g[k] != known[k] {
            return Err("Player spell identity or tags differ from the audited model");
        }
    }

    let mut m = Mods::default();
    if gear.changes > 0 {
        m.sources.push(format!(
            "Verified {} edited item roll coordinate(s) against the pinned tier bounds.",
            gear.changes
        ));
    }
    for rune in &gear.sockets {
        m.sources.push(format!(
            "{} socket {}: {} · {}",
            rune.item_name, rune.socket_number, rune.rune_name, rune.source_label
        ));
    }
    let equipment = crate::skill_system::GearContext::checked_recorded(&gear.items)?;
    for item in equipment.wearer_rows() {
        for stat in item["stats"]
            .as_array()
            .ok_or("Missing audited item stats")?
        {
            let code = stat[0].as_str().ok_or("Missing stat ID")?;
            let v = stat[1].as_f64().ok_or("Missing exact item stat roll")?;
            match code {
                "spell_damage_+%" | "damage_+%" => m.inc += v,
                "spell_physical_damage_+%" | "physical_damage_+%" => m.physical += v,
                "cold_damage_+%" => m.cold += v,
                "lightning_damage_+%" => m.lightning += v,
                "fire_damage_+%" => m.fire += v,
                "chaos_damage_+%" => m.chaos += v,
                "non_skill_base_all_damage_%_to_gain_as_physical" => m.extra_physical += v,
                "non_skill_base_all_damage_%_to_gain_as_cold" => m.extra_cold += v,
                key if crate::skill_system::stat_applies(key, |tag| {
                    known["tags"].as_array().is_some_and(|tags| {
                        tags.iter().any(|t| {
                            t.as_str()
                                .is_some_and(|name| name.eq_ignore_ascii_case(tag))
                        })
                    })
                }) && (1. ..=20.).contains(&v)
                    && v.fract() == 0. =>
                {
                    m.levels += v as u64
                }
                "wand_mod_all_spell_damage_+%_final" => m.more.push(1.0 + v / 100.0),
                "spell_critical_strike_chance_+%" | "critical_strike_chance_+%" => m.crit_inc += v,
                "base_critical_strike_multiplier_+" | "base_spell_critical_strike_multiplier_+" => {
                    m.crit_bonus += v
                }
                "base_mana_cost_efficiency_+%" | "base_spell_mana_cost_efficiency_+%" => {
                    m.mana_eff += v
                }
                // Sceptre ally effects, minion-only modifiers, defenses, etc. are not player hit stats.
                _ => continue,
            }
            m.sources.push(format!(
                "{}: {}",
                item["name"].as_str().unwrap_or("Item"),
                stat[2].as_str().unwrap_or(code)
            ));
        }
    }

    for node in seed["tree"]
        .as_array()
        .ok_or("Missing audited tree")?
        .iter()
        .chain(std::iter::once(&seed["instill"]))
    {
        for v in node["stats"]
            .as_array()
            .ok_or("Missing audited passive stats")?
        {
            let text = v.as_str().ok_or("Invalid audited passive stat")?;
            let mut used = true;
            if let Some(v) = ["Damage", "Spell Damage", "Area Damage", "Spell Area Damage"]
                .into_iter()
                .chain(is_vines.then_some("Damage with Plant Skills"))
                .find_map(|s| increase(text, s))
            {
                m.inc += v;
            } else if let Some(v) = increase(text, "Physical Damage") {
                m.physical += v;
            } else if let Some(v) = increase(text, "Cold Damage") {
                m.cold += v;
            } else if let Some(v) = increase(text, "Lightning Damage") {
                m.lightning += v;
            } else if let Some(v) = increase(text, "Fire Damage") {
                m.fire += v;
            } else if let Some(v) = increase(text, "Chaos Damage") {
                m.chaos += v;
            } else if let Some(v) = increase(text, "Mana Cost Efficiency") {
                m.mana_eff += v;
            } else if let Some(v) = increase(text, "Critical Hit Chance")
                .or_else(|| increase(text, "Critical Hit Chance for Spells"))
            {
                m.crit_inc += v;
            } else if let Some(v) = increase(text, "Critical Damage Bonus")
                .or_else(|| increase(text, "Critical Spell Damage Bonus"))
            {
                m.crit_bonus += v;
            } else if let Some((source, destination, pct)) = crate::skill_modifiers::gain_line(text)
            {
                m.gains.add(source, destination, pct);
            } else if node["id"] == "49363"
                && text.contains("deal 50% more damage")
                && text.contains("cost 50% less")
            {
                m.more.push(1.5);
                m.less_cost.push(0.5);
                m.sources.push(
                    "Wildsurge Incantation: 50% more Plant/Storm spell damage; 50% less cost"
                        .into(),
                );
                used = false;
            } else {
                used = false;
            }
            if used {
                m.sources.push(format!(
                    "{}: {text}",
                    node["name"].as_str().unwrap_or("Passive")
                ));
            }
        }
    }

    let audited_links = known["links"].as_array().ok_or("Missing audited links")?;
    let mut multiplier = 1.0;
    let mut heft = false;
    let mut seen = BTreeSet::new();
    for link in g["links"].as_array().ok_or("Missing exact player links")? {
        let id = link["id"].as_str().ok_or("Missing support game ID")?;
        if !seen.insert(id) || !audited_links.iter().any(|a| a == link) {
            return Err("Support differs from the audited player spell model");
        }
        let name = link["name"].as_str().ok_or("Missing support name")?;
        multiplier *= link["mult"]
            .as_f64()
            .ok_or("Missing reviewed support cost multiplier")?
            / 100.0;
        match name {
            "Efficiency II" => m.less_cost.push(0.6),
            "Concentrated Area" if is_vines => m.more.push(1.3),
            "Physical Mastery" if is_vines => m.levels += 1,
            "Heft" if is_vines => heft = true,
            "Rapid Casting II" | "Prolonged Duration II" | "Magnified Area II" => {}
            _ => return Err("Support effect is not modeled for this player spell"),
        }
        for effect in link["stat"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if name == "Rapid Casting II"
                || name == "Prolonged Duration II"
                || name == "Magnified Area II"
                || effect.contains("Area of Effect")
            {
                m.sources
                    .push(format!("{name}: {effect} (does not scale the single hit)"));
            } else {
                m.sources.push(format!("{name}: {effect}"));
            }
        }
    }
    let effective_level = g["lv"]
        .as_u64()
        .filter(|v| (1..=20).contains(v))
        .and_then(|v| v.checked_add(m.levels))
        .ok_or("Missing base spell level or level overflow")?;
    let &(lo, hi, base_mana) = table
        .get((effective_level - 1) as usize)
        .ok_or("Level outside pinned raw hit/cost curves")?;
    let base = Range {
        low: f64::from(lo),
        high: f64::from(hi),
    };
    let crit_chance = (base_crit * (1.0 + m.crit_inc / 100.0)).clamp(0.0, 100.0);
    let crit_damage_bonus = (100.0 + m.crit_bonus).max(0.0);
    let hit = |overgrowth_factor: f64| {
        let more = m.more.iter().product::<f64>() * overgrowth_factor;
        let range = |share, typed, maximum_only| {
            let [low, high] = crate::hit_rules::Component {
                share,
                increased_multiplier: 1. + (m.inc + typed) / 100.,
                more,
                maximum_only,
            }
            .hit([base.low, base.high]);
            Range { low, high }
        };
        use crate::skill_modifiers::DamageType;
        let mut gains = m.gains;
        gains.add(None, DamageType::Physical, m.extra_physical);
        gains.add(None, DamageType::Cold, m.extra_cold);
        let converted = [f64::from(is_vines), 0., 0., f64::from(!is_vines), 0.];
        let hit_basis = crate::damage::PlayerHitBasis {
            base: [base.low, base.high],
            converted,
            gains,
            increased: [m.physical, m.fire, m.cold, m.lightning, m.chaos]
                .map(|typed| 1. + (m.inc + typed) / 100.),
            more: [more; 5],
            maximum_only: [if heft { 1.3 } else { 1. }, 1., 1., 1., 1.],
            attack_shares: None,
            crit_increase_from_base100: Some(m.crit_bonus),
        };
        let shares = gains.after_conversion(converted);
        let physical = range(shares[0], m.physical, if heft { 1.3 } else { 1. });
        let fire = range(shares[1], m.fire, 1.);
        let cold = range(shares[2], m.cold, 1.);
        let lightning = range(shares[3], m.lightning, 1.);
        let chaos = range(shares[4], m.chaos, 1.);
        let total = Range {
            low: physical.low + fire.low + cold.low + lightning.low + chaos.low,
            high: physical.high + fire.high + cold.high + lightning.high + chaos.high,
        };
        let crit_free_average = (total.low + total.high) * 0.5;
        Hit {
            hit_basis,
            physical,
            fire,
            chaos,
            cold,
            lightning,
            total,
            crit_free_average,
            expected_average: crit_free_average * (1.0 + crit_chance * crit_damage_bonus / 10000.0),
        }
    };
    let normal = hit(1.0);
    let overgrown = is_vines.then(|| hit(1.5));
    let discount = m.less_cost.iter().product::<f64>();
    let mana_per_use =
        crate::hit_rules::flat_mana(f64::from(base_mana), multiplier, discount, m.mana_eff) as u64;
    m.sources.push(format!("Pinned PoB v0.26.0 level {effective_level}: base hit {lo}–{hi}; {base_crit}% crit; {base_mana} Mana"));
    if is_vines {
        m.sources.push(
            "Pinned RePoE/PoB: 50% more Vines damage only while Overgrown; no Drench assumption"
                .into(),
        );
    }
    Ok(SpellReport {
        spell,
        part,
        effective_level,
        base,
        normal,
        overgrown,
        crit_chance,
        crit_damage_bonus,
        mana_per_use,
        base_mana_per_use: u64::from(base_mana),
        sources: m.sources,
    })
}

// RePoE 1.0.0.4 skills source 39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b.
// Matched all 40 hit endpoints against Path of Building–PoE2 v0.26.0
// src/Data/Skills/act_str.lua (038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee).
// The same pinned Lua provides Mana and base crit; web minion-data's mana table
// was checked independently against the raw Lua Mana entries.
const VINES: [(u16, u16, u16); 40] = [
    (5, 8, 14),
    (7, 11, 17),
    (10, 15, 20),
    (13, 19, 23),
    (16, 24, 27),
    (20, 30, 31),
    (24, 36, 36),
    (29, 43, 41),
    (34, 51, 46),
    (39, 59, 52),
    (46, 69, 58),
    (53, 79, 65),
    (61, 91, 73),
    (70, 105, 82),
    (80, 120, 91),
    (91, 136, 101),
    (103, 155, 112),
    (117, 176, 124),
    (133, 200, 138),
    (151, 226, 152),
    (170, 255, 168),
    (192, 289, 185),
    (217, 326, 203),
    (245, 368, 224),
    (276, 415, 246),
    (312, 468, 270),
    (352, 527, 296),
    (397, 595, 324),
    (447, 671, 354),
    (505, 757, 388),
    (570, 855, 424),
    (643, 965, 463),
    (727, 1090, 505),
    (821, 1232, 551),
    (929, 1393, 601),
    (1051, 1576, 655),
    (1190, 1785, 714),
    (1348, 2022, 777),
    (1529, 2293, 846),
    (1735, 2602, 920),
];
const STORM: [(u16, u16, u16); 40] = [
    (1, 5, 12),
    (1, 7, 14),
    (1, 10, 17),
    (1, 13, 20),
    (1, 16, 23),
    (1, 20, 26),
    (1, 24, 30),
    (1, 29, 34),
    (1, 35, 39),
    (1, 41, 44),
    (1, 48, 49),
    (1, 56, 55),
    (2, 65, 62),
    (2, 76, 69),
    (2, 88, 77),
    (3, 102, 86),
    (3, 117, 95),
    (3, 135, 105),
    (4, 155, 117),
    (5, 179, 129),
    (5, 205, 142),
    (6, 236, 157),
    (7, 271, 172),
    (8, 311, 189),
    (9, 357, 208),
    (11, 410, 228),
    (12, 472, 250),
    (14, 542, 274),
    (16, 624, 300),
    (18, 719, 328),
    (21, 829, 359),
    (25, 956, 392),
    (28, 1104, 428),
    (33, 1276, 467),
    (38, 1476, 509),
    (44, 1710, 555),
    (51, 1983, 605),
    (59, 2303, 658),
    (69, 2677, 716),
    (80, 3117, 779),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(v: f64, expected: f64) {
        assert!((v - expected).abs() < 1e-8, "{v} != {expected}");
    }

    #[test]
    fn exact_player_vines_matches_web_primary_average() {
        let v = evaluate(&crate::planned(), PlayerSpell::ThrashingVines).unwrap();
        assert_eq!(v.effective_level, 28);
        assert_eq!(
            v.base,
            Range {
                low: 397.0,
                high: 595.0
            }
        );
        assert_eq!(
            v.normal.physical,
            Range {
                low: 6793.0,
                high: 13235.0
            }
        );
        assert_eq!(
            v.normal.cold,
            Range {
                low: 1652.0,
                high: 2476.0
            }
        );
        assert_eq!(v.normal.lightning, Range::default());
        assert_eq!(
            v.normal.total,
            Range {
                low: 8445.0,
                high: 15711.0
            }
        );
        approx(v.normal.expected_average, 15_797.299_32);
        approx(v.crit_chance, 17.30);
        assert_eq!(v.crit_damage_bonus, 178.0);
        let grown = v.overgrown.unwrap();
        assert_eq!(
            grown.total,
            Range {
                low: 12667.0,
                high: 23566.0
            }
        );
        approx(grown.expected_average, 23_695.295_01);
        assert_eq!((v.base_mana_per_use, v.mana_per_use), (324, 64));
    }

    #[test]
    fn exact_player_storm_keeps_gained_physical_and_cold_distinct() {
        let v = evaluate(&crate::planned(), PlayerSpell::Thunderstorm).unwrap();
        assert_eq!(v.effective_level, 23); // No physical spell weapon levels or mastery.
        assert_eq!(
            v.base,
            Range {
                low: 7.0,
                high: 271.0
            }
        );
        assert_eq!(
            v.normal.physical,
            Range {
                low: 10.0,
                high: 373.0
            }
        );
        assert_eq!(
            v.normal.cold,
            Range {
                low: 18.0,
                high: 684.0
            }
        );
        assert_eq!(
            v.normal.lightning,
            Range {
                low: 52.0,
                high: 2023.0
            }
        );
        assert_eq!(
            v.normal.total,
            Range {
                low: 80.0,
                high: 3080.0
            }
        );
        approx(v.normal.crit_free_average, 1580.0);
        approx(v.crit_chance, 15.57);
        approx(v.normal.expected_average, 2017.89068);
        assert!(v.overgrown.is_none()); // Thunderstorm enables plant growth, not a boosted storm hit.
        assert_eq!((v.base_mana_per_use, v.mana_per_use), (172, 45));
    }

    #[test]
    fn actual_player_links_change_use_cost_and_typed_damage_without_magus() {
        let mut b = crate::planned();
        let original = evaluate(&b, PlayerSpell::ThrashingVines).unwrap();
        {
            let g = b["gems"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|g| g["name"] == "Thrashing Vines")
                .unwrap();
            g["links"]
                .as_array_mut()
                .unwrap()
                .retain(|v| v["name"] != "Heft");
        }
        let no_heft = evaluate(&b, PlayerSpell::ThrashingVines).unwrap();
        assert_eq!(no_heft.effective_level, original.effective_level);
        assert_eq!(no_heft.normal.physical.low, original.normal.physical.low);
        assert!(no_heft.normal.physical.high < original.normal.physical.high);
        assert_eq!(no_heft.normal.cold, original.normal.cold);
        assert!(no_heft.mana_per_use < original.mana_per_use);
        let gems = b["gems"].as_array_mut().unwrap();
        gems.retain(|g| g["name"] != "Thrashing Vines");
        assert!(evaluate(&b, PlayerSpell::ThrashingVines).is_err()); // Magus still has a Vines link.
    }

    #[test]
    fn unknown_link_or_unaudited_gear_changes_fail_closed() {
        let mut b = crate::planned();
        b["gems"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| g["name"] == "Thrashing Vines")
            .unwrap()["links"][0]["mult"] = serde_json::json!(110);
        assert!(evaluate(&b, PlayerSpell::ThrashingVines).is_err());
        assert!(evaluate(&b, PlayerSpell::Thunderstorm).is_ok());
        let mut b = crate::planned();
        b["items"][0]["stats"][0][1] = serde_json::json!(5);
        assert!(evaluate(&b, PlayerSpell::ThrashingVines).is_err());
    }
}
