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
