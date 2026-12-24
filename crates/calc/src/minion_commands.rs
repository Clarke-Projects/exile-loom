//! Separately scoped minion commands. Never augment idle/basic attack DPS.
use crate::catalog_skill;
use crate::damage::{self, Actor, Basis, SkillReport, TypedDamage};
use crate::skill_modifiers::DamageType;
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("minion-command-data.json"))
        .expect("pinned minion command evidence");
    assert_eq!(v["schema"], 2);
    v
});

fn checked_row(gem: &str) -> Option<&'static Value> {
    DATA["rows"].as_array()?.iter().find(|row| {
        row["ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == gem))
    })
}

pub fn known(gem: &str) -> bool {
    checked_row(gem).is_some()
}

pub fn display_name(gem: &str) -> Option<&'static str> {
    checked_row(gem)?["display"].as_str()
}

pub struct CommandProjection {
    /// Actor IDs are independent of the gem's localized display name.
    pub minion_id: String,
    pub command_id: String,
    pub action_id: String,
    /// Cost of the player's command at this recorded rank, before support
    /// cost multipliers. It is not a cost per minion hit.
    pub command_base_mana: f64,
    /// Separate listed timings, never an effective damage or use rate.
    pub command_action_ms: f64,
    pub child_action_ms: Option<f64>,
    pub child_cooldown_ms: Option<f64>,
    pub child_stored_uses: Option<u16>,
    pub condition: &'static str,
    pub hit: SkillReport,
}

/// Independent command components from the selected version. They must
/// never be counted as basic attacks, target uptime, or damage per second.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentCommand {
    pub actor_id: String,
    pub command_id: String,
    pub action_id: String,
    pub name: String,
    pub description: String,
    pub effective_rank: u64,
    pub base_mana: Option<f64>,
    pub command_action_ms: f64,
    pub child_action_ms: f64,
    pub child_cooldown_ms: Option<f64>,
    pub child_stored_uses: Option<u64>,
    pub parts: Vec<CurrentCommandPart>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandDamageScope {
    Attack,
    Spell,
    Secondary,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandHitSubtotal {
    pub hit_range: [f64; 2],
    pub damage_types: std::collections::BTreeMap<String, [f64; 2]>,
    pub crit_chance: Option<f64>,
    pub crit_bonus: Option<f64>,
    pub crit_weighted_average: Option<f64>,
    pub sources: Vec<String>,
    pub unevaluated_supports: Vec<String>,
    pub flat_added_damage_omitted: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentCommandPart {
    pub id: String,
    pub name: String,
    pub element: String,
    pub hit_range: [f64; 2],
    pub requires_freeze: bool,
    pub damage_scope: CommandDamageScope,
    pub base_crit_chance: Option<f64>,
    pub base_crit_bonus: Option<f64>,
    pub scoped_hit: Option<CommandHitSubtotal>,
}
pub(crate) fn is_current_hound_grant(detail: &Value) -> bool {
    detail["effects"].as_array().is_some_and(|effects| {
        effects
            .iter()
            .any(|e| e["id"] == "SummonInfernalHoundPlayer")
    })
}
pub fn current_command(detail: &Value, rank: u64) -> Option<CurrentCommand> {
    if detail["state"] != "released" || detail.get("sourceRequirements").is_none() {
        return None;
    }
    let row = &detail["sourceMinionCommands"];
    if row["schema"] != 1 {
        return None;
    }
    let grant = row["grant"].as_str()?;
    let actor = row["actor"].as_str()?;
    let command = row["command"].as_str()?;
    let action = row["action"].as_str()?;
    let owner = &detail["sourceMinionActors"]["actors"][actor];
    if owner["grant"] != grant {
        return None;
    }
    let mut actions = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == action);
    let actor_action = actions.next()?;
    if actions.next().is_some() {
        return None;
    }
    let skills = catalog_skill::evaluate(detail, rank).ok()?;
    skills
        .actions
        .iter()
        .find(|a| a.id == grant && a.has_type("CreatesMinion"))?;
    let wrapper = skills.actions.iter().find(|a| {
        a.id == command
            && a.activity == catalog_skill::Activity::MinionCommand
            && !a.has_type("Hit")
            && a.has_exact_level
    })?;
    let base_mana = wrapper.costs.get("Mana").copied();
    let command_action_ms = wrapper.timing()?.listed_action_ms?;
    let mut parts = Vec::new();
    for p in row["parts"].as_array()? {
        let r = &p["levels"][rank.to_string()];
        let bounds = [r[0].as_f64()?, r[1].as_f64()?];
        if bounds[0] < 0. || bounds[1] < bounds[0] || !bounds.iter().all(|n| n.is_finite()) {
            return None;
        }
        let id = p["id"].as_str()?;
        let mut sets = actor_action["statSets"]
            .as_array()?
            .iter()
            .filter(|s| s["id"] == id);
        let set = sets.next()?;
        if sets.next().is_some() {
            return None;
        }
        let first = set["static"]["stats"].as_array()?.first()?["id"].as_str()?;
        let types = actor_action["types"].as_array()?;
        let tag = |name| types.iter().any(|t| t == name);
        let damage_scope = if first.starts_with("secondary_minimum_base_") {
            CommandDamageScope::Secondary
        } else if first.starts_with("spell_minimum_base_") && tag("Spell") {
            CommandDamageScope::Spell
        } else if tag("Attack")
            && set["static"]["damage_multiplier"]
                .as_f64()
                .is_some_and(|n| n > 0.)
        {
            CommandDamageScope::Attack
        } else {
            return None;
        };
        let raw_crit = set["static"]["crit_chance"].as_f64();
        let same = set["perLevel"]
            .as_object()?
            .values()
            .all(|v| v.get("crit_chance").is_none() || v["crit_chance"].as_f64() == raw_crit);
        let base_crit_chance = if !same {
            None
        } else if let Some(crit) = raw_crit {
            (0. ..=10000.).contains(&crit).then_some(crit / 100.)
        } else if damage_scope == CommandDamageScope::Attack
            && detail["sourceMinionBasic"]["actor"] == actor
            && detail["sourceMinionBasic"]["attack"] == true
        {
            detail["sourceMinionBasic"]["crit"]
                .as_f64()
                .filter(|n| (0. ..=100.).contains(n))
        } else {
            None
        };
        parts.push(CurrentCommandPart {
            id: id.into(),
            name: p["name"].as_str()?.into(),
            element: p["element"].as_str()?.into(),
            hit_range: bounds,
            requires_freeze: p["requiresFreeze"].as_bool()?,
            damage_scope,
            base_crit_chance,
            base_crit_bonus: detail["sourceMinionActors"]["baseCritBonus"]
                .as_f64()
                .filter(|n| n.is_finite() && (0. ..=10000.).contains(n)),
            scoped_hit: None,
        });
    }
    if parts.is_empty() {
        return None;
    }
    Some(CurrentCommand {
        actor_id: actor.into(),
        command_id: command.into(),
        action_id: action.into(),
        name: row["name"].as_str()?.into(),
        description: row["description"].as_str().unwrap_or("").into(),
        effective_rank: rank,
        base_mana,
        command_action_ms,
        child_action_ms: row["actionMs"].as_f64()?,
        child_cooldown_ms: row["cooldownMs"].as_f64(),
        child_stored_uses: row["storedUses"].as_u64(),
        parts,
    })
}

/// Project command damage using the same selected gear, scoped passive
/// and verified link inputs as the primary minion action.
pub(crate) fn current_command_with_inputs(
    input: &crate::skill_system::Input<'_>,
    rank: u64,
    options: crate::minions::MinionOptions,
) -> Option<CurrentCommand> {
    let mut command = current_command(input.detail, rank)?;
    let owner = &input.detail["sourceMinionActors"]["actors"][&command.actor_id];
    let action = owner["source"]["actions"]
        .as_array()?
        .iter()
        .find(|a| a["id"] == command.action_id)?;
    let types = action["types"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    for part in &mut command.parts {
        part.scoped_hit = crate::minions::command_hit_with_inputs(part, &types, input, options);
    }
    Some(command)
}

/// One landed command component, before crit, rounding, buffs or mitigation.
/// This is a base reference even when the command and its hit are separate.
pub fn base_impact(gem: &str, detail: &Value, rank: u64) -> Option<CommandProjection> {
    // Pinned historical command curves cannot be reused under a different
    // official source contract, even when the summon and child IDs survive.
    if detail.get("sourceRequirements").is_some() {
        return None;
    }
    let row = checked_row(gem)?;
    if detail["state"] != "released" {
        return None;
    }
    let actions = catalog_skill::evaluate(detail, rank).ok()?;
    let [summon, command] = actions.actions.as_slice() else {
        return None;
    };
    if summon.id.as_str() != row["summon"].as_str()?
        || !summon.has_type("CreatesMinion")
        || !summon.has_type("CommandableMinion")
        || command.id.as_str() != row["command"].as_str()?
        || command.activity != catalog_skill::Activity::MinionCommand
        || command.has_type("Hit")
        || !command.has_exact_level
    {
        return None;
    }
    let mana = command.costs.get("Mana").copied()?;
    let name = row["display"].as_str()?;
    let label = row["part"].as_str()?;
    let minion = row["actor"].as_str()?;
    let (kind, [minimum, maximum], scope) = match row["element"].as_str()? {
        "Physical" => {
            let percent = row["coefficient_percent"].as_u64()?;
            if !(1..=1000).contains(&percent) {
                return None;
            }
            // Read the weapon base, without copying the basic action's
            // level multiplier, hit rate or modifiers.
            let range = damage::pinned_command_weapon_range(gem, minion, rank)?;
            (
                DamageType::Physical,
                range.map(|n| n * percent as f64 / 100.),
                format!("Impact {percent}% of minion Physical weapon base"),
            )
        }
        "Cold" => {
            let [minimum, maximum] = row["exact_range"][rank.to_string()].as_array()?.as_slice()
            else {
                return None;
            };
            let minimum = minimum.as_f64()?;
            let maximum = maximum.as_f64()?;
            if !(0. < minimum && minimum <= maximum && maximum.is_finite()) {
                return None;
            }
            (
                DamageType::Cold,
                [minimum, maximum],
                "exact secondary Cold range for this minion rank".into(),
            )
        }
        _ => return None,
    };
    let mut part = damage::hit(format!("{name} · {label}"), minimum, maximum, None);
    part.kind = Basis::BaseReference;
    part.typed_damage = vec![TypedDamage {
        kind,
        bounds: [minimum, maximum],
        share_bps: (kind == DamageType::Physical).then_some(10_000),
    }];
    part.note = Some(row["note"].as_str()?.into());
    let action = row["child"].as_str()?;
    Some(CommandProjection {
        minion_id: minion.into(),
        command_id: command.id.clone(),
        action_id: action.into(),
        command_base_mana: mana,
        command_action_ms: command.timing()?.listed_action_ms?,
        child_action_ms: row["listed_ms"].as_f64(),
        child_cooldown_ms: row["cooldown_ms"].as_f64(),
        child_stored_uses: row["stored_uses"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok()),
        condition: row["condition"].as_str()?,
        hit: SkillReport {
            minion_defences: None,
            minion_command: None,
            group_id: gem.into(),
            name: name.into(),
            actor: Actor::Minion,
            effective_level: rank,
            repeatable: None,
            count: None,
            parts: vec![part],
            sources: vec![
                format!(
                    "Pinned RePoE and PoB2: {} → {minion} → {action} · {scope}.",
                    summon.id
                ),
                format!(
                    "Separate player command {}: {mana} base Mana before links.",
                    command.id
                ),
            ],
        },
    })
}
