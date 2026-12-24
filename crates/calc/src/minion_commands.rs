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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_effective_rank: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actor_effects: Vec<String>,
    pub base_mana: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_mana_per_minute: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_after_links: Option<f64>,
    pub command_action_ms: f64,
    pub child_action_ms: Option<f64>,
    pub child_cooldown_ms: Option<f64>,
    pub child_stored_uses: Option<u64>,
    pub parts: Vec<CurrentCommandPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon_context: Option<WeaponCommandContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ice_armour: Option<IceArmourContext>,
}
/// Exact utility data and a separate, optional one-recipient hit reference.
/// The reactive base amount is not a Frost Mage attack or spell DPS component.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IceArmourContext {
    pub radius_metres: f64,
    pub duration_seconds: f64,
    pub less_hit_damage_percent: f64,
    pub reactive_cold_base: [f64; 2],
    pub recipient_counts_as_frozen: bool,
    pub explicit_recipient_hit_before_ice_armour: Option<f64>,
    pub explicit_recipient_hit_after_ice_armour: Option<f64>,
}

/// Verified conditional data belongs to the command rather than base DPS.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaponCommandContext {
    pub ally_life_threshold: Option<f64>,
    pub extra_fire_percent_of_ally_max_life: Option<f64>,
    pub extra_fire_percent_per_quality_point: Option<f64>,
    pub listed_volleys: Option<f64>,
    pub listed_volley_interval_ms: Option<f64>,
    pub listed_explosion_delay_ms: Option<f64>,
    pub ravens_expended: Option<f64>,
    pub listed_tick_interval_ms: Option<f64>,
    pub listed_duration_ms: Option<f64>,
    pub selected_ally: Option<CommandAlly>,
    pub extra_fire_from_ally: Option<f64>,
    pub eligible_ally: Option<bool>,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAlly {
    pub maximum_life: u64,
    pub current_life: u64,
    pub quality: u16,
    pub eligible_damageable_untargeted_minion: bool,
}
impl CommandAlly {
    pub fn valid(self) -> bool {
        self.maximum_life > 0
            && self.maximum_life <= 1_000_000_000
            && self.current_life > 0
            && self.current_life <= self.maximum_life
            && self.quality <= 100
    }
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
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub typed_base: std::collections::BTreeMap<String, [f64; 2]>,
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
    if detail["sourceMinionIceArmour"]["schema"] == 1 {
        return ice_armour_utility_command(detail, rank);
    }
    if detail["sourceMinionRage"]["schema"] == 1 {
        return rage_utility_command(detail, rank);
    }
    if detail["sourceMinionWeaponCommand"]["schema"] == 1 {
        return weapon_command_from_row(
            detail,
            detail,
            &detail["sourceMinionWeaponCommand"],
            rank,
            rank,
            false,
        );
    }
    command_from_row(detail, detail, row, rank, rank, false)
}

fn ice_armour_utility_command(detail: &Value, rank: u64) -> Option<CurrentCommand> {
    let row = &detail["sourceMinionIceArmour"];
    let actor = row["actor"].as_str()?;
    let grant = row["grant"].as_str()?;
    let command = row["command"].as_str()?;
    let action = row["action"].as_str()?;
    let owner = &detail["sourceMinionActors"]["actors"][actor];
    if owner["grant"] != grant || detail["sourceMinionBasic"]["actor"] != actor {
        return None;
    }
    let mut actions = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == action);
    let child = actions.next()?;
    if actions.next().is_some()
        || !child["types"].as_array()?.iter().any(|t| t == "Buff")
        || child["types"].as_array()?.iter().any(|t| t == "Hit")
    {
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
    let radius = row["radiusDecimetres"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)?
        / 10.;
    let duration = row["durationMs"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)?
        / 1000.;
    let less = -row["hitDamageTakenFinalPct"]
        .as_f64()
        .filter(|v| (-100. ..=0.).contains(v))?;
    let values = &row["reactiveColdBase"][rank.to_string()];
    let bounds = [values[0].as_f64()?, values[1].as_f64()?];
    if !bounds.iter().all(|n| n.is_finite() && *n >= 0.) || bounds[0] > bounds[1] {
        return None;
    }
    Some(CurrentCommand {
        actor_id: actor.into(),
        command_id: command.into(),
        action_id: action.into(),
        name: row["name"].as_str()?.into(),
        description: row["description"].as_str()?.into(),
        effective_rank: rank,
        actor_effective_rank: None,
        actor_effects: vec![
            format!(
                "Eligible allied minions in {radius:.1}m receive Ice Armour for {duration:.1}s: {less:.0}% less damage taken from Hits and count as Frozen for other effects. No recipient, range or uptime assumed."
            ),
            format!(
                "Reactive Cold base reference {:.0}–{:.0} per incoming hit. Recipient/trigger damage ownership and hit cadence are not inferred; this does not add to ordinary hit or DPS.",
                bounds[0], bounds[1]
            ),
        ],
        base_mana: wrapper.costs.get("Mana").copied(),
        base_mana_per_minute: wrapper.costs.get("ManaPerMinute").copied(),
        mana_after_links: None,
        command_action_ms: wrapper.timing()?.listed_action_ms?,
        child_action_ms: Some(row["actionMs"].as_f64()?),
        child_cooldown_ms: row["cooldownMs"].as_f64(),
        child_stored_uses: row["storedUses"].as_u64(),
        parts: vec![],
        weapon_context: None,
        ice_armour: Some(IceArmourContext {
            radius_metres: radius,
            duration_seconds: duration,
            less_hit_damage_percent: less,
            reactive_cold_base: bounds,
            recipient_counts_as_frozen: true,
            explicit_recipient_hit_before_ice_armour: None,
            explicit_recipient_hit_after_ice_armour: None,
        }),
    })
}

// Utility action: no fake damage component or assumed sustained Rage.
fn rage_utility_command(detail: &Value, rank: u64) -> Option<CurrentCommand> {
    let row = &detail["sourceMinionRage"];
    let actor = row["actor"].as_str()?;
    let grant = row["grant"].as_str()?;
    let command = row["command"].as_str()?;
    let action = row["action"].as_str()?;
    let owner = &detail["sourceMinionActors"]["actors"][actor];
    if owner["grant"] != grant
        || detail["sourceMinionBasic"]["actor"] != actor
        || detail["sourceMinionBasic"]["action"] != row["basic"]
    {
        return None;
    }
    let mut actions = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == action);
    let child = actions.next()?;
    if actions.next().is_some()
        || !child["types"].as_array()?.iter().any(|t| t == "Buff")
        || child["types"].as_array()?.iter().any(|t| t == "Hit")
    {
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
    let cap = row["maxBaseRage"].as_u64()?;
    let gain = row["gainRageOnAttackHit"].as_u64()?;
    let drain = row["initialLifeDrainPctPerMinute"].as_u64()?;
    let escalation = row["drainEscalationPct"].as_u64()?;
    let delay = row["lossDelayMs"].as_u64()?;
    let loss = row["lossPerMinute"].as_u64()?;
    let quality = row["qualityRageEffectPerPointMilliPct"].as_u64()?;
    Some(CurrentCommand {
        actor_id: actor.into(),
        command_id: command.into(),
        action_id: action.into(),
        name: row["name"].as_str()?.into(),
        description: row["description"].as_str()?.into(),
        effective_rank: rank,
        actor_effective_rank: None,
        actor_effects: vec![
            format!(
                "Enraged Reavers gain {gain} Rage on each attack hit. Initial maximum Life loss: {:.1}%/s; separate decay escalation stat {escalation}%. No time-to-death or sustained Rage inferred.",
                drain as f64 / 60.
            ),
            format!(
                "Verified base maximum Rage {cap}; base loss {loss}/min after {:.1}s delay.",
                delay as f64 / 1000.
            ),
            format!(
                "Gem quality: {:.1}% increased effect of Rage per quality point. Quality and other Rage-effect modifiers are not applied to the explicit base-Rage reference.",
                quality as f64 / 1000.
            ),
        ],
        base_mana: wrapper.costs.get("Mana").copied(),
        base_mana_per_minute: wrapper.costs.get("ManaPerMinute").copied(),
        mana_after_links: None,
        command_action_ms: wrapper.timing()?.listed_action_ms?,
        child_action_ms: Some(row["actionMs"].as_f64()?),
        child_cooldown_ms: row["cooldownMs"].as_f64(),
        child_stored_uses: row["storedUses"].as_u64(),
        parts: vec![],
        weapon_context: None,
        ice_armour: None,
    })
}

fn command_from_row(
    detail: &Value,
    owner_detail: &Value,
    row: &Value,
    rank: u64,
    actor_rank: u64,
    separate: bool,
) -> Option<CurrentCommand> {
    if row["schema"] != 1 {
        return None;
    }
    let grant = row["grant"].as_str()?;
    let actor = row["actor"].as_str()?;
    let command = row["command"].as_str()?;
    let action = row["action"].as_str()?;
    let owner = &owner_detail["sourceMinionActors"]["actors"][actor];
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
    let actor_skills = catalog_skill::evaluate(owner_detail, actor_rank).ok()?;
    actor_skills
        .actions
        .iter()
        .find(|a| a.id == grant && a.has_type("CreatesMinion"))?;
    let skills = catalog_skill::evaluate(detail, rank).ok()?;
    let wrapper = skills.actions.iter().find(|a| {
        a.id == command
            && a.activity == catalog_skill::Activity::MinionCommand
            && !a.has_type("Hit")
            && a.has_exact_level
    })?;
    let base_mana = wrapper.costs.get("Mana").copied();
    let base_mana_per_minute = wrapper.costs.get("ManaPerMinute").copied();
    let command_action_ms = wrapper.timing()?.listed_action_ms?;
    let mut parts = Vec::new();
    for p in row["parts"].as_array()? {
        let r = &p["levels"][actor_rank.to_string()];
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
            && owner_detail["sourceMinionBasic"]["actor"] == actor
            && owner_detail["sourceMinionBasic"]["attack"] == true
        {
            owner_detail["sourceMinionBasic"]["crit"]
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
            typed_base: Default::default(),
            requires_freeze: p["requiresFreeze"].as_bool()?,
            damage_scope,
            base_crit_chance,
            base_crit_bonus: owner_detail["sourceMinionActors"]["baseCritBonus"]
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
        actor_effective_rank: separate.then_some(actor_rank),
        actor_effects: Vec::new(),
        base_mana,
        base_mana_per_minute,
        mana_after_links: None,
        command_action_ms,
        child_action_ms: Some(row["actionMs"].as_f64()?),
        child_cooldown_ms: row["cooldownMs"].as_f64(),
        child_stored_uses: row["storedUses"].as_u64(),
        parts,
        weapon_context: None,
        ice_armour: None,
    })
}

/// Common checked damage partition for an owned weapon-based actor action.
fn weapon_part(
    component: &Value,
    weapon: &Value,
    owner: &Value,
    crit_bonus: &Value,
    id: &str,
    name: String,
    actor_rank: u64,
) -> Option<CurrentCommandPart> {
    let selected_rank = &component["levels"][actor_rank.to_string()];
    let read_bounds = |v: &Value| -> Option<[f64; 2]> {
        let a = [v[0].as_f64()?, v[1].as_f64()?];
        (a.iter().all(|n| n.is_finite() && *n >= 0.) && a[0] <= a[1]).then_some(a)
    };
    let hit_range = read_bounds(&selected_rank["hitRange"])?;
    if selected_rank["actorLevel"]
        != owner["source"]["baseDefence"]["rankBases"][actor_rank.to_string()]["actorLevel"]
    {
        return None;
    }
    let typed_base = selected_rank["types"]
        .as_object()?
        .iter()
        .map(|(k, v)| {
            if !matches!(
                k.as_str(),
                "physical" | "cold" | "fire" | "lightning" | "chaos"
            ) {
                return None;
            }
            Some((k.clone(), read_bounds(v)?))
        })
        .collect::<Option<std::collections::BTreeMap<_, _>>>()?;
    if typed_base.is_empty()
        || (0..2)
            .any(|i| (typed_base.values().map(|v| v[i]).sum::<f64>() - hit_range[i]).abs() > 1e-6)
    {
        return None;
    }
    Some(CurrentCommandPart {
        id: id.into(),
        name: name.clone(),
        element: if typed_base.len() == 1 {
            typed_base.keys().next()?.clone()
        } else {
            "mixed".into()
        },
        hit_range,
        typed_base,
        requires_freeze: false,
        damage_scope: CommandDamageScope::Attack,
        base_crit_chance: weapon["crit"].as_f64().filter(|n| (0. ..=100.).contains(n)),
        base_crit_bonus: crit_bonus.as_f64().filter(|n| (0. ..=10000.).contains(n)),
        scoped_hit: None,
    })
}

fn weapon_command_from_row(
    detail: &Value,
    owner_detail: &Value,
    row: &Value,
    rank: u64,
    actor_rank: u64,
    separate: bool,
) -> Option<CurrentCommand> {
    if row["schema"] != 1 {
        return None;
    }
    let grant = row["grant"].as_str()?;
    let actor = row["actor"].as_str()?;
    let id = row["action"].as_str()?;
    let command = row["command"].as_str()?;
    let owner = &owner_detail["sourceMinionActors"]["actors"][actor];
    if owner["grant"] != grant
        || row["weapon"]["actor"] != actor
        || row["weapon"]["native"] != owner["source"]["nativeId"]
        || row["component"]["id"] != id
    {
        return None;
    }
    let mut selected = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|v| v["id"] == id);
    let action = selected.next()?;
    if selected.next().is_some() || !action["types"].as_array()?.iter().any(|v| v == "Attack") {
        return None;
    }
    catalog_skill::evaluate(owner_detail, actor_rank)
        .ok()?
        .actions
        .into_iter()
        .find(|a| a.id == grant && a.has_type("CreatesMinion") && a.has_exact_level)?;
    let skills = catalog_skill::evaluate(detail, rank).ok()?;
    let wrapper = skills.actions.iter().find(|a| {
        a.id == command
            && a.activity == catalog_skill::Activity::MinionCommand
            && a.has_exact_level
            && !a.has_type("Hit")
    })?;
    let context = &row["component"]["context"];
    let n = |key: &str| context[key].as_f64().filter(|x| x.is_finite() && *x >= 0.);
    let weapon_context = WeaponCommandContext {
        ally_life_threshold: row["allyThresholds"][rank.to_string()].as_f64(),
        extra_fire_percent_of_ally_max_life: n("extraFirePercentOfTargetAllyMaximumLife"),
        extra_fire_percent_per_quality_point: n("extraFirePercentPerQualityPoint"),
        listed_volleys: n("listedVolleys"),
        listed_volley_interval_ms: n("listedVolleyIntervalMs"),
        listed_explosion_delay_ms: n("listedExplosionDelayMs"),
        ravens_expended: n("ravensExpended"),
        listed_tick_interval_ms: n("listedTickIntervalMs"),
        listed_duration_ms: n("listedDurationMs"),
        ..Default::default()
    };
    let name = row["name"].as_str()?.to_owned();
    let part = weapon_part(
        &row["component"],
        &row["weapon"],
        owner,
        &owner_detail["sourceMinionActors"]["baseCritBonus"],
        id,
        name.clone(),
        actor_rank,
    )?;
    let animation = row["animationDerivedTime"] == true;
    let child_action_ms = if animation {
        // Only a verified implicit animation-length action may omit timing.
        if !row["actionMs"].is_null()
            || !action["statSets"].as_array()?.iter().any(|set| {
                set["static"]["stats"].as_array().is_some_and(|stats| {
                    stats.iter().any(|st| {
                        st["id"] == "action_attack_or_cast_time_uses_animation_length"
                            && st["value"] == 1
                    })
                })
            })
        {
            return None;
        }
        None
    } else {
        Some(row["actionMs"].as_f64()?)
    };
    let mut actor_effects = Vec::new();
    if animation {
        if owner["source"]["invulnerable"] == true {
            actor_effects
                .push("Undamageable companion; no fabricated Life or defence total.".into());
        }
        if owner["source"]["usesOwnerCullThreshold"] == true
            && row["component"]["ownerFrenzyChargeOnCull"] == true
        {
            actor_effects.push("Uses the owner's Culling Strike threshold; grants the owner a Frenzy Charge when it culls. No assumed cull frequency.".into());
        }
        if let Some(radius) = row["component"]["radiusMetres"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.)
        {
            actor_effects.push(format!("Exact impact radius: {radius:.1} m."));
        }
        actor_effects.push("Animation-dependent action duration; no assumed rate.".into());
    }
    Some(CurrentCommand {
        actor_id: actor.into(),
        command_id: command.into(),
        action_id: id.into(),
        name,
        description: row["description"].as_str().unwrap_or("").into(),
        effective_rank: rank,
        actor_effective_rank: separate.then_some(actor_rank),
        actor_effects,
        base_mana: wrapper.costs.get("Mana").copied(),
        base_mana_per_minute: wrapper.costs.get("ManaPerMinute").copied(),
        mana_after_links: None,
        command_action_ms: wrapper.timing()?.listed_action_ms?,
        child_action_ms,
        child_cooldown_ms: row["cooldownMs"].as_f64(),
        child_stored_uses: row["storedUses"].as_u64(),
        parts: vec![part],
        weapon_context: Some(weapon_context),
        ice_armour: None,
    })
}
/// Fixed companion automatic action: separately calculated per hit using the
/// same owner and support scopes as commands. The action animation/AI rate is
/// unknown, so this never contributes a modeled total or roster DPS.
pub(crate) fn checked_fixed_companion_basic(
    skill_id: &str,
    input: &crate::skill_system::Input<'_>,
    rank: u64,
    options: crate::minions::MinionOptions,
) -> Option<SkillReport> {
    let detail = input.detail;
    let row = &detail["sourceMinionWeaponCommand"];
    if row["schema"] != 1 || row["animationDerivedTime"] != true {
        return None;
    }
    let c = &row["basicComponent"];
    if c["schema"] != 1 || c["animationDerivedTime"] != true {
        return None;
    }
    let actor = row["actor"].as_str()?;
    let grant = row["grant"].as_str()?;
    let id = c["id"].as_str()?;
    let owner = &detail["sourceMinionActors"]["actors"][actor];
    if owner["grant"] != grant
        || row["weapon"]["actor"] != actor
        || row["weapon"]["native"] != owner["source"]["nativeId"]
        || c["id"] == row["action"]
    {
        return None;
    }
    catalog_skill::evaluate(detail, rank)
        .ok()?
        .actions
        .into_iter()
        .find(|a| a.id == grant && a.has_type("CreatesMinion") && a.has_exact_level)?;
    let mut actions = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == id);
    let action = actions.next()?;
    if actions.next().is_some() || !action["types"].as_array()?.iter().any(|v| v == "Attack") {
        return None;
    }
    let types = action["types"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let part = weapon_part(
        c,
        &row["weapon"],
        owner,
        &detail["sourceMinionActors"]["baseCritBonus"],
        id,
        c["name"].as_str()?.into(),
        rank,
    )?;
    let scoped = crate::minions::command_hit_with_inputs(&part, &types, input, options, 0.);
    let (range, damage_types, kind, average, crit, bonus) = match &scoped {
        Some(h) => (
            h.hit_range,
            &h.damage_types,
            Basis::DraftSubtotal,
            h.crit_weighted_average,
            h.crit_chance,
            h.crit_bonus,
        ),
        None => (
            part.hit_range,
            &part.typed_base,
            Basis::BaseReference,
            None,
            None,
            None,
        ),
    };
    let typed_damage = DamageType::ALL
        .into_iter()
        .filter_map(|kind| {
            let bounds = *damage_types.get(&kind.label().to_ascii_lowercase())?;
            Some(TypedDamage {
                kind,
                share_bps: None,
                bounds,
            })
        })
        .collect();
    let mut sources=vec![format!("Exact official fixed companion actor {} · {} · effective rank {rank}.",owner["source"]["nativeId"].as_str()?,id),
        "Animation-dependent automatic action; no assumed attack rate, AI rotation, target overlap or roster DPS.".into()];
    if owner["source"]["invulnerable"] == true {
        sources.push("Undamageable companion; no fabricated defence total.".into());
    }
    if let Some(h) = &scoped {
        sources.extend(h.sources.clone());
        for name in &h.unevaluated_supports {
            sources.push(format!("{name}: not evaluated for this automatic action."));
        }
    }
    Some(SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: skill_id.into(),
        name: owner["source"]["name"].as_str()?.into(),
        actor: Actor::Minion,
        effective_level: rank,
        count: None,
        repeatable: None,
        parts: vec![damage::PartReport {
            name: part.name,
            minimum: range[0],
            maximum: range[1],
            typed_damage,
            hit_basis: None,
            average,
            dps: None,
            dps_kind: None,
            timed_dot: None,
            scheduled_hit: None,
            rate: None,
            rate_kind: None,
            mana_per_use: None,
            crit_chance: crit,
            crit_bonus: bonus,
            kind,
            note: Some("Per landed automatic hit; animation and AI cadence unavailable.".into()),
        }],
        sources,
    })
}

/// Explicit ally input affects only the command component. With no
/// eligible recipient, preserve a base reference rather than invent a hit.
fn apply_command_ally(command: &mut CurrentCommand, selected: Option<CommandAlly>) {
    let Some(c) = command.weapon_context.as_mut() else {
        return;
    };
    let (Some(threshold), Some(pct), Some(q), Some(ally)) = (
        c.ally_life_threshold,
        c.extra_fire_percent_of_ally_max_life,
        c.extra_fire_percent_per_quality_point,
        selected.filter(|a| a.valid()),
    ) else {
        return;
    };
    c.selected_ally = Some(ally);
    let eligible =
        ally.eligible_damageable_untargeted_minion && ally.current_life as f64 <= threshold;
    c.eligible_ally = Some(eligible);
    if eligible {
        // Quality's stat contribution is truncated to the integer game stat.
        let extra = ally.maximum_life as f64 * (pct + (q * f64::from(ally.quality)).trunc()) / 100.;
        c.extra_fire_from_ally = Some(extra);
    }
}
/// Use the actual command wrapper's versioned resource row, never the
/// summon's reservation or an unrelated action's mana.
fn apply_command_mana(
    command: &mut CurrentCommand,
    input: &crate::skill_system::Input<'_>,
    rank: u64,
) {
    let resources = crate::skill_resources::evaluate(input.detail, Some(rank), input.links);
    if resources.unavailable_cost.is_empty() {
        let mut actions = resources
            .actions
            .iter()
            .filter(|a| a.id == command.command_id);
        if let Some(action) = actions.next()
            && actions.next().is_none()
        {
            command.mana_after_links = action
                .costs
                .iter()
                .find(|c| c.key == "Mana")
                // The resource report omits a redundant post-link value
                // when every verified modifier is neutral. It is not
                // unknown: the exact base is also the linked expenditure.
                .map(|c| c.mana_with_supports.unwrap_or(c.base));
        }
    }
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
    apply_command_mana(&mut command, input, rank);
    if let Some(ice) = &mut command.ice_armour
        && let Some(hit) = options
            .ice_armour_recipient_hit
            .filter(|n| n.is_finite() && (0. ..=1e9).contains(n))
    {
        let after = hit * (1. - ice.less_hit_damage_percent / 100.);
        ice.explicit_recipient_hit_before_ice_armour = Some(hit);
        ice.explicit_recipient_hit_after_ice_armour = Some(after);
        command.actor_effects.push(format!("Explicit Ice Armour recipient hit reference: {hit:.1} before Ice Armour → {after:.1} after Ice Armour. Other mitigation is already included in the input."));
    }
    apply_command_ally(&mut command, options.command_ally);
    let extra = command
        .weapon_context
        .as_ref()
        .and_then(|c| c.extra_fire_from_ally);
    let eligible = command
        .weapon_context
        .as_ref()
        .and_then(|c| c.eligible_ally);
    for part in &mut command.parts {
        if eligible == Some(false) {
            continue;
        }
        let mut scaled = part.clone();
        if let Some(extra) = extra {
            let fire = scaled.typed_base.entry("fire".into()).or_default();
            for x in fire.iter_mut() {
                *x += extra;
            }
            for x in &mut scaled.hit_range {
                *x += extra;
            }
        }
        part.scoped_hit =
            crate::minions::command_hit_with_inputs(&scaled, &types, input, options, 0.);
    }
    Some(command)
}

/// Calculate one independently allocated class command. The wrapper's
/// resource rank and the summoned actor's rank are explicitly distinct.
/// The caller must prove both allocated nodes and exact link ownership.
/// Unknown hit components and utility skills never become fake zero hits.
pub fn checked_granted_command(
    input: &crate::skill_system::Input<'_>,
    owner_input: &crate::skill_system::Input<'_>,
    options: crate::minions::MinionOptions,
) -> Option<CurrentCommand> {
    let source = &input.detail["sourceGrantedCommand"];
    let owner = &owner_input.detail["sourceGrantedCommand"];
    if source["schema"] != 1
        || owner["schema"] != 1
        || owner["offset"] != 0
        || source["ownerNode"] != owner["node"]
        || source["ownerGem"] != owner["ownerGem"]
        || source["actor"] != owner["actor"]
        || source["ownerGrant"] != owner["ownerGrant"]
        || source["command"] != source["hit"]["command"]
        || source["action"] != source["hit"]["action"]
        || source["actor"] != source["hit"]["actor"]
        || input.equipment.scope() != owner_input.equipment.scope()
    {
        return None;
    }
    let rank = crate::skill_system::rank(input).effective;
    let actor_rank = crate::skill_system::rank(owner_input).effective;
    let mut command = if source["hit"]["component"]["schema"] == 1 {
        weapon_command_from_row(
            input.detail,
            owner_input.detail,
            &source["hit"],
            rank,
            actor_rank,
            true,
        )?
    } else {
        command_from_row(
            input.detail,
            owner_input.detail,
            &source["hit"],
            rank,
            actor_rank,
            true,
        )?
    };
    apply_command_mana(&mut command, input, rank);
    let types = source["actionSource"]["types"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let separate = source["node"] != source["ownerNode"];
    // Read the exact owning summon stat set, not the separate command
    // wrapper's tags. These are intrinsic actor effects in the live data.
    let owner_action = catalog_skill::evaluate(owner_input.detail, actor_rank)
        .ok()?
        .actions
        .into_iter()
        .find(|a| {
            a.id == source["ownerGrant"].as_str().unwrap_or_default() && a.has_type("CreatesMinion")
        })?;
    let component = owner_action
        .components
        .iter()
        .find(|c| c.source_stat_set_id.as_deref() == source["ownerGrant"].as_str())?;
    let stats = &component.source_stats;
    let innate_bonus = stats
        .get("base_critical_strike_multiplier_+")
        .copied()
        .unwrap_or(0) as f64;
    let recent_pct = stats
        .get("djinn_damage_+%_final_per_number_of_damaging_skills_my_parent_has_used_recently")
        .copied()
        .unwrap_or(0) as f64;
    if !(0. ..=10000.).contains(&innate_bonus) || !(0. ..=1000.).contains(&recent_pct) {
        return None;
    }
    if innate_bonus > 0. {
        command.actor_effects.push(format!(
            "Exact owning summon: +{innate_bonus:.0}% Critical Damage Bonus."
        ));
    }
    if let Some(n) = stats
        .get("apply_X_stacks_of_critical_weakness_on_hit")
        .filter(|n| **n > 0)
    {
        command.actor_effects.push(format!("Applies {n} stack(s) of Critical Weakness on hit. Existing target stacks are a separate condition, not assumed."));
    }
    if let Some(n) = stats
        .get("minion_1%_damage_+%_per_X_player_strength")
        .filter(|n| **n > 0)
    {
        if let Some([strength, _, _]) = options.character_attributes {
            command.actor_effects.push(format!("Owning summon: +{}% increased damage from {strength} selected player Strength (1% per {n}).", strength / n));
        } else {
            command.actor_effects.push(format!("Owning summon: 1% increased damage per {n} player Strength. Selected character attribute subtotal unavailable."));
        }
    }
    if let Some(n) = stats
        .get("minion_1%_area_of_effect_+%_per_X_player_dexterity")
        .filter(|n| **n > 0)
    {
        if let Some([_, dexterity, _]) = options.character_attributes {
            command.actor_effects.push(format!("Owning summon: +{}% increased Area of Effect from {dexterity} selected player Dexterity (1% per {n}). No overlap inferred.", dexterity / n));
        } else {
            command.actor_effects.push(format!("Owning summon: 1% increased Area of Effect per {n} player Dexterity. Selected attribute subtotal unavailable. No overlap inferred."));
        }
    }
    let mut multiplier = 1.;
    if recent_pct > 0. {
        if let Some(n) = options.recent_damaging_skills {
            if n > 100 {
                return None;
            }
            multiplier *= 1. + recent_pct * f64::from(n) / 100.;
            command.actor_effects.push(format!("Explicit scenario: {n} different damaging skills used recently · {recent_pct:.0}% more damage each."));
        } else {
            command.actor_effects.push(format!("{recent_pct:.0}% more damage per different damaging Skill used Recently: count unknown, conditional multiplier excluded."));
        }
    }
    // Only actor-wide, independently verified support stats on the owning
    // summon inherit to an extra command. Direct supports remain scoped to
    // their own action; unknown inheritance is explicit, never double-counted.
    let mut inherited = Vec::new();
    let mut omitted_owner = Vec::new();
    if separate {
        for link in owner_input.links? {
            if link.id == "Metadata/Items/Gems/SupportGemMinionMastery" {
                continue;
            }
            if input.links?.iter().any(|l| l.id == link.id) {
                omitted_owner.push(format!(
                    "Owner summon: {} (shared identity; no duplicate multiplier)",
                    link.name
                ));
                continue;
            }
            let mut applied = false;
            if link
                .detail
                .is_some_and(|d| d.get("sourceRequirements").is_some())
                && let Some(effect) = crate::skill_resources::support_effect(link)
                && let Some([statset]) = effect["levels"]["1"]["effects"]
                    .as_array()
                    .map(Vec::as_slice)
                && let Some(stats) = statset["sourceStats"].as_object()
            {
                for id in [
                    "feeding_frenzy_minion_damage_+%_final",
                    "support_meat_shield_minion_damage_+%_final",
                ] {
                    if let Some(n) = stats
                        .get(id)
                        .and_then(|v| v.as_f64())
                        .filter(|n| n.is_finite() && (-100. ..=10000.).contains(n))
                    {
                        multiplier *= 1. + n / 100.;
                        inherited.push(format!(
                            "Owning summon · {}: {n:+.0}% final actor damage ({id}).",
                            link.name
                        ));
                        applied = true;
                    }
                }
            }
            if !applied {
                omitted_owner.push(format!("Owner summon: {}", link.name));
            }
        }
    }
    let strength_increased = stats
        .get("minion_1%_damage_+%_per_X_player_strength")
        .filter(|n| **n > 0)
        .zip(options.character_attributes)
        .map_or(0., |(n, [strength, _, _])| (strength / n) as f64);
    for part in &mut command.parts {
        part.base_crit_bonus = part.base_crit_bonus.map(|base| base + innate_bonus);
        part.scoped_hit = crate::minions::command_hit_with_inputs(
            part,
            &types,
            input,
            options,
            strength_increased,
        );
        if let Some(scoped) = &mut part.scoped_hit {
            scoped.sources.extend(inherited.iter().cloned());
            scoped.sources.extend(command.actor_effects.iter().cloned());
            scoped
                .unevaluated_supports
                .extend(omitted_owner.iter().cloned());
            if multiplier != 1. {
                for bounds in scoped.damage_types.values_mut() {
                    *bounds = bounds.map(|n| n * multiplier);
                }
                scoped.hit_range = scoped.hit_range.map(|n| n * multiplier);
                scoped.crit_weighted_average = scoped.crit_weighted_average.map(|n| n * multiplier);
            }
        }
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
