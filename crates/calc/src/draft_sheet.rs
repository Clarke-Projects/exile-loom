//! Verified subtotals for general native drafts. A base template is not
//! a rolled item; unique ranges and effects that require combat state are not guessed.
use serde_json::Value;

pub const IGNIFERIS_ID: &str = "unique:140";
const IGNIFERIS_SUPPRESSION: &str = "Life Recovery from Regeneration is not applied";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeriodicLifeRecovery {
    interval_seconds: u8,
    life: u8,
    regen_per_second_tenths: u8,
}
impl PeriodicLifeRecovery {
    /// Recognize only the reviewed pinned and applied catalog lines. A
    /// captured tooltip alone can't establish the active catalog rule.
    pub fn from_catalog_lines(lines: &[Value]) -> Option<Self> {
        if !lines.iter().any(|line| line == IGNIFERIS_SUPPRESSION) {
            return None;
        }
        let mut matched = lines.iter().filter_map(|line| match line.as_str()? {
            "Every 4 seconds, Recover 4 Life for every 0.2 Life Recovery per second from Regeneration" => Some(2),
            "Every 4 seconds, Recover 4 Life for every 0.5 Life Recovery per second from Regeneration" => Some(5),
            _ => None,
        });
        let regen_per_second_tenths = matched.next()?;
        if matched.next().is_some() {
            return None;
        }
        Some(Self {
            interval_seconds: 4,
            life: 4,
            regen_per_second_tenths,
        })
    }
    pub fn exact_line(self) -> String {
        format!(
            "Every {} seconds, Recover {} Life for every 0.{} Life Recovery per second from Regeneration",
            self.interval_seconds, self.life, self.regen_per_second_tenths
        )
    }
    pub fn suppression(self) -> &'static str {
        IGNIFERIS_SUPPRESSION
    }
    pub fn equipped_record(item: &Value) -> Option<Self> {
        if item["id"] != IGNIFERIS_ID || item["slot"] != "amulet" {
            return None;
        }
        let line = item["verified_periodic_life_recovery"].as_str()?;
        Self::from_catalog_lines(&[
            Value::String(line.into()),
            Value::String(IGNIFERIS_SUPPRESSION.into()),
        ])
    }
}

#[derive(Debug)]
pub struct Sheet {
    pub attributes: [i64; 3],
    pub known_life: Option<i64>,
    pub known_mana: Option<i64>,
    pub known_spirit: i64,
    pub periodic_life_recovery: Option<PeriodicLifeRecovery>,
    pub cast_speed_increased: i64,
    pub minion_damage_increased: i64,
    pub resistance_contributions: [i64; 4],
    pub max_resistance_contributions: [i64; 4],
    /// Sums of selected ordinary item base Armour/Evasion/Energy Shield.
    /// These are not final character defences.
    pub item_bases: [[i64; 2]; 4],
    pub sources: Vec<String>,
    pub omitted: Vec<String>,
}
pub struct Input<'a> {
    pub class: [i64; 3],
    pub level: Option<u8>,
    pub chosen: [u64; 3],
    pub unassigned: usize,
    pub ordinary: &'a [(String, Vec<String>)],
    pub campaign: super::campaign::Totals,
    pub gear: &'a [Value],
}

const ATTR: [&str; 3] = ["strength", "dexterity", "intelligence"];
const ELEMENT: [&str; 4] = ["fire", "cold", "lightning", "chaos"];
const RESOURCE: [&str; 3] = ["maximum life", "maximum mana", "spirit"];
const BASE_RATING: [&str; 4] = ["armour", "evasion", "energy_shield", "ward"];
#[derive(Default)]
struct Mods {
    flat: [i64; 3],
    inc: [i64; 3],
    pool: [i64; 3],
    pool_inc: [i64; 3],
    resist: [i64; 4],
    max_resist: [i64; 4],
    cast_speed: i64,
    minion_damage: i64,
}
fn contribution(dst: &mut [i64], keys: &[&str], label: &str, value: i64) -> bool {
    if label == "all attributes" {
        dst.iter_mut().for_each(|n| *n += value);
        return true;
    }
    let parts = label
        .split(" and ")
        .map(|s| keys.iter().position(|k| *k == s))
        .collect::<Option<Vec<_>>>();
    if let Some(ix) = parts {
        for p in ix {
            dst[p] += value;
        }
        true
    } else {
        false
    }
}
fn passive(mods: &mut Mods, lower: &str) -> bool {
    let Some((number, rest)) = lower.split_once(' ') else {
        return false;
    };
    let pct = number.ends_with('%');
    let Some(n) = number
        .trim_end_matches('%')
        .parse::<i64>()
        .ok()
        .filter(|v| (-1000..=1000).contains(v))
    else {
        return false;
    };
    if let Some(s) = rest.strip_prefix("to ") {
        if !pct {
            if contribution(&mut mods.flat, &ATTR, s, n) {
                return true;
            }
            if let Some(idx) = RESOURCE.iter().position(|k| *k == s) {
                mods.pool[idx] += n;
                return true;
            }
        } else if let Some(s) = s
            .strip_suffix(" resistances")
            .or_else(|| s.strip_suffix(" resistance"))
        {
            if s == "all elemental" || s == "all maximum elemental" {
                let target = if s == "all elemental" {
                    &mut mods.resist
                } else {
                    &mut mods.max_resist
                };
                target[..3].iter_mut().for_each(|v| *v += n);
                return true;
            }
            let (is_max, s) = s.strip_prefix("maximum ").map_or((false, s), |r| (true, r));
            if let Some(j) = ELEMENT.iter().position(|e| *e == s) {
                let target = if is_max {
                    &mut mods.max_resist
                } else {
                    &mut mods.resist
                };
                target[j] += n;
                return true;
            }
        }
    }
    if pct {
        let term = rest
            .strip_prefix("increased ")
            .map(|s| (s, n))
            .or_else(|| rest.strip_prefix("reduced ").map(|s| (s, -n)));
        if let Some((term, delta)) = term {
            if contribution(
                &mut mods.inc,
                &ATTR,
                if term == "attributes" {
                    "all attributes"
                } else {
                    term
                },
                delta,
            ) {
                return true;
            }
            if let Some(idx) = RESOURCE.iter().position(|k| *k == term) {
                mods.pool_inc[idx] += delta;
                return true;
            }
            if matches!(term, "cast speed" | "attack and cast speed") {
                mods.cast_speed += delta;
                return true;
            }
            if term == "minion damage" {
                mods.minion_damage += delta;
                return true;
            }
        }
    }
    false
}
fn typed(mods: &mut Mods, key: &str, value: i64) -> bool {
    let dst = match key {
        "additional_strength" => &mut mods.flat[0],
        "additional_dexterity" => &mut mods.flat[1],
        "additional_intelligence" => &mut mods.flat[2],
        "strength_+%" => &mut mods.inc[0],
        "dexterity_+%" => &mut mods.inc[1],
        "intelligence_+%" => &mut mods.inc[2],
        "additional_all_attributes" => {
            mods.flat.iter_mut().for_each(|n| *n += value);
            return true;
        }
        "base_maximum_life" => &mut mods.pool[0],
        "base_maximum_mana" => &mut mods.pool[1],
        "base_spirit_from_equipment" | "base_maximum_spirit" | "base_spirit" => &mut mods.pool[2],
        "maximum_life_+%" => &mut mods.pool_inc[0],
        "maximum_mana_+%" => &mut mods.pool_inc[1],
        "spirit_+%" => &mut mods.pool_inc[2],
        "base_fire_damage_resistance_%" => &mut mods.resist[0],
        "base_cold_damage_resistance_%" => &mut mods.resist[1],
        "base_lightning_damage_resistance_%" => &mut mods.resist[2],
        "base_chaos_damage_resistance_%" => &mut mods.resist[3],
        "base_resist_all_elements_%" => {
            mods.resist[..3].iter_mut().for_each(|n| *n += value);
            return true;
        }
        "base_cast_speed_+%" | "attack_and_cast_speed_+%" => &mut mods.cast_speed,
        "minion_damage_+%" => &mut mods.minion_damage,
        _ => return false,
    };
    *dst += value;
    true
}

fn number(v: &Value) -> Option<[i64; 2]> {
    let out = if let Some(n) = v.as_i64() {
        [n, n]
    } else {
        [v["min"].as_i64()?, v["max"].as_i64()?]
    };
    (out[0] <= out[1] && out.iter().all(|v| (0..=1_000_000).contains(v))).then_some(out)
}
pub fn evaluate(i: Input<'_>) -> Result<Sheet, &'static str> {
    if i.class.iter().any(|&v| !(0..=100).contains(&v))
        || i.level.is_some_and(|n| !(1..=100).contains(&n))
        || i.chosen.iter().any(|&n| n > 1000)
        || i.ordinary.len() > 132
    {
        return Err("Invalid base class, level or allocation range.");
    }
    if i.gear.len() > loadout::Slot::ALL.len() {
        return Err("More items than equipment positions in the selected weapon set.");
    }
    // The public calculator accepts caller-supplied aggregates as well as validated
    // ledger totals. Reject malformed numbers before adding or scaling them.
    let campaign_values = i
        .campaign
        .attributes
        .into_iter()
        .chain(i.campaign.resistances)
        .chain([
            i.campaign.maximum_life_flat,
            i.campaign.maximum_life_increased,
            i.campaign.maximum_mana_increased,
            i.campaign.mana_regeneration_increased,
            i.campaign.spirit,
        ]);
    if campaign_values
        .into_iter()
        .any(|n| !(-1_000_000..=1_000_000).contains(&n))
    {
        return Err("Campaign contribution is outside the calculator input range.");
    }
    let mut mods = Mods {
        flat: std::array::from_fn(|j| i.class[j] + i.chosen[j] as i64 + i.campaign.attributes[j]),
        resist: i.campaign.resistances,
        pool: [i.campaign.maximum_life_flat, 0, i.campaign.spirit],
        pool_inc: [
            i.campaign.maximum_life_increased,
            i.campaign.maximum_mana_increased,
            0,
        ],
        ..Default::default()
    };
    let [a, b, c] = i.class;
    let mut sources = vec![format!("Pinned class base: {a} Str / {b} Dex / {c} Int")];
    sources.extend(super::recovery::campaign_resource_sources(i.campaign));
    let mut omitted = Vec::new();
    if i.unassigned != 0 {
        omitted.push(format!(
            "{} allocated generic passives still need an explicit attribute choice.",
            i.unassigned
        ));
    }
    if i.chosen != [0; 3] {
        let [a, b, c] = i.chosen;
        sources.push(format!(
            "Recorded passive choices: +{a} Str / +{b} Dex / +{c} Int"
        ));
    }
    if i.campaign.attributes != [0; 3] {
        let [a, b, c] = i.campaign.attributes;
        sources.push(format!(
            "Recorded campaign claims: {a:+} Str / {b:+} Dex / {c:+} Int"
        ));
    }
    if i.campaign.spirit != 0 {
        sources.push(format!("Recorded campaign Spirit: {:+}", i.campaign.spirit));
    }
    if i.campaign.resistances != [0; 4] {
        let [a, b, c, d] = i.campaign.resistances;
        sources.push(format!("Recorded campaign resistances: {a:+}% Fire / {b:+}% Cold / {c:+}% Lightning / {d:+}% Chaos"));
    }
    for (name, stats) in i.ordinary {
        for line in stats.iter().flat_map(|x| x.lines()).map(str::trim) {
            let lower = line.to_ascii_lowercase();
            if passive(&mut mods, &lower) {
                sources.push(format!("{name}: {line}"));
            } else if [
                "attribute",
                "strength",
                "dexterity",
                "intelligence",
                "maximum life",
                "maximum mana",
                "spirit",
                "resistance",
            ]
            .iter()
            .any(|k| lower.contains(k))
                && ![
                    "minions ",
                    "companions ",
                    "offerings ",
                    "shades ",
                    "totems ",
                    "damage penetrates ",
                    "enemies ",
                ]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
            {
                omitted.push(format!("Not applied from {name}: {line}"));
            }
        }
    }
    let mut bases = [[0_i64; 2]; 4];
    for item in i.gear {
        let name = item["name"].as_str().unwrap_or("Unnamed item");
        if matches!(
            item["category"].as_str(),
            Some("Life Flasks" | "Mana Flasks" | "Charms")
        ) {
            continue;
        }
        let unique = item["rarity"] == "Unique";
        let exact = item["craft_exact"] == true;
        if item["rarity"] != "Base target" && !exact && !unique {
            omitted.push(format!("{name}: not a supported equipment record."));
            continue;
        }
        if unique {
            for line in item["verified_template_lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                for s in line.lines().map(str::trim) {
                    if passive(&mut mods, &s.to_ascii_lowercase()) {
                        sources.push(format!("{name}: {s} · fixed unique template modifier"));
                    }
                }
            }
            omitted.push(format!(
                "{name}: unselected unique rolls and unsupported effects are not counted."
            ));
        }
        for stat in item["fixed_implicit_stats"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let (Some(key), Some(value), Some(desc)) = (
                stat[0].as_str(),
                stat[1]
                    .as_i64()
                    .filter(|n| (-1_000_000..=1_000_000).contains(n)),
                stat[2].as_str(),
            ) && typed(&mut mods, key, value)
            {
                sources.push(format!("{name}: {desc} · fixed base implicit"));
            }
        }
        let p = &item["properties"];
        let sceptre = !unique
            && item["category"] == "Sceptres"
            && matches!(item["slot"].as_str(), Some("main" | "off"));
        let mut local_spirit = 0;
        if exact {
            for stat in item["craft_stats"].as_array().into_iter().flatten() {
                let (Some(key), Some(value), Some(spec)) = (
                    stat[0].as_str(),
                    stat[1]
                        .as_i64()
                        .filter(|n| (-1_000_000..=1_000_000).contains(n)),
                    stat[2].as_str(),
                ) else {
                    omitted.push(format!("{name}: malformed typed roll."));
                    continue;
                };
                if key == "local_spirit_+%" && sceptre {
                    local_spirit += value;
                    sources.push(format!("{name}: {value:+}% local Spirit · {spec}"));
                } else if typed(&mut mods, key, value) {
                    let display = match key {
                        "base_cast_speed_+%" => "increased cast speed",
                        "attack_and_cast_speed_+%" => "increased attack and cast speed",
                        "minion_damage_+%" => "increased minion damage",
                        "base_maximum_life" => "maximum life",
                        "base_maximum_mana" => "maximum mana",
                        "base_spirit_from_equipment" => "flat equipment Spirit",
                        _ => key,
                    };
                    sources.push(format!("{name}: {value:+} {display} · {spec}"));
                } else {
                    omitted.push(format!(
                        "{name}: {spec} / {key} has no evaluator on this sheet."
                    ));
                }
            }
        }
        for stat in item["socket_stats"].as_array().into_iter().flatten() {
            if let (
                Some(key @ ("base_fire_damage_resistance_%" | "base_cold_damage_resistance_%")),
                Some(amount),
                Some(source),
            ) = (
                stat[0].as_str(),
                stat[1].as_i64().filter(|n| (1..=100).contains(n)),
                stat[2].as_str(),
            ) {
                typed(&mut mods, key, amount);
                let element = if key == "base_fire_damage_resistance_%" {
                    "Fire"
                } else {
                    "Cold"
                };
                sources.push(format!(
                    "{name}: +{amount}% {element} Resistance · {source}"
                ));
            }
        }
        omitted.extend(
            item["socket_notes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|note| format!("{name}: {note}")),
        );
        if sceptre {
            if let Some([low, _]) = number(&p["spirit"]).filter(|[a, b]| a == b) {
                let total = low * (100 + local_spirit).max(0) / 100;
                mods.pool[2] += total;
                sources.push(format!(
                    "{name}: +{total} Spirit ({low} base, {local_spirit:+}% local)"
                ));
            } else {
                omitted.push(format!(
                    "{name}: no verified fixed base Spirit in this record."
                ));
            }
        }
        for (ix, name_key) in BASE_RATING.iter().enumerate() {
            if let Some([low, high]) = number(&p[*name_key]) {
                bases[ix][0] += low;
                bases[ix][1] += high;
                let key = name_key.replace('_', " ");
                let amount = if low == high {
                    low.to_string()
                } else {
                    format!("{low}–{high}")
                };
                sources.push(format!("{name}: {amount} base {key}"));
            }
        }
    }
    if !i.gear.is_empty() {
        omitted.push("Only recorded ordinary rolls and supported fixed template modifiers are counted. Quality, missing rolls and unsupported effects are not inferred.".into());
    }
    let scales = |base: i64, percent: i64| base.max(0) * (100 + percent).max(0) / 100;
    let attributes = std::array::from_fn(|j| scales(mods.flat[j], mods.inc[j]));
    let pools = i.level.and_then(crate::character_level::base_pools);
    Ok(Sheet {
        attributes,
        known_life: pools.as_ref().map(|base| {
            scales(
                base.life + 2 * attributes[0] + mods.pool[0],
                mods.pool_inc[0],
            )
        }),
        known_mana: pools.map(|base| {
            scales(
                base.mana + 2 * attributes[2] + mods.pool[1],
                mods.pool_inc[1],
            )
        }),
        known_spirit: scales(mods.pool[2], mods.pool_inc[2]),
        periodic_life_recovery: i
            .gear
            .iter()
            .find_map(PeriodicLifeRecovery::equipped_record),
        cast_speed_increased: mods.cast_speed,
        minion_damage_increased: mods.minion_damage,
        resistance_contributions: mods.resist,
        max_resistance_contributions: mods.max_resist,
        item_bases: bases,
        sources,
        omitted,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn malformed_campaign_aggregate_returns_error_instead_of_overflowing() {
        use super::{Input, evaluate};
        let campaign = crate::campaign::Totals {
            attributes: [i64::MAX, 0, 0],
            ..Default::default()
        };
        assert_eq!(
            evaluate(Input {
                class: [7, 7, 15],
                level: Some(60),
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[],
                campaign,
                gear: &[],
            })
            .unwrap_err(),
            "Campaign contribution is outside the calculator input range."
        );
    }

    #[test]
    fn campaign_flat_rewards_scale_before_additive_increases() {
        let passive = [("Growth".into(), vec!["10% increased maximum Life".into()])];
        let calculate = |campaign, level| {
            super::evaluate(super::Input {
                class: [7, 7, 15],
                level,
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &passive,
                campaign,
                gear: &[],
            })
            .unwrap()
        };
        let base = calculate(Default::default(), Some(60));
        assert_eq!((base.known_life, base.known_mana), (Some(825), Some(300)));
        assert!(
            base.sources
                .iter()
                .all(|s| !s.starts_with("Recorded campaign reward:"))
        );
        let campaign = crate::campaign::Totals {
            maximum_life_flat: 20,
            maximum_life_increased: 5,
            maximum_mana_increased: 5,
            mana_regeneration_increased: 25,
            ..Default::default()
        };
        let report = calculate(campaign, Some(60));
        assert_eq!(
            (report.known_life, report.known_mana),
            (Some(885), Some(315))
        );
        assert_eq!(calculate(campaign, None).known_life, None);
        assert!(
            report
                .sources
                .iter()
                .any(|s| s == "Recorded campaign reward: +25% increased Mana regeneration rate")
        );
    }

    #[test]
    fn igniferis_is_periodic_and_only_considers_reviewed_equipped_catalog_rule() {
        use super::{IGNIFERIS_ID, IGNIFERIS_SUPPRESSION, PeriodicLifeRecovery};
        use serde_json::json;
        let old_line = "Every 4 seconds, Recover 4 Life for every 0.2 Life Recovery per second from Regeneration";
        let patched_line = "Every 4 seconds, Recover 4 Life for every 0.5 Life Recovery per second from Regeneration";
        let old = PeriodicLifeRecovery::from_catalog_lines(&[
            json!(old_line),
            json!(IGNIFERIS_SUPPRESSION),
        ])
        .unwrap();
        let patched = PeriodicLifeRecovery::from_catalog_lines(&[
            json!(patched_line),
            json!(IGNIFERIS_SUPPRESSION),
        ])
        .unwrap();
        assert_ne!(old, patched);
        assert!(PeriodicLifeRecovery::from_catalog_lines(&[json!(patched_line)]).is_none());
        assert!(
            PeriodicLifeRecovery::from_catalog_lines(&[
                json!(old_line),
                json!(patched_line),
                json!(IGNIFERIS_SUPPRESSION)
            ])
            .is_none()
        );
        assert!(
            PeriodicLifeRecovery::equipped_record(
                &json!({"id":IGNIFERIS_ID,"slot":"amulet","lines":[patched_line]})
            )
            .is_none()
        );
        assert!(PeriodicLifeRecovery::equipped_record(&json!({"id":IGNIFERIS_ID,"slot":"belt","verified_periodic_life_recovery":patched_line})).is_none());
        let shown = PeriodicLifeRecovery::equipped_record(&json!({"id":IGNIFERIS_ID,"slot":"amulet","verified_periodic_life_recovery":patched_line})).unwrap();
        assert_eq!(shown.exact_line(), patched_line);
        assert_eq!(shown.suppression(), IGNIFERIS_SUPPRESSION);
    }
    #[test]
    fn exact_passives_and_active_gear_keep_conditions_separate() {
        let n = vec![
            (
                "Known stats".into(),
                [
                    "+5 to Intelligence",
                    "+15 to maximum Life",
                    "3% increased maximum Life",
                    "10% reduced maximum Mana",
                    "+8% to Cold Resistance",
                    "+2% to all Maximum Elemental Resistances",
                    "20% increased Spirit",
                ]
                .map(str::to_owned)
                .to_vec(),
            ),
            (
                "Other actor or condition".into(),
                [
                    "Attributes from all passives are doubled",
                    "Minions have +20% to Cold Resistance",
                    "+50 to Spirit when you have killed Recently",
                ]
                .map(str::to_owned)
                .to_vec(),
            ),
        ];
        let gear = [
            serde_json::json!({"name":"Clasped Sceptre","category":"Sceptres","slot":"off","rarity":"Base target","properties":{"spirit":100}}),
            serde_json::json!({"name":"Sacramental Robe","category":"Body Armours","slot":"body","rarity":"Base target","properties":{"energy_shield":{"min":153,"max":153}}}),
            serde_json::json!({"name":"Bones of Ullr","category":"Boots","slot":"boots","rarity":"Unique","properties":{"energy_shield":{"min":27,"max":27}}}),
        ];
        let r = super::evaluate(super::Input {
            class: [7, 7, 15],
            level: Some(60),
            chosen: [5, 0, 0],
            unassigned: 1,
            ordinary: &n,
            campaign: crate::campaign::Totals {
                spirit: 30,
                resistances: [0, 5, 0, 0],
                ..Default::default()
            },
            gear: &gear,
        })
        .unwrap();
        assert_eq!(r.attributes, [12, 7, 20]);
        assert_eq!(r.known_life, Some(798));
        assert_eq!(r.known_mana, Some(279));
        assert_eq!(r.known_spirit, 156);
        assert_eq!(r.resistance_contributions, [0, 13, 0, 0]);
        assert_eq!(r.max_resistance_contributions, [2, 2, 2, 0]);
        assert_eq!(r.item_bases, [[0, 0], [0, 0], [180, 180], [0, 0]]);
        assert_eq!(r.omitted.len(), 5);
    }
}
