//! Native workbench projections over the audited actor-specific evaluators.
//! No aggregation across skills, assumed overlap, or sustained encounter DPS.
use crate::{
    minions,
    skill_modifiers::{DamageType, HitModifiers},
    spell_parts,
};
use serde_json::Value;
use std::sync::LazyLock;
#[path = "proxy_hits.rs"]
mod proxy_hits;
#[path = "weapon_attacks.rs"]
pub(crate) mod weapon_attacks;

pub const WORLDCUTTER: &str = "Metadata/Items/Gems/SkillGemWorldcutter";

/// Recorded-rank weapon subtotal with checked local rolls only. This does
/// not infer effective rank, global modifiers, stance effects or release cadence.
pub fn worldcutter_stage(
    detail: &Value,
    rank: u64,
    gear: crate::skill_system::GearContext<'_>,
    stage: u8,
) -> Result<SkillReport, &'static str> {
    gear.validate_slots()?;
    let skill =
        crate::catalog_skill::evaluate(detail, rank).map_err(|_| "No checked Worldcutter rank.")?;
    let [action] = skill.actions.as_slice() else {
        return Err("No exact Worldcutter action.");
    };
    if detail["state"] != "released"
        || action.id != "WorldcutterPlayer"
        || !action.has_exact_level
        || !["Attack", "Melee", "Hit", "Channel", "GainsStages"]
            .into_iter()
            .all(|t| action.has_type(t))
        || !action
            .always
            .iter()
            .any(|v| v == "150% more Damage per additional Stage")
    {
        return Err("No exact Worldcutter stage evidence.");
    }
    weapon_attacks::worldcutter_stage(rank, gear.wearer_rows(), stage)
}

/// Separate Ancestral Warrior Totem proxy hit; not a player's attack and
/// not a full damage estimate. The caller must pass the selected active gear.
pub fn ancestral_mace_proxy_hit(
    parent_id: &str,
    parent: &Value,
    child_id: &str,
    rank: u64,
    child: &Value,
    gear: crate::skill_system::GearContext<'_>,
) -> Option<Result<SkillReport, &'static str>> {
    (parent_id == proxy_hits::ANCESTRAL)
        .then(|| proxy_hits::linked_mace_hit(parent, child_id, rank, child, gear))
}

pub const ANCESTRAL_MACE_HOST: &str = proxy_hits::ANCESTRAL;

/// True only if the active released action exactly matches a reviewed curve
/// whose reviewed weapon list, which always includes any allowed mace class, rules out both mace classes. Missing or changed
/// data does not become negative compatibility evidence.
pub fn ruled_out_ancestral_mace_child(parent: &str, child: &str, detail: &Value) -> bool {
    if parent != proxy_hits::ANCESTRAL || detail["state"] != "released" {
        return false;
    }
    let Some(curve) = weapon_attacks::curve(child) else {
        return false;
    };
    let Some(effects) = detail["effects"].as_array() else {
        return false;
    };
    let [action] = effects.as_slice() else {
        return false;
    };
    action["id"].is_string()
        && action["id"] == curve["effect_id"]
        && curve["weapon_categories"].as_array().is_some_and(|cats| {
            !cats.is_empty()
                && cats.iter().all(|c| {
                    c.as_str()
                        .is_some_and(|name| !matches!(name, "One Hand Maces" | "Two Hand Maces"))
                })
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Actor {
    Player,
    Minion,
    DemonMagus,
    TriggeredAction,
    ProxyAction,
    CatalogEffect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Basis {
    Modeled,
    BaseReference,
    /// An explicitly partial draft projection using the named verified inputs.
    DraftSubtotal,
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
    /// Base game-data damage per second for a conditional ground effect;
    /// not a hit, aggregate combat DPS or estimate of uptime.
    BaseDamageOverTime,
    ScopedDamageOverTime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypedDamage {
    pub kind: DamageType,
    /// Partition of raw Physical weapon base when an exact split exists.
    /// Spell gains and minion flat additions are not conversion shares.
    pub share_bps: Option<u64>,
    pub bounds: [f64; 2],
}

impl TypedDamage {
    pub(crate) fn minion(hit: &minions::Hit) -> Vec<Self> {
        DamageType::ALL
            .into_iter()
            .filter_map(|kind| {
                let bounds = *hit.damage_types.get(&kind.label().to_ascii_lowercase())?;
                Some(Self {
                    kind,
                    share_bps: None,
                    bounds,
                })
            })
            .collect()
    }
}

pub(crate) fn total_typed(parts: &[TypedDamage]) -> [f64; 2] {
    parts.iter().fold([0., 0.], |[min, max], p| {
        [min + p.bounds[0], max + p.bounds[1]]
    })
}

/// Reconstruct a verified player hit from its unscaled converted shares and
/// destination multipliers. Never derive new gains from rounded hit damage.
#[derive(Clone, Debug)]
pub struct PlayerHitBasis {
    pub(crate) base: [f64; 2],
    pub(crate) converted: [f64; 5],
    pub(crate) gains: crate::skill_modifiers::GainMatrix,
    pub(crate) increased: [f64; 5],
    pub(crate) more: [f64; 5],
    pub(crate) maximum_only: [f64; 5],
    pub(crate) attack_shares: Option<[u64; 5]>,
    /// Sum of known increased crit-bonus modifiers for a verified base-100%
    /// bonus and no separate more/override effects.
    pub(crate) crit_increase_from_base100: Option<f64>,
}

impl PlayerHitBasis {
    pub(crate) fn project(&self, extra_physical: f64) -> Vec<TypedDamage> {
        let mut gains = self.gains;
        gains.add(None, DamageType::Physical, extra_physical);
        let shares = gains.after_conversion(self.converted);
        DamageType::ALL
            .into_iter()
            .filter_map(|kind| {
                let i = kind as usize;
                let share = shares[i];
                let bounds = if self.attack_shares.is_some() {
                    self.base.map(|base| {
                        let v = base * share * self.increased[i];
                        (v + 8. * f64::EPSILON * v.abs().max(1.)).round()
                    })
                } else {
                    crate::hit_rules::Component {
                        share,
                        increased_multiplier: self.increased[i],
                        more: self.more[i],
                        maximum_only: self.maximum_only[i],
                    }
                    .hit(self.base)
                };
                let share_bps = self.attack_shares.and_then(|s| (s[i] > 0).then_some(s[i]));
                let visible = if self.attack_shares.is_some() {
                    share_bps.is_some() || bounds[1] > 0.
                } else {
                    share > 0.
                };
                visible.then_some(TypedDamage {
                    kind,
                    bounds,
                    share_bps,
                })
            })
            .collect()
    }

    /// Refuse a stale, incomplete or altered baseline even when the caller
    /// provides a seemingly compatible projection.
    pub(crate) fn with_extra_physical(
        &self,
        original: &[TypedDamage],
        pct: f64,
    ) -> Option<Vec<TypedDamage>> {
        if self.project(0.) != original || !pct.is_finite() || !(0. ..=10000.).contains(&pct) {
            return None;
        }
        let parts = self.project(pct);
        parts
            .iter()
            .all(|p| {
                p.bounds[0].is_finite()
                    && p.bounds[1].is_finite()
                    && p.bounds[0] >= 0.
                    && p.bounds[0] <= p.bounds[1]
            })
            .then_some(parts)
    }
}

#[derive(Clone, Debug)]
pub struct PartReport {
    pub name: String,
    /// Pre-crit, pre-mitigation hit bounds.
    pub minimum: f64,
    pub maximum: f64,
    /// Present only when the shown subtotal has verified per-type contributions.
    pub typed_damage: Vec<TypedDamage>,
    pub hit_basis: Option<PlayerHitBasis>,
    /// Modeled crit-weighted mean, or raw midpoint for a base reference.
    pub average: Option<f64>,
    pub dps: Option<f64>,
    pub dps_kind: Option<DpsKind>,
    pub timed_dot: Option<crate::timed_dot::Output>,
    pub scheduled_hit: Option<crate::scheduled_hit::Output>,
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
    pub minion_defences: Option<minions::Defences>,
    pub minion_command: Option<crate::minion_commands::CurrentCommand>,
    pub group_id: String,
    pub name: String,
    pub actor: Actor,
    pub effective_level: u64,
    pub count: Option<u64>,
    /// Independently repeatable scoped player hit; never replaces a per-part metric.
    pub repeatable: Option<crate::repeatable_player::Output>,
    pub parts: Vec<PartReport>,
    pub sources: Vec<String>,
}

/// Repeated basic-action throughput at the explicit active roster count.
/// This does not include different commands, conditional hits, or enemy mitigation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinionRosterDps {
    pub count: u64,
    pub per_minion: f64,
    pub total: f64,
}

impl MinionRosterDps {
    pub fn from_known(count: u64, per_minion: f64) -> Option<Self> {
        if !per_minion.is_finite() || per_minion < 0. {
            return None;
        }
        let total = per_minion * count as f64;
        total.is_finite().then_some(Self {
            count,
            per_minion,
            total,
        })
    }
}

impl SkillReport {
    pub fn minion_roster_dps(&self) -> Option<MinionRosterDps> {
        if self.actor != Actor::Minion {
            return None;
        }
        let count = self.count?;
        let mut basics = self
            .parts
            .iter()
            .filter(|p| p.dps_kind == Some(DpsKind::PerMinionAction));
        let part = basics.next()?;
        // Never assume whether two separately reported actions alternate or
        // overlap. One verified basic action can be repeated by each minion.
        if basics.next().is_some()
            || part.kind == Basis::BaseReference
            || part.rate_kind.is_none()
            || !part.rate.is_some_and(|rate| rate.is_finite() && rate > 0.)
        {
            return None;
        }
        MinionRosterDps::from_known(count, part.dps?)
    }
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

static EXTRA_MINION_BASICS: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("minion-extra-basic.json"))
        .expect("pinned additional minion basic attacks");
    assert_eq!(v["schema"], 1);
    v
});

fn minion_curve(input: &str) -> Option<(&'static str, &'static Value, bool)> {
    let alias = match input {
        "Spectre: Plague Harvester" => "Plague Harvester",
        "Infernal Hound"
        | "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound"
        | "SummonInfernalHoundPlayer" => "Summon Infernal Hound",
        "Skeletal Warriors"
        | "Metadata/Items/Gems/SkillGemSkeletalWarriorWeaponSkill"
        | "SummonSkeletalWarriorsPlayer" => "Skeletal Warrior",
        "Metadata/Items/Gems/SkillGemSkeletalReaver" | "SummonSkeletalReaversPlayer" => {
            "Skeletal Reaver"
        }
        "Metadata/Items/Gems/SkillGemSkeletalBrute" | "SummonSkeletalBrutesPlayer" => {
            "Skeletal Brute"
        }
        "Metadata/Items/Gems/SkillGemSkeletalFrostMage" | "SummonSkeletalFrostMagesPlayer" => {
            "Skeletal Frost Mage"
        }
        _ => input,
    };
    let candidates = MINION_CATALOG["rows"].as_object()?;
    let (name, raw, extra) = if let Some((name, raw)) = candidates
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(alias))
    {
        (name, raw, false)
    } else {
        let (name, raw) = EXTRA_MINION_BASICS["rows"]
            .as_object()?
            .iter()
            .find(|(name, raw)| {
                name.eq_ignore_ascii_case(input)
                    || raw["aliases"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(input)))
            })?;
        (name, raw, true)
    };
    Some((name.as_str(), raw, extra))
}

pub(crate) fn pinned_command_weapon_range(id: &str, actor: &str, rank: u64) -> Option<[f64; 2]> {
    let (_, row, extension) = minion_curve(id)?;
    (extension && row["actor"] == actor && row["attack"] == true).then(|| range(row, rank))?
}

fn minion_base_reference(input: &str, level: u64) -> Option<SkillReport> {
    let (name, raw, extra) = minion_curve(input)?;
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
    let sources = if extra {
        let context = raw["note"].as_str()?;
        p.note.as_mut()?.push(' ');
        p.note.as_mut()?.push_str(context);
        vec![
            format!(
                "{} · {} → {}",
                EXTRA_MINION_BASICS["source"].as_str()?,
                raw["actor"].as_str()?,
                raw["action"].as_str()?,
            ),
            format!(
                "Data/Minions.lua SHA-256: {}",
                EXTRA_MINION_BASICS["sha256"]["Minions.lua"].as_str()?,
            ),
        ]
    } else {
        vec![
            format!(
                "{} · pinned minion basic-action data",
                MINION_CATALOG["source"].as_str()?
            ),
            format!(
                "Data/Skills/minion.lua SHA-256: {}",
                MINION_CATALOG["hashes"]["Data/Skills/minion.lua"].as_str()?
            ),
        ]
    };
    Some(SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: input.into(),
        name: name.into(),
        actor: Actor::Minion,
        effective_level: level,
        repeatable: None,
        count: None,
        parts: vec![p],
        sources,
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

/// Project an independently pinned basic action without inventing roster
/// copies, commands, conditional buffs, or secondary hit frequency.
pub(crate) fn checked_minion_basic(
    skill_id: &str,
    input: &crate::skill_system::Input<'_>,
    rank: &crate::skill_system::SkillRank,
    options: minions::MinionOptions,
) -> Option<SkillReport> {
    if input.detail["state"] != "released"
        || !input.detail["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == "minion"))
    {
        return None;
    }
    if minion_curve(skill_id)?.0 == "Summon Infernal Hound" {
        // Class grants are evaluated only after a checked allocation and rank.
        return None;
    }
    project_minion_basic(skill_id, input, rank, options)
}

/// Project a current source actor rather than selecting a historical minion
/// curve. The catalog projection already proved the exact grant/action join.
pub(crate) fn checked_versioned_minion_basic(
    skill_id: &str,
    input: &crate::skill_system::Input<'_>,
    rank: &crate::skill_system::SkillRank,
    options: minions::MinionOptions,
) -> Option<SkillReport> {
    if input.detail["state"] != "released" || input.links.is_none() {
        return None;
    }
    let row = &input.detail["sourceMinionBasic"];
    let grant = row["grant"].as_str()?;
    if row["schema"] != 1
        || !input.detail["effects"]
            .as_array()?
            .iter()
            .any(|e| e["id"] == grant)
    {
        return None;
    }
    let name = row["name"].as_str()?;
    let actor = row["actor"].as_str()?;
    let action = row["action"].as_str()?;
    let bounds = &row["levels"][rank.effective.to_string()];
    let attack = row["attack"].as_bool()?;
    let element = row["element"].as_str()?;
    let projection = minions::typed_basic_hit_with_inputs(
        bounds,
        row["crit"].as_f64(),
        attack,
        row["seconds"].as_f64(),
        element,
        input,
        options,
    )
    .ok()?;
    let h = &projection.hit;
    let mut p = hit(name.into(), h.minimum, h.maximum, h.average);
    p.typed_damage = TypedDamage::minion(h);
    p.crit_chance = h.crit_chance;
    p.crit_bonus = h.crit_bonus;
    p.rate = projection.rate;
    p.rate_kind = p.rate.map(|_| RateKind::ActionsPerSecond);
    p.dps = p.average.zip(p.rate).map(|(a, r)| a * r);
    p.dps_kind = p.dps.map(|_| DpsKind::PerMinionAction);
    p.kind = Basis::DraftSubtotal;
    p.note=Some("Current source per-minion basic action. Known typed effects only; commands, roster and encounter uptime are not inferred.".into());
    let defences = projection.current_defences(input.detail, rank.effective);
    let mut sources = rank.sources.clone();
    sources.extend(projection.sources);
    sources.push(format!("Exact selected-version minion ownership {grant} → {actor} → {action}, current ally level/damage and actor timing."));
    Some(SkillReport {
        minion_defences: defences,
        minion_command: None,
        group_id: skill_id.into(),
        name: name.into(),
        actor: Actor::Minion,
        effective_level: rank.effective,
        repeatable: None,
        count: None,
        parts: vec![p],
        sources,
    })
}

/// For the exact checked class grant, never a socketable skill gem. The
/// caller proves the allocation; this boundary also verifies the pinned rank.
pub fn checked_infernal_hound_basic(
    character_level: u64,
    input: &crate::skill_system::Input<'_>,
    options: minions::MinionOptions,
) -> Option<SkillReport> {
    let id = "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound";
    let level = minions::infernal_hound_grant_level_for(input.detail, character_level)?;
    if input.base != level
        || input.detail["state"] != "released"
        || !input.detail["effects"]
            .as_array()?
            .iter()
            .any(|e| e["id"] == "SummonInfernalHoundPlayer")
        || input.links.is_none_or(|links| {
            links
                .iter()
                .any(|link| crate::skill_resources::support_effect(link).is_none())
        })
    {
        return None;
    }
    let rank = crate::skill_system::rank(input);
    let mut report = if input.detail.get("sourceRequirements").is_some() {
        checked_versioned_minion_basic(id, input, &rank, options)?
    } else {
        project_minion_basic(id, input, &rank, options)?
    };
    report.name = "Summon Infernal Hound".into();
    report.minion_command =
        crate::minion_commands::current_command_with_inputs(input, rank.effective, options);
    report.sources.insert(0, format!("Exact Loyal Hellhound grant: base rank {level} at character level {character_level}; basic action with checked links."));
    Some(report)
}

fn project_minion_basic(
    skill_id: &str,
    input: &crate::skill_system::Input<'_>,
    rank: &crate::skill_system::SkillRank,
    options: minions::MinionOptions,
) -> Option<SkillReport> {
    let (_, raw, _) = minion_curve(skill_id)?;
    let mut report = minion_base_reference(skill_id, rank.effective)?;
    let bounds = &raw["levels"][rank.effective.to_string()];
    let attack = raw["attack"].as_bool()?;
    let projection = crate::minions::basic_hit_with_inputs(
        bounds,
        raw["crit"].as_f64(),
        attack,
        raw["seconds"].as_f64(),
        input,
        options,
    )
    .ok()?;
    let p = report.parts.first_mut()?;
    p.typed_damage = TypedDamage::minion(&projection.hit);
    p.minimum = projection.hit.minimum;
    p.maximum = projection.hit.maximum;
    p.average = projection.hit.average;
    p.crit_chance = projection.hit.crit_chance;
    p.crit_bonus = projection.hit.crit_bonus;
    p.rate = projection.rate;
    p.rate_kind = p.rate.map(|_| RateKind::ActionsPerSecond);
    p.dps = p.average.zip(p.rate).map(|(average, rate)| average * rate);
    p.dps_kind = p.dps.map(|_| DpsKind::PerMinionAction);
    p.kind = Basis::DraftSubtotal;
    p.note = Some(format!(
        "Per minion basic action. Includes only verified modifiers, with only the explicitly selected conditions. Commands, roster count and enemy uptime are not inferred. {}",
        raw["note"].as_str().unwrap_or("")
    ).trim().into());
    report.minion_defences = Some(projection.historical_defences(skill_id, rank.effective));
    report.sources.extend(rank.sources.iter().cloned());
    report.sources.extend(projection.sources);
    Some(report)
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
            typed_damage: Vec::new(),
            hit_basis: None,
            average: Some((minimum + maximum) / 2.),
            dps: None, dps_kind: None,
        timed_dot: None, scheduled_hit: None, rate: None, rate_kind: None, mana_per_use: None,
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
        minion_defences: None,
        minion_command: None,
        group_id: id.clone(),
        name: row["name"].as_str()?.into(),
        actor: Actor::Player,
        effective_level: level,
        repeatable: None,
        count: None,
        parts,
        sources: vec![
            format!("Pinned RePoE 1.0.0.4 skill curve / browser skill-damage.json: {id}"),
            format!("Source SHA-256: {}", CATALOG["sourceSHA256"].as_str()?),
        ],
    })
}

const ENTANGLE: &str = "Metadata/Items/Gem/SkillGemEntangle";
const BLADE_PLUNGE: &str = "Metadata/Items/Gems/SkillGemBladePlunge";
const CONSIDERED_CASTING: &str = "Metadata/Items/Gem/SupportGemConsideredCasting";
const FREEZE: &str = "Metadata/Items/Gems/SupportGemGlaciation";
const EFFICIENCY_II: &str = "Metadata/Items/Gems/SupportGemInspirationTwo";
const HEFT: &str = "Metadata/Items/Gem/SupportGemHeft";
const COLD_ATTUNEMENT: &str = "Metadata/Items/Gems/SupportGemColdInfusion";
const ACCELERATED_GROWTH: &str = "Metadata/Items/Gems/SupportGemExplosiveGrowth";

const PHYSICAL_MASTERY: &str = "Metadata/Items/Gems/SupportGemPhysicalMastery";

const CONCENTRATED_AREA: &str = "Metadata/Items/Gems/SupportGemConcentratedEffect";
const RAPID_CASTING_II: &str = "Metadata/Items/Gems/SupportGemArcaneTempoTwo";
const PROLONGED_DURATION_II: &str = "Metadata/Items/Gems/SupportGemPersistenceTwo";
const MAGNIFIED_AREA_II: &str = "Metadata/Items/Gems/SupportGemMagnifiedEffectTwo";

/// Only checked action/component records use this projection. No branch in
/// the arithmetic depends on the selected build or display name.
#[derive(serde::Deserialize)]
struct ReviewedComponent {
    // Verified against the independently pinned source at the audit gate.
    #[serde(rename = "id")]
    _stat_set_id: String,
    label: String,
    display: Option<String>,
    crit: Option<f64>,
    condition: Option<HitCondition>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
enum HitCondition {
    FireInfusion,
    ChannelStageUnmodeled,
    ProjectileContactUnmodeled,
    Contact,
    SeedDetonation,
    ChildProjectile,
    DelayedDetonation,
    TerrainContact,
}

impl HitCondition {
    fn note(self) -> &'static str {
        match self {
            Self::FireInfusion => {
                "Requires consuming a Fire Infusion. Hits are not combined with the projectile or explosion."
            }
            Self::ChannelStageUnmodeled => {
                "Eruption hit before extra channel stages. Channel duration and repeating effects are not assumed."
            }
            Self::ProjectileContactUnmodeled => {
                "One projectile impact. Repeated sprays, Slam frequency and projectile contact are not assumed."
            }
            Self::Contact => {
                "One spike explosion on enemy contact. Number of contacts is not assumed."
            }
            Self::SeedDetonation => {
                "One explosion if the seed detonates. Damage threshold and time to detonation are not inferred."
            }
            Self::ChildProjectile => {
                "One shard hit, before any ground or Orb bonuses. The Eye itself does not hit."
            }
            Self::DelayedDetonation => {
                "One detonation at the end of the effect. Hit timing and enemy Exposure are not included."
            }
            Self::TerrainContact => {
                "Explosion on terrain contact. It is not assumed to land in addition to the projectile."
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct ReviewedProfile {
    action: String,
    components: Vec<ReviewedComponent>,
}

static REVIEWED_SPELLS: std::sync::LazyLock<std::collections::BTreeMap<String, ReviewedProfile>> =
    std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("reviewed-spell-components.json"))
            .expect("bundled reviewed player spell components")
    });

struct DirectSpellProfile {
    action: &'static str,
    supplemental_crit: Option<f64>,
    named_components: Option<&'static [ReviewedComponent]>,
}

fn direct_spell_profile(gem: &str) -> Option<DirectSpellProfile> {
    if let Some(review) = REVIEWED_SPELLS.get(gem) {
        return Some(DirectSpellProfile {
            action: &review.action,
            supplemental_crit: None,
            named_components: Some(&review.components),
        });
    }
    let (action, supplemental_crit) = match gem {
        ENTANGLE => ("EntanglePlayer", None),
        "Metadata/Items/Gem/SkillGemThrashingVines" => ("ThrashingVinesPlayer", None),
        // The checked impact's crit comes from the same pinned PoB v0.26.0
        // evidence as the independent spell_parts oracle.
        "Metadata/Items/Gems/SkillGemThunderstorm" => ("ThunderstormPlayer", Some(9.)),
        _ => return None,
    };
    Some(DirectSpellProfile {
        action,
        supplemental_crit,
        named_components: None,
    })
}

/// Keep internal stat sets out of damage presentation even when the
/// detailed calculation cannot be built (e.g. ambiguous linked supports).
pub(crate) fn hidden_reviewed_component(action: &str, component: &str) -> bool {
    REVIEWED_SPELLS.values().any(|review| {
        review.action == action
            && review
                .components
                .iter()
                .any(|set| set.hidden && set.label == component)
    })
}

fn draft_effect<'a>(detail: Option<&'a Value>, exact_id: &str) -> Option<&'a Value> {
    let detail = detail.filter(|d| d["state"] == "released")?;
    let mut effects = detail["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["id"] == exact_id);
    let exact = effects.next()?;
    effects.next().is_none().then_some(exact)
}

fn note_sources(report: &mut SkillReport, supports: &[String], allowed: &[&str]) {
    report.sources.push("Draft projection only: only the sources listed as applied are included. Other equipment effects, passives, mitigation and encounter uptime are not included.".into());
    report.sources.extend(
        supports
            .iter()
            .filter(|s| !allowed.contains(&s.as_str()))
            .map(|s| {
                format!("Unmodeled linked support: {s}. The displayed values exclude its effects.")
            }),
    );
}

#[derive(Clone, Copy)]
pub struct DraftEffects<'a> {
    pub passive_hits: &'a HitModifiers,
    pub rank: Option<&'a crate::skill_system::SkillRank>,
    pub(crate) checked_links: Option<&'a [crate::skill_resources::Support<'a>]>,
    pub(crate) catalog_links_requested: bool,
}

/// A selected draft gem needs a recorded base level. All returned rows are
/// base references or explicitly labeled partial projections, never the
/// complete build's effective damage or activation/requirement verification.
pub fn draft_reference(
    skill_id: &str,
    base_level: Option<u64>,
    supports: &[String],
    catalog_detail: Option<&Value>,
) -> Result<SkillReport, &'static str> {
    draft_with_weapon(skill_id, base_level, supports, catalog_detail, None)
}

/// As above, with an optional already resolved main-hand record from the
/// active weapon set. Only Blade Plunge consumes the pinned weapon base.
pub fn draft_with_weapon(
    skill_id: &str,
    base_level: Option<u64>,
    supports: &[String],
    catalog_detail: Option<&Value>,
    main_hand: Option<&Value>,
) -> Result<SkillReport, &'static str> {
    draft_calculation(
        skill_id,
        base_level,
        supports,
        catalog_detail,
        main_hand,
        &[],
        DraftEffects {
            passive_hits: &HitModifiers::default(),
            rank: None,
            checked_links: None,
            catalog_links_requested: false,
        },
    )
}

/// Whole active-set equipment projection from a validated native workspace.
/// Compatibility entry point for exact reviewed level stats on verified
/// equipment. The native planner uses the shared catalog group evaluator.
pub fn draft_from_equipment(
    skill_id: &str,
    base_level: Option<u64>,
    supports: &[String],
    catalog_detail: Option<&Value>,
    equipment: &[Value],
) -> Result<SkillReport, &'static str> {
    draft_with_build_effects(
        skill_id,
        base_level,
        supports,
        catalog_detail,
        equipment,
        DraftEffects {
            passive_hits: &HitModifiers::default(),
            rank: None,
            checked_links: None,
            catalog_links_requested: false,
        },
    )
}

/// Build-independent entry point: only the already verified active equipment
/// and unconditional passive effects influence a scoped estimate.
pub fn draft_with_build_effects(
    skill_id: &str,
    base_level: Option<u64>,
    supports: &[String],
    catalog_detail: Option<&Value>,
    equipment: &[Value],
    effects: DraftEffects<'_>,
) -> Result<SkillReport, &'static str> {
    let mut slots = std::collections::BTreeSet::new();
    if equipment
        .iter()
        .filter_map(|row| row["slot"].as_str())
        .any(|slot| !slots.insert(slot))
    {
        return Err("Skill input must contain only one equipment record per active slot.");
    }
    let main_hand = equipment.iter().find(|row| row["slot"] == "main");
    draft_calculation(
        skill_id,
        base_level,
        supports,
        catalog_detail,
        main_hand,
        equipment,
        effects,
    )
}

fn entangle_gear_levels(equipment: &[Value]) -> (u64, Vec<String>) {
    let mut levels = 0;
    let mut sources = Vec::new();
    for item in equipment {
        if item["catalog_base_units"] != true
            || !matches!(
                item["slot"].as_str(),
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
        {
            continue;
        }
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for (field, evidence) in [
            ("craft_stats", "exact ordinary roll"),
            ("fixed_implicit_stats", "fixed base implicit"),
            ("socket_stats", "checked socket"),
        ] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for stat in item[field].as_array().into_iter().flatten() {
                let Some(key) = stat[0].as_str().filter(|key| {
                    crate::skill_system::stat_applies(key, |tag| {
                        matches!(tag, "spell" | "physical" | "plant")
                    })
                }) else {
                    continue;
                };
                let stat_name = key
                    .strip_suffix("_skill_gem_level_+")
                    .unwrap_or(key)
                    .replace('_', " ");
                if let Some(value) = stat[1].as_u64().filter(|v| (1..=20).contains(v)) {
                    levels += value;
                    sources.push(format!(
                        "{name}: +{value} to Level of {stat_name} · {evidence}."
                    ));
                }
            }
        }
    }
    (levels, sources)
}

/// Exact global spell-hit effects only. Local weapon damage and unpublished
/// template rolls cannot enter this projection.
#[derive(Default)]
struct SpellGear {
    increase: f64,
    global_increase: f64,
    dot_increase: f64,
    spell_physical: f64,
    increased_by_type: [f64; 5],
    mana_efficiency: f64,
    extra_cold: f64,
    extra_physical: f64,
    cast_speed: f64,
    critical_chance: f64,
    critical_bonus: f64,
    more: Vec<f64>,
    sources: Vec<String>,
    dot_sources: Vec<String>,
}

impl SpellGear {
    fn from_equipment(items: &[Value]) -> Self {
        let mut out = Self::default();
        for item in items
            .iter()
            .filter(|item| item["catalog_base_units"] == true)
        {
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
                        "spell_damage_+%" => out.increase += n,
                        "damage_+%" => {
                            out.increase += n;
                            out.global_increase += n;
                        }
                        "damage_over_time_+%" => out.dot_increase += n,
                        "spell_physical_damage_+%" => out.spell_physical += n,
                        "physical_damage_+%" => {
                            out.increased_by_type[DamageType::Physical as usize] += n
                        }
                        "cold_damage_+%" => out.increased_by_type[DamageType::Cold as usize] += n,
                        "lightning_damage_+%" => {
                            out.increased_by_type[DamageType::Lightning as usize] += n
                        }
                        "fire_damage_+%" => out.increased_by_type[DamageType::Fire as usize] += n,
                        "chaos_damage_+%" => out.increased_by_type[DamageType::Chaos as usize] += n,
                        "base_mana_cost_efficiency_+%" | "base_spell_mana_cost_efficiency_+%" => {
                            out.mana_efficiency += n
                        }
                        "base_cast_speed_+%" | "attack_and_cast_speed_+%" => out.cast_speed += n,
                        "spell_critical_strike_chance_+%" | "critical_strike_chance_+%" => {
                            out.critical_chance += n
                        }
                        "base_spell_critical_strike_multiplier_+"
                        | "base_critical_strike_multiplier_+" => out.critical_bonus += n,
                        "non_skill_base_all_damage_%_to_gain_as_cold" => out.extra_cold += n,
                        "non_skill_base_all_damage_%_to_gain_as_physical" => {
                            out.extra_physical += n
                        }
                        "wand_mod_all_spell_damage_+%_final" => {
                            out.more.push((1. + n / 100.).max(0.))
                        }
                        _ => continue,
                    }
                    let source = format!(
                        "{}: {key} {n} · exact equipped stat",
                        item["name"].as_str().unwrap_or("Equipment")
                    );
                    if matches!(
                        key,
                        "damage_+%"
                            | "damage_over_time_+%"
                            | "physical_damage_+%"
                            | "cold_damage_+%"
                            | "lightning_damage_+%"
                            | "fire_damage_+%"
                            | "chaos_damage_+%"
                    ) {
                        out.dot_sources.push(source.clone());
                    }
                    out.sources.push(source);
                }
            }
        }
        out
    }
}

struct SpellHitScale<'a> {
    gear: &'a SpellGear,
    passives: &'a HitModifiers,
    plant: bool,
    area: bool,
    more: f64,
    extra_cold: f64,
    less_fire_lightning: f64,
    maximum_physical: f64,
}

impl SpellHitScale<'_> {
    fn basis(&self, primary: DamageType, base: [f64; 2]) -> PlayerHitBasis {
        let mut gains = self.passives.gains();
        gains.add(None, DamageType::Physical, self.gear.extra_physical);
        gains.add(None, DamageType::Cold, self.extra_cold);
        PlayerHitBasis {
            base,
            converted: DamageType::ALL.map(|ty| f64::from(primary == ty)),
            gains,
            increased: DamageType::ALL.map(|ty| {
                self.passives.scoped_spell_multiplier(
                    ty,
                    self.plant,
                    self.area,
                    self.gear.increase
                        + self.gear.increased_by_type[ty as usize]
                        + if ty == DamageType::Physical {
                            self.gear.spell_physical
                        } else {
                            0.
                        },
                )
            }),
            more: DamageType::ALL.map(|ty| {
                self.more
                    * if matches!(ty, DamageType::Fire | DamageType::Lightning) {
                        self.less_fire_lightning
                    } else {
                        1.
                    }
            }),
            maximum_only: DamageType::ALL.map(|ty| {
                if ty == DamageType::Physical {
                    self.maximum_physical
                } else {
                    1.
                }
            }),
            attack_shares: None,
            crit_increase_from_base100: Some(
                self.gear.critical_bonus + self.passives.critical_bonus(),
            ),
        }
    }
}

/// For an exact, intrinsically single-type hit without a reviewed profile,
/// apply only additive/global/typed inputs that do not require Area proof.
pub(crate) struct IntrinsicSpellScale {
    gear: SpellGear,
    mods: crate::spell_supports::Modifiers,
    support_extra_cold: f64,
    support_fire_lightning_factor: f64,
}

impl IntrinsicSpellScale {
    pub fn from_inputs(input: &crate::skill_system::Input<'_>) -> Self {
        let mut support_extra_cold = 0.;
        let mut support_fire_lightning_factor = 1.;
        let mut mods =
            crate::spell_supports::Modifiers::from_verified_links(input.links, &[COLD_ATTUNEMENT]);
        let mut seen = std::collections::BTreeSet::new();
        for link in input.links.into_iter().flatten() {
            if !seen.insert(link.id) {
                continue;
            }
            let Some(effect) = crate::skill_resources::support_effect(link) else {
                continue;
            };
            if link
                .detail
                .is_some_and(|d| d.get("sourceRequirements").is_some())
            {
                // Both values are exact linked action stat IDs. Read rank one
                // only for fixed-rank support gems; no historical constants.
                if !effect["levels"]
                    .as_object()
                    .is_some_and(|r| r.len() == 1 && r.contains_key("1"))
                {
                    if link.id == COLD_ATTUNEMENT {
                        mods.verified_cast_rate = false;
                    }
                    continue;
                }
                let sets = effect["levels"]["1"]["effects"].as_array();
                let mut matching = sets
                    .into_iter()
                    .flatten()
                    .filter(|s| s["sourceStatSetId"] == effect["id"]);
                let stats = matching
                    .next()
                    .filter(|_| matching.next().is_none())
                    .map(|s| &s["sourceStats"]);
                let gain = stats
                    .and_then(|s| s["non_skill_base_all_damage_%_to_gain_as_cold"].as_i64())
                    .filter(|n| (0..=1000).contains(n));
                let less = stats
                    .and_then(|s| s["support_fire_and_lightning_damage_+%_final"].as_i64())
                    .filter(|n| (-100..=1000).contains(n));
                if let (Some(gain), Some(less)) = (gain, less) {
                    support_extra_cold += gain as f64;
                    support_fire_lightning_factor *= 1. + less as f64 / 100.;
                    mods.sources.push(format!("{}: exact source gain {gain}% Cold, {less:+}% multiplicative Fire and Lightning damage.",link.name));
                } else if link.id == COLD_ATTUNEMENT {
                    mods.verified_cast_rate = false;
                    mods.sources.push(format!(
                        "{}: exact current gain/reduction source incomplete.",
                        link.name
                    ));
                }
            } else if link.id == COLD_ATTUNEMENT {
                support_extra_cold += 25.;
                support_fire_lightning_factor *= 0.5;
            }
        }
        Self {
            gear: SpellGear::from_equipment(input.equipment.wearer_rows()),
            mods,
            support_extra_cold,
            support_fire_lightning_factor,
        }
    }

    pub(crate) fn repeatable_inputs(
        &self,
        base_crit: f64,
        passives: &HitModifiers,
    ) -> Option<(f64, f64)> {
        if !self.mods.verified_cast_rate {
            return None;
        }
        let speed = (1.
            + (self.gear.cast_speed + passives.cast_speed() + self.mods.cast_increased) / 100.)
            * self.mods.cast_more;
        let crit = if self.mods.can_crit {
            (base_crit * (1. + (self.gear.critical_chance + passives.critical_chance()) / 100.))
                .clamp(0., 100.)
        } else {
            0.
        };
        let crit_bonus = (100. + self.gear.critical_bonus + passives.critical_bonus()).max(0.);
        Some((speed, 1. + crit * crit_bonus / 10000.))
    }

    pub fn dot(
        &self,
        per_second: f64,
        ty: DamageType,
        passives: &HitModifiers,
        spell_scales: bool,
    ) -> f64 {
        // A per-stat-set flag is required for spell modifiers; crit, gains,
        // support-side conditions, and target uptime are not inferred.
        let gear_bonus = self.gear.global_increase
            + self.gear.dot_increase
            + self.gear.increased_by_type[ty as usize]
            + if spell_scales {
                self.gear.increase - self.gear.global_increase
            } else {
                0.
            };
        per_second
            * passives.dot_multiplier(ty, gear_bonus, spell_scales)
            * if spell_scales {
                self.gear.more.iter().product::<f64>()
            } else {
                1.
            }
    }

    pub fn explicit_spell_dot_sources(&self, passives: &HitModifiers) -> Vec<String> {
        self.gear
            .sources
            .iter()
            .filter(|s| {
                s.contains(": spell_damage_+% ")
                    || s.contains(": wand_mod_all_spell_damage_+%_final ")
            })
            .chain(passives.sources().iter().filter(|s| {
                s.ends_with("% increased Spell Damage") || s.ends_with("% reduced Spell Damage")
            }))
            .cloned()
            .collect()
    }

    pub fn dot_sources(&self) -> &[String] {
        &self.gear.dot_sources
    }

    pub fn sources(&self) -> impl Iterator<Item = &String> {
        self.gear.sources.iter().chain(&self.mods.sources)
    }

    pub fn basis(
        &self,
        base: [f64; 2],
        ty: DamageType,
        action: &crate::catalog_skill::Action,
        passives: &HitModifiers,
    ) -> PlayerHitBasis {
        let plant = action.has_type("Plant");
        let storm_or_plant = plant || action.has_type("Storm");
        SpellHitScale {
            gear: &self.gear,
            passives,
            plant,
            area: false,
            more: self.gear.more.iter().product::<f64>()
                * self.mods.hit_more
                * if passives.wildsurge(storm_or_plant) {
                    1.5
                } else {
                    1.
                },
            extra_cold: self.gear.extra_cold + self.support_extra_cold,
            less_fire_lightning: self.support_fire_lightning_factor,
            maximum_physical: self.mods.physical_maximum_more,
        }
        .basis(ty, base)
    }
}
fn spell_tooltip(
    raw: &Value,
    p: &mut PartReport,
    cast_speed: f64,
    cast_more: f64,
    crit_increase: f64,
    crit_bonus: f64,
) {
    let (Some(time), Some(critical_chance)) = (
        raw["tooltip"]["castMs"].as_f64(),
        raw["tooltip"]["critChance"].as_f64(),
    ) else {
        return;
    };
    let rate = 1000. / time * (1. + cast_speed / 100.).max(0.) * cast_more;
    let crit = (critical_chance * (1. + crit_increase / 100.)).clamp(0., 100.);
    let (average, dps) = crate::tooltip_damage(p.minimum, p.maximum, rate, crit, crit_bonus);
    p.kind = Basis::DraftSubtotal;
    p.average = Some(average);
    p.dps = Some(dps);
    p.dps_kind = Some(DpsKind::Tooltip);
    p.rate = Some(rate);
    p.rate_kind = Some(RateKind::CastsPerSecond);
    p.crit_chance = Some(crit);
    p.crit_bonus = Some(crit_bonus);
}

fn draft_calculation(
    skill_id: &str,
    base_level: Option<u64>,
    supports: &[String],
    catalog_detail: Option<&Value>,
    main_hand: Option<&Value>,
    equipment: &[Value],
    effects: DraftEffects<'_>,
) -> Result<SkillReport, &'static str> {
    let passive_hits = effects.passive_hits;
    let level = base_level.ok_or("Record this skill’s base gem level to calculate a result.")?;
    if !(1..=20).contains(&level) {
        return Err("Base gem level must be from 1 to 20.");
    }
    let mut seen = std::collections::BTreeSet::new();
    if supports.iter().any(|id| !seen.insert(id.as_str())) {
        return Err("The draft contains a duplicate support.");
    }
    if let Some(proxy) = proxy_hits::evaluate(
        skill_id,
        effects.rank.map_or(level, |rank| rank.effective),
        catalog_detail,
        supports,
        main_hand,
        equipment,
    ) {
        return proxy;
    }
    if let Some(attack) = weapon_attacks::curve(skill_id) {
        let verified_melee_area = attack["verified_primary_scope"] == "melee_area_channel";
        let (scaling, gear_sources) = weapon_attacks::AttackScaling::from_inputs(
            passive_hits,
            equipment,
            verified_melee_area,
        );
        let physical = passive_hits.physical_attack_multiplier();
        let report = if let Some(rank) = effects.rank {
            let modeled = rank
                .applied_supports
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            weapon_attacks::evaluate_with_rank(
                attack,
                rank.effective,
                rank.sources.iter().cloned().chain(gear_sources).collect(),
                supports,
                &modeled,
                main_hand,
                equipment,
                scaling,
            )
        } else if verified_melee_area || scaling.gains.nonzero() {
            let (rank, sources, mastery) =
                weapon_attacks::effective_level(attack, level, supports, equipment)?;
            weapon_attacks::evaluate_with_rank(
                attack,
                rank,
                sources.into_iter().chain(gear_sources).collect(),
                supports,
                if mastery { &[PHYSICAL_MASTERY] } else { &[] },
                main_hand,
                equipment,
                scaling,
            )
        } else if physical != 1. {
            weapon_attacks::evaluate_with_multiplier(
                attack, level, supports, main_hand, equipment, physical,
            )
        } else {
            weapon_attacks::evaluate(attack, level, supports, main_hand, equipment)
        }
        .map(|mut report| {
            report.group_id = skill_id.into();
            if scaling.modified() {
                report.sources.push(
                    "Recognized unconditional passive lines (scope-filtered for this subtotal):"
                        .into(),
                );
                report
                    .sources
                    .extend(passive_hits.sources().iter().cloned());
            }
            report
        });
        if skill_id == BLADE_PLUNGE {
            let effective = effects.rank.map_or_else(
                || report.as_ref().map_or(level, |r| r.effective_level),
                |r| r.effective,
            );
            return blade_plunge_draft(effective, catalog_detail, report);
        }
        return report;
    }
    let Some(profile) =
        direct_spell_profile(skill_id).filter(|_| effects.rank.is_some() || skill_id == ENTANGLE)
    else {
        let effective = effects.rank.map_or(level, |r| r.effective);
        let mut r = base_reference(skill_id, effective)
            .ok_or("No checked damage curve is available for this exact skill and level.")?;
        if let Some(rank) = effects.rank {
            r.sources.extend(rank.sources.iter().cloned());
        }
        note_sources(&mut r, supports, &[]);
        return Ok(r);
    };
    let (effective, gear_sources, mastery) = if let Some(rank) = effects.rank {
        (
            rank.effective,
            rank.sources.clone(),
            rank.applied_supports
                .iter()
                .any(|id| id == PHYSICAL_MASTERY),
        )
    } else {
        let (gear_levels, gear_sources) = entangle_gear_levels(equipment);
        let mastery = seen.contains(PHYSICAL_MASTERY);
        (
            level + gear_levels + u64::from(mastery),
            gear_sources,
            mastery,
        )
    };
    let mut r = base_reference(skill_id, effective)
        .ok_or("No checked damage curve is available at the resulting effective level.")?;
    r.sources.extend(gear_sources);
    if mastery && effects.rank.is_none() {
        r.sources.push("Physical Mastery: +1 to Level of Supported Physical Skills (pinned RePoE 1.0.0.4 and PoB2 v0.26.0).".into());
    }
    let heft = seen.contains(HEFT);
    let cold = seen.contains(COLD_ATTUNEMENT);
    let growth = seen.contains(ACCELERATED_GROWTH);
    let considered = seen.contains(CONSIDERED_CASTING);
    let recognized = [
        HEFT,
        COLD_ATTUNEMENT,
        ACCELERATED_GROWTH,
        PHYSICAL_MASTERY,
        CONSIDERED_CASTING,
        FREEZE,
        EFFICIENCY_II,
        CONCENTRATED_AREA,
        RAPID_CASTING_II,
        PROLONGED_DURATION_II,
        MAGNIFIED_AREA_II,
    ];
    let mut additional =
        crate::spell_supports::Modifiers::from_verified_links(effects.checked_links, &recognized);
    if !effects.catalog_links_requested {
        additional.verified_cast_rate = true;
    }
    let gear = SpellGear::from_equipment(equipment);
    let total_cold = gear.extra_cold + if cold { 25. } else { 0. };
    let catalog_action = draft_effect(catalog_detail, profile.action);
    let plant = catalog_action
        .and_then(|action| action["types"].as_array())
        .map_or(skill_id == ENTANGLE, |types| {
            types.iter().any(|t| t == "Plant")
        });
    let wildsurge = passive_hits.wildsurge(catalog_action.is_some_and(plant_or_storm_spell));
    let more = gear.more.iter().product::<f64>()
        * additional.hit_more
        * if considered { 1.35 } else { 1. }
        * if wildsurge { 1.5 } else { 1. };
    let cast_more = additional.cast_more * if considered { 0.85 } else { 1. };
    let concentrated = seen.contains(CONCENTRATED_AREA);
    let rapid_cast = if seen.contains(RAPID_CASTING_II) {
        20.
    } else {
        0.
    };
    r.sources.extend(gear.sources.iter().cloned());
    if considered {
        r.sources.push("Considered Casting: supported spells deal 35% more damage and have 15% less cast speed.".into());
    }
    let mut included = recognized
        .into_iter()
        .filter(|&id| id != PHYSICAL_MASTERY || mastery)
        .collect::<Vec<_>>();
    if let Some(rank) = effects.rank {
        included.extend(rank.applied_supports.iter().map(String::as_str));
    }
    included.extend(additional.modeled_links.iter().map(String::as_str));
    note_sources(&mut r, supports, &included);
    r.sources.append(&mut additional.sources);

    if concentrated {
        r.sources
            .push("Concentrated Area: 30% more Area Damage only.".into());
    }
    if rapid_cast != 0. {
        r.sources.push(
            "Rapid Casting II: 20% increased Cast Speed; does not increase a single hit.".into(),
        );
    }
    if heft {
        r.sources.push("Heft: 30% more maximum Physical Hit Damage only; no extra minimum damage or direct increase to non-physical components. 120% base cost multiplier.".into());
    }
    if cold {
        r.sources.push("Cold Attunement: 25% of the base hit as extra Cold; 50% less Fire and Lightning damage.".into());
    }
    if growth {
        r.sources.push("Accelerated Growth: separate triggered skill when a plant Overgrows; not modeled as part of the parent hits.".into());
    }
    let cost_is_known = supports.iter().all(|id| {
        matches!(
            id.as_str(),
            HEFT | COLD_ATTUNEMENT | ACCELERATED_GROWTH | PHYSICAL_MASTERY
        )
    });
    if effects.rank.is_none() && !supports.is_empty() && cost_is_known {
        r.sources.push("Support cost multipliers verified in RePoE 1.0.0.4 and PoB2 v0.26.0: Heft 120%; Cold Attunement, Accelerated Growth and Physical Mastery 100%.".into());
    }
    let mana = catalog_action
        .and_then(|e| e["levels"][effective.to_string()]["costs"]["Mana"].as_u64())
        .filter(|&n| n <= 10_000);
    if let Some(base_mana) = mana {
        r.sources.push(format!(
            "Pinned RePoE base cost at effective level {effective}: {base_mana} Mana."
        ));
    }
    if !cost_is_known && effects.rank.is_none() {
        r.sources.push("Mana/use is not shown because at least one linked support has an unmodeled cost multiplier.".into());
    }
    let passive_change = !passive_hits.sources().is_empty();
    if passive_change {
        r.sources.extend(passive_hits.sources().iter().cloned());
    }

    let named_action = if profile.named_components.is_some() {
        let c = crate::catalog_skill::evaluate(
            catalog_detail.ok_or("Missing checked spell catalog entry.")?,
            effective,
        )?;
        let mut actions = c.actions.into_iter().filter(|action| {
            action.id == profile.action
                && action.is_direct_player_spell()
                && action.has_exact_level
                && action.has_type("Hit")
        });
        Some(
            actions
                .next()
                .filter(|_| actions.next().is_none())
                .ok_or("Missing or ambiguous reviewed direct player action.")?,
        )
    } else {
        None
    };
    if profile
        .named_components
        .is_some_and(|components| components.len() != r.parts.len())
    {
        return Err("Missing or ambiguous reviewed spell curves at this level.");
    }
    let mut alternates = Vec::new();
    let mut visible_parts = Vec::new();
    for (index, mut part) in std::mem::take(&mut r.parts).into_iter().enumerate() {
        let p = &mut part;
        let raw = CATALOG["rows"][skill_id]["parts"]
            .as_array()
            .and_then(|parts| parts.iter().find(|row| row["label"] == p.name))
            .ok_or("Missing pinned hit component scope.")?;
        let area = raw["area"].as_bool().ok_or("Missing pinned area scope.")?;
        let primary = match raw["type"].as_str() {
            Some("physical") => DamageType::Physical,
            Some("fire") => DamageType::Fire,
            Some("cold") => DamageType::Cold,
            Some("lightning") => DamageType::Lightning,
            Some("chaos") => DamageType::Chaos,
            _ => return Err("Missing pinned hit component damage type."),
        };
        let base = [p.minimum, p.maximum];
        let reviewed = profile.named_components.and_then(|rows| rows.get(index));
        if let (Some(component), Some(action)) = (reviewed, &named_action) {
            use crate::catalog_skill::IntrinsicDamage;
            let expected = if profile.named_components.is_some_and(|rows| rows.len() == 1) {
                "Base hit".into()
            } else {
                format!("Stat set {}", index + 1)
            };
            if p.name != expected {
                return Err("Reviewed spell stat-set order differs from the checked curve.");
            }
            let mut matching = action
                .components
                .iter()
                .filter(|part| part.label == component.label);
            let verified = matching.next().filter(|_| matching.next().is_none()).is_some_and(|row| {
                matches!(row.damage.as_slice(), [IntrinsicDamage::Hit { element, low, high }]
                    if [*low, *high] == base && crate::skill_system::damage_type(*element) == primary)
            });
            if !verified {
                return Err("Reviewed spell component differs from the exact catalog action.");
            }
            if component.hidden {
                continue;
            }
            p.name = component
                .display
                .as_ref()
                .unwrap_or(&component.label)
                .clone();
        }
        let calculate_types = |alternate_more: f64| {
            SpellHitScale {
                gear: &gear,
                passives: passive_hits,
                plant,
                area,
                more: more
                    * alternate_more
                    * if area {
                        additional.area_more * if concentrated { 1.3 } else { 1. }
                    } else {
                        1.
                    },
                extra_cold: total_cold,
                less_fire_lightning: if cold { 0.5 } else { 1. },
                maximum_physical: additional.physical_maximum_more * if heft { 1.3 } else { 1. },
            }
            .basis(primary, base)
        };
        let crit_bonus = (100. + gear.critical_bonus + passive_hits.critical_bonus()).max(0.);
        let crit_increase = gear.critical_chance + passive_hits.critical_chance();
        let base_crit = raw["hitCritChance"]
            .as_f64()
            .or_else(|| reviewed.and_then(|component| component.crit))
            .or(profile.supplemental_crit)
            .or_else(|| (!additional.can_crit).then_some(0.));
        let hit_report = |part: &mut PartReport, multiplier| {
            let basis = calculate_types(multiplier);
            part.typed_damage = basis.project(0.);
            part.hit_basis = Some(basis);
            [part.minimum, part.maximum] = total_typed(&part.typed_damage);
            part.average = Some((part.minimum + part.maximum) / 2.);
            part.kind = Basis::DraftSubtotal;
            part.note = Some("Per landed hit before mitigation; unmodeled modifiers, overlap and cadence are excluded.".into());
            if let Some(base_crit) = base_crit {
                let crit = if additional.can_crit {
                    (base_crit * (1. + crit_increase / 100.)).clamp(0., 100.)
                } else {
                    0.
                };
                part.crit_chance = Some(crit);
                part.crit_bonus = Some(crit_bonus);
                part.average = part
                    .average
                    .map(|avg| avg * (1. + crit * crit_bonus / 10000.));
            }
        };
        let baseline_basis = calculate_types(1.);
        let baseline_types = baseline_basis.project(0.);
        let bounds_changed = total_typed(&baseline_types) != base;
        if bounds_changed || effective != level || passive_change || base_crit.is_some() {
            hit_report(p, 1.);
        } else {
            p.typed_damage = baseline_types;
            p.hit_basis = Some(baseline_basis);
        }
        if let Some(condition) = reviewed.and_then(|component| component.condition) {
            p.note = Some(condition.note().into());
        }
        if let Some(more) = raw["overgrownMore"].as_f64() {
            let mut overgrown = p.clone();
            overgrown.name.push_str(" · Overgrown");
            hit_report(&mut overgrown, 1. + more / 100.);
            overgrown.note = Some("Conditional hit while Overgrown; not added to the normal hit or assumed always active.".into());
            alternates.push(overgrown);
            r.sources.push(format!(
                "Pinned Overgrown modifier: {more}% more damage only while Overgrown."
            ));
        }
        // The curated projection uses per-hit evidence only. A source
        // tooltip flag cannot imply cadence for delayed or child impacts.
        if reviewed.is_none() && raw["tooltip"].is_object() {
            if cost_is_known && effects.rank.is_none() {
                p.mana_per_use =
                    mana.map(|base| ((if heft { base * 120 } else { base * 100 }) / 100) as f64);
            }
            if effects.rank.is_some() {
                if additional.verified_cast_rate {
                    spell_tooltip(
                        raw,
                        p,
                        gear.cast_speed
                            + passive_hits.cast_speed()
                            + rapid_cast
                            + additional.cast_increased,
                        cast_more,
                        if additional.can_crit {
                            crit_increase
                        } else {
                            -100.
                        },
                        crit_bonus,
                    );
                    p.note = Some("Tooltip DPS for modeled modifiers, before mitigation. Other components, overlap and encounter uptime are not included.".into());
                } else {
                    hit_report(p, 1.);
                    p.crit_chance = None;
                    p.note = Some("Per landed hit only. The linked setup does not have a verified action rate.".into());
                }
            }
        }
        visible_parts.push(part);
    }
    r.parts = visible_parts;
    r.parts.extend(alternates);
    Ok(r)
}

fn plant_or_storm_spell(action: &Value) -> bool {
    action["types"].as_array().is_some_and(|types| {
        types.iter().any(|t| t == "Spell") && types.iter().any(|t| t == "Plant" || t == "Storm")
    })
}

/// Attach cost only to the independently identified player cast, never to its
/// child hits. The scope comes from the catalog action, not the build identity.
pub(crate) fn apply_checked_action_costs(
    report: &mut SkillReport,
    input: &crate::skill_system::Input<'_>,
) {
    let Some(profile) =
        direct_spell_profile(&report.group_id).filter(|_| report.actor == Actor::Player)
    else {
        return;
    };
    // These profile rows put the primary action first. The same cast does
    // not charge again for later component hits or alternate states.
    let Some(part) = report.parts.first_mut() else {
        return;
    };
    let catalog = crate::catalog_skill::evaluate(input.detail, report.effective_level).ok();
    let mut actions = catalog
        .iter()
        .flat_map(|catalog| &catalog.actions)
        .filter(|action| {
            action.id == profile.action && action.is_direct_player_spell() && action.has_exact_level
        });
    let Some(action) = actions.next().filter(|_| actions.next().is_none()) else {
        return;
    };
    let Some(base) = action.costs.get("Mana").copied() else {
        return;
    };
    let scoped = action.has_type("Plant") || action.has_type("Storm");
    let checked = {
        crate::skill_resources::upfront_mana(
            base,
            input.links,
            if input.passives.wildsurge(scoped) {
                0.5
            } else {
                1.
            },
            input.passives.mana_efficiency()
                + SpellGear::from_equipment(input.equipment.wearer_rows()).mana_efficiency,
        )
    };
    part.mana_per_use = checked.as_ref().map(|(cost, _)| *cost);
    if let Some((_, sources)) = checked {
        report.sources.extend(sources);
    } else {
        report
            .sources
            .push("Mana/use is not shown because the full cost could not be verified.".into());
    }
}

// Blood Ground is an exact stance-dependent DoT component, independent
// of whether a weapon hit could be calculated in the active set.
fn blade_plunge_draft(
    level: u64,
    detail: Option<&Value>,
    weapon_report: Result<SkillReport, &'static str>,
) -> Result<SkillReport, &'static str> {
    let effect = draft_effect(detail, "BladePlungePlayer")
        .ok_or("No verified Blade Plunge catalog action was supplied.")?;
    let row = &effect["levels"][level.to_string()];
    let mut lines = row["effects"]
        .as_array()
        .ok_or("Blade Plunge has no checked effect for this level.")?
        .iter()
        .filter(|part| part["set"] == "BloodGround")
        .flat_map(|part| part["lines"].as_array().into_iter().flatten())
        .filter_map(|line| {
            line.as_str()?
                .strip_prefix("Deals ")?
                .strip_suffix(" Physical damage per second")
        })
        .filter_map(|n| n.parse::<f64>().ok())
        .filter(|&n| (0.0..100_000.).contains(&n));
    let blood_dps = lines
        .next()
        .ok_or("No checked Blade Plunge Blood Ground value.")?;
    if lines.next().is_some() {
        return Err("Ambiguous Blade Plunge Blood Ground value.");
    }
    let mut blood = hit(
        "Blood Ground (Blood Stance)".into(),
        blood_dps,
        blood_dps,
        None,
    );
    blood.dps = Some(blood_dps);
    blood.dps_kind = Some(DpsKind::BaseDamageOverTime);
    blood.kind = Basis::BaseReference;
    blood.note = Some("Base physical damage over time while in Blood Stance, not a hit or assumed stance/encounter uptime.".into());
    let mut r = weapon_report.unwrap_or_else(|reason| SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: BLADE_PLUNGE.into(),
        name: "Blade Plunge".into(),
        actor: Actor::Player,
        effective_level: level,
        repeatable: None,
        count: None,
        parts: Vec::new(),
        sources: vec![format!("No Plunge attack hit shown: {reason}")],
    });
    r.parts.push(blood);
    r.sources.push(format!(
        "Pinned RePoE 1.0.0.4 Blade Plunge / Blood Ground level {level}: {blood_dps} base physical damage per second."
    ));
    if let Some(cost) = row["costs"]["ManaPerMinute"]
        .as_u64()
        .filter(|&n| n <= 100_000)
    {
        r.sources.push(format!("Catalog base cost: {cost} Mana/minute while channeling ({:.2} Mana/s before attack speed or any modifiers).", cost as f64 / 60.));
    }
    Ok(r)
}

pub(crate) fn hit(name: String, minimum: f64, maximum: f64, average: Option<f64>) -> PartReport {
    PartReport {
        name,
        minimum,
        maximum,
        typed_damage: Vec::new(),
        hit_basis: None,
        average,
        dps: None,
        dps_kind: None,
        timed_dot: None,
        scheduled_hit: None,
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
    let mut out = legacy_player_spell_reports(b);
    out.extend(evaluate_actor_groups(b, options));
    if let Ok(r) = crate::evaluate(b) {
        let mut p = hit("Fissure".into(), r.low, r.high, Some(r.average));
        p.typed_damage = r.typed_damage;
        p.hit_basis = Some(r.hit_basis);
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
            p.typed_damage = vine.typed_damage;
            p.hit_basis = Some(vine.hit_basis);
            p.note = Some("Non-area vine hit. No verified Vine crit or per-target hit rate in the pinned curve.".into());
            parts.push(p);
        }
        out.insert(
            0,
            SkillReport {
                minion_defences: None,
                minion_command: None,
                group_id: ENTANGLE.into(),
                name: "Entangle".into(),
                actor: Actor::Player,
                effective_level: r.effective,
                repeatable: None,
                count: None,
                parts,
                sources: r.sources,
            },
        );
    }
    out
}

fn legacy_player_spell_reports(b: &Value) -> Vec<SkillReport> {
    let mut out = Vec::new();
    use spell_parts::PlayerSpell::{ThrashingVines, Thunderstorm};
    for (skill, name, id) in [
        (
            ThrashingVines,
            "Thrashing Vines",
            "Metadata/Items/Gem/SkillGemThrashingVines",
        ),
        (
            Thunderstorm,
            "Thunderstorm",
            "Metadata/Items/Gems/SkillGemThunderstorm",
        ),
    ] {
        if let Ok(r) = spell_parts::evaluate(b, skill) {
            let project = |name, h: &spell_parts::Hit| {
                let mut p = hit(name, h.total.low, h.total.high, Some(h.expected_average));
                p.typed_damage = h.hit_basis.project(0.);
                p.hit_basis = Some(h.hit_basis.clone());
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
                minion_defences: None,
                minion_command: None,
                group_id: id.into(),
                name: name.into(),
                actor: Actor::Player,
                effective_level: r.effective_level,
                repeatable: None,
                count: None,
                parts,
                sources: r.sources,
            });
        }
    }
    out
}

/// Non-player reports retain explicitly separate minion/Magus ownership.
pub fn evaluate_actor_groups(b: &Value, options: minions::MinionOptions) -> Vec<SkillReport> {
    let mut out = Vec::new();
    if let Ok(r) = minions::inspect(b, options) {
        for a in r.basic_actions {
            let h = a.hit;
            let mut p = hit(a.action, h.minimum, h.maximum, h.average);
            p.typed_damage = TypedDamage::minion(&h);
            p.dps = Some(a.dps_per_minion);
            p.dps_kind = Some(DpsKind::PerMinionAction);
            p.rate = Some(a.action_rate);
            p.rate_kind = Some(RateKind::ActionsPerSecond);
            p.crit_chance = h.crit_chance;
            p.crit_bonus = h.crit_bonus;
            p.note = Some("Per minion for this action; does not assume target uptime.".into());
            out.push(SkillReport {
                minion_defences: Some(a.defence),
                minion_command: None,
                group_id: a.gem_id,
                name: a.name,
                actor: Actor::Minion,
                effective_level: a.effective_level,
                repeatable: None,
                count: a.recorded_count,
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
                        p.typed_damage = TypedDamage::minion(&h);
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
                    minion_defences: None,
                    minion_command: None,
                    group_id: "Metadata/Items/Gems/SkillGemDemonMagus".into(),
                    name: s.name,
                    actor: Actor::DemonMagus,
                    effective_level: s.effective_level,
                    repeatable: None,
                    count: None,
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
    #[test]
    fn known_minion_roster_multiplies_one_repeatable_action_only() {
        use super::*;
        let mut part = hit("Basic attack".into(), 98., 102., Some(100.));
        part.kind = Basis::Modeled;
        part.rate = Some(2.);
        part.rate_kind = Some(RateKind::ActionsPerSecond);
        part.dps = Some(200.);
        part.dps_kind = Some(DpsKind::PerMinionAction);
        let mut report = SkillReport {
            minion_defences: None,
            minion_command: None,
            actor: Actor::Minion,
            group_id: "checked-minion".into(),
            name: "Checked minion".into(),
            effective_level: 20,
            repeatable: None,
            count: Some(12),
            parts: vec![part.clone()],
            sources: Vec::new(),
        };
        assert_eq!(
            report.minion_roster_dps(),
            Some(MinionRosterDps {
                count: 12,
                per_minion: 200.,
                total: 2400.
            })
        );
        report.count = Some(0);
        assert_eq!(report.minion_roster_dps().unwrap().total, 0.);
        report.count = None;
        assert!(report.minion_roster_dps().is_none());
        report.count = Some(12);
        report.parts.push(part);
        assert!(report.minion_roster_dps().is_none());
        report.parts.pop();
        report.actor = Actor::TriggeredAction;
        assert!(report.minion_roster_dps().is_none());
        report.actor = Actor::Minion;
        report.parts[0].rate = None;
        assert!(report.minion_roster_dps().is_none());
    }
    use super::*;
    #[test]
    fn snapshot_minion_actor_never_converts_missing_or_duplicate_count_to_one() {
        use serde_json::json;
        const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        const MAGE: &str = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";
        let mut b: Value =
            serde_json::from_str(include_str!("../../../assets/preview/planned-input.json"))
                .unwrap();
        let idx = b["gems"]
            .as_array()
            .unwrap()
            .iter()
            .position(|g| g["id"] == BRUTE)
            .unwrap();
        let mage_idx = b["gems"]
            .as_array()
            .unwrap()
            .iter()
            .position(|g| g["id"] == MAGE)
            .unwrap();
        let project = |input: &Value| {
            evaluate_actor_groups(input, Default::default())
                .into_iter()
                .filter(|r| r.group_id == BRUTE)
                .collect::<Vec<_>>()
        };
        let mut original = project(&b);
        assert_eq!(original.len(), 1);
        let start = original.remove(0);
        assert_eq!(start.count, None);
        let modeled_rate = start.parts[0].dps.unwrap();
        for (value, wanted) in [
            (json!(0), Some(0)),
            (json!(12), Some(12)),
            (json!("12"), None),
            (json!(-1), None),
        ] {
            b["gems"][idx]["count"] = value;
            let r = project(&b).remove(0);
            assert_eq!(r.count, wanted);
            assert_eq!(r.parts[0].dps, Some(modeled_rate));
        }
        b["gems"][idx]["count"] = json!(12);
        b["gems"][mage_idx]["count"] = json!(3);
        let output = evaluate_actor_groups(&b, Default::default());
        assert!(
            output
                .iter()
                .any(|r| r.group_id == BRUTE && r.count == Some(12))
        );
        assert!(
            output
                .iter()
                .any(|r| r.group_id == MAGE && r.count == Some(3))
        );
        assert!(
            output
                .iter()
                .filter(|r| r.actor == Actor::DemonMagus)
                .all(|r| r.count.is_none())
        );
        let duplicate = b["gems"][idx].clone();
        b["gems"].as_array_mut().unwrap().push(duplicate);
        let duplicated = project(&b);
        assert_eq!(duplicated.len(), 2);
        assert!(duplicated.iter().all(|r| r.count.is_none()));
    }

    #[test]
    fn weapon_rank_support_accounting_uses_id_not_display_text() {
        use crate::skill_resources::Support;
        use crate::skill_system::{GearContext, Input, evaluate_group};
        use serde_json::json;

        let detail = json!({"state":"released", "tags":["physical"]});
        let support = json!({"state":"released","effects":[{
            "supportRules":{}, "always":["+1 to Level of Supported Physical Skills"]
        }]});
        let wrong_rule = json!({"state":"released","effects":[{
            "supportRules":{}, "always":["Unverified gem rule"]
        }]});
        let weapon = json!({"slot":"main", "category":"Two Hand Maces", "catalog_base_units":true,
            "properties":{"physical_damage_min":100,"physical_damage_max":200}});
        let equipment = [weapon];
        let passives = HitModifiers::default();
        let projection = |name, exact| {
            let links = [Support {
                id: PHYSICAL_MASTERY,
                name,
                detail: Some(exact),
            }];
            evaluate_group(
                "Metadata/Items/Gems/SkillGemSunder",
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&equipment),
                    links: Some(&links),
                    passives: &passives,
                },
            )
            .damage
            .unwrap()
        };
        let english = projection("Physical Mastery", &support);
        let translated = projection("Physische Meisterschaft", &support);
        assert_eq!(translated.effective_level, 21);
        assert_eq!(translated.parts[0].minimum, english.parts[0].minimum);
        assert!(
            translated
                .sources
                .iter()
                .any(|source| source.starts_with("Physische Meisterschaft:"))
        );
        assert!(
            !translated
                .sources
                .iter()
                .any(|source| source.contains("Unmodeled linked support"))
        );
        let unverified = projection("Physical Mastery", &wrong_rule);
        assert_eq!(unverified.effective_level, 20);
        assert!(
            unverified
                .sources
                .iter()
                .any(|source| source.contains("Unmodeled linked support"))
        );
    }

    #[test]
    fn area_support_uses_component_scope_not_the_whole_spell() {
        let rank = crate::skill_system::SkillRank {
            effective: 20,
            sources: Vec::new(),
            applied_supports: Vec::new(),
        };
        let passives = HitModifiers::default();
        let plain = || DraftEffects {
            passive_hits: &passives,
            rank: Some(&rank),
            checked_links: None,
            catalog_links_requested: false,
        };
        let base = draft_with_build_effects(ENTANGLE, Some(20), &[], None, &[], plain()).unwrap();
        let linked = draft_with_build_effects(
            ENTANGLE,
            Some(20),
            &[CONCENTRATED_AREA.into()],
            None,
            &[],
            plain(),
        )
        .unwrap();
        assert!(linked.parts[0].minimum > base.parts[0].minimum);
        assert_eq!(linked.parts[1].minimum, base.parts[1].minimum);
        assert_eq!(linked.parts[1].maximum, base.parts[1].maximum);
    }

    #[test]
    fn entangle_tooltip_dps_uses_verified_inputs_without_build_identity() {
        let rank = crate::skill_system::SkillRank {
            effective: 1,
            sources: Vec::new(),
            applied_supports: Vec::new(),
        };
        let empty = HitModifiers::default();
        let base = draft_with_build_effects(
            ENTANGLE,
            Some(1),
            &[],
            None,
            &[],
            DraftEffects {
                passive_hits: &empty,
                rank: Some(&rank),
                checked_links: None,
                catalog_links_requested: false,
            },
        )
        .unwrap();
        let p = &base.parts[0];
        let [lo, hi] = pinned_base_range(ENTANGLE, "Fissure", 1).unwrap();
        assert_eq!([p.minimum, p.maximum], [lo, hi]);
        assert!((p.dps.unwrap() - ((lo + hi) / 2. * 1.1 * 1.11)).abs() < 1e-10);
        assert!(base.parts[1].dps.is_none());
        let gear = serde_json::json!({"slot":"main","name":"Verified wand","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["base_cast_speed_+%",25],["spell_damage_+%",100],["spell_critical_strike_chance_+%",50]]});
        let modified = draft_with_build_effects(
            ENTANGLE,
            Some(1),
            &[CONSIDERED_CASTING.to_owned()],
            None,
            &[gear],
            DraftEffects {
                passive_hits: &empty,
                rank: Some(&rank),
                checked_links: None,
                catalog_links_requested: false,
            },
        )
        .unwrap();
        let p = &modified.parts[0];
        assert_eq!(p.crit_chance, Some(15.));
        assert!((p.rate.unwrap() - (1000. / 900. * 1.25 * 0.85)).abs() < 1e-10);
        assert!((p.dps.unwrap() - ((p.minimum + p.maximum) / 2. * 1.15 * 1.18)).abs() < 1e-10);
        assert!(modified.parts[1].dps.is_none());
    }

    #[test]
    fn exact_selected_spell_level_roll_and_physical_mastery_change_entangle_curve() {
        let set_1 = [
            serde_json::json!({"name":"Attuned Wand","slot":"main","catalog_base_units":true,"craft_exact":true,
                "craft_stats":[["spell_skill_gem_level_+",3,"Exact spell level"],["cold_spell_skill_gem_level_+",5,"Cold only"]]}),
            serde_json::json!({"name":"Amulet","slot":"amulet","catalog_base_units":true,
                "fixed_implicit_stats":[["physical_spell_skill_gem_level_+",1,"Fixed base implicit"]]}),
        ];
        let set_2 = [
            serde_json::json!({"name":"Another Wand","slot":"main","catalog_base_units":true,
                "craft_stats":[["spell_skill_gem_level_+",3,"Unverified; not a checked roll"]],
                "verified_template_lines":["+3 to Level of all Spell Skills"]}),
            set_1[1].clone(),
        ];
        let detail = serde_json::json!({"state":"released","effects":[{"id":"EntanglePlayer",
            "levels":{"22":{"costs":{"Mana":116}},"25":{"costs":{"Mana":154}}}}]});
        let supports = [PHYSICAL_MASTERY.into()];
        let lvl_25 =
            draft_from_equipment(ENTANGLE, Some(20), &supports, Some(&detail), &set_1).unwrap();
        let lvl_22 =
            draft_from_equipment(ENTANGLE, Some(20), &supports, Some(&detail), &set_2).unwrap();
        assert_eq!(lvl_25.effective_level, 25);
        assert_eq!(lvl_22.effective_level, 22);
        assert_eq!(
            (lvl_25.parts[0].minimum, lvl_25.parts[0].maximum),
            (211., 317.)
        );
        assert_eq!(
            (lvl_22.parts[0].minimum, lvl_22.parts[0].maximum),
            (144., 216.)
        );
        assert_eq!(
            (lvl_25.parts[0].mana_per_use, lvl_22.parts[0].mana_per_use),
            (Some(154.), Some(116.))
        );
        assert_eq!(lvl_25.parts[0].kind, Basis::DraftSubtotal);
        assert!(
            lvl_25
                .sources
                .iter()
                .any(|s| s.contains("Attuned Wand: +3"))
        );
        assert!(
            lvl_25
                .sources
                .iter()
                .any(|s| s.contains("Physical Mastery: +1"))
        );
        assert!(lvl_22.sources.iter().all(|s| !s.contains("Another Wand")));
        assert!(draft_from_equipment(ENTANGLE, None, &supports, None, &set_1).is_err());
        assert!(
            draft_from_equipment(
                ENTANGLE,
                Some(20),
                &supports,
                None,
                &[set_1[0].clone(), set_2[0].clone()]
            )
            .is_err()
        );
    }

    #[test]
    fn new_build_does_not_infer_levels_or_hide_linked_entangle_subtotals() {
        let detail = serde_json::json!({"state":"released","effects":[{"id":"EntanglePlayer",
            "levels":{"20":{"costs":{"Mana":95}}}}]});
        let links = [
            ACCELERATED_GROWTH.into(),
            COLD_ATTUNEMENT.into(),
            HEFT.into(),
        ];
        assert!(
            draft_reference(ENTANGLE, None, &links, Some(&detail))
                .unwrap_err()
                .contains("base gem level")
        );
        assert!(draft_reference(ENTANGLE, Some(21), &links, Some(&detail)).is_err());
        let base = draft_reference(ENTANGLE, Some(20), &[], Some(&detail)).unwrap();
        assert_eq!(
            (
                base.parts[0].minimum,
                base.parts[0].maximum,
                base.parts[0].mana_per_use
            ),
            (111., 167., Some(95.))
        );
        let r = draft_reference(ENTANGLE, Some(20), &links, Some(&detail)).unwrap();
        assert_eq!(
            (
                r.parts[0].minimum,
                r.parts[0].maximum,
                r.parts[0].mana_per_use
            ),
            (139., 259., Some(114.))
        );
        assert_eq!(
            (
                r.parts[1].minimum,
                r.parts[1].maximum,
                r.parts[1].mana_per_use
            ),
            (36., 67., None)
        );
        assert!(
            r.parts
                .iter()
                .all(|p| p.dps.is_none() && p.kind == Basis::DraftSubtotal)
        );
        assert!(
            r.sources
                .iter()
                .any(|s| s.contains("separate triggered skill"))
        );
        let unmodeled = draft_reference(
            ENTANGLE,
            Some(20),
            &[HEFT.into(), "some-other-support".into()],
            Some(&detail),
        )
        .unwrap();
        assert_eq!(unmodeled.parts[0].minimum, 111.);
        assert_eq!(unmodeled.parts[0].maximum, 217.);
        assert_eq!(unmodeled.parts[0].mana_per_use, None);
        assert!(
            unmodeled
                .sources
                .iter()
                .any(|s| s.contains("Unmodeled linked support"))
        );
        assert!(
            draft_reference(
                ENTANGLE,
                Some(20),
                &[HEFT.into(), HEFT.into()],
                Some(&detail)
            )
            .is_err()
        );
    }

    #[test]
    fn blade_plunge_requires_an_exact_active_sword_and_keeps_stance_damage_separate() {
        // Exact pinned RePoE 1.0.0.4 SQLite skill detail for the relevant
        // BladePlungePlayer row; raw text and cost units are intentional.
        let detail = serde_json::json!({"state":"released","effects":[{"id":"BladePlungePlayer",
            "levels":{"20":{"costs":{"ManaPerMinute":3207},"effects":[{"set":"BloodGround",
                "lines":["Deals 536.9 Physical damage per second"]}]}}}]});
        let sword = serde_json::json!({"name":"Chieftain Sword","slot":"main","category":"Two Hand Swords",
            "catalog_base_units":true,"properties":{"physical_damage_min":39,"physical_damage_max":72}});
        let other_set_sword = serde_json::json!({"name":"Corroded Longsword","slot":"main","category":"Two Hand Swords",
            "catalog_base_units":true,"properties":{"physical_damage_min":9,"physical_damage_max":14}});
        let mut wrong_weapon = sword.clone();
        wrong_weapon["category"] = "One Hand Swords".into();
        for main in [None, Some(&wrong_weapon)] {
            let r = draft_with_weapon(BLADE_PLUNGE, Some(20), &[], Some(&detail), main).unwrap();
            assert_eq!(r.parts.len(), 1);
            let blood = &r.parts[0];
            assert_eq!(
                (blood.dps, blood.dps_kind, blood.mana_per_use),
                (Some(536.9), Some(DpsKind::BaseDamageOverTime), None)
            );
            assert!(blood.note.as_deref().unwrap().contains("Blood Stance"));
            assert!(r.sources.iter().any(|s| s.contains("3207 Mana/minute")));
            assert!(r.sources.iter().any(|s| s.contains("No Plunge attack hit")));
        }
        let one =
            draft_with_weapon(BLADE_PLUNGE, Some(20), &[], Some(&detail), Some(&sword)).unwrap();
        assert_eq!((one.parts[0].minimum, one.parts[0].maximum), (37., 68.));
        assert_eq!(one.parts[0].dps, None);
        let two = draft_with_weapon(
            BLADE_PLUNGE,
            Some(20),
            &[],
            Some(&detail),
            Some(&other_set_sword),
        )
        .unwrap();
        assert_eq!((two.parts[0].minimum, two.parts[0].maximum), (8., 13.));
        assert_eq!(one.parts[1].dps, two.parts[1].dps);
        assert!(draft_with_weapon(BLADE_PLUNGE, None, &[], Some(&detail), Some(&sword)).is_err());
    }

    #[test]
    fn exact_native_minion_gem_ids_resolve_to_intrinsic_actions_only() {
        for (exact, summon, name) in [
            (
                "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound",
                "SummonInfernalHoundPlayer",
                "Summon Infernal Hound",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalWarriorWeaponSkill",
                "SummonSkeletalWarriorsPlayer",
                "Skeletal Warrior",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalReaver",
                "SummonSkeletalReaversPlayer",
                "Skeletal Reaver",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalBrute",
                "SummonSkeletalBrutesPlayer",
                "Skeletal Brute",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalFrostMage",
                "SummonSkeletalFrostMagesPlayer",
                "Skeletal Frost Mage",
            ),
        ] {
            let named = base_reference(name, 20).unwrap();
            for id in [exact, summon] {
                let report = base_reference(id, 20).unwrap();
                assert_eq!(report.name, name);
                assert_eq!(report.actor, Actor::Minion);
                assert_eq!(report.count, None);
                assert_eq!(report.parts.len(), 1);
                let actual = &report.parts[0];
                assert_eq!(actual.name, named.parts[0].name, "{id}");
                assert_eq!(actual.minimum, named.parts[0].minimum, "{id}");
                assert_eq!(actual.maximum, named.parts[0].maximum, "{id}");
                assert!(actual.dps.is_none());
            }
        }
        for unresolved in [
            "Metadata/Items/Gems/SkillGemBindSpectre",
            "CommandSkeletalFrostMagePlayer",
            "CommandSkeletalBrutesPlayer",
            "CommandSkeletalReaversPlayer",
            "CommandInfernalHoundPlayer",
        ] {
            assert!(base_reference(unresolved, 20).is_none());
        }
    }

    #[test]
    fn extra_minion_basics_do_not_replace_hybrid_or_command_damage() {
        for (exact, bounds, condition) in [
            (
                "Metadata/Items/Gems/SkillGemRaiseZombie",
                (107., 198.),
                "Normal zombie",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalSniper",
                (164., 304.),
                "excludes the gas arrow",
            ),
            (
                "Metadata/Items/Gems/SkillGemSkeletalWarrior",
                (164., 304.),
                "excludes the gas arrow",
            ),
            (
                "Metadata/Items/Gems/SkillGemRhoaMount",
                (326., 489.),
                "Unridden companion",
            ),
            (
                "Bone Crawler",
                (107., 198.),
                "distinct from the player's spell hit",
            ),
        ] {
            let report = base_reference(exact, 20).unwrap();
            let part = &report.parts[0];
            assert_eq!(report.actor, Actor::Minion);
            assert_eq!((part.minimum, part.maximum), bounds);
            assert_eq!(part.kind, Basis::BaseReference);
            assert!(part.dps.is_none() && report.count.is_none());
            assert!(part.note.as_deref().unwrap().contains(condition));
        }
        let player = base_reference("Metadata/Items/Gem/SkillGemUnearth", 20).unwrap();
        assert_ne!(player.actor, Actor::Minion);
        assert!(base_reference("CommandSkeletalSniperPlayer", 20).is_none());
    }

    #[test]
    fn cyclone_primary_uses_verified_attack_area_and_melee_mods_without_channel_dps() {
        let equipment = [
            serde_json::json!({"slot":"main","category":"Two Hand Swords",
                "catalog_base_units":true, "name":"Chieftain Sword",
                "properties":{"physical_damage_min":39,"physical_damage_max":72,"attack_time":800}
            }),
        ];
        let modifiers = HitModifiers::from_allocated([
            (
                "48006",
                "Devastation",
                &["15% increased [Attack] Area Damage".into()][..],
            ),
            (
                "15427",
                "Melee Damage",
                &["12% increased [Melee] Damage".into()][..],
            ),
            (
                "rejected",
                "Excluded",
                &[
                    "200% increased [Melee] Damage against [HeavyStun|Heavy Stunned] enemies"
                        .into(),
                    "200% increased Spell Area Damage".into(),
                ][..],
            ),
        ]);
        let empty = HitModifiers::default();
        let rank = crate::skill_system::SkillRank {
            effective: 20,
            sources: Vec::new(),
            applied_supports: Vec::new(),
        };
        let calculate = |name, hits, projected| {
            draft_with_build_effects(
                name,
                Some(20),
                &[],
                None,
                &equipment,
                DraftEffects {
                    passive_hits: hits,
                    rank: projected,
                    checked_links: None,
                    catalog_links_requested: false,
                },
            )
            .unwrap()
        };
        for name in [
            "Metadata/Items/Gem/SkillGemCyclone",
            "Metadata/Items/Gem/SkillGemArcticCyclone",
        ] {
            for projected in [None, Some(&rank)] {
                let plain = calculate(name, &empty, projected);
                let changed = calculate(name, &modifiers, projected);
                let p = &plain.parts[0];
                assert_eq!([p.minimum, p.maximum], [22., 40.]);
                let p = &changed.parts[0];
                // Arctic splits Physical/Cold and rounds each independently.
                let high = if name.ends_with("ArcticCyclone") {
                    52.
                } else {
                    51.
                };
                assert_eq!([p.minimum, p.maximum], [28., high]); // 56% × (1 + 15% + 12%)
                assert!(p.rate.is_none() && p.dps.is_none() && changed.repeatable.is_none());
                assert_eq!(changed.parts.len(), 1);
                assert!(
                    changed
                        .sources
                        .iter()
                        .any(|line| line.starts_with("Devastation:"))
                );
                assert!(
                    changed
                        .sources
                        .iter()
                        .any(|line| line.contains("Sand-Enhanced")
                            && line.contains("Blood-Enhanced"))
                );
                assert!(
                    !changed
                        .sources
                        .iter()
                        .any(|line| line.starts_with("Excluded:") && !line.contains("Spell"))
                );
            }
        }
        assert!(weapon_attacks::curve(BLADE_PLUNGE).unwrap()["verified_primary_scope"].is_null());
        let other = "Metadata/Items/Gems/SkillGemEviscerate";
        for projected in [None, Some(&rank)] {
            let plain = calculate(other, &empty, projected);
            let changed = calculate(other, &modifiers, projected);
            assert_eq!(plain.parts[0].minimum, changed.parts[0].minimum);
            assert_eq!(plain.parts[0].maximum, changed.parts[0].maximum);
        }
    }

    #[test]
    fn bone_shrapnel_support_cannot_borrow_the_distinct_pin_curve() {
        let support = "Metadata/Items/Gem/SupportGemBoneShrapnel";
        let on_pin = "Metadata/Items/Gems/SkillGemTriggeredBoneShrapnelOnPin";
        assert_eq!(pinned_base_range(support, "Base hit", 20), None);
        assert_eq!(
            pinned_base_range(on_pin, "Base hit", 20),
            Some([376., 563.])
        );
    }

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
                recent_damaging_skills: None,
                command_ally: None,
                minion_base_rage: None,
                ice_armour_recipient_hit: None,
                character_attributes: None,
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
