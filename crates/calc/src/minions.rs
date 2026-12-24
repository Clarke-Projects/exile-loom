//! Checked minion basic-action model and Magus per-hit/per-cast model.
//! No AI behavior, enemy mitigation, secondary multi-hit rate, or Magus cadence.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[path = "minion_defence.rs"]
mod defence;
pub use defence::{Defences, RESISTANCES};

static TABLES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/minion-inputs.json"))
        .expect("bundled minion inputs")
});

pub(crate) fn is_infernal_hound(g: &Value) -> bool {
    let id = text(g, "id");
    !id.is_empty() && normalize_gem_id(id) == normalize_gem_id(text(&TABLES["hound"], "id"))
}

fn normalize_gem_id(id: &str) -> String {
    id.replace("/Items/Gems/", "/Items/Gem/")
}

/// Pinned ordinary ascendancy grant: a zero-base-reservation roster.
/// The application must prove the exact selected grant; never generalize to
/// an arbitrary skill whose reservation data is absent.
pub fn infernal_hound_grant_roster() -> Option<u64> {
    let row = &TABLES["hound"];
    (row["base_reservation"].as_f64()? == 0.)
        .then(|| row["count"].as_u64())
        .flatten()
}

/// Current grant capacity, not a count invented from a missing cost.
pub fn infernal_hound_grant_roster_for(detail: &Value) -> Option<u64> {
    if detail.get("sourceRequirements").is_none() {
        return infernal_hound_grant_roster();
    }
    let max = detail["sourceMaxLevel"].as_u64()?;
    if !(1..=40).contains(&max) || detail["state"] != "released" {
        return None;
    }
    let mut capacity = None;
    for rank in 1..=max {
        let checked = crate::catalog_skill::evaluate(detail, rank).ok()?;
        let grant = checked.actions.iter().find(|a| {
            a.id == "SummonInfernalHoundPlayer"
                && a.has_type("CreatesMinion")
                && a.has_type("HasReservation")
                && a.has_exact_level
        })?;
        // Hound is the exact previously established zero-reservation class
        // grant. Any new nonzero source reservation invalidates that rule.
        if grant.reservations.values().any(|v| *v != 0.) {
            return None;
        }
        let mut stats = grant
            .components
            .iter()
            .filter(|c| c.source_stat_set_id.as_deref() == Some("SummonInfernalHoundPlayer"));
        let stat = stats.next()?;
        if stats.next().is_some() {
            return None;
        }
        let count = u64::try_from(
            *stat
                .source_stats
                .get("number_of_infernal_familiars_allowed")?,
        )
        .ok()?;
        if count == 0
            || count > 100
            || stat
                .source_stats
                .get("skill_desired_amount_override")
                .and_then(|v| u64::try_from(*v).ok())
                != Some(count)
            || capacity.is_some_and(|n| n != count)
        {
            return None;
        }
        capacity = Some(count);
    }
    capacity
}

/// Select the grant rank from the exact published character-level track.
pub fn infernal_hound_grant_level(character_level: u64) -> Option<u64> {
    if !(1..=100).contains(&character_level) {
        return None;
    }
    TABLES["hound"]["required_levels"]
        .as_object()?
        .iter()
        .filter_map(|(lv, required)| {
            (required.as_u64()? <= character_level)
                .then(|| lv.parse::<u64>().ok())
                .flatten()
        })
        .max()
}

/// Select the grant's own rank track from the active game version.
pub fn infernal_hound_grant_level_for(detail: &Value, character_level: u64) -> Option<u64> {
    if detail.get("sourceRequirements").is_none() {
        return infernal_hound_grant_level(character_level);
    }
    if !detail["effects"]
        .as_array()?
        .iter()
        .any(|e| e["id"] == "SummonInfernalHoundPlayer")
    {
        return None;
    }
    current_grant_level(detail, character_level)
}

/// Pure natural-rank lookup. The caller must independently verify an
/// allocated grant owns this exact active-version rank track.
pub fn current_grant_level(detail: &Value, character_level: u64) -> Option<u64> {
    if !(1..=100).contains(&character_level) || detail["state"] != "released" {
        return None;
    }
    let max = detail["sourceMaxLevel"].as_u64()?;
    if !(1..=40).contains(&max) {
        return None;
    }
    let mut previous = 0;
    let mut rank = None;
    for lv in 1..=max {
        let required = detail["sourceRequirements"][lv.to_string()]["level"].as_u64()?;
        if required < previous || !(1..=100).contains(&required) {
            return None;
        }
        previous = required;
        if required <= character_level {
            rank = Some(lv);
        }
    }
    rank
}

/// Exact source identity and scope in a projected native snapshot.
fn snapshot_hound_capacity(b: &Value) -> Option<u64> {
    if b["character_class"] != "Witch" || b["ascendancy"] != "Infernalist" {
        return None;
    }
    let tree = b["tree"].as_array()?;
    let exact = |id: &str, stat: &str| {
        let mut rows = tree.iter().filter(|n| n["id"] == id);
        let row = rows.next()?;
        (rows.next().is_none()
            && row["allocation"] == "asc"
            && row["stats"].as_array()?.as_slice() == [Value::from(stat)])
        .then_some(())
    };
    exact("17754", "Grants Skill: Summon Infernal Hound")?;
    let base = infernal_hound_grant_roster()?;
    if tree.iter().any(|n| n["id"] == "10694") {
        exact("10694", "Summon 2 additional Infernal Hounds")?;
        Some(base + 2)
    } else {
        Some(base)
    }
}

/// Derive the free tree skill's base from the pinned character-level track;
/// +minion item levels remain separate and don't modify the grant requirement.
pub(crate) fn infernal_hound_base(b: &Value, g: &Value) -> Result<(u64, f64), &'static str> {
    if !is_infernal_hound(g) {
        return Err("Not the exact Infernal Hound grant");
    }
    let capacity = snapshot_hound_capacity(b)
        .ok_or("Loyal Hellhound and any Loyal Pack effect must have exact allocated sources")?;
    if b["gems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| is_infernal_hound(g))
        .count()
        != 1
    {
        return Err("Duplicate Infernal Hound group");
    }
    if g.get("count")
        .is_some_and(|count| !count.is_null() && count.as_u64().is_none_or(|n| n > capacity))
    {
        return Err("Infernal Hound recorded count exceeds the verified granted roster");
    }
    let character_level = b["level"]
        .as_u64()
        .ok_or("Missing character level for the Infernal Hound grant")?;
    let level = infernal_hound_grant_level(character_level)
        .ok_or("Missing supported Infernal Hound base level")?;
    let cost = TABLES["hound"]["base_reservation"]
        .as_f64()
        .ok_or("Missing Infernal Hound base Spirit reservation")?;
    Ok((level, cost))
}

pub(crate) fn infernal_hound_support_reservation(id: &str) -> Option<f64> {
    let costs = &TABLES["hound"]["approved_support_reservations"];
    costs[id]
        .as_f64()
        .or_else(|| costs[normalize_gem_id(id)].as_f64())
        .or_else(|| costs[id.replace("/Items/Gem/", "/Items/Gems/")].as_f64())
}

/// Base cap of an exact source-owned Rage actor. Historical source rows
/// without the mechanic do not imply a cap or permit a Rage scenario.
pub fn minion_base_rage_cap(detail: &Value) -> Option<u16> {
    let source = &detail["sourceMinionRage"];
    let basic = &detail["sourceMinionBasic"];
    if source["schema"] != 1
        || basic["schema"] != 1
        || source["actor"] != basic["actor"]
        || source["grant"] != basic["grant"]
        || source["basic"] != basic["action"]
        || basic["attack"] != true
        || source["actor"].as_str().is_none()
    {
        return None;
    }
    source["maxBaseRage"]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|n| (1..=10000).contains(n))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MinionOptions {
    pub recent_player_hit: bool,
    pub minions_in_presence: bool,
    /// Explicit number of different damaging skills used recently. None
    /// leaves the conditional Djinn multiplier outside the subtotal.
    pub recent_damaging_skills: Option<u16>,
    pub command_ally: Option<crate::minion_commands::CommandAlly>,
    /// Explicit base-Rage reference for source-verified minions, excluding unknown quality and other Rage-effect modifiers.
    pub minion_base_rage: Option<u16>,
    /// Explicit one eligible Ice Armour recipient's incoming hit after other
    /// mitigation, before Ice Armour; never treated as changing the roster.
    pub ice_armour_recipient_hit: Option<f64>,
    /// Internally derived selected character sheet attributes, never caller scenario inputs.
    pub character_attributes: Option<[i64; 3]>,
}
#[derive(Debug)]
pub struct Hit {
    pub minimum: f64,
    pub maximum: f64,
    pub average: Option<f64>,
    pub crit_chance: Option<f64>,
    pub crit_bonus: Option<f64>,
    pub damage_types: BTreeMap<String, [f64; 2]>,
}
#[derive(Debug)]
pub struct DamageModifiers {
    pub increased: f64,
    pub more_multiplier: f64,
    pub increased_attack_speed: f64,
    pub increased_cast_speed: f64,
}
impl DamageModifiers {
    fn from_mods(m: &Mods, o: MinionOptions, native_scaling: f64) -> Self {
        Self {
            increased: m.inc + if o.recent_player_hit { m.if_hit } else { 0. },
            more_multiplier: m.more * native_scaling,
            increased_attack_speed: m.attack,
            increased_cast_speed: m.cast,
        }
    }
}
#[derive(Debug)]
pub struct BasicAction {
    pub gem_id: String,
    pub name: String,
    pub action: String,
    pub base_level: u64,
    pub defence: Defences,
    pub modifiers: DamageModifiers,
    pub base_action_seconds: f64,
    pub effective_level: u64,
    pub attack: bool,
    pub hit: Hit,
    pub action_rate: f64,
    pub dps_per_minion: f64,
    /// Legacy standalone preview count; absent input used one model instance.
    pub count: u64,
    /// Explicit count on a unique exact saved snapshot group. None is not one.
    pub recorded_count: Option<u64>,
    pub sources: Vec<String>,
}
/// Sum only independently repeatable, known groups. This subtotal is not
/// a claim of per-target uptime or a number for unresolved groups.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KnownBasicRosterDps {
    pub known_groups: usize,
    pub unresolved_groups: usize,
    pub known_minions: u64,
    pub dps: f64,
}

pub fn known_basic_roster_dps(actions: &[BasicAction]) -> Option<KnownBasicRosterDps> {
    let mut ids = std::collections::BTreeMap::new();
    for a in actions {
        *ids.entry(a.gem_id.as_str()).or_insert(0usize) += 1;
    }
    let mut out = KnownBasicRosterDps::default();
    for (id, occurrences) in ids {
        let contribution = (occurrences == 1)
            .then(|| actions.iter().find(|action| action.gem_id == id))
            .flatten()
            .and_then(|action| {
                crate::damage::MinionRosterDps::from_known(
                    action.recorded_count?,
                    action.dps_per_minion,
                )
            });
        if let Some(group) = contribution {
            out.known_groups += 1;
            out.known_minions = out.known_minions.checked_add(group.count)?;
            out.dps += group.total;
        } else {
            out.unresolved_groups += 1;
        }
    }
    (out.known_groups > 0 && out.dps.is_finite()).then_some(out)
}

#[derive(Debug)]
pub struct MagusPart {
    pub name: String,
    pub modifiers: DamageModifiers,
    pub hit: Hit,
}
#[derive(Debug)]
pub struct MagusSpell {
    pub name: String,
    pub effective_level: u64,
    pub parts: Vec<MagusPart>,
    pub mana_per_cast: Option<f64>,
    pub sources: Vec<String>,
}
#[derive(Debug)]
pub struct MagusReport {
    pub base_level: u64,
    pub defence: Defences,
    pub effective_level: u64,
    pub distinct_spells: usize,
    pub more_per_roster_percent: f64,
    pub spells: Vec<MagusSpell>,
    pub sources: Vec<String>,
}
#[derive(Debug)]
pub struct MinionReport {
    pub basic_actions: Vec<BasicAction>,
    pub magus: Option<MagusReport>,
    pub magus_unavailable: Option<&'static str>,
    pub unmodeled_minions: Vec<(String, Option<u64>, Option<u64>, &'static str)>,
}
const TYPES: [&str; 5] = ["physical", "cold", "fire", "lightning", "chaos"];
#[derive(Clone, Debug)]
struct Mods {
    defence: defence::Modifiers,
    minion_levels: f64,
    inc: f64,
    spell_inc: f64,
    if_hit: f64,
    attack: f64,
    cast: f64,
    cast_more: f64,
    crit: f64,
    bonus: f64,
    more: f64,
    typed_inc: [f64; 5],
    type_more: [f64; 5],
    gain: [f64; 5],
    physical_gain: [f64; 5],
    added_any: [[f64; 2]; 5],
    added_attack: [[f64; 2]; 5],
    no_crit: bool,
    sources: Vec<String>,
}
impl Default for Mods {
    fn default() -> Self {
        Self {
            defence: defence::Modifiers::default(),
            minion_levels: 0.,
            inc: 0.,
            spell_inc: 0.,
            if_hit: 0.,
            attack: 0.,
            cast: 0.,
            cast_more: 1.,
            crit: 0.,
            bonus: 0.,
            more: 1.,
            typed_inc: [0.; 5],
            type_more: [1.; 5],
            gain: [0.; 5],
            physical_gain: [0.; 5],
            added_any: [[0.; 2]; 5],
            added_attack: [[0.; 2]; 5],
            no_crit: false,
            sources: Vec::new(),
        }
    }
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn tag(v: &Value, t: &str) -> bool {
    v["tags"]
        .as_array()
        .is_some_and(|x| x.iter().any(|a| a == t))
}
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v[k].as_array().into_iter().flatten()
}
fn pct(line: &str, suffix: &str) -> Option<(f64, bool)> {
    let l = line.strip_suffix(suffix)?;
    for (tail, sign, more) in [
        ("% increased ", 1., false),
        ("% reduced ", -1., false),
        ("% more ", 1., true),
        ("% less ", -1., true),
    ] {
        if let Some(v) = l.strip_suffix(tail) {
            return Some((v.parse::<f64>().ok()? * sign, more));
        }
    }
    None
}
fn add(m: &mut Mods, code: &str, v: f64, label: &str, src: &str, o: MinionOptions) {
    m.defence.item(code, v, label, src, o.minions_in_presence);
    let route =
        crate::equipment_effects::route_minion(crate::equipment_effects::Owner::Wearer, code);
    apply_routed(m, route, v, label, src, o);
}

fn apply_routed(
    m: &mut Mods,
    route: crate::equipment_effects::Route,
    value: f64,
    label: &str,
    source: &str,
    options: MinionOptions,
) -> bool {
    use crate::equipment_effects::{Condition, Kind, Route};
    let Route::Apply { kind, when } = route else {
        return false;
    };
    if when == Condition::InWearerPresence && !options.minions_in_presence {
        return false;
    }
    let out = match kind {
        Kind::Damage if when == Condition::WearerHitRecently => &mut m.if_hit,
        Kind::Damage => &mut m.inc,
        Kind::SpellDamage => &mut m.spell_inc,
        Kind::PhysicalDamage => &mut m.typed_inc[0],
        Kind::AttackSpeed => &mut m.attack,
        Kind::CastSpeed => &mut m.cast,
        Kind::AttackAndCastSpeed => {
            m.attack += value;
            &mut m.cast
        }
        Kind::CritChance => &mut m.crit,
        Kind::CritBonus => &mut m.bonus,
        Kind::MinionGemLevel => &mut m.minion_levels,
        Kind::PhysicalAsCold => &mut m.physical_gain[1],
        Kind::Added {
            kind,
            upper,
            attacks_only,
        } => {
            let group = if attacks_only {
                &mut m.added_attack
            } else {
                &mut m.added_any
            };
            &mut group[kind][usize::from(upper)]
        }
    };
    *out += value;
    let suffix = if when == Condition::WearerHitRecently && !options.recent_player_hit {
        " (conditional, not active)"
    } else {
        ""
    };
    m.sources.push(format!("{source}: {label}{suffix}"));
    true
}
fn passive(m: &mut Mods, raw: &str, src: &str, o: MinionOptions) {
    let line = raw.replace('’', "'");
    m.defence.passive(&line, src);
    if let Some(v) = line
        .strip_suffix(" to Level of all Minion Skills")
        .and_then(|s| s.parse::<f64>().ok())
    {
        add(m, "minion_skill_gem_level_+", v, &line, src, o);
        return;
    }
    let Some(s) = line
        .strip_prefix("Minions deal ")
        .or_else(|| line.strip_prefix("Minions have "))
    else {
        return;
    };
    for (suffix, code) in [
        ("Damage", "minion_damage_+%"),
        (
            "Damage if you've Hit Recently",
            "minion_damage_+%_if_enemy_hit_recently",
        ),
        ("Attack Speed", "minion_attack_speed_+%"),
        ("Cast Speed", "minion_cast_speed_+%"),
        ("Attack and Cast Speed", "minion_attack_and_cast_speed_+%"),
        ("Critical Hit Chance", "minion_critical_strike_chance_+%"),
        (
            "Critical Damage Bonus",
            "minion_critical_strike_multiplier_+",
        ),
    ] {
        if let Some((v, is_more)) = pct(s, suffix) {
            if code == "minion_damage_+%" && is_more {
                m.more *= 1. + v / 100.;
                m.sources.push(format!("{src}: {line}"));
            } else if !is_more {
                add(m, code, v, &line, src, o);
            }
            return;
        }
    }
    for (i, t) in TYPES.iter().enumerate() {
        if let Some((v, false)) = pct(s, &format!("{}{} Damage", t[..1].to_uppercase(), &t[1..])) {
            m.typed_inc[i] += v;
            m.sources.push(format!("{src}: {line}"));
            return;
        }
    }
}
fn modifiers(b: &Value, o: MinionOptions) -> Result<Mods, &'static str> {
    let mut m = Mods::default();
    let mut slots = BTreeSet::new();
    let equipment = crate::skill_system::GearContext::from_snapshot(b)?;
    for item in equipment.wearer_grant_sources() {
        let slot = text(item, "slot");
        if slot.is_empty() || !slots.insert(slot) {
            return Err("Missing or repeated equipment slot in minion input");
        }
        for s in item["stats"].as_array().ok_or("Missing item rolls")? {
            let code = s[0].as_str().ok_or("Invalid item roll ID")?;
            let n = s[1].as_f64().ok_or("Invalid item roll value")?;
            add(
                &mut m,
                code,
                n,
                s[2].as_str().unwrap_or(code),
                &format!("{} · {slot}", text(item, "name")),
                o,
            );
        }
    }
    let mut seen = BTreeSet::new();
    for n in b["tree"]
        .as_array()
        .ok_or("Missing minion passive allocations")?
    {
        if !seen.insert(text(n, "id")) {
            return Err("Duplicate passive in minion input");
        }
        for stat in n["stats"]
            .as_array()
            .ok_or("Missing passive stats")?
            .iter()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
        {
            passive(&mut m, stat, text(n, "name"), o);
        }
    }
    Ok(m)
}
fn gem_name(g: &Value) -> &str {
    text(g, "name")
}
fn apply_support(
    m: &mut Mods,
    g: &Value,
    is_attack: bool,
    area: bool,
    child: bool,
) -> Result<(), &'static str> {
    let n = gem_name(g);
    if !text(g, "id").contains("/SupportGem") {
        return Ok(());
    }
    m.defence.support(n);
    let effect = match n {
        "Minion Mastery" if !child => {
            m.minion_levels += 1.;
            "+1 minion skill level"
        }
        "Minion Mastery" => return Ok(()), // Parent level already counted, not a child-spell support.
        "Feeding Frenzy I" => {
            m.more *= 1.3;
            "30% more minion damage"
        }
        "Feeding Frenzy II" => {
            m.more *= 1.35;
            "35% more minion damage"
        }
        "Meat Shield I" => {
            m.more *= 0.65;
            "35% less minion damage"
        }
        "Meat Shield II" => {
            m.more *= 0.60;
            "40% less minion damage dealt; 40% less damage taken (not a hit modifier)"
        }
        "Rapid Attacks I" if is_attack => {
            m.attack += 15.;
            "+15% attack speed"
        }
        "Rapid Attacks II" if is_attack => {
            m.attack += 20.;
            "+20% attack speed"
        }
        "Rapid Casting I" if !is_attack && !child => {
            m.cast += 15.;
            "+15% cast speed"
        }
        "Rapid Casting II" if !is_attack && !child => {
            m.cast += 20.;
            "+20% cast speed"
        }
        "Rapid Attacks I" | "Rapid Attacks II" | "Rapid Casting I" | "Rapid Casting II" => {
            return Ok(());
        }
        "Cold Attunement" => {
            m.gain[1] += 25.;
            m.type_more[2] *= 0.5;
            m.type_more[3] *= 0.5;
            "25% gained as cold; half fire/lightning damage"
        }
        "Brutality I" | "Brutality II" => {
            m.gain[0] += if n == "Brutality I" { 25. } else { 30. };
            for i in 1..=3 {
                m.type_more[i] *= 0.5;
            }
            "extra physical; half elemental damage"
        }
        "Pure Brutality" => {
            m.type_more[0] *= 1.30;
            for i in 1..=4 {
                m.type_more[i] = 0.;
            }
            "30% more physical; no elemental/chaos damage"
        }
        "Concentrated Area" if child && area => {
            m.more *= 1.30;
            "30% more area damage"
        }
        "Controlled Destruction" if child && !is_attack => {
            m.more *= 1.30;
            m.no_crit = true;
            "30% more spell damage; cannot crit"
        }
        "Last Gasp" => "delays death by 4 seconds after reaching zero Life; no basic-hit modifier",
        "Elemental Army" => "+30% to minion elemental resistances; no basic-hit modifier",
        "Freeze" | "Efficiency I" | "Efficiency II" | "Zenith II" | "Concentrated Area" => {
            return Ok(());
        }
        _ => return Err("Unmodeled minion support; no complete minion result inferred"),
    };
    m.sources.push(format!("{n}: {effect}"));
    Ok(())
}
/// Current source support numbers are read from exact resolved stat IDs,
/// not the legacy names/percentages table. Unknown effects remain omitted.
fn current_basic_support(
    m: &mut Mods,
    link: &crate::skill_resources::Support<'_>,
    attack: bool,
) -> Result<(), &'static str> {
    let effect = crate::skill_resources::support_effect(link)
        .ok_or("Missing exact current support action.")?;
    if link
        .detail
        .is_none_or(|d| d.get("sourceRequirements").is_none())
    {
        return Err("Missing versioned support data.");
    }
    let [component] = effect["levels"]["1"]["effects"]
        .as_array()
        .ok_or("Missing exact support rank.")?
        .as_slice()
    else {
        return Err("Ambiguous current support statset.");
    };
    let stats = component["sourceStats"]
        .as_object()
        .ok_or("Missing resolved support stats.")?;
    let mut applied = false;
    for (id, v) in stats {
        let n = v
            .as_f64()
            .filter(|n| n.is_finite() && (-1000. ..=10000.).contains(n))
            .ok_or("Invalid current support value.")?;
        let more = 1. + n / 100.;
        match id.as_str() {
            "feeding_frenzy_minion_damage_+%_final"
            | "support_meat_shield_minion_damage_+%_final"
            | "support_faster_attacks_damage_+%_final"
                if more >= 0. =>
            {
                m.more *= more
            }
            "attack_speed_+%" if attack => m.attack += n,
            "base_cast_speed_+%" if !attack => m.cast += n,
            "support_slow_cast_cast_speed_+%_final" if !attack && more >= 0. => m.cast_more *= more,
            "support_slow_cast_spell_damage_+%_final" if !attack && more >= 0. => m.more *= more,
            "non_skill_base_all_damage_%_to_gain_as_cold" => m.gain[1] += n,
            "non_skill_base_all_damage_%_to_gain_as_physical" => m.gain[0] += n,
            "support_fire_and_lightning_damage_+%_final" if more >= 0. => {
                m.type_more[2] *= more;
                m.type_more[3] *= more;
            }
            "support_steel_infusion_elemental_damage_+%_final" if more >= 0. => {
                for k in 1..=3 {
                    m.type_more[k] *= more;
                }
            }
            "support_brutality_physical_damage_+%_final" if more >= 0. => m.type_more[0] *= more,
            "deal_no_elemental_damage" if n == 1. => {
                for k in 1..=3 {
                    m.type_more[k] = 0.;
                }
            }
            "base_deal_no_chaos_damage" if n == 1. => m.type_more[4] = 0.,
            "supported_minion_skill_gem_level_+" => continue,
            _ if m.defence.current_support(id, n, link.name) => {}
            _ => continue,
        }
        applied = true;
        m.sources.push(format!(
            "{}: exact current support stat {id} {n:+}.",
            link.name
        ));
    }
    if !applied {
        return Err("No checked current basic-hit support modifier.");
    }
    Ok(())
}

fn decimal(v: f64, places: i32) -> f64 {
    let f = 10_f64.powi(places);
    (v * f + 1e-8).round() / f
}
fn hit(
    base: &Value,
    m: &Mods,
    o: MinionOptions,
    main: &str,
    crit: Option<f64>,
    attack: bool,
) -> Result<Hit, &'static str> {
    let lo = base[0].as_f64().ok_or("Missing pinned base hit range")?;
    let hi = base[1].as_f64().ok_or("Missing pinned base hit range")?;
    let more = m.more * base[2].as_f64().unwrap_or(1.);
    let mut damage_types = BTreeMap::new();
    for (i, t) in TYPES.iter().enumerate() {
        let own = if main == *t { 1. } else { 0. };
        let gained = (m.gain[i]
            + if main == "physical" {
                m.physical_gain[i]
            } else {
                0.
            })
            / 100.;
        let f = (1.
            + (m.inc
                + if attack { 0. } else { m.spell_inc }
                + if o.recent_player_hit { m.if_hit } else { 0. }
                + m.typed_inc[i])
                / 100.)
            .max(0.)
            * more
            * m.type_more[i];
        let flat =
            |end: usize| m.added_any[i][end] + if attack { m.added_attack[i][end] } else { 0. };
        let ends = [
            decimal(((own + gained) * lo + flat(0)) * f, 0),
            decimal(((own + gained) * hi + flat(1)) * f, 0),
        ];
        if ends[1] > 0. {
            damage_types.insert(t.to_string(), ends);
        }
    }
    let minimum = damage_types.values().map(|b| b[0]).sum::<f64>();
    let maximum = damage_types.values().map(|b| b[1]).sum::<f64>();
    let crit_chance = crit.map(|p| {
        if m.no_crit {
            0.
        } else {
            (p * (1. + m.crit / 100.)).clamp(0., 100.)
        }
    });
    let bonus = crit.map(|_| (100. + m.bonus).max(0.));
    let average = crit_chance
        .zip(bonus)
        .map(|(p, b)| (minimum + maximum) / 2. * (1. + p * b / 10000.));
    Ok(Hit {
        minimum,
        maximum,
        average,
        crit_chance,
        crit_bonus: bonus,
        damage_types,
    })
}
pub(crate) struct BasicHitProjection {
    pub hit: Hit,
    defences: defence::Modifiers,
    pub rate: Option<f64>,
    pub sources: Vec<String>,
}

impl BasicHitProjection {
    pub(crate) fn current_defences(&self, detail: &Value, rank: u64) -> Option<Defences> {
        self.defences.evaluate_current(detail, rank)
    }
    pub(crate) fn historical_defences(&self, id: &str, rank: u64) -> Defences {
        self.defences.evaluate(id, rank)
    }
}

pub(crate) fn basic_hit_with_inputs(
    curve: &Value,
    crit: Option<f64>,
    attack: bool,
    seconds: Option<f64>,
    input: &crate::skill_system::Input<'_>,
    options: MinionOptions,
) -> Result<BasicHitProjection, &'static str> {
    typed_basic_hit_with_inputs(
        curve,
        crit,
        attack,
        seconds,
        if attack { "physical" } else { "cold" },
        input,
        options,
    )
}

/// Shared wearer-to-minion ownership projection. No action-specific scaling
/// is selected here.
fn owner_modifiers(
    input: &crate::skill_system::Input<'_>,
    options: MinionOptions,
) -> Result<Mods, &'static str> {
    let mut mods = Mods::default();
    let mut slots = BTreeSet::new();
    for item in input
        .equipment
        .wearer_grant_sources()
        .iter()
        .filter(|item| item["catalog_base_units"] == true)
    {
        let Some(slot) = item["slot"].as_str() else {
            continue;
        };
        if !slots.insert(slot) {
            return Err("Duplicate active minion equipment slot");
        }
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for stat in item[field].as_array().into_iter().flatten() {
                let (Some(code), Some(amount)) = (stat[0].as_str(), stat[1].as_f64()) else {
                    continue;
                };
                if !(-1000. ..=10000.).contains(&amount) || code == "minion_skill_gem_level_+" {
                    continue;
                }
                add(
                    &mut mods,
                    code,
                    amount,
                    stat[2].as_str().unwrap_or(code),
                    name,
                    options,
                );
            }
        }
    }
    for (id, value, route) in input.equipment.recipient_rows() {
        apply_routed(
            &mut mods,
            *route,
            f64::from(*value),
            id,
            "Transferred equipped modifier",
            options,
        );
    }
    for (name, line) in input.passives.minion_lines() {
        passive(&mut mods, line, name, options);
    }
    Ok(mods)
}

pub(crate) fn typed_basic_hit_with_inputs(
    curve: &Value,
    crit: Option<f64>,
    attack: bool,
    seconds: Option<f64>,
    element: &str,
    input: &crate::skill_system::Input<'_>,
    options: MinionOptions,
) -> Result<BasicHitProjection, &'static str> {
    if !TYPES.contains(&element) {
        return Err("Missing exact damage element for the minion action.");
    }
    let mut mods = owner_modifiers(input, options)?;
    let mut seen = BTreeSet::new();
    for link in input.links.into_iter().flatten() {
        if !seen.insert(link.id) {
            return Err("Duplicate support on minion skill.");
        }
        // Levels are already projected by shared rank. Supports without a
        // unique released effect never supply numbers to this actor.
        if link.id == "Metadata/Items/Gems/SupportGemMinionMastery" {
            continue;
        }
        if input.detail.get("sourceMinionBasic").is_some() {
            if current_basic_support(&mut mods, link, attack).is_err() {
                mods.sources.push(format!(
                    "{}: no checked current modifier for this basic action.",
                    link.name
                ));
            }
            continue;
        }
        let row = serde_json::json!({"id":link.id, "name":link.name});
        if crate::skill_resources::support_effect(link).is_none()
            || apply_support(&mut mods, &row, attack, false, false).is_err()
        {
            mods.sources.push(format!(
                "{}: no checked modifier for this basic action.",
                link.name
            ));
        }
    }
    if attack && input.detail["sourceMinionRage"]["schema"] == 1 {
        let row = &input.detail["sourceMinionRage"];
        let basic = &input.detail["sourceMinionBasic"];
        if row["actor"] != basic["actor"]
            || row["grant"] != basic["grant"]
            || row["basic"] != basic["action"]
        {
            return Err("Rage source lacks exact basic-action ownership.");
        }
        let cap =
            u64::from(minion_base_rage_cap(input.detail).ok_or("Missing verified Rage cap.")?);
        let damage = row["attackDamageFinalPermyriadPerRage"]
            .as_u64()
            .filter(|n| *n <= 10000)
            .ok_or("Missing verified damage per Rage.")?;
        let speed = row["attackSpeedIncreasedPerRage"]
            .as_u64()
            .filter(|n| *n <= 100)
            .ok_or("Missing verified attack speed per Rage.")?;
        if let Some(rage) = options.minion_base_rage {
            let rage = u64::from(rage);
            if rage > cap {
                return Err("Selected minion Rage exceeds verified base cap.");
            }
            mods.more *= 1. + (damage * rage) as f64 / 10000.;
            mods.attack += (speed * rage) as f64;
            mods.sources.push(format!("Explicit {rage}/{cap} base Rage (zero-quality reference): {:.1}% more Attack Damage, {}% increased Attack Speed. Other Rage-effect modifiers and sustained Rage are not inferred.", (damage * rage) as f64 / 100., speed * rage));
        } else {
            mods.sources.push(format!(
                "Rage is not assumed. Choose an explicit base-Rage reference between 0 and {cap}."
            ));
        }
    }
    let mut h = hit(curve, &mods, options, element, crit, attack)?;
    if let Some(base) = input.detail["sourceMinionActors"]["baseCritBonus"]
        .as_f64()
        .filter(|n| n.is_finite() && (0. ..=10000.).contains(n))
    {
        h.crit_bonus = h.crit_chance.map(|_| (base + mods.bonus).max(0.));
        h.average = h
            .crit_chance
            .zip(h.crit_bonus)
            .map(|(chance, bonus)| (h.minimum + h.maximum) / 2. * (1. + chance * bonus / 10000.));
    }
    let rate = seconds.filter(|v| *v > 0.).map(|seconds| {
        let increase = if attack { mods.attack } else { mods.cast };
        decimal(
            (1. + increase / 100.).max(0.) * (if attack { 1. } else { mods.cast_more }) / seconds,
            2,
        )
    });
    Ok(BasicHitProjection {
        hit: h,
        rate,
        defences: mods.defence,
        sources: mods.sources,
    })
}

/// Verified command-component subtotal. Scope is explicit: a secondary
/// explosion is not a spell. Command rate and unverified added-damage
/// effectiveness are deliberately outside this calculation.
pub(crate) fn command_hit_with_inputs(
    part: &crate::minion_commands::CurrentCommandPart,
    action_types: &[String],
    input: &crate::skill_system::Input<'_>,
    options: MinionOptions,
    intrinsic_increased: f64,
) -> Option<crate::minion_commands::CommandHitSubtotal> {
    use crate::minion_commands::{CommandDamageScope, CommandHitSubtotal};
    let mut mods = owner_modifiers(input, options).ok()?;
    mods.inc += intrinsic_increased;
    let mut omitted = Vec::new();
    let mut seen = BTreeSet::new();
    for link in input.links? {
        if !seen.insert(link.id) {
            return None;
        }
        let effect = crate::skill_resources::support_effect(link)?;
        if link
            .detail
            .is_none_or(|d| d.get("sourceRequirements").is_none())
        {
            return None;
        }
        let [component] = effect["levels"]["1"]["effects"].as_array()?.as_slice() else {
            return None;
        };
        let stats = component["sourceStats"].as_object()?;
        let rule = &effect["supportRules"];
        // Only direct, simple OR type expressions are projected here. A
        // support ignoring minion types must not be copied from the wearer.
        let simple = |v: &Value| -> Option<Vec<String>> {
            v.as_array()?
                .iter()
                .map(|t| t.as_str().map(str::to_owned))
                .collect()
        };
        let allowed = simple(&rule["allowed_types"]);
        let excluded = if rule.get("excluded_types").is_none() {
            Some(Vec::new())
        } else {
            simple(&rule["excluded_types"])
        };
        let direct = rule["ignore_minion_types"] == false
            && allowed
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|t| action_types.contains(t)))
            && excluded
                .as_ref()
                .is_some_and(|tags| !tags.iter().any(|t| action_types.contains(t)));
        let mut applied = false;
        for (id, value) in stats {
            let n = value
                .as_f64()
                .filter(|n| n.is_finite() && (-1000. ..=10000.).contains(n))?;
            let more = 1. + n / 100.;
            // Exact actor-wide effects on an already validated link do not
            // depend on whether the minion uses a spell or weapon command.
            match id.as_str() {
                "feeding_frenzy_minion_damage_+%_final"
                | "support_meat_shield_minion_damage_+%_final"
                    if more >= 0. =>
                {
                    mods.more *= more;
                }
                "support_faster_attacks_damage_+%_final"
                    if direct && part.damage_scope == CommandDamageScope::Attack && more >= 0. =>
                {
                    mods.more *= more;
                }
                "support_slow_cast_spell_damage_+%_final"
                    if direct && part.damage_scope == CommandDamageScope::Spell && more >= 0. =>
                {
                    mods.more *= more;
                }
                "non_skill_base_all_damage_%_to_gain_as_cold" if direct => mods.gain[1] += n,
                "non_skill_base_all_damage_%_to_gain_as_physical" if direct => mods.gain[0] += n,
                "support_fire_and_lightning_damage_+%_final" if direct && more >= 0. => {
                    mods.type_more[2] *= more;
                    mods.type_more[3] *= more;
                }
                "support_steel_infusion_elemental_damage_+%_final" if direct && more >= 0. => {
                    for k in 1..=3 {
                        mods.type_more[k] *= more;
                    }
                }
                "support_brutality_physical_damage_+%_final" if direct && more >= 0. => {
                    mods.type_more[0] *= more
                }
                "deal_no_elemental_damage" if direct && n == 1. => {
                    for k in 1..=3 {
                        mods.type_more[k] = 0.;
                    }
                }
                "base_deal_no_chaos_damage" if direct && n == 1. => mods.type_more[4] = 0.,
                // Rank is accounted for upstream, not applied as damage.
                "supported_minion_skill_gem_level_+" => continue,
                _ => continue,
            }
            applied = true;
            mods.sources.push(format!(
                "{}: exact current command support stat {id} {n:+}.",
                link.name
            ));
        }
        if !applied && link.id != "Metadata/Items/Gems/SupportGemMinionMastery" {
            omitted.push(link.name.to_owned());
        }
    }
    let mut damage_types = BTreeMap::new();
    for (i, element) in TYPES.iter().enumerate() {
        let base = if part.typed_base.is_empty() {
            if part.element == *element {
                part.hit_range
            } else {
                [0.; 2]
            }
        } else {
            part.typed_base.get(*element).copied().unwrap_or_default()
        };
        let phys = if part.typed_base.is_empty() {
            if part.element == "physical" {
                part.hit_range
            } else {
                [0.; 2]
            }
        } else {
            part.typed_base.get("physical").copied().unwrap_or_default()
        };
        // Gain uses the already converted base. Crit is calculated once for
        // the total typed damage, not independently per element.
        let gain = mods.gain[i] / 100.;
        let physical_gain = mods.physical_gain[i] / 100.;
        let inc = mods.inc
            + if options.recent_player_hit {
                mods.if_hit
            } else {
                0.
            }
            + if part.damage_scope == CommandDamageScope::Spell {
                mods.spell_inc
            } else {
                0.
            }
            + mods.typed_inc[i];
        let f = (1. + inc / 100.).max(0.) * mods.more * mods.type_more[i];
        let bounds = std::array::from_fn(|j| {
            (base[j] + part.hit_range[j] * gain + phys[j] * physical_gain).max(0.) * f
        });
        if bounds.iter().any(|n| !n.is_finite() || *n < 0.) {
            return None;
        }
        if bounds[1] > 0. {
            damage_types.insert((*element).to_owned(), bounds);
        }
    }
    let bounds = [
        damage_types.values().map(|v| v[0]).sum::<f64>(),
        damage_types.values().map(|v| v[1]).sum::<f64>(),
    ];
    let crit_chance = part.base_crit_chance.map(|n| {
        if mods.no_crit {
            0.
        } else {
            (n * (1. + mods.crit / 100.)).clamp(0., 100.)
        }
    });
    let crit_bonus = crit_chance
        .zip(part.base_crit_bonus)
        .map(|(_, base)| (base + mods.bonus).max(0.));
    let average = crit_chance
        .zip(crit_bonus)
        .map(|(chance, bonus)| (bounds[0] + bounds[1]) / 2. * (1. + chance * bonus / 10000.));
    Some(CommandHitSubtotal {
        hit_range: bounds,
        damage_types,
        crit_chance,
        crit_bonus,
        crit_weighted_average: average,
        sources: mods.sources,
        unevaluated_supports: omitted,
        flat_added_damage_omitted: true,
    })
}

fn level(lv: u64, delta: f64) -> Result<u64, &'static str> {
    let v = lv as f64 + delta;
    if !(1. ..=100.).contains(&v) || v.fract() != 0. {
        return Err("Invalid effective minion level");
    }
    Ok(v as u64)
}
fn native_lookup<'a>(root: &'a Value, id: &str) -> &'a Value {
    root.get(id)
        .or_else(|| root.get(id.replace("/Items/Gems/", "/Items/Gem/")))
        .or_else(|| root.get(id.replace("/Items/Gem/", "/Items/Gems/")))
        .unwrap_or(&Value::Null)
}
fn basic(
    row: &Value,
    g: &Value,
    base: &Mods,
    o: MinionOptions,
) -> Result<BasicAction, &'static str> {
    let r = &row["row"];
    let attack = r["attack"]
        .as_bool()
        .ok_or("Missing pinned basic-action type")?;
    let mut m = base.clone();
    for l in list(g, "links") {
        apply_support(&mut m, l, attack, false, false)?;
    }
    let base_level = g["lv"].as_u64().ok_or("Missing minion base level")?;
    let lv = level(base_level, m.minion_levels)?;
    let hit_base = &r["levels"][&lv.to_string()];
    let computed = hit(
        hit_base,
        &m,
        o,
        if attack { "physical" } else { "cold" },
        r["crit"].as_f64(),
        attack,
    )?;
    let act_time = r["seconds"]
        .as_f64()
        .filter(|v| *v > 0.)
        .ok_or("Missing pinned basic action time")?;
    let action_rate = decimal(
        (1. + if attack { m.attack } else { m.cast } / 100.).max(0.) / act_time,
        2,
    );
    let dps_per_minion = computed
        .average
        .ok_or("Missing pinned basic-action critical chance")?
        * action_rate;
    Ok(BasicAction {
        gem_id: text(g, "id").into(),
        name: text(row, "name").into(),
        action: text(r, "name").into(),
        base_level,
        defence: m.defence.evaluate(text(g, "id"), lv),
        modifiers: DamageModifiers::from_mods(&m, o, hit_base[2].as_f64().unwrap_or(1.)),
        base_action_seconds: act_time,
        effective_level: lv,
        attack,
        hit: computed,
        action_rate,
        dps_per_minion,
        count: g["count"].as_u64().unwrap_or(1),
        recorded_count: None,
        sources: m.sources,
    })
}
/// Recover the exact child gem from a checked Magus report and validated
/// socket group. The damage adapter constructs the report name and part
/// order from this same pinned model, never from localized build labels.
/// Duplicate model matches and unowned/missing links are refused.
pub fn magus_child_id<'a>(
    links: &'a [String],
    report: &crate::damage::SkillReport,
) -> Option<&'a str> {
    if report.actor != crate::damage::Actor::DemonMagus
        || report.group_id != TABLES["magus"]["id"].as_str()?
    {
        return None;
    }
    let mut matched = links.iter().filter(|id| {
        let source = native_lookup(&TABLES["spells"], id);
        source["name"] == report.name
            && source["parts"].as_array().is_some_and(|parts| {
                parts.len() == report.parts.len()
                    && parts
                        .iter()
                        .zip(&report.parts)
                        .all(|(p, r)| p["label"] == r.name)
            })
    });
    let id = matched.next()?;
    if matched.next().is_some() {
        return None;
    }
    Some(id.as_str())
}

fn mana_in_one_cast(curve: &Value, lv: u64, supports: &[&Value], less: f64) -> Option<f64> {
    let base = curve[&lv.to_string()].as_f64()?;
    let mult = supports
        .iter()
        .map(|s| s["mult"].as_f64().unwrap_or(100.) / 100.)
        .product::<f64>();
    let named = |name| supports.iter().any(|s| gem_name(s) == name);
    let eff = if named("Zenith II") { 1.25 } else { 1. };
    let cost = if named("Efficiency II") {
        0.60
    } else if named("Efficiency I") {
        0.70
    } else {
        1.
    };
    Some(
        ((((base * mult + 1e-10).floor() * (1. - less / 100.) * cost) - 1e-10).ceil() / eff)
            .round(),
    )
}
fn magus(t: &Value, g: &Value, base: &Mods, o: MinionOptions) -> Result<MagusReport, &'static str> {
    let root = &t["magus"];
    let mut m = base.clone();
    let mut seen = BTreeSet::new();
    let mut skills = Vec::new();
    let mut supports = Vec::new();
    for l in list(g, "links") {
        let id = text(l, "id");
        if id.contains("/SupportGem") {
            if gem_name(l) == "Minion Mastery" {
                apply_support(&mut m, l, false, false, false)?;
            } else {
                supports.push(l);
            }
        } else if seen.insert(id.replace("/Items/Gem/", "/Items/Gems/")) {
            let data = native_lookup(&t["spells"], id);
            if data.is_null() {
                return Err("No pinned model for a socketed Magus spell");
            }
            skills.push((l, data));
        }
    }
    let parent = g["lv"].as_u64().ok_or("Missing Magus base level")?;
    let effective_level = level(parent, m.minion_levels)?;
    let distinct_spells = skills.len();
    let per = root["more_per_spell"]
        .as_f64()
        .ok_or("Missing Magus roster multiplier")?;
    let parent_more = per * distinct_spells as f64;
    let less = root["less_mana"]
        .as_f64()
        .ok_or("Missing Magus cost modifier")?;
    let mut spells = Vec::new();
    for (link, data) in skills {
        let source_level = link["lv"]
            .as_u64()
            .ok_or("Missing base level of socketed spell")?;
        let lv = level(parent.min(source_level), m.minion_levels)?;
        let mut parts = Vec::new();
        let mut sources = BTreeSet::new();
        for part in list(data, "parts") {
            let area = part["area"].as_bool().unwrap_or(false);
            let mut child = m.clone();
            for s in &supports {
                apply_support(&mut child, s, false, area, true)?;
            }
            child.more *= 1. + parent_more / 100.;
            for s in child.sources.iter().skip(m.sources.len()).cloned() {
                sources.insert(s);
            }
            sources.insert(format!("Demon Magus: {parent_more}% more damage from {distinct_spells} different socketed spells"));
            // Deliberately do not use the player's cast rate or the Magus summoning animation.
            let computed = hit(
                &part["levels"][&lv.to_string()],
                &child,
                o,
                text(part, "type"),
                part["crit"].as_f64(),
                false,
            )?;
            parts.push(MagusPart {
                name: text(part, "label").into(),
                modifiers: DamageModifiers::from_mods(&child, o, 1.),
                hit: computed,
            });
        }
        let mana_per_cast = mana_in_one_cast(&data["mana"], lv, &supports, less);
        if mana_per_cast.is_some() {
            sources.insert(format!(
                "Demon Magus: {less}% less Mana cost; the player pays per cast"
            ));
            for s in &supports {
                if matches!(gem_name(s), "Efficiency I" | "Efficiency II" | "Zenith II") {
                    sources.insert(format!("{}: supported cost modifier", gem_name(s)));
                }
            }
        }
        spells.push(MagusSpell {
            name: text(data, "name").into(),
            effective_level: lv,
            parts,
            mana_per_cast,
            sources: sources.into_iter().collect(),
        });
    }
    let mut defences = m.defence.clone();
    for support in &supports {
        // Only defensive effects shared by the minion, not repeated for each spell.
        defences.support(gem_name(support));
    }
    Ok(MagusReport {
        base_level: parent,
        defence: defences.evaluate(text(g, "id"), effective_level),
        effective_level,
        distinct_spells,
        more_per_roster_percent: parent_more,
        spells,
        sources: m.sources,
    })
}
pub fn evaluate(b: &Value, o: MinionOptions) -> Result<MinionReport, &'static str> {
    evaluate_scoped(b, o, false)
}

/// Roster inspection keeps independently verified actors visible when another
/// selected minion has no pinned action model. Aggregate callers stay strict.
pub fn inspect(b: &Value, o: MinionOptions) -> Result<MinionReport, &'static str> {
    evaluate_scoped(b, o, true)
}

fn evaluate_scoped(
    b: &Value,
    o: MinionOptions,
    partial: bool,
) -> Result<MinionReport, &'static str> {
    if b["schema"] != 1
        || b["catalog"] != "1.0.0.4"
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Minions require the checked Witch/Infernalist input schema");
    }
    let t = &*TABLES;
    if b["tree_revision"] != t["tree_revision"] {
        return Err("Minion table tree revision mismatch");
    }
    let base = modifiers(b, o)?;
    let mut out = MinionReport {
        basic_actions: Vec::new(),
        magus: None,
        magus_unavailable: None,
        unmodeled_minions: Vec::new(),
    };
    for (index, g) in b["gems"]
        .as_array()
        .ok_or("Missing minion roster")?
        .iter()
        .enumerate()
        .filter(|(_, g)| tag(g, "Minion"))
    {
        if crate::new_gem_without_roster_count(b, index, g) {
            let reason = "The new minion gem has no selected roster count.";
            if partial {
                out.unmodeled_minions
                    .push((gem_name(g).into(), g["lv"].as_u64(), None, reason));
                continue;
            }
            return Err(reason);
        }
        let id = text(g, "id");
        let row = native_lookup(&t["basic"], id);
        if id == text(&t["magus"], "id") {
            if out.magus.is_some() || out.magus_unavailable.is_some() {
                return Err("Duplicate Demon Magus group");
            }
            let mut custom_supports = false;
            if let Some(original) = b["gem_editor_base"]
                .get(index)
                .filter(|r| r["id"] == g["id"])
            {
                let supports = |row: &Value| {
                    list(row, "links")
                        .filter(|l| l["mult"].is_u64())
                        .map(|l| text(l, "id").to_owned())
                        .collect::<Vec<_>>()
                };
                custom_supports = supports(original) != supports(g);
            }
            let result = if custom_supports {
                Err("Damage for the new Demon Magus support combination is not verified.")
            } else {
                magus(t, g, &base, o)
            };
            match result {
                Ok(report) => out.magus = Some(report),
                Err(message) if partial || b["gem_editor_base"].is_array() => {
                    out.magus_unavailable = Some(message)
                }
                Err(message) => return Err(message),
            }
        } else {
            let result = if is_infernal_hound(g) {
                infernal_hound_base(b, g).and_then(|(lv, _)| {
                    let mut group = g.clone();
                    group["lv"] = Value::from(lv);
                    let mut report = basic(row, &group, &base, o)?;
                    report.sources.insert(0, format!(
                        "Loyal Hellhound: base level {lv} from character level; basic attack only, excluding innate Ignite, command explosion and uptime"
                    ));
                    Ok(report)
                })
            } else if !row.is_null() {
                basic(row, g, &base, o)
            } else {
                Err("No pinned basic-action model for an active minion")
            };
            match result {
                Ok(mut report) => {
                    // A legacy one-actor preview is not a recorded roster.
                    // Multiple exact groups are ambiguous rather than additive.
                    let unique = b["gems"].as_array().is_some_and(|groups| {
                        groups.iter().filter(|row| row["id"] == id).count() == 1
                    });
                    report.recorded_count = unique.then(|| g["count"].as_u64()).flatten();
                    if let Some(recorded) = report.recorded_count {
                        report.sources.push(format!(
                            "Explicit count in this saved snapshot: {recorded}."
                        ));
                    }
                    out.basic_actions.push(report);
                }
                Err(message) if partial => out.unmodeled_minions.push((
                    gem_name(g).into(),
                    g["lv"].as_u64(),
                    g["count"].as_u64(),
                    message,
                )),
                Err(message) => return Err(message),
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_basic_roster_sums_distinct_groups_with_explicit_counts_only() {
        let mut model = crate::planned();
        let roster = |model: &serde_json::Value| {
            super::inspect(model, super::MinionOptions::default())
                .unwrap()
                .basic_actions
        };
        let empty = roster(&model);
        assert!(super::known_basic_roster_dps(&empty).is_none());
        let gems = model["gems"].as_array_mut().unwrap();
        gems[6]["count"] = serde_json::json!(3);
        gems[7]["count"] = serde_json::json!(12);
        let actions = roster(&model);
        let result = super::known_basic_roster_dps(&actions).unwrap();
        assert_eq!((result.known_groups, result.known_minions), (2, 15));
        let expected = actions
            .iter()
            .filter_map(|row| row.recorded_count.map(|n| row.dps_per_minion * n as f64))
            .sum::<f64>();
        assert!((result.dps - expected).abs() < 1e-8);
        model["gems"][6]["count"] = serde_json::Value::Null;
        model["gems"][7]["count"] = serde_json::json!(0);
        let partial = super::known_basic_roster_dps(&roster(&model)).unwrap();
        assert_eq!(
            (
                partial.known_groups,
                partial.unresolved_groups,
                partial.known_minions,
                partial.dps
            ),
            (1, 1, 0, 0.)
        );
    }
    use super::*;
    fn assert_hit(h: &Hit, lo: f64, hi: f64, average: Option<f64>) {
        assert_eq!([h.minimum, h.maximum], [lo, hi]);
        assert_eq!(h.average.map(|x| decimal(x, 2)), average);
    }
    #[test]
    fn exact_ownership_plan_consumes_atomic_recipient_effects_with_set_switch() {
        use crate::ownership_redirect::{
            AllocationScope, Effect, Equipment, Evidence, Resolution, ScopedAllocation, resolve,
        };
        use crate::skill_system::{ActiveWeaponSet, GearScope};
        use serde_json::json;
        let n = crate::passive_coverage::OmittedLine {
            id: crate::passive_coverage::NECROMANTIC_TALISMAN.into(),
            name: "Necromantic Talisman".into(),
            text:
                "All bonuses from [Equipped] Amulet apply to your [Minion|Minions] instead of you"
                    .into(),
        };
        let alloc = [ScopedAllocation {
            scope: AllocationScope::Weapon(ActiveWeaponSet::I),
            node: &n,
        }];
        let effects = [
            Effect {
                id: "intrinsic-header",
                evidence: Evidence::SpiritHeader { exact_value: 138 },
            },
            Effect {
                id: "spell-affix",
                evidence: Evidence::Global {
                    code: "spell_damage_+%",
                    value: 40,
                },
            },
            Effect {
                id: "crit-affix",
                evidence: Evidence::Global {
                    code: "base_critical_strike_multiplier_+",
                    value: 25,
                },
            },
        ];
        let score = |scope, active| {
            let mods = &mut Mods::default();
            let resolution = resolve(
                scope,
                active,
                Equipment::Equipped {
                    slot: loadout::Slot::Amulet,
                    scope,
                    item_id: "neutral-test-only",
                    complete: true,
                    effects: &effects,
                },
            );
            match resolution {
                Resolution::Checked(plan) => {
                    assert_eq!(plan.retained_wearer_evidence(), [&effects[0]]);
                    assert_eq!(plan.transferred_minion_effects().len(), 2);
                    for (effect, route) in plan.transferred_minion_effects() {
                        let Evidence::Global { code, value } = effect.evidence else {
                            panic!("non-numeric recipient effect");
                        };
                        assert!(apply_routed(
                            mods,
                            *route,
                            f64::from(value),
                            code,
                            "Verified fixture",
                            Default::default()
                        ));
                    }
                }
                Resolution::Unchanged => {
                    for effect in effects {
                        if let Evidence::Global { code, value } = effect.evidence {
                            add(
                                mods,
                                code,
                                f64::from(value),
                                code,
                                "Wearer fixture",
                                Default::default(),
                            );
                        }
                    }
                }
                Resolution::Unavailable(blocks) => panic!("unexpected blocks {blocks:?}"),
            }
            let attack = hit(
                &json!([100., 200.]),
                mods,
                Default::default(),
                "physical",
                Some(10.),
                true,
            )
            .unwrap();
            let spell = hit(
                &json!([100., 200.]),
                mods,
                Default::default(),
                "cold",
                Some(10.),
                false,
            )
            .unwrap();
            (attack.minimum, attack.average, spell.minimum, spell.average)
        };
        let base = (100., Some(165.), 100., Some(165.));
        assert_eq!(score(GearScope::SetI, &[]), base);
        assert_eq!(
            score(GearScope::SetI, &alloc),
            (100., Some(168.75), 140., Some(236.25))
        );
        assert_eq!(score(GearScope::SetII, &alloc), base);
        assert_eq!(score(GearScope::SetI, &[]), base);
    }

    #[test]
    fn exact_minion_recipient_routes_owned_stats_without_wearer_leakage() {
        use crate::equipment_effects::{Owner, Route, Unavailable, route_minion};
        use serde_json::json;
        let curve = json!([100., 200.]);
        let options = MinionOptions::default();
        let stats = [
            ("damage_+%", 10.),
            ("spell_damage_+%", 40.),
            ("physical_damage_+%", 50.),
            ("base_cast_speed_+%", 24.),
            ("base_critical_strike_multiplier_+", 25.),
        ];
        let project = |owner| {
            let mut mods = Mods::default();
            for (code, value) in stats {
                let routed = route_minion(owner, code);
                assert_eq!(
                    apply_routed(&mut mods, routed, value, code, "Exact fixture", options),
                    owner == Owner::Minion
                );
            }
            mods
        };
        let before = project(Owner::Wearer);
        let inside = project(Owner::Minion);
        let after = project(Owner::Wearer);
        for (main, attack, expected) in [
            ("physical", true, (160., 320., Some(270.))),
            ("cold", false, (150., 300., Some(253.125))),
        ] {
            let h = hit(&curve, &before, options, main, Some(10.), attack).unwrap();
            assert_eq!((h.minimum, h.maximum, h.average), (100., 200., Some(165.)));
            let h = hit(&curve, &inside, options, main, Some(10.), attack).unwrap();
            assert_eq!((h.minimum, h.maximum, h.average), expected);
            assert_eq!(h.crit_bonus, Some(125.));
            let h = hit(&curve, &after, options, main, Some(10.), attack).unwrap();
            assert_eq!((h.minimum, h.maximum, h.average), (100., 200., Some(165.)));
        }
        assert_eq!(
            (inside.attack, inside.cast, inside.minion_levels),
            (0., 24., 0.)
        );
        assert_eq!(inside.sources.len(), stats.len());
        // Conditions and nested grant/rank data cannot be silently re-scoped by
        // applying the existing wearer parser to an already minion-owned stat.
        for (code, why) in [
            ("base_maximum_mana", Unavailable::ActorResource),
            ("base_spirit_from_equipment", Unavailable::ActorResource),
            ("spell_skill_gem_level_+", Unavailable::PlayerGemRank),
            ("minion_skill_gem_level_+", Unavailable::PlayerGemRank),
            (
                "minion_damage_+%_if_enemy_hit_recently",
                Unavailable::UnverifiedEffect,
            ),
            (
                "wand_mod_all_spell_damage_+%_final",
                Unavailable::UnverifiedEffect,
            ),
            ("unreviewed_stat", Unavailable::UnverifiedEffect),
        ] {
            let route = route_minion(Owner::Minion, code);
            assert_eq!(route, Route::Unavailable(why));
            let mut omitted = Mods::default();
            assert!(!apply_routed(
                &mut omitted,
                route,
                901.,
                code,
                "Exact fixture",
                options
            ));
            assert!(omitted.sources.is_empty());
            let h = hit(&curve, &omitted, options, "physical", Some(10.), true).unwrap();
            assert_eq!((h.minimum, h.maximum, h.average), (100., 200., Some(165.)));
        }
    }

    #[test]
    fn exact_canonical_browser_basic_and_magus() {
        let r = evaluate(&crate::planned(), MinionOptions::default()).unwrap();
        let find = |name| r.basic_actions.iter().find(|a| a.name == name).unwrap();
        let f = find("Skeletal Frost Mage");
        let b = find("Skeletal Brute");
        assert_eq!((f.effective_level, b.effective_level), (27, 27));
        assert_hit(&f.hit, 843., 1263., Some(1168.83));
        assert_hit(&b.hit, 3007., 5585., Some(4510.8));
        assert_eq!((f.action_rate, b.action_rate), (0.90, 0.64));
        assert_eq!(
            (decimal(f.dps_per_minion, 2), decimal(b.dps_per_minion, 2)),
            (1051.95, 2886.91)
        );
        let m = r.magus.unwrap();
        assert_eq!(
            (
                m.effective_level,
                m.distinct_spells,
                m.more_per_roster_percent
            ),
            (27, 3, 45.)
        );
        assert_eq!(
            m.spells.iter().map(|s| s.mana_per_cast).collect::<Vec<_>>(),
            vec![Some(56.), Some(89.), Some(75.)]
        );
        assert_hit(&m.spells[0].parts[0].hit, 1183., 1775., Some(1626.90));
        assert_hit(&m.spells[0].parts[1].hit, 331., 496., None);
        assert_hit(&m.spells[1].parts[0].hit, 1531., 2292., Some(2102.65));
        assert_hit(&m.spells[2].parts[0].hit, 52., 2053., None);
    }
    #[test]
    fn conditional_changes_and_player_scope() {
        let mut b = crate::planned();
        let o = MinionOptions {
            recent_player_hit: true,
            minions_in_presence: true,
            recent_damaging_skills: None,
            command_ally: None,
            minion_base_rage: None,
            ice_armour_recipient_hit: None,
            character_attributes: None,
        };
        let r = evaluate(&b, o).unwrap();
        assert_eq!(
            r.basic_actions
                .iter()
                .filter(|a| a.name != "Summon Infernal Hound")
                .map(|a| decimal(a.dps_per_minion, 2))
                .collect::<Vec<_>>(),
            vec![1936.68, 4513.15]
        );
        let m = r.magus.unwrap();
        assert_hit(&m.spells[0].parts[0].hit, 1850., 2775., Some(2543.75));
        assert_hit(&m.spells[2].parts[0].hit, 82., 3210., None);
        let wand = b["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|i| i["slot"] == "main")
            .unwrap();
        wand["stats"].as_array_mut().unwrap().extend([
            serde_json::json!(["spell_damage_+%", 900, "player only"]),
            serde_json::json!(["base_cast_speed_+%", 900, "player only"]),
        ]);
        let changed = evaluate(&b, o).unwrap();
        assert_eq!(
            r.basic_actions[0].dps_per_minion,
            changed.basic_actions[0].dps_per_minion
        );
        assert_eq!(
            m.spells[0].parts[0].hit.minimum,
            changed.magus.unwrap().spells[0].parts[0].hit.minimum
        );
        let mag = b["gems"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| g["name"] == "Demon Magus")
            .unwrap();
        mag["links"]
            .as_array_mut()
            .unwrap()
            .retain(|l| l["name"] != "Thunderstorm");
        let mag = evaluate(&b, o).unwrap().magus.unwrap();
        assert_eq!((mag.distinct_spells, mag.more_per_roster_percent), (2, 30.));
        assert!(mag.spells[0].parts[0].hit.minimum < m.spells[0].parts[0].hit.minimum);
    }
    #[test]
    fn hound_uses_grant_level_and_keeps_magus_damage_and_spirit() {
        use crate::recovery::{RecoveryOptions, evaluate as recovery};
        use serde_json::json;
        let mut b = crate::planned();
        b["gems"]
            .as_array_mut()
            .unwrap()
            .retain(|g| !is_infernal_hound(g));
        let base_spirit = recovery(&b, RecoveryOptions::default())
            .unwrap()
            .spirit_reserved;
        let old_magus = evaluate(&b, MinionOptions::default())
            .unwrap()
            .magus
            .unwrap();
        b["gems"].as_array_mut().unwrap().push(json!({
            "id": "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound",
            "name": "Summon Infernal Hound", "lv": 1, "count": 1,
            "tags": ["Minion","CreatesMinion","Persistent","Fire","CreatesDemonMinion",
                     "MinionsCanExplode","HasReservation","AttackInPlace"],
            "links": [
                {"id": "Metadata/Items/Gem/SupportGemLastGasp", "name": "Last Gasp"},
                {"id": "Metadata/Items/Gems/SupportGemMeatShieldTwo", "name": "Meat Shield II"},
                {"id": "Metadata/Items/Gems/SupportGemElementalArmy", "name": "Elemental Army"}
            ]
        }));
        let g = b["gems"].as_array().unwrap().last().unwrap();
        assert_eq!(infernal_hound_base(&b, g), Ok((20, 0.)));
        let r = evaluate(&b, MinionOptions::default()).unwrap();
        let hound = r
            .basic_actions
            .iter()
            .find(|a| a.name == "Summon Infernal Hound")
            .unwrap();
        assert_eq!(hound.effective_level, 26);
        assert_eq!(hound.count, 1);
        assert_hit(&hound.hit, 646., 1201., Some(969.68));
        assert_eq!(hound.action_rate, 1.49);
        assert_eq!(decimal(hound.dps_per_minion, 2), 1444.82);
        let new_magus = r.magus.unwrap();
        assert_eq!(
            old_magus.spells[0].parts[0].hit.minimum,
            new_magus.spells[0].parts[0].hit.minimum
        );
        let resources = recovery(&b, RecoveryOptions::default()).unwrap();
        assert_eq!(resources.spirit_reserved, base_spirit);
        let line = resources
            .reservations
            .iter()
            .find(|v| v.name == hound.name)
            .unwrap();
        assert_eq!((line.base_each, line.reserved_each), (0., 0.));
        b["level"] = json!(84);
        assert_eq!(
            infernal_hound_base(&b, b["gems"].as_array().unwrap().last().unwrap()),
            Ok((19, 0.))
        );
        // A saved roster can include all three granted Hounds only when
        // the additional grant is an exact allocated ascendancy source.
        let i = b["gems"].as_array().unwrap().len() - 1;
        b["gems"][i]["count"] = json!(3);
        assert!(infernal_hound_base(&b, &b["gems"][i]).is_err());
        b["tree"].as_array_mut().unwrap().push(json!({
            "id":"10694","allocation":"asc","stats":["Summon 2 additional Infernal Hounds"]
        }));
        assert_eq!(infernal_hound_base(&b, &b["gems"][i]), Ok((19, 0.)));
        let actions = evaluate(&b, MinionOptions::default())
            .unwrap()
            .basic_actions;
        let hound = actions
            .iter()
            .find(|r| r.name == "Summon Infernal Hound")
            .unwrap();
        assert_eq!(hound.recorded_count, Some(3));
        assert_eq!(hound.count, 3);
        let resources = recovery(&b, RecoveryOptions::default()).unwrap();
        let line = resources
            .reservations
            .iter()
            .find(|v| v.name == hound.name)
            .unwrap();
        assert_eq!((line.count, line.reserved_each), (3, 0.));
        b["gems"][i]["count"] = json!(4);
        assert!(infernal_hound_base(&b, &b["gems"][i]).is_err());
        b["gems"][i].as_object_mut().unwrap().remove("count");
        assert!(
            evaluate(&b, MinionOptions::default())
                .unwrap()
                .basic_actions
                .iter()
                .find(|r| r.name == "Summon Infernal Hound")
                .unwrap()
                .recorded_count
                .is_none()
        );
        b["tree"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["id"] != "17754");
        assert!(evaluate(&b, MinionOptions::default()).is_err());
    }
    #[test]
    fn defence_keeps_intrinsic_and_conditional_values_separate() {
        let mut b = crate::planned();
        let stats = b["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|i| i["slot"] == "main")
            .unwrap()["stats"]
            .as_array_mut()
            .unwrap();
        stats.push(serde_json::json!([
            "allies_in_presence_life_regeneration_rate_per_minute",
            204,
            "Allies in your Presence Regenerate 3.4 Life per second"
        ]));
        let base = inspect(&b, MinionOptions::default()).unwrap();
        let presence = inspect(
            &b,
            MinionOptions {
                minions_in_presence: true,
                ..Default::default()
            },
        )
        .unwrap();
        let locate = |r: &MinionReport| -> usize {
            r.basic_actions
                .iter()
                .position(|a| a.name == "Skeletal Frost Mage")
                .unwrap()
        };
        let a = &base.basic_actions[locate(&base)];
        let active = &presence.basic_actions[locate(&presence)];
        assert_eq!(a.defence.monster_level, Some(54));
        assert_eq!(a.defence.life_regen_per_second, Some(0.));
        assert_eq!(active.defence.life_regen_per_second, Some(3.4));
        assert_eq!(a.defence.max_life, active.defence.max_life);
        let cold = &a.defence.resistances.as_ref().unwrap()[1];
        let presence_cold = &active.defence.resistances.as_ref().unwrap()[1];
        assert_eq!((cold.base, cold.cap, cold.effective), (50., 80., 80.));
        assert_eq!(presence_cold.uncapped - cold.uncapped, 18.);
        assert_eq!(base.magus.unwrap().defence.max_life, None);
    }

    #[test]
    fn an_unmodeled_spectre_does_not_hide_other_minions() {
        let mut b = crate::planned();
        b["gems"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "Metadata/Items/Gem/SkillGemBindSpectre",
            "name": "Bind Spectre", "tags": ["Minion"], "lv": 20, "count": 1
        }));
        assert!(evaluate(&b, MinionOptions::default()).is_err());
        let result = inspect(&b, MinionOptions::default()).unwrap();
        assert_eq!(result.unmodeled_minions.len(), 1);
        assert!(
            result
                .basic_actions
                .iter()
                .any(|a| a.name == "Skeletal Frost Mage")
        );
        assert!(result.magus.is_some());
    }
}

#[cfg(test)]
mod condition_owner_tests {
    use super::*;

    #[test]
    fn magus_child_identity_requires_exact_link_and_parts() {
        let fixture = crate::planned();
        let reports = crate::damage::evaluate_actor_groups(&fixture, Default::default());
        let magus = reports
            .iter()
            .find(|r| r.actor == crate::damage::Actor::DemonMagus && r.name == "Entangle")
            .unwrap();
        let link = "Metadata/Items/Gem/SkillGemEntangle".to_owned();
        assert_eq!(
            magus_child_id(std::slice::from_ref(&link), magus),
            Some(link.as_str())
        );
        assert!(magus_child_id(&[], magus).is_none());
        assert!(magus_child_id(&[link.clone(), link], magus).is_none());
        let mut wrong = magus.clone();
        wrong.parts[0].name = "Invented".into();
        assert!(magus_child_id(&["Metadata/Items/Gem/SkillGemEntangle".into()], &wrong).is_none());
    }
}
