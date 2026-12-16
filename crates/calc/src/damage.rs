//! Native workbench projections over the audited actor-specific evaluators.
//! No aggregation across skills, assumed overlap, or sustained encounter DPS.
use crate::{minions, spell_parts};
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Actor {
    Player,
    Minion,
    DemonMagus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Basis {
    Modeled,
    BaseReference,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RateKind {
    CastsPerSecond,
    ActionsPerSecond,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DpsKind {
    Tooltip,
    PerMinionAction,
}

#[derive(Clone, Debug)]
pub struct PartReport {
    pub name: String,
    /// Pre-crit, pre-mitigation hit bounds.
    pub minimum: f64,
    pub maximum: f64,
    /// Modeled crit-weighted mean, or raw midpoint for a base reference.
    pub average: Option<f64>,
    pub dps: Option<f64>,
    pub dps_kind: Option<DpsKind>,
    pub rate: Option<f64>,
    pub rate_kind: Option<RateKind>,
    pub mana_per_use: Option<f64>,
    /// Percentage points (for example 10.0 means 10%).
    pub crit_chance: Option<f64>,
    pub crit_bonus: Option<f64>,
    pub kind: Basis,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SkillReport {
    pub name: String,
    pub actor: Actor,
    pub effective_level: u64,
    pub count: Option<u64>,
    pub parts: Vec<PartReport>,
    pub sources: Vec<String>,
}

static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("skill-damage-data.json"))
        .expect("pinned browser skill curves");
    assert_eq!(v["schema"], 1);
    assert_eq!(v["version"], "1.0.0.4");
    v
});

static MINION_CATALOG: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("minion-damage-data.json"))
        .expect("pinned browser minion action curves");
    assert_eq!(v["schema"], 1);
    v
});

fn minion_base_reference(input: &str, level: u64) -> Option<SkillReport> {
    let alias = match input {
        "Spectre: Plague Harvester" => "Plague Harvester",
        "Infernal Hound" => "Summon Infernal Hound",
        "Skeletal Warriors" => "Skeletal Warrior",
        _ => input,
    };
    let (name, raw) = MINION_CATALOG["rows"]
        .as_object()?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(alias))?;
    let [minimum, maximum] = range(raw, level)?;
    let intrinsic = raw["levels"][level.to_string()][2].as_f64()?;
    let minimum = (minimum * intrinsic).round();
    let maximum = (maximum * intrinsic).round();
    let ty = if raw["attack"].as_bool()? {
        "physical"
    } else {
        "cold"
    };
    let mut p = hit(
        raw["name"].as_str()?.into(),
        minimum,
        maximum,
        Some((minimum + maximum) / 2.),
    );
    p.kind = Basis::BaseReference;
    p.crit_chance = raw["crit"].as_f64();
    p.note = Some(format!(
        "Intrinsic {ty} basic-action hit, before supports, player/minion modifiers and crit weighting. No modeled DPS."
    ));
    Some(SkillReport {
        name: name.clone(),
        actor: Actor::Minion,
        effective_level: level,
        count: None,
        parts: vec![p],
        sources: vec![
            format!(
                "{} · pinned minion basic-action data",
                MINION_CATALOG["source"].as_str()?
            ),
            format!(
                "Data/Skills/minion.lua SHA-256: {}",
                MINION_CATALOG["hashes"]["Data/Skills/minion.lua"].as_str()?
            ),
        ],
    })
}

fn range(raw: &Value, level: u64) -> Option<[f64; 2]> {
    let pair = &raw["levels"][level.to_string()];
    Some([pair[0].as_f64()?, pair[1].as_f64()?])
}

pub(crate) fn pinned_base_range(id: &str, part: &str, level: u64) -> Option<[f64; 2]> {
    let row = CATALOG["rows"][id]["parts"]
        .as_array()?
        .iter()
        .find(|raw| raw["label"] == part)?;
    range(row, level)
}

/// Reference curve at the exact requested effective level; no gear, supports,
/// passives, mitigation or actor modifiers. Ambiguous names must use the ID.
pub fn base_reference(name_or_id: &str, level: u64) -> Option<SkillReport> {
    let rows = CATALOG["rows"].as_object()?;
    let (id, row) = if let Some(pair) = rows.get_key_value(name_or_id) {
        pair
    } else {
        let mut matches = rows.iter().filter(|(_, row)| {
            row["name"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(name_or_id))
        });
        let Some(pair) = matches.next() else {
            return minion_base_reference(name_or_id, level);
        };
        if matches.next().is_some() {
            return None;
        }
        pair
    };
    let parts: Vec<_> = row["parts"].as_array()?.iter().filter_map(|raw| {
        let [minimum, maximum] = range(raw, level)?;
        let damage_type = raw["type"].as_str()?;
        Some(PartReport {
            name: raw["label"].as_str()?.into(),
            minimum, maximum,
            average: Some((minimum + maximum) / 2.),
            dps: None, dps_kind: None, rate: None, rate_kind: None, mana_per_use: None,
            crit_chance: raw["tooltip"]["critChance"].as_f64(), crit_bonus: None,
            kind: Basis::BaseReference,
            note: Some(if row["name"] == "Power Siphon" {
                format!("{damage_type} base hit. Item-granted culling spell; only targets enemies in culling range. No DPS estimate.")
            } else {
                format!("{damage_type} base hit. No equipment, passives, supports, or crit weighting.")
            }),
        })
    }).collect();
    if parts.is_empty() {
        return None;
    }
    Some(SkillReport {
        name: row["name"].as_str()?.into(),
        actor: Actor::Player,
        effective_level: level,
        count: None,
        parts,
        sources: vec![
            format!("Pinned RePoE 1.0.0.4 skill curve / browser skill-damage.json: {id}"),
            format!("Source SHA-256: {}", CATALOG["sourceSHA256"].as_str()?),
        ],
    })
}

fn hit(name: String, minimum: f64, maximum: f64, average: Option<f64>) -> PartReport {
    PartReport {
        name,
        minimum,
        maximum,
        average,
        dps: None,
        dps_kind: None,
        rate: None,
        rate_kind: None,
        mana_per_use: None,
        crit_chance: None,
        crit_bonus: None,
        kind: Basis::Modeled,
        note: None,
    }
}

/// Calculate supported combat actions in this one loadout/tree/gem profile.
/// A missing report is unsupported, never zero; see base_reference separately.
pub fn evaluate(b: &Value, options: minions::MinionOptions) -> Vec<SkillReport> {
    let mut out = Vec::new();
    if let Ok(r) = crate::evaluate(b) {
        let mut p = hit("Fissure".into(), r.low, r.high, Some(r.average));
        p.dps = Some(r.dps);
        p.dps_kind = Some(DpsKind::Tooltip);
        p.rate = Some(r.cast_rate);
        p.rate_kind = Some(RateKind::CastsPerSecond);
        p.mana_per_use = Some(r.mana_per_cast);
        p.crit_chance = Some(r.crit);
        p.crit_bonus = Some(r.crit_bonus);
        p.note = Some(
            "Fissure tooltip DPS, not sustained DPS. Vine and Overgrowth hits are not included."
                .into(),
        );
        let mut parts = vec![p];
        if let Ok(vine) = crate::evaluate_entangle(b, false) {
            let mut p = hit("Vine".into(), vine.low, vine.high, None);
            p.note = Some("Non-area vine hit. No verified Vine crit or per-target hit rate in the pinned curve.".into());
            parts.push(p);
        }
        out.push(SkillReport {
            name: "Entangle".into(),
            actor: Actor::Player,
            effective_level: r.effective,
            count: None,
            parts,
            sources: r.sources,
        });
    }
    use spell_parts::PlayerSpell::{ThrashingVines, Thunderstorm};
    for (skill, name) in [
        (ThrashingVines, "Thrashing Vines"),
        (Thunderstorm, "Thunderstorm"),
    ] {
        if let Ok(r) = spell_parts::evaluate(b, skill) {
            let project = |name, h: &spell_parts::Hit| {
                let mut p = hit(name, h.total.low, h.total.high, Some(h.expected_average));
                p.mana_per_use = Some(r.mana_per_use as f64);
                p.crit_chance = Some(r.crit_chance);
                p.crit_bonus = Some(r.crit_damage_bonus);
                p.note =
                    Some("Per landed hit before mitigation; no overlap or cadence assumed.".into());
                p
            };
            let mut parts = vec![project(r.part.into(), &r.normal)];
            if let Some(h) = &r.overgrown {
                parts.push(project(format!("{} · Overgrown", r.part), h));
            }
            out.push(SkillReport {
                name: name.into(),
                actor: Actor::Player,
                effective_level: r.effective_level,
                count: None,
                parts,
                sources: r.sources,
            });
        }
    }
    if let Ok(r) = minions::evaluate(b, options) {
        for a in r.basic_actions {
            let h = a.hit;
            let mut p = hit(a.action, h.minimum, h.maximum, h.average);
            p.dps = Some(a.dps_per_minion);
            p.dps_kind = Some(DpsKind::PerMinionAction);
            p.rate = Some(a.action_rate);
            p.rate_kind = Some(RateKind::ActionsPerSecond);
            p.crit_chance = h.crit_chance;
            p.crit_bonus = h.crit_bonus;
            p.note = Some("Per minion for this action; does not assume target uptime.".into());
            out.push(SkillReport {
                name: a.name,
                actor: Actor::Minion,
                effective_level: a.effective_level,
                count: Some(a.count),
                parts: vec![p],
                sources: a.sources,
            });
        }
        if let Some(m) = r.magus {
            for s in m.spells {
                let mut sources = m.sources.clone();
                sources.extend(s.sources);
                sources.sort();
                sources.dedup();
                let parts = s
                    .parts
                    .into_iter()
                    .map(|a| {
                        let h = a.hit;
                        let mut p = hit(a.name, h.minimum, h.maximum, h.average);
                        p.mana_per_use = s.mana_per_cast;
                        p.crit_chance = h.crit_chance;
                        p.crit_bonus = h.crit_bonus;
                        p.note = Some(
                            "Demon Magus socketed spell hit. Cast cadence is not inferred.".into(),
                        );
                        p
                    })
                    .collect();
                out.push(SkillReport {
                    name: s.name,
                    actor: Actor::DemonMagus,
                    effective_level: s.effective_level,
                    count: Some(1),
                    parts,
                    sources,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_pinned_base_bounds_and_no_unmodeled_dps() {
        let e = base_reference("Entangle", 28).unwrap();
        assert_eq!(
            e.parts
                .iter()
                .map(|p| [p.minimum, p.maximum])
                .collect::<Vec<_>>(),
            [[309., 464.], [87., 131.]]
        );
        assert!(
            e.parts
                .iter()
                .all(|p| p.dps.is_none() && p.kind == Basis::BaseReference)
        );
        let s = base_reference("Power Siphon", 20).unwrap();
        assert_eq!(
            (
                s.parts[0].minimum,
                s.parts[0].maximum,
                s.parts[0].crit_chance
            ),
            (109., 202., Some(15.))
        );
        assert!(s.parts[0].dps.is_none());
        assert!(base_reference("Entangle", 41).is_none());
        let hound = base_reference("Summon Infernal Hound", 17).unwrap();
        assert_eq!(hound.actor, Actor::Minion);
        assert_eq!(
            (hound.parts[0].minimum, hound.parts[0].maximum),
            (121., 225.)
        );
        assert!(hound.parts[0].dps.is_none());
        let spectre = base_reference("Spectre: Plague Harvester", 17).unwrap();
        assert_eq!(
            (spectre.parts[0].minimum, spectre.parts[0].maximum),
            (276., 413.)
        );
    }

    #[test]
    fn actor_reports_preserve_tooltip_action_and_per_hit_boundaries() {
        let reports = evaluate(&crate::planned(), minions::MinionOptions::default());
        let e = reports
            .iter()
            .find(|r| r.name == "Entangle" && r.actor == Actor::Player)
            .unwrap();
        assert_eq!(format!("{:.2}", e.parts[0].dps.unwrap()), "25195.15");
        assert_eq!(e.parts[0].dps_kind, Some(DpsKind::Tooltip));
        assert_eq!(e.parts[1].name, "Vine");
        assert!(e.parts[1].minimum < e.parts[0].minimum && e.parts[1].dps.is_none());
        assert!(
            reports
                .iter()
                .filter(|r| r.actor == Actor::DemonMagus)
                .all(|r| r.parts.iter().all(|p| p.dps.is_none() && p.rate.is_none()))
        );
        assert_eq!(
            reports
                .iter()
                .filter(|r| r.actor == Actor::DemonMagus)
                .count(),
            3
        );
        let frost = reports
            .iter()
            .find(|r| r.name == "Skeletal Frost Mage")
            .unwrap();
        assert_eq!(format!("{:.2}", frost.parts[0].dps.unwrap()), "1051.95");
        assert_eq!(frost.parts[0].dps_kind, Some(DpsKind::PerMinionAction));
    }

    #[test]
    fn vine_ignores_area_increases_and_base_curve_has_no_actor_stats() {
        let extract = |build: &Value| {
            let r = evaluate(build, minions::MinionOptions::default()).remove(0);
            [r.parts[0].minimum, r.parts[1].minimum]
        };
        let mut b = crate::planned();
        let initial = extract(&b);
        b["tree"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "test-area", "name": "Area test", "stats": ["10% increased Area Damage"]
        }));
        let with_area = extract(&b);
        assert!(with_area[0] > initial[0]);
        assert_eq!(with_area[1], initial[1]);
        assert_ne!(
            base_reference("Entangle", 28).unwrap().parts[1].minimum,
            initial[1]
        );
    }

    #[test]
    fn workbench_conditions_are_scoped_to_minion_actions() {
        let b = crate::planned();
        let baseline = evaluate(&b, minions::MinionOptions::default());
        let buffed = evaluate(
            &b,
            minions::MinionOptions {
                recent_player_hit: true,
                minions_in_presence: true,
            },
        );
        let value = |reports: &[SkillReport], actor| {
            reports.iter().find(|r| r.actor == actor).unwrap().parts[0]
                .average
                .unwrap()
        };
        assert_eq!(
            value(&baseline, Actor::Player),
            value(&buffed, Actor::Player)
        );
        assert!(value(&baseline, Actor::Minion) < value(&buffed, Actor::Minion));
    }
}
