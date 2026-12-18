//! Separately scoped minion commands. Never augment idle/basic attack DPS.
use crate::catalog_skill;
use crate::damage::{self, Actor, Basis, SkillReport, TypedDamage};
use crate::skill_modifiers::DamageType;
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("minion-command-data.json"))
        .expect("pinned minion command evidence");
    assert_eq!(v["schema"], 1);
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

pub struct CommandProjection {
    /// Actor IDs are independent of the gem's localized display name.
    pub minion_id: String,
    pub command_id: String,
    pub action_id: String,
    /// Cost of the player's command at this recorded rank, before support
    /// cost multipliers. It is not a cost per minion hit.
    pub command_base_mana: f64,
    pub hit: SkillReport,
}

/// One landed command component, before crit, rounding, buffs or mitigation.
/// This is a base reference even when the command and its hit are separate.
pub fn base_impact(gem: &str, detail: &Value, rank: u64) -> Option<CommandProjection> {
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
    let percent = row["coefficient_percent"].as_u64()?;
    if row["element"] != "Physical" || !(1..=1000).contains(&percent) {
        return None;
    }
    // Read the underlying minion weapon-base range without copying its basic
    // action level factor, rate, count, crit, or player modifiers.
    let minion = row["actor"].as_str()?;
    let [lo, hi] = damage::pinned_command_weapon_range(gem, minion, rank)?;
    let [minimum, maximum] = [lo, hi].map(|n| n * percent as f64 / 100.);
    let mut part = damage::hit(format!("{name} · {label}"), minimum, maximum, None);
    part.kind = Basis::BaseReference;
    part.typed_damage = vec![TypedDamage {
        kind: DamageType::Physical,
        bounds: [minimum, maximum],
        share_bps: Some(10_000),
    }];
    part.note = Some("The command has no hit of its own. This is one landed arrow impact only; gas poison, cloud detonation, crit, supports and encounter rate are not modeled.".into());
    let action = row["child"].as_str()?;
    Some(CommandProjection {
        minion_id: minion.into(),
        command_id: command.id.clone(),
        action_id: action.into(),
        command_base_mana: mana,
        hit: SkillReport {
            group_id: gem.into(),
            name: name.into(),
            actor: Actor::Minion,
            effective_level: rank,
            repeatable: None,
            count: None,
            parts: vec![part],
            sources: vec![
                format!(
                    "Pinned RePoE and PoB2: {} → {minion} → {action}, Impact {percent}% of minion Physical weapon base.",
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
