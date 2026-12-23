//! Verified subtotals for general native drafts. A base template is not
//! a rolled item; unique ranges and effects that require combat state are not guessed.
use crate::character_stats::{self, Modifiers};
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
    pub known_mana_regen: Option<f64>,
    pub known_spirit: i64,
    pub spirit_pool: Option<f64>,
    pub spirit_efficiency: crate::spirit::Efficiency,
    pub spirit_efficiency_verified: bool,
    pub periodic_life_recovery: Option<PeriodicLifeRecovery>,
    pub cast_speed_increased: i64,
    pub minion_damage_increased: i64,
    pub resistance_contributions: [i64; 4],
    pub max_resistance_contributions: [i64; 4],
    /// Sums of selected ordinary item base Armour/Evasion/Energy Shield.
    /// These are not final character defences.
    pub item_bases: [[i64; 2]; 4],
    pub defences: Result<crate::defences::Report, &'static str>,
    pub energy_shield: Result<crate::energy_shield::DraftReport, &'static str>,
    pub runic_ward: Result<crate::runic_ward::Report, &'static str>,
    pub life_recoup: Result<crate::life_recoup::Report, &'static str>,
    pub sources: Vec<String>,
    pub omitted: Vec<String>,
    pub omitted_passives: Vec<crate::passive_coverage::OmittedLine>,
}
pub struct PassiveInput {
    pub id: String,
    pub name: String,
    pub stats: Vec<String>,
}
pub struct Input<'a> {
    pub class: [i64; 3],
    pub level: Option<u8>,
    pub chosen: [u64; 3],
    pub unassigned: usize,
    pub ordinary: &'a [PassiveInput],
    pub campaign: super::campaign::Totals,
    pub mana_from_one_sixth_of_life: bool,
    pub gear: crate::skill_system::GearContext<'a>,
}

const RESOURCE: [&str; 3] = ["maximum life", "maximum mana", "spirit"];
const BASE_RATING: [&str; 4] = ["armour", "evasion", "energy_shield", "ward"];
#[derive(Default)]
struct Mods {
    character: Modifiers,
    mana_recovery: crate::mana_recovery::ManaRecovery,
    no_int_mana: bool,
    no_spirit: bool,
    spirit_efficiency: crate::spirit::Efficiency,
    pool: [i64; 3],
    pool_inc: [i64; 3],
    cast_speed: i64,
    minion_damage: i64,
}
fn passive(mods: &mut Mods, lower: &str) -> bool {
    if lower == "you have no spirit" {
        mods.no_spirit = true;
        return true;
    }
    if lower == "gain no inherent bonus from intelligence" {
        mods.no_int_mana = true;
        return true;
    }
    if mods.character.passive(lower)
        || mods.mana_recovery.passive(lower)
        || mods.spirit_efficiency.passive(lower)
    {
        return true;
    }
    if let Some(value) = lower
        .strip_prefix("minions deal ")
        .and_then(|line| line.strip_suffix("% increased damage"))
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| (0..=1_000).contains(value))
    {
        mods.minion_damage += value;
        return true;
    }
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
    if !pct
        && let Some(s) = rest.strip_prefix("to ")
        && let Some(idx) = RESOURCE.iter().position(|k| *k == s)
    {
        mods.pool[idx] += n;
        return true;
    }
    if pct {
        let term = rest
            .strip_prefix("increased ")
            .map(|s| (s, n))
            .or_else(|| rest.strip_prefix("reduced ").map(|s| (s, -n)));
        if let Some((term, delta)) = term {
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
    if mods.character.typed(key, value)
        || mods.mana_recovery.typed(key, value as f64)
        || mods.spirit_efficiency.typed(key, value as f64)
    {
        return true;
    }
    let dst = match key {
        "base_maximum_life" => &mut mods.pool[0],
        "base_maximum_mana" => &mut mods.pool[1],
        "base_spirit_from_equipment" | "base_maximum_spirit" | "base_spirit" => &mut mods.pool[2],
        "maximum_life_+%" => &mut mods.pool_inc[0],
        "maximum_mana_+%" => &mut mods.pool_inc[1],
        "spirit_+%" => &mut mods.pool_inc[2],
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
    i.gear.validate_slots()?;
    let gear = i.gear.wearer_rows();
    if gear.len() > loadout::Slot::ALL.len() {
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
        character: Modifiers {
            flat: std::array::from_fn(|j| {
                i.class[j] + i.chosen[j] as i64 + i.campaign.attributes[j]
            }),
            resistance: i.campaign.resistances,
            ..Default::default()
        },
        pool: [i.campaign.maximum_life_flat, 0, i.campaign.spirit],
        pool_inc: [
            i.campaign.maximum_life_increased,
            i.campaign.maximum_mana_increased,
            0,
        ],
        ..Default::default()
    };
    mods.mana_recovery.increased = i.campaign.mana_regeneration_increased as f64;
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
    let mut spirit_pool_verified = true;
    let mut spirit_efficiency_verified = true;
    let from_life = i
        .ordinary
        .iter()
        .any(|node| node.id == crate::spirit::BEIDATS_WILL_PASSIVE);
    let spirit_scope = |line: &str| {
        let line = line.to_ascii_lowercase();
        (
            line.contains("spirit") && !line.contains("reserv"),
            line.contains("reserv") && (line.contains("efficien") || line.contains("spirit")),
        )
    };
    let mut omitted_passives = Vec::new();
    let mut seen_nodes = std::collections::BTreeSet::new();
    for node in i.ordinary {
        if !seen_nodes.insert(node.id.as_str()) {
            return Err("Duplicate passive in character stat input.");
        }
        for line in node
            .stats
            .iter()
            .flat_map(|x| x.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            let lower = line.to_ascii_lowercase();
            if passive(&mut mods, &lower)
                || (i.mana_from_one_sixth_of_life
                    && crate::passive_coverage::mana_from_life_line(&node.id, line))
            {
                sources.push(format!("{} #{}: {line}", node.name, node.id));
            } else if from_life
                && node.id == crate::spirit::BEIDATS_WILL_PASSIVE
                && lower == "+1 to maximum spirit per 25 maximum life"
            {
                // Coverage is recorded below only if maximum Life is known.
            } else {
                let (pool, efficiency) = spirit_scope(line);
                spirit_pool_verified &= !pool;
                spirit_efficiency_verified &= !efficiency;
                omitted_passives.push(crate::passive_coverage::OmittedLine {
                    id: node.id.clone(),
                    name: node.name.clone(),
                    text: line.into(),
                });
            }
        }
    }
    let mut bases = [[0_i64; 2]; 4];
    for item in gear {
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
            spirit_pool_verified = false;
            spirit_efficiency_verified = false;
            omitted.push(format!("{name}: not a supported equipment record."));
            continue;
        }
        if unique {
            let fixed = item["verified_template_lines"].as_array();
            // The workspace adapter rechecks the item, variant, range and
            // typed modifier ID on reopen. Only that exact resolved line
            // discharges an unselected template effect.
            let mut selected_lines = std::collections::BTreeSet::new();
            for roll in item["checked_unique_rolls"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let (Some(key), Some(amount), Some(line), Some(source)) = (
                    roll["key"].as_str(),
                    roll["amount"].as_i64(),
                    roll["line"].as_str(),
                    roll["source"].as_str(),
                ) else {
                    continue;
                };
                if !fixed.is_some_and(|rows| rows.iter().filter(|row| *row == line).count() == 1)
                    || selected_lines.contains(line)
                {
                    continue;
                }
                if typed(&mut mods, key, amount) {
                    selected_lines.insert(line);
                    sources.push(format!(
                        "{name}: {amount} · selected unique roll {source} ({line})"
                    ));
                }
            }
            for line in item["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !selected_lines.contains(line)
                    && (!fixed.is_some_and(|rows| rows.iter().any(|row| row == line))
                        || (line.contains('(') && line.contains('-')))
                {
                    let (pool, efficiency) = spirit_scope(line);
                    spirit_pool_verified &= !pool;
                    spirit_efficiency_verified &= !efficiency;
                }
            }
            for line in item["verified_template_lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if selected_lines.contains(line) {
                    continue;
                }
                for s in line.lines().map(str::trim) {
                    if passive(&mut mods, &s.to_ascii_lowercase()) {
                        sources.push(format!("{name}: {s} · fixed unique template modifier"));
                    } else {
                        let (pool, efficiency) = spirit_scope(s);
                        spirit_pool_verified &= !pool;
                        spirit_efficiency_verified &= !efficiency;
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
                } else if !crate::energy_shield::is_typed_key(key) {
                    let (pool, efficiency) = spirit_scope(key);
                    spirit_pool_verified &= !pool;
                    spirit_efficiency_verified &= !efficiency;
                    omitted.push(format!(
                        "{name}: {spec} / {key} has no evaluator on this sheet."
                    ));
                }
            }
        }
        for stat in item["socket_stats"].as_array().into_iter().flatten() {
            if let (Some(key), Some(amount), Some(source)) = (
                stat[0].as_str(),
                stat[1].as_i64().filter(|n| (1..=100).contains(n)),
                stat[2].as_str(),
            ) && typed(&mut mods, key, amount)
            {
                let label = match key {
                    "base_fire_damage_resistance_%" => "Fire Resistance",
                    "base_cold_damage_resistance_%" => "Cold Resistance",
                    "mana_regeneration_rate_+%" => "Mana Regeneration Rate (%)",
                    "reservation_efficiency_+%_of_minion_skills" => {
                        "Minion Skill Reservation Efficiency (%)"
                    }
                    _ => key,
                };
                sources.push(format!("{name}: +{amount} {label} · {source}"));
            }
        }
        for (index, socket) in item["socket_details"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if socket["state"] == "unknown" {
                spirit_pool_verified = false;
                spirit_efficiency_verified = false;
            }
            // Socket text is reference evidence only unless the exact
            // supported effect appears among the verified typed rows.
            for line in socket["effects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let (pool, efficiency) = spirit_scope(line);
                let effect = &socket["checked_resource_effect"];
                let covered = effect["line"] == line
                    && (1..=100).contains(&effect["amount"].as_i64().unwrap_or_default())
                    && socket["name"].as_str().is_some_and(|name| {
                        let source = format!("{name} · socket {}", index + 1);
                        item["socket_stats"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|stat| {
                                stat[0] == effect["key"]
                                    && stat[1] == effect["amount"]
                                    && stat[2] == source
                            })
                    });
                // A checked item-owned socket amount belongs on this sceptre,
                // never on the wearer. Add it to the ordinary local affixes
                // before scaling the item's base Spirit exactly once.
                let checked_local = covered
                    && sceptre
                    && p["spirit"] == 100
                    && effect["key"] == "local_spirit_+%"
                    && effect["local"] == true;
                if checked_local {
                    let amount = effect["amount"].as_i64().expect("verified socket amount");
                    local_spirit += amount;
                    sources.push(format!(
                        "{name}: {amount:+}% local Spirit · {} · socket {}",
                        socket["name"].as_str().expect("verified socket source"),
                        index + 1
                    ));
                }
                let checked_efficiency = covered
                    && effect["key"] == "reservation_efficiency_+%_of_minion_skills"
                    && effect["local"] == false;
                spirit_pool_verified &= !pool || checked_local;
                spirit_efficiency_verified &= !efficiency
                    || checked_efficiency
                    || socket["ineligible_resource_effect"] == line;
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
                let total = crate::spirit::local_pool(low as f64, local_spirit as f64) as i64;
                mods.pool[2] += total;
                sources.push(format!(
                    "{name}: +{total} Spirit ({low} base, {local_spirit:+}% local)"
                ));
            } else {
                spirit_pool_verified = false;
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
    if !gear.is_empty() {
        omitted.push("Only recorded ordinary rolls and supported fixed template modifiers are counted. Quality, missing rolls and unsupported effects are not inferred.".into());
    }
    let core = character_stats::project([mods.character; 2]);
    let attributes = core.attributes.map(|[value, _]| value);
    let pools = i.level.and_then(crate::character_level::base_pools);
    let (max_life, max_mana) = pools.map_or((None, None), |base| {
        let (life, mana) = crate::character_level::maximum(crate::character_level::MaximumInput {
            flat_life: (base.life + mods.pool[0]) as f64,
            flat_mana: (base.mana + mods.pool[1]) as f64,
            strength: attributes[0],
            intelligence: attributes[2],
            increased_life: mods.pool_inc[0] as f64,
            increased_mana: mods.pool_inc[1] as f64,
            suppress_intelligence_mana: mods.no_int_mana,
            mana_from_one_sixth_of_life: i.mana_from_one_sixth_of_life,
        });
        (Some(life as i64), Some(mana as i64))
    });
    let mana = max_mana.map(|value| value as f64);
    // A generic unassigned attribute may become Strength; the current
    // maximum Life subtotal cannot then establish a Life-derived base.
    let life = (i.unassigned == 0)
        .then_some(max_life)
        .flatten()
        .map(|value| value as f64);
    let known_mana_regen = mods.mana_recovery.per_second(mana, life, 0.0);
    if known_mana_regen.is_some() {
        sources.push(mods.mana_recovery.inherent_description().into());
    }
    if let Some(description) = mods.mana_recovery.life_description(life) {
        sources.push(description);
    }
    let defences = crate::defences::evaluate_draft(gear, i.ordinary);
    if let Ok(verified) = &defences {
        omitted_passives.retain(|row| {
            !verified
                .applied_passives
                .contains(&(row.id.clone(), row.text.clone()))
        });
    }
    let energy_shield =
        crate::energy_shield::evaluate_draft(gear, i.ordinary, max_life.map(|value| value as f64));
    if let Ok(verified) = &energy_shield {
        omitted_passives.retain(|row| {
            !verified
                .applied_passives
                .contains(&(row.id.clone(), row.text.clone()))
        });
    }
    let runic_ward = crate::runic_ward::workspace(i.gear, i.ordinary);
    if let Ok(verified) = &runic_ward {
        omitted_passives.retain(|row| {
            !verified
                .applied_passives
                .contains(&(row.id.clone(), row.text.clone()))
        });
    }
    let life_recoup = crate::life_recoup::evaluate(
        &i.ordinary
            .iter()
            .map(|p| crate::life_recoup::Passive {
                id: &p.id,
                name: &p.name,
                lines: &p.stats,
            })
            .collect::<Vec<_>>(),
        i.gear,
    );
    let pool = crate::spirit::total_pool(
        mods.pool[2] as f64,
        mods.pool_inc[2] as f64,
        mods.no_spirit,
        from_life,
        max_life.map(|n| n as f64),
    );
    let spirit_pool = (spirit_pool_verified || mods.no_spirit)
        .then_some(pool)
        .flatten();
    let known_spirit = pool.unwrap_or_else(|| {
        crate::spirit::total_pool(
            mods.pool[2] as f64,
            mods.pool_inc[2] as f64,
            false,
            false,
            None,
        )
        .unwrap_or_default()
    }) as i64;
    if from_life {
        if max_life.is_some() {
            sources.push("Beidat's Will · recorded maximum Life contributes to Spirit.".into());
        } else {
            omitted_passives.push(crate::passive_coverage::OmittedLine {
                id: crate::spirit::BEIDATS_WILL_PASSIVE.into(),
                name: "Beidat's Will".into(),
                text: "+1 to Maximum Spirit per 25 Maximum Life (maximum Life unrecorded)".into(),
            });
        }
    }
    Ok(Sheet {
        attributes,
        known_life: max_life,
        known_mana: max_mana,
        known_mana_regen,
        known_spirit,
        spirit_pool,
        spirit_efficiency: mods.spirit_efficiency,
        spirit_efficiency_verified,
        periodic_life_recovery: gear.iter().find_map(PeriodicLifeRecovery::equipped_record),
        cast_speed_increased: mods.cast_speed,
        minion_damage_increased: mods.minion_damage,
        resistance_contributions: core.resistances.map(|r| r.uncapped[0]),
        max_resistance_contributions: mods.character.maximum_resistance,
        item_bases: bases,
        defences,
        energy_shield,
        runic_ward,
        life_recoup,
        sources,
        omitted,
        omitted_passives,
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
                mana_from_one_sixth_of_life: false,
                gear: crate::skill_system::GearContext::from_recorded(&[]),
            })
            .unwrap_err(),
            "Campaign contribution is outside the calculator input range."
        );
    }

    #[test]
    fn campaign_flat_rewards_scale_before_additive_increases() {
        let calculate = |campaign, level| {
            let passive = [super::PassiveInput {
                id: "test-node".into(),
                name: "Growth".into(),
                stats: vec!["10% increased maximum Life".into()],
            }];
            super::evaluate(super::Input {
                class: [7, 7, 15],
                level,
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &passive,
                campaign,
                mana_from_one_sixth_of_life: false,
                gear: crate::skill_system::GearContext::from_recorded(&[]),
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
            super::PassiveInput {
                id: "known".into(),
                name: "Known stats".into(),
                stats: [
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
            },
            super::PassiveInput {
                id: "other".into(),
                name: "Other actor or condition".into(),
                stats: [
                    "Attributes from all passives are doubled",
                    "Minions have +20% to Cold Resistance",
                    "+50 to Spirit when you have killed Recently",
                ]
                .map(str::to_owned)
                .to_vec(),
            },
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
            mana_from_one_sixth_of_life: false,
            gear: crate::skill_system::GearContext::from_recorded(&gear),
        })
        .unwrap();
        assert_eq!(r.attributes, [12, 7, 20]);
        assert_eq!(r.known_life, Some(798));
        assert_eq!(r.known_mana, Some(279));
        assert_eq!(r.known_spirit, 156);
        assert_eq!(r.resistance_contributions, [0, 13, 0, 0]);
        assert_eq!(r.max_resistance_contributions, [2, 2, 2, 0]);
        assert_eq!(r.item_bases, [[0, 0], [0, 0], [180, 180], [0, 0]]);
        assert_eq!(r.omitted.len(), 3);
        assert_eq!(r.omitted_passives.len(), 3);
    }
}
