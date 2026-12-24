//! Shared native condition report, using the same scoped gear, allocation,
//! catalog links and modeled damage inputs as the skill calculator.
use calc::{
    conditions::{self, ActorEffects, Effects},
    damage::{Actor, Basis, SkillReport},
};
use serde_json::{Value, json};
use std::path::Path;

pub const SCOPE: &str = "Verified outgoing modifier subtotals and pre-mitigation hit damage types. Reference single-hit poise numerators and per-application ailment subtotals use pinned base constants; actual threshold, mitigation, proc uptime, application order and simultaneous skills are not assumed. Unresolved rules are not zero.";

#[derive(Clone, Debug)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub actor: &'static str,
    pub effects: Effects,
    pub hits: Vec<Hit>,
    pub notes: Vec<String>,
    pub actions: Vec<Action>,
    pub curse_trigger_sources: Option<calc::curse_triggers::LinkedCurseEvidence>,
}
#[derive(Clone, Debug)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub component: String,
    pub effects: Effects,
    pub merged: bool,
    pub changes_hit_conditions: bool,
    pub rank: u64,
}
impl Action {
    pub fn json(&self) -> Value {
        json!({"action_id":self.id,"name":self.name,"component":self.component,"effects":self.effects.json(),"includes_group_modifiers":self.merged,"changes_hit_conditions":self.changes_hit_conditions,"effective_rank":self.rank})
    }
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub action: String,
    pub types: Vec<(String, [f64; 2])>,
    pub rate: Option<f64>,
    pub count: Option<u64>,
    /// Non-critical cold hit weighted by the verified external freeze
    /// modifiers. Not a percentage of the enemy's threshold.
    pub freeze_cold_input: Option<[f64; 2]>,
    pub roster_freeze_cold_input_per_second: Option<[f64; 2]>,
    pub condition_references: Vec<conditions::HitCondition>,
    pub scenario: Option<conditions::scenario::HitInput>,
}
impl Group {
    pub fn json(&self) -> Value {
        self.json_at(None)
    }
    pub fn json_at(&self, threshold: Option<f64>) -> Value {
        self.json_with_facts(threshold, &[])
    }
    pub fn json_with_facts(
        &self,
        threshold: Option<f64>,
        facts: &[conditions::conditional::Fact],
    ) -> Value {
        self.json_with_target(threshold, facts, conditions::scenario::Target::default())
    }
    pub fn json_with_target(
        &self,
        threshold: Option<f64>,
        facts: &[conditions::conditional::Fact],
        target: conditions::scenario::Target,
    ) -> Value {
        self.json_with_target_and_pin(threshold, facts, target, None)
    }
    pub fn json_with_target_and_pin(
        &self,
        threshold: Option<f64>,
        facts: &[conditions::conditional::Fact],
        target: conditions::scenario::Target,
        pin: Option<conditions::scenario::ActiveBreakingPin>,
    ) -> Value {
        json!({"skill_id":self.id,"name":self.name,"actor":self.actor,"effects":self.effects.json(),
            "hits":self.hits.iter().map(|h|json!({"action":h.action,"damage_types":h.types.iter().map(|(kind,bounds)|json!({"type":kind,"hit_range":bounds})).collect::<Vec<_>>(),"action_rate":h.rate,"minion_count":h.count,"freeze_cold_input":h.freeze_cold_input,"roster_freeze_cold_input_per_second":h.roster_freeze_cold_input_per_second,"condition_scenario":h.scenario.as_ref().and_then(|input|input.preview_target_with_pin(facts,threshold,target,pin).ok()),"condition_references":h.condition_references.iter().map(|r|{let mut v=serde_json::to_value(r).expect("serializable finite hit reference");v["reference_buildup_percent"]=json!(threshold.and_then(|t|r.reference_buildup_percent(t)));v["drenched_reference_buildup_percent"]=json!(threshold.and_then(|t|r.drenched_reference_percent(t)));v}).collect::<Vec<_>>()})).collect::<Vec<_>>(),"notes":self.notes,"curse_trigger_sources":self.curse_trigger_sources,"action_conditions":self.actions.iter().map(Action::json).collect::<Vec<_>>()})
    }
}
#[derive(Clone, Debug)]
pub struct BreakingPinSource {
    pub source: conditions::scenario::ActiveBreakingPin,
    pub skill_id: String,
    pub skill: String,
    pub actor: &'static str,
    pub action: String,
    pub provenance: String,
}
#[derive(Default, Debug)]
pub struct Report {
    pub global: ActorEffects,
    pub groups: Vec<Group>,
    pub notes: Vec<String>,
}
impl Report {
    /// Discover only exact ordinary player/minion hits with verified Pin
    /// capability and one rank-checked breaking-pin support effect.
    /// Ambiguous duplicate skill/action ownership is not selectable.
    pub fn breaking_pin_sources(&self) -> Vec<BreakingPinSource> {
        use conditions::{Condition, Metric};
        let mut sources = vec![];
        for g in &self.groups {
            if !matches!(g.actor, "player" | "minion") {
                continue;
            }
            for hit in &g.hits {
                if !hit.condition_references.iter().any(|r| {
                    r.condition == Condition::Pin
                        && r.quantity == "poise_numerator"
                        && r.range[1] > 0.
                }) {
                    continue;
                }
                let Some(input) = hit.scenario.as_ref() else {
                    continue;
                };
                if input.effects.disabled.contains(&Condition::Pin) {
                    continue;
                }
                let Some(m) = input.effects.modifier(
                    Condition::ArmourBreak,
                    Metric::ArmourBreakWhilePinnedBySkill,
                ) else {
                    continue;
                };
                let [provenance] = m.sources.as_slice() else {
                    continue;
                };
                if !m.added.is_finite() || !(0. ..=10000.).contains(&m.added) || m.added == 0. {
                    continue;
                }
                let appearances = self
                    .groups
                    .iter()
                    .filter(|o| o.id == g.id && o.actor == g.actor)
                    .flat_map(|o| o.hits.iter())
                    .filter(|h| h.action == hit.action)
                    .count();
                if appearances != 1 {
                    continue;
                }
                sources.push(BreakingPinSource {
                    source: conditions::scenario::ActiveBreakingPin {
                        source: sources.len() as u32,
                        flat_armour: m.added,
                    },
                    skill_id: g.id.clone(),
                    skill: g.name.clone(),
                    actor: g.actor,
                    action: hit.action.clone(),
                    provenance: provenance.clone(),
                });
            }
        }
        sources
    }
    pub fn resolve_breaking_pin(
        &self,
        target: conditions::scenario::Target,
    ) -> Result<Option<conditions::scenario::ActiveBreakingPin>, &'static str> {
        target
            .breaking_pin_source
            .map(|idx| {
                self.breaking_pin_sources().into_iter()
            .find(|s|s.source.source==idx).map(|s|s.source)
            .ok_or("Breaking Pin source is unavailable or ambiguous in this build and weapon set.")
            })
            .transpose()
    }
    pub fn header_json(&self) -> Value {
        json!({"scope":SCOPE,"player":self.global.player.json(),"minions":self.global.minion.json(),"notes":self.notes,"breaking_pin_sources":self.breaking_pin_sources().iter().map(|s|json!({"source":s.source,"skill_id":s.skill_id,"skill":s.skill,"actor":s.actor,"action":s.action,"provenance":s.provenance})).collect::<Vec<_>>()})
    }
    pub fn json(&self) -> Value {
        let mut r = self.header_json();
        r["groups"] = json!(self.groups.iter().map(Group::json).collect::<Vec<_>>());
        r
    }
}
#[derive(Clone)]
struct GroupInput {
    id: String,
    name: String,
    detail: Value,
    rank: u64,
    links: Option<Vec<String>>,
    bound_spectre: Option<String>,
    granted_owner: Option<(Value, u64)>,
}
fn group(
    c: &builds::drafts::Catalog<'_>,
    id: &str,
    rank: u64,
    links: Option<Vec<String>>,
) -> Option<GroupInput> {
    Some(GroupInput {
        id: id.into(),
        name: c.gem_label(id, false)?,
        detail: c.skill_detail(id)?,
        rank,
        links,
        bound_spectre: None,
        granted_owner: None,
    })
}
fn player_rank(
    g: &mut GroupInput,
    c: &builds::drafts::Catalog<'_>,
    gear: calc::skill_system::GearContext<'_>,
) {
    if g.detail["tier"].as_u64().is_none_or(|t| t == 0)
        || g.detail["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|t| t == "minion"))
    {
        return;
    }
    let exact = g.links.as_ref().map(|ids| {
        ids.iter()
            .map(|id| {
                (
                    id,
                    c.gem_label(id, true).unwrap_or_else(|| id.clone()),
                    c.support_detail(id),
                )
            })
            .collect::<Vec<_>>()
    });
    let links = exact.as_ref().map(|rows| {
        rows.iter()
            .map(|(id, name, detail)| calc::skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>()
    });
    g.rank = calc::skill_system::rank(&calc::skill_system::Input {
        detail: &g.detail,
        base: g.rank,
        equipment: gear,
        links: links.as_deref(),
        passives: &Default::default(),
    })
    .effective;
}
fn linked_curse_sources(
    c: &builds::drafts::Catalog<'_>,
    g: &GroupInput,
) -> Option<calc::curse_triggers::LinkedCurseEvidence> {
    let ids = g.links.as_ref()?;
    let exact = ids
        .iter()
        .map(|id| {
            (
                id,
                c.gem_label(id, true).unwrap_or_else(|| id.clone()),
                c.support_detail(id),
            )
        })
        .collect::<Vec<_>>();
    let links = exact
        .iter()
        .map(|(id, name, detail)| calc::skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect::<Vec<_>>();
    calc::curse_triggers::linked_curse_evidence_at_rank(&g.detail, g.rank, Some(&links))
}
fn effects(c: &builds::drafts::Catalog<'_>, g: &GroupInput, checked_rank: Option<u64>) -> Effects {
    let mut effects = Effects::default();
    let Some(links) = &g.links else {
        effects
            .unresolved
            .push("Support group could not be verified.".into());
        return effects;
    };
    for id in links {
        let Some(detail) = c.support_detail(id) else {
            continue;
        }; // linked skill, not support
        if detail["state"] != "released" {
            effects
                .unresolved
                .push(format!("{id}: released support metadata unavailable."));
            continue;
        }
        let name = c.gem_label(id, true).unwrap_or_else(|| id.clone());
        for effect in detail["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["supportRules"].is_object())
        {
            // The pinned support is rank-scaled by the supported active skill.
            // Its effect is a source-specific Pin debuff, not a generic hit bonus.
            if id == "Metadata/Items/Gems/SupportGemBreakingPin"
                && effect["id"] == "SupportBreakingPinPlayer"
            {
                let lines = checked_rank
                    .and_then(|rank| effect["levels"][rank.to_string()]["effects"].as_array())
                    .and_then(|sets| {
                        let [set] = sets.as_slice() else {
                            return None;
                        };
                        (set["set"] == "SupportBreakingPinPlayer")
                            .then(|| set["lines"].as_array())
                            .flatten()
                    });
                if let Some(lines) = lines {
                    for line in lines.iter().filter_map(Value::as_str) {
                        conditions::support(
                            &mut effects,
                            &name,
                            &crate::game_text::clean_game_text(line),
                        );
                    }
                } else {
                    effects
                        .unresolved
                        .push("Breaking Pin: no verified supported-skill rank row.".into());
                }
            }
            for line in effect["always"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                conditions::support(
                    &mut effects,
                    &name,
                    &crate::game_text::clean_game_text(line),
                );
            }
        }
    }
    effects
}
fn skill_actions(detail: &Value, rank: u64, group: &Effects, player: bool) -> Vec<Action> {
    let Ok(data) = calc::catalog_skill::evaluate(detail, rank) else {
        return vec![];
    };
    let mut result = Vec::new();
    for action in data.actions {
        if !action.has_exact_level {
            continue;
        }
        let mut common = Effects::default();
        for line in &action.always {
            conditions::intrinsic(
                &mut common,
                &action.name,
                &crate::game_text::clean_game_text(line),
            );
        }
        let direct = player
            && (action.is_direct_player_spell()
                || action.activity == calc::catalog_skill::Activity::Attack
                    && !action.has_type("Minion"));
        let components = if action.components.is_empty() {
            vec![("Always", &[][..])]
        } else {
            action
                .components
                .iter()
                .map(|c| (c.label.as_str(), c.lines.as_slice()))
                .collect()
        };
        for (component, lines) in components {
            let mut intrinsic = common.clone();
            for line in lines {
                conditions::intrinsic(
                    &mut intrinsic,
                    &action.name,
                    &crate::game_text::clean_game_text(line),
                );
            }
            if intrinsic.is_empty() {
                continue;
            }
            let changes_hit_conditions = intrinsic.modifiers().next().is_some()
                || intrinsic
                    .applications
                    .iter()
                    .any(|a| a.condition == conditions::Condition::Impale)
                || !intrinsic.disabled.is_empty()
                || !intrinsic.eligibility.is_empty()
                || !intrinsic.conditional.is_empty()
                || intrinsic.rules.iter().any(|r| {
                    let r = r.to_ascii_lowercase();
                    r.contains("contributes")
                        || r.contains("cannot")
                        || r.contains("more freeze buildup")
                        || r.contains("more stun buildup")
                });
            if direct {
                intrinsic.merge(group);
            }
            intrinsic.finish();
            result.push(Action {
                id: action.id.clone(),
                name: action.name.clone(),
                component: component.into(),
                effects: intrinsic,
                merged: direct,
                changes_hit_conditions,
                rank,
            });
        }
    }
    result
}
/// Intrinsic special-action evidence is separate from the evaluated basic
/// hit. Call after hit projection: a different action's stun/freeze rules
/// never suppress or multiply that basic hit's condition reference.
fn minion_special_actions(g: &GroupInput, rank: u64) -> Vec<Action> {
    // Current-source gems may not consult historical actor action values.
    // v8/v9 snapshots explicitly lack this projection; v10 carries exact
    // owned current raw stat sets, including separately scoped commands.
    if g.detail["sourceGrantedCommand"]["schema"] == 1 {
        let Some((actor, actor_rank)) = &g.granted_owner else {
            return Vec::new();
        };
        // Only the selected, allocated child action is eligible. The primary
        // summon does not implicitly grant every command in its actor list.
        let mut actor = actor.clone();
        let id = &g.detail["sourceGrantedCommand"]["action"];
        let Some(actions) = actor["actions"].as_array_mut() else {
            return Vec::new();
        };
        actions.retain(|a| &a["id"] == id);
        return current_minion_special_actions(
            &json!({"sourceMinionActors":{"actors":{"selected":{"source":actor}}}}),
            *actor_rank,
        );
    }
    if g.detail.get("sourceRequirements").is_some() {
        return current_minion_special_actions(&g.detail, rank);
    }
    let mut owned = calc::minion_conditions::summon_actions(&g.detail);
    if g.id == builds::drafts::BIND_SPECTRE
        && let Some(bound) = g.bound_spectre.as_deref()
        && let Ok(catalog) = catalog::spectres::load()
        && let Some(spectre) = catalog.lookup(bound)
    {
        owned.extend(
            spectre
                .actions
                .iter()
                .filter_map(|a| calc::minion_conditions::owned_action(&spectre.id, a)),
        );
    }
    let mut result = Vec::new();
    for action in owned {
        let source = format!(
            "{} · {} · pinned PoB2 v0.26.0 {}",
            action.actor, action.id, action.source
        );
        if let Some(description) = action.description {
            let mut effects = Effects::default();
            effects.rules.push(format!("{source}: {description}"));
            result.push(Action {
                id: action.id.into(),
                name: action.name.into(),
                component: "Innate action rule".into(),
                effects,
                merged: false,
                changes_hit_conditions: false,
                rank,
            });
        }
        for component in action.components {
            let mut effects = Effects::default();
            for (stat, line) in component.lines {
                conditions::intrinsic(&mut effects, &format!("{source} · {stat}"), line);
            }
            effects.finish();
            result.push(Action {
                id: action.id.into(),
                name: action.name.into(),
                component: component.label.into(),
                effects,
                merged: false,
                changes_hit_conditions: true,
                rank,
            });
        }
    }
    result
}

/// Current raw stat descriptions are only calculable when an exact actor
/// level is present or every named stat is invariant. Never silently use
/// the first tooltip row for a rank-dependent command.
fn current_condition_component(set: &Value, actor_level: u64, source: &str) -> Effects {
    let mut out = Effects::default();
    let levels = &set["perLevel"];
    let static_values = &set["static"]["stats"];
    let exact = levels
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .find(|row| row["actor_level"].as_f64() == Some(actor_level as f64));
    let static_text = &set["static"]["stat_text"];
    let mut text = std::collections::BTreeMap::new();
    if let Some(lines) = static_text.as_object() {
        for (ids, line) in lines {
            let invariant = ids.split('\n').all(|id| {
                let Some((index, stat)) = static_values
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .find(|(_, row)| row["id"] == id)
                else {
                    return false;
                };
                if !matches!(stat["type"].as_str(), Some("constant" | "implicit")) {
                    return false;
                }
                levels
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values())
                    .all(|row| {
                        let v = &row["stats"][index];
                        v.is_null() || v["value"] == stat["value"]
                    })
            });
            if invariant {
                text.insert(ids.as_str(), line);
            }
        }
    }
    if let Some(lines) = exact.and_then(|row| row["stat_text"].as_object()) {
        text.extend(lines.iter().map(|(id, line)| (id.as_str(), line)));
    }
    for (id, line) in text {
        if let Some(line) = line.as_str().filter(|v| !v.is_empty()) {
            let cleaned = crate::game_text::clean_game_text(line);
            conditions::intrinsic(&mut out, &format!("{source} · {id}"), &cleaned);
        }
    }
    out.finish();
    out
}
fn current_minion_special_actions(detail: &Value, rank: u64) -> Vec<Action> {
    let mut out = Vec::new();
    for row in detail["sourceMinionActors"]["actors"]
        .as_object()
        .into_iter()
        .flat_map(|v| v.values())
    {
        let actor = &row["source"];
        let Some(lv) = actor["baseDefence"]["rankBases"][rank.to_string()]["actorLevel"].as_u64()
        else {
            continue;
        };
        for action in actor["actions"].as_array().into_iter().flatten() {
            let Some(id) = action["id"].as_str() else {
                continue;
            };
            let name = action["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .or_else(|| action["exportedName"].as_str())
                .unwrap_or(id);
            let source = format!(
                "Current official source · {} · {id}",
                actor["nativeId"].as_str().unwrap_or("")
            );
            if let Some(line) = action["description"].as_str().filter(|v| !v.is_empty()) {
                let mut e = Effects::default();
                conditions::intrinsic(&mut e, &source, &crate::game_text::clean_game_text(line));
                if !e.is_empty() {
                    out.push(Action {
                        id: id.into(),
                        name: name.into(),
                        component: "Innate action rule".into(),
                        effects: e,
                        merged: false,
                        changes_hit_conditions: false,
                        rank,
                    });
                }
            }
            for set in action["statSets"].as_array().into_iter().flatten() {
                let e = current_condition_component(set, lv, &source);
                if e.is_empty() {
                    continue;
                }
                out.push(Action {
                    id: id.into(),
                    name: name.into(),
                    component: set["label"]
                        .as_str()
                        .filter(|n| !n.is_empty())
                        .unwrap_or("Always")
                        .into(),
                    effects: e,
                    merged: false,
                    changes_hit_conditions: true,
                    rank,
                });
            }
        }
    }
    out
}
/// Match the evaluated primary part by exact actor, action and derived
/// source label, not a minion display-name alias or the summon wrapper.
fn current_basic_action<'a>(
    detail: &'a Value,
    part: &str,
) -> Option<(&'a Value, &'a Value, &'a Value)> {
    let basic = &detail["sourceMinionBasic"];
    if basic["name"] == part {
        let actor = &detail["sourceMinionActors"]["actors"][basic["actor"].as_str()?]["source"];
        let action = actor["actions"]
            .as_array()?
            .iter()
            .find(|a| a["id"] == basic["action"])?;
        let set = action["statSets"].as_array()?.first()?;
        return Some((actor, action, set));
    }
    // A fixed companion can have an exact automatic action without an
    // animation-derived rate. It is not a repeatable sourceMinionBasic.
    let row = &detail["sourceMinionWeaponCommand"];
    let raw = &row["basicComponent"];
    if row["schema"] != 1
        || raw["schema"] != 1
        || raw["animationDerivedTime"] != true
        || raw["name"] != part
        || raw["id"] == row["action"]
    {
        return None;
    }
    let id = row["actor"].as_str()?;
    let owner = &detail["sourceMinionActors"]["actors"][id];
    if owner["grant"] != row["grant"]
        || owner["source"]["nativeId"] != row["weapon"]["native"]
        || row["weapon"]["actor"] != id
    {
        return None;
    }
    let actor = &owner["source"];
    let mut actions = actor["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == raw["id"]);
    let action = actions.next()?;
    if actions.next().is_some() || !action["types"].as_array()?.iter().any(|t| t == "Attack") {
        return None;
    }
    let [set] = action["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if set["id"] != raw["id"] {
        return None;
    }
    Some((actor, action, set))
}
fn current_basic_conditions(actor: &Value, action: &Value, set: &Value, rank: u64) -> Effects {
    let mut out = Effects::default();
    let source = format!(
        "Current official source · {} · {}",
        actor["nativeId"].as_str().unwrap_or(""),
        action["id"].as_str().unwrap_or("")
    );
    if let Some(stun) = actor["objectStats"]["active_skill_hit_damage_stun_multiplier_+%_final"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.)
    {
        conditions::intrinsic(&mut out, &source, &format!("{stun}% more Stun Buildup"));
    }
    if let Some(lv) = actor["baseDefence"]["rankBases"][rank.to_string()]["actorLevel"].as_u64() {
        out.merge(&current_condition_component(set, lv, &source));
    }
    out.finish();
    out
}

/// Exact checked actor/basic-action pair, not a summon wrapper or localized
/// name guess. Source: PoB2 v0.26.0 Data/Minions.lua sha256 e7179200…
/// and minion.lua sha256 cb506cc8… (see pinned minion extract). Basic flags
/// are read from the stat set, not the broad SkillType union (bow lists Melee).
fn basic_minion_action(
    id: &str,
    part: &str,
) -> Option<(&'static str, &'static str, bool, Option<&'static str>)> {
    let id = id.replace("/Items/Gem/", "/Items/Gems/");
    let (actor, action, melee, intrinsic) = match id.strip_prefix("Metadata/Items/Gems/SkillGem")? {
        "SkeletalBrute" => (
            "RaisedSkeletonBrute",
            "MinionMeleeStep",
            true,
            Some("50% more Stun Buildup"),
        ),
        "SkeletalFrostMage" => (
            "RaisedSkeletonFrostMage",
            "FrostBoltSkeletonMageMinion",
            false,
            Some("100% more Freeze Buildup"),
        ),
        "SkeletalWarriorWeaponSkill" => ("RaisedSkeletonWarriors", "MinionMeleeStep", true, None),
        "SkeletalReaver" => ("RaisedSkeletonReaver", "MinionMeleeStep", true, None),
        "AscendancySummonInfernalHound" => ("SummonedHellhound", "MinionMelee", true, None),
        "RaiseZombie" => ("RaisedZombie", "MinionMeleeStep", true, None),
        "SkeletalSniper" | "SkeletalWarrior" => {
            ("RaisedSkeletonSniper", "MinionMeleeBow", false, None)
        }
        "RhoaMount" => ("SummonedRhoa", "MinionMelee", true, None),
        _ => return None,
    };
    if part
        != if action == "FrostBoltSkeletonMageMinion" {
            "Ice Shard projectile"
        } else {
            "Basic Attack"
        }
    {
        return None;
    }
    Some((actor, action, melee, intrinsic))
}

/// Reuse the same selected owner rank and exact recorded support evidence
/// for every allocated command, including non-damaging utility commands.
fn granted_condition_group(
    grant: &builds::drafts::granted_command::GrantedCommand,
    character_level: u64,
    catalog: &builds::drafts::Catalog<'_>,
    gear: calc::skill_system::GearContext<'_>,
    ids: &impl Fn(&str) -> Option<Vec<String>>,
) -> Option<GroupInput> {
    let base = grant.base_rank(character_level, catalog)?;
    let owner_base = grant.owner_base_rank(character_level, catalog)?;
    let mut group = group(catalog, grant.gem(), base, Some(ids(grant.gem())?))?;
    let owner = catalog.skill_detail(grant.owner_gem())?;
    let exact = ids(grant.owner_gem())?
        .into_iter()
        .map(|id| {
            let name = catalog.gem_label(&id, true).unwrap_or_else(|| id.clone());
            let detail = catalog.support_detail(&id);
            (id, name, detail)
        })
        .collect::<Vec<_>>();
    let links = exact
        .iter()
        .map(|(id, name, detail)| calc::skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect::<Vec<_>>();
    let owner_rank = calc::skill_system::rank(&calc::skill_system::Input {
        detail: &owner,
        base: owner_base,
        equipment: gear,
        links: Some(&links),
        passives: &Default::default(),
    })
    .effective;
    let actor = group.detail["sourceGrantedCommand"]["actor"].as_str()?;
    group.granted_owner = Some((
        owner["sourceMinionActors"]["actors"][actor]["source"]
            .as_object()
            .map(|v| Value::Object(v.clone()))?,
        owner_rank,
    ));
    Some(group)
}
/// Prove the exact owned actor action. Only class commands may use a
/// distinct recorded owner rank; ordinary/item commands use their group rank.
fn command_condition_source<'a>(
    group: &'a GroupInput,
    command: &calc::minion_commands::CurrentCommand,
) -> Option<(&'a Value, u64, &'a Value)> {
    let (actor, rank) = if let Some((actor, rank)) = &group.granted_owner {
        if command.actor_effective_rank != Some(*rank)
            || group.detail["sourceGrantedCommand"]["actor"] != command.actor_id
        {
            return None;
        }
        (actor, *rank)
    } else {
        if command.actor_effective_rank.is_some() {
            return None;
        }
        let row = if group.detail["sourceMinionWeaponCommand"]["schema"] == 1 {
            &group.detail["sourceMinionWeaponCommand"]
        } else {
            &group.detail["sourceMinionCommands"]
        };
        if row["schema"] != 1
            || row["actor"] != command.actor_id
            || row["action"] != command.action_id
            || row["command"] != command.command_id
        {
            return None;
        }
        let owner = &group.detail["sourceMinionActors"]["actors"][&command.actor_id];
        if owner["grant"] != row["grant"] {
            return None;
        }
        (&owner["source"], command.effective_rank)
    };
    let mut actions = actor["actions"]
        .as_array()?
        .iter()
        .filter(|a| a["id"] == command.action_id);
    let selected = actions.next()?;
    if actions.next().is_some() {
        return None;
    }
    if group.granted_owner.is_some()
        && &group.detail["sourceGrantedCommand"]["actionSource"] != selected
    {
        return None;
    }
    Some((actor, rank, selected))
}

/// A group link must also be eligible for the exact command action.
/// Complex type expressions are not assumed to be eligible. Report the
/// omission instead of silently inheriting a basic attack's conditions.
fn command_link_effects(
    c: &builds::drafts::Catalog<'_>,
    group: &GroupInput,
    selected: &Value,
    rank: u64,
) -> Effects {
    let Some(links) = &group.links else {
        return effects(c, group, Some(rank));
    };
    let mut result = Effects::default();
    let mut scoped = group.clone();
    let mut direct = Vec::new();
    let tags = selected["types"].as_array();
    for id in links {
        let mut one = group.clone();
        one.links = Some(vec![id.clone()]);
        let relevant = effects(c, &one, Some(rank));
        if relevant.is_empty() {
            continue;
        }
        let eligible = c.support_detail(id).is_some_and(|detail| {
            let Some(rows) = detail["effects"].as_array() else {
                return false;
            };
            let mut rows = rows.iter().filter(|r| r["supportRules"].is_object());
            let Some(row) = rows.next() else {
                return false;
            };
            if rows.next().is_some() || detail.get("sourceRequirements").is_none() {
                return false;
            }
            let rule = &row["supportRules"];
            let Some(tags) = tags else {
                return false;
            };
            let Some(allowed) = rule["allowed_types"].as_array() else {
                return false;
            };
            let exclude = rule.get("excluded_types").map(Value::as_array);
            rule["ignore_minion_types"] == false
                && allowed.iter().all(Value::is_string)
                && allowed.iter().any(|t| tags.contains(t))
                && exclude.is_none_or(|v| {
                    v.is_some_and(|v| {
                        v.iter().all(Value::is_string) && !v.iter().any(|t| tags.contains(t))
                    })
                })
        });
        if eligible {
            direct.push(id.clone());
        } else {
            result.unresolved.push(format!(
                "{id}: condition support inheritance to {} is not verified.",
                selected["id"].as_str().unwrap_or("command")
            ));
        }
    }
    scoped.links = Some(direct);
    result.merge(&effects(c, &scoped, Some(rank)));
    result
}

fn command_condition_hits(
    c: &builds::drafts::Catalog<'_>,
    group: &GroupInput,
    command: &calc::minion_commands::CurrentCommand,
    global: &Effects,
) -> Vec<Hit> {
    use calc::{
        conditions::{Condition, Metric, conditional::Fact},
        minion_commands::CommandDamageScope,
        skill_modifiers::DamageType,
    };
    let Some((actor, rank, selected)) = command_condition_source(group, command) else {
        return Vec::new();
    };
    // A weapon-only reference is not a real Explosive Demise hit unless
    // the selected ally satisfies its explicit current-Life and eligibility rules.
    if command
        .weapon_context
        .as_ref()
        .is_some_and(|c| c.ally_life_threshold.is_some() && c.eligible_ally != Some(true))
    {
        return Vec::new();
    }
    if actor["baseDefence"]["rankBases"][rank.to_string()]["actorLevel"]
        .as_u64()
        .is_none()
    {
        return Vec::new();
    }
    let linked = command_link_effects(c, group, selected, command.effective_rank);
    let tags = &selected["types"];
    let has = |tag: &str| tags.as_array().is_some_and(|a| a.iter().any(|v| v == tag));
    command
        .parts
        .iter()
        .filter_map(|part| {
            let scoped = part.scoped_hit.as_ref()?;
            let typed = scoped
                .damage_types
                .iter()
                .map(|(kind, bounds)| {
                    let kind = DamageType::ALL
                        .into_iter()
                        .find(|t| t.label().eq_ignore_ascii_case(kind))?;
                    Some(calc::damage::TypedDamage {
                        kind,
                        share_bps: None,
                        bounds: *bounds,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            let mut sets = selected["statSets"]
                .as_array()?
                .iter()
                .filter(|s| s["id"] == part.id);
            let set = sets.next()?;
            if sets.next().is_some() {
                return None;
            }
            // Start from wearer-wide minion effects, not the primary
            // attack's condition component; e.g. Ice Shard's intrinsic
            // freeze multiplier must never leak to a separate command.
            let mut local = global.clone();
            local.merge(&linked);
            local.merge(&current_basic_conditions(actor, selected, set, rank));
            local.finish();
            let mut facts = vec![Fact::MinionAction];
            if part.damage_scope == CommandDamageScope::Attack && has("Attack") {
                facts.push(Fact::Attack)
            }
            if part.damage_scope == CommandDamageScope::Spell && has("Spell") {
                facts.push(Fact::Spell)
            }
            if has("Fire") {
                facts.push(Fact::FireSkill)
            }
            if has("Projectile") {
                facts.push(Fact::Projectile)
            }
            let melee = part.damage_scope == CommandDamageScope::Attack && has("Melee");
            if melee {
                facts.push(Fact::Melee)
            }
            let normal = local.scenario(&facts).ok();
            let freeze = normal
                .as_ref()
                .filter(|e| !e.disabled.contains(&Condition::Freeze))
                .and_then(|e| {
                    typed.iter().find(|p| p.kind == DamageType::Cold).map(|p| {
                        p.bounds.map(|x| {
                            x * e
                                .modifier(Condition::Freeze, Metric::Buildup)
                                .map_or(1., |m| m.multiplier())
                        })
                    })
                });
            Some(Hit {
                action: format!("{} · {}", command.name, part.name),
                types: typed
                    .iter()
                    .map(|p| (p.kind.label().into(), p.bounds))
                    .collect(),
                rate: None,
                count: None,
                freeze_cold_input: freeze,
                roster_freeze_cold_input_per_second: None,
                condition_references: normal
                    .as_ref()
                    .map(|e| conditions::hit_references(e, &typed, true, melee))
                    .unwrap_or_default(),
                scenario: Some(conditions::scenario::HitInput {
                    parts: typed,
                    hit_basis: None,
                    effects: local,
                    action_facts: facts,
                    minion: true,
                    melee,
                    crit_chance: scoped.crit_chance,
                    crit_bonus: scoped.crit_bonus,
                    repeatable: None,
                }),
            })
        })
        .collect()
}
fn assemble(
    report: &mut Report,
    c: &builds::drafts::Catalog<'_>,
    groups: Vec<GroupInput>,
    damage: &[SkillReport],
) {
    for g in groups {
        let minion = g.granted_owner.is_some()
            || g.detail["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|v| v == "minion"));
        let linked = effects(c, &g, None);
        let matching = damage
            .iter()
            .filter(|r| r.group_id == g.id)
            .collect::<Vec<_>>();
        let mut group_rows = Vec::new();
        if matching.is_empty() {
            let actor = if minion { "minion" } else { "player / skill" };
            let mut effects = if minion {
                report.global.minion.clone()
            } else if calc::catalog_skill::evaluate(&g.detail, g.rank)
                .is_ok_and(|d| d.actions.iter().any(|a| a.has_type("Hit")))
            {
                report.global.player.clone()
            } else {
                Effects::default()
            };
            effects.merge(&linked);
            let mut actions = skill_actions(&g.detail, g.rank, &effects, !minion);
            if minion {
                actions.extend(minion_special_actions(&g, g.rank));
            }
            effects.finish();
            group_rows.push(Group {
                id: g.id.clone(),
                name: g.name.clone(),
                actor,
                effects,
                hits: vec![],
                actions,
                curse_trigger_sources: None,
                notes: vec![
                    "No independently verified per-action hit damage for this group.".into(),
                ],
            });
        } else {
            for r in matching {
                let checked_rank =
                    matches!(r.actor, Actor::Player | Actor::Minion).then_some(r.effective_level);
                let linked = effects(c, &g, checked_rank);
                let (actor, mut effects) = match r.actor {
                    Actor::Player => ("player", report.global.player.clone()),
                    Actor::Minion => ("minion", report.global.minion.clone()),
                    Actor::DemonMagus => ("demon magus", report.global.minion.clone()),
                    Actor::ProxyAction => ("proxy", Effects::default()),
                    Actor::TriggeredAction => ("triggered", Effects::default()),
                    Actor::CatalogEffect => ("catalog effect", Effects::default()),
                };
                let mut notes = Vec::new();
                let current_source = g.detail.get("sourceRequirements").is_some();
                let basic = (!current_source && r.actor == Actor::Minion && r.parts.len() == 1)
                    .then(|| basic_minion_action(&g.id, &r.parts[0].name))
                    .flatten();
                let current_basic =
                    (current_source && r.actor == Actor::Minion && r.parts.len() == 1)
                        .then(|| current_basic_action(&g.detail, &r.parts[0].name))
                        .flatten();
                let fixed_basic = g.detail["sourceMinionWeaponCommand"]["basicComponent"]["schema"]
                    == 1
                    && current_basic.is_some();
                let linked = if fixed_basic {
                    command_link_effects(
                        c,
                        &g,
                        current_basic.expect("checked fixed action").1,
                        r.effective_level,
                    )
                } else {
                    linked
                };
                let spectre = (!current_source
                    && r.actor == Actor::Minion
                    && g.id == builds::drafts::BIND_SPECTRE)
                    .then_some(g.bound_spectre.as_deref())
                    .flatten()
                    .and_then(|id| {
                        if let Some(action) = calc::spectre_basic::action_id(id) {
                            (r.parts.len() == 1
                                && r.parts[0].name == "Basic Attack"
                                && action == "MASExtraAttackDistance6")
                                .then_some((id, action, true))
                        } else {
                            calc::spectre_projectile::action_id(id)
                                .map(|action| (id, action, false))
                        }
                    });
                if let Some((actor, action, set)) = current_basic {
                    effects.merge(&current_basic_conditions(
                        actor,
                        action,
                        set,
                        r.effective_level,
                    ));
                    notes.push(format!(
                        "Exact owned current primary action: {} · {}.",
                        actor["nativeId"].as_str().unwrap_or(""),
                        action["id"].as_str().unwrap_or("")
                    ));
                } else if let Some((actor, action, _, intrinsic)) = basic {
                    if let Some(line) = intrinsic {
                        conditions::intrinsic(
                            &mut effects,
                            &format!("{actor} · {action} · pinned PoB2 v0.26.0"),
                            line,
                        );
                    }
                    notes.push(format!("Exact owned basic action: {actor} · {action}."));
                } else if let Some((actor, action, _)) = spectre {
                    notes.push(format!("Exact bound Spectre action: {actor} · {action}."));
                } else if r.actor == Actor::Minion {
                    notes.push("Heavy stun reference includes verified minion physical scaling; unidentified melee classification is not inferred.".into());
                }
                // Only attach a validated group's support modifiers to its
                // ordinary player or minion action. Nested, proxy and trigger
                // ownership needs exact action-link proof, not parent guessing.
                if matches!(r.actor, Actor::Player | Actor::Minion) {
                    effects.merge(&linked);
                } else if !linked.is_empty() {
                    notes.push("Action-specific support inheritance not verified; parent support totals not copied.".into());
                }
                let magus_child = (r.actor == Actor::DemonMagus)
                    .then(|| {
                        g.links
                            .as_deref()
                            .and_then(|ids| calc::minions::magus_child_id(ids, r))
                            .and_then(|id| c.skill_detail(id))
                    })
                    .flatten();
                let actor_detail = magus_child.as_ref().unwrap_or(&g.detail);
                let owned_magus = magus_child.is_some() && linked.is_empty();
                let owned_hit = matches!(r.actor, Actor::Player | Actor::Minion) || owned_magus;
                let minion_hit = matches!(r.actor, Actor::Minion | Actor::DemonMagus);
                let mut actions = if r.actor == Actor::DemonMagus && magus_child.is_none() {
                    vec![]
                } else {
                    skill_actions(
                        actor_detail,
                        r.effective_level,
                        &effects,
                        r.actor == Actor::Player || owned_magus,
                    )
                };
                if magus_child.is_some() {
                    notes.push("Exact socketed child action identified from the saved Demon Magus links; unverified parent condition-support inheritance is withheld.".into());
                }
                effects.finish();
                let mut hits: Vec<Hit> = r
                    .parts
                    .iter()
                    .filter(|p| {
                        p.kind != Basis::BaseReference
                            && !p.typed_damage.is_empty()
                            && p.timed_dot.is_none()
                    })
                    .map(|p| {
                        use calc::conditions::{Condition, Metric};
                        use conditions::conditional::Fact;
                        let exact =
                            calc::catalog_skill::evaluate(actor_detail, r.effective_level).ok();
                        let action = exact.as_ref().and_then(|data| {
                            let mut hit_actions = data.actions.iter().filter(|a| a.has_type("Hit"));
                            let first = hit_actions.next()?;
                            hit_actions.next().is_none().then_some(first)
                        });
                        // Exact current actor weapon category, not the broad
                        // attack skill type union that includes bows and melee.
                        let current_melee = current_basic.is_some_and(|(actor, _, _)| {
                            matches!(
                                actor["weaponType"].as_str(),
                                Some(
                                    "One Hand Mace"
                                        | "Two Hand Mace"
                                        | "One Hand Sword"
                                        | "Two Hand Sword"
                                        | "Quarterstaff"
                                        | "Spear"
                                        | "Claw"
                                        | "Dagger"
                                        | "One Hand Axe"
                                        | "Two Hand Axe"
                                )
                            )
                        });
                        let melee = current_melee
                            || basic.is_some_and(|(_, _, m, _)| m)
                            || spectre.is_some_and(|(_, _, m)| m)
                            || r.actor == Actor::Player
                                && action.is_some_and(|a| a.has_type("Melee"));
                        let mut facts = Vec::new();
                        if minion_hit {
                            facts.push(Fact::MinionAction);
                            if let Some((_, action, _)) = current_basic {
                                let types = &action["types"];
                                let has = |kind: &str| {
                                    types
                                        .as_array()
                                        .is_some_and(|a| a.iter().any(|v| v == kind))
                                };
                                if g.detail["sourceMinionBasic"]["attack"] == true
                                    || (fixed_basic && has("Attack"))
                                {
                                    facts.push(Fact::Attack);
                                    if fixed_basic && has("Projectile") {
                                        facts.push(Fact::Projectile);
                                    }
                                } else if has("Spell") {
                                    facts.push(Fact::Spell);
                                    if has("Projectile") {
                                        facts.push(Fact::Projectile);
                                    }
                                }
                            } else if basic
                                .is_some_and(|(_, id, _, _)| id == "FrostBoltSkeletonMageMinion")
                            {
                                facts.extend([Fact::Spell, Fact::Projectile]);
                            } else if melee
                                || basic.is_some_and(|(_, id, _, _)| id == "MinionMeleeBow")
                            {
                                facts.push(Fact::Attack);
                            }
                        }
                        if (r.actor == Actor::Player || owned_magus)
                            && let Some(a) = action
                        {
                            if a.activity == calc::catalog_skill::Activity::Attack {
                                facts.push(Fact::Attack);
                            }
                            if a.is_direct_player_spell() {
                                facts.push(Fact::Spell);
                            }
                            if a.has_type("Fire") {
                                facts.push(Fact::FireSkill);
                            }
                            if a.has_type("Projectile") {
                                facts.push(Fact::Projectile);
                            }
                        }
                        if melee {
                            facts.push(Fact::Melee);
                        }
                        // Exact component identity only: never apply an alternate
                        // command, ground effect or stat-set to every hit.
                        let hit_effects = if !owned_hit {
                            None
                        } else if fixed_basic || actions.iter().all(|a| !a.changes_hit_conditions) {
                            Some(&effects)
                        } else {
                            let mut candidates = actions.iter().filter(|a| {
                                a.merged
                                    && action.is_some_and(|x| {
                                        x.id == a.id
                                            && (a.component == p.name
                                                || (a.component == "Always" && a.name == p.name)
                                                // If the exact skill has one hit action, one stat
                                                // set and one modeled part, its descriptive part
                                                // label need not match the catalog stat-set ID.
                                                || (r.parts.len() == 1 && x.components.len() <= 1))
                                    })
                            });
                            let first = candidates.next();
                            if candidates.next().is_none() {
                                first.map(|a| &a.effects)
                            } else {
                                None
                            }
                        };
                        let normal = hit_effects.and_then(|e| e.scenario(&facts).ok());
                        let cold = p
                            .typed_damage
                            .iter()
                            .find(|t| t.kind == calc::skill_modifiers::DamageType::Cold)
                            .map(|t| t.bounds);
                        let freeze_cold_input = normal
                            .as_ref()
                            .filter(|e| !e.disabled.contains(&Condition::Freeze))
                            .and_then(|e| {
                                cold.map(|bounds| {
                                    bounds.map(|x| {
                                        x * e
                                            .modifier(Condition::Freeze, Metric::Buildup)
                                            .map_or(1., |m| m.multiplier())
                                    })
                                })
                            });
                        let roster_freeze_cold_input_per_second = if minion_hit
                            && p.dps_kind == Some(calc::damage::DpsKind::PerMinionAction)
                        {
                            freeze_cold_input
                                .zip(p.rate)
                                .zip(r.count)
                                .map(|((v, rate), count)| v.map(|x| x * rate * count as f64))
                        } else {
                            None
                        };
                        let scenario = hit_effects.map(|e| conditions::scenario::HitInput {
                            parts: p.typed_damage.clone(),
                            hit_basis: if r.actor == Actor::Player {
                                p.hit_basis.clone()
                            } else {
                                None
                            },
                            effects: e.clone(),
                            action_facts: facts,
                            minion: minion_hit,
                            melee,
                            crit_chance: p.crit_chance,
                            crit_bonus: p.crit_bonus,
                            repeatable: if minion_hit
                                && p.dps_kind == Some(calc::damage::DpsKind::PerMinionAction)
                            {
                                p.rate.zip(r.count.and_then(|n| u32::try_from(n).ok()))
                            } else if r.actor == Actor::Player
                                && p.dps_kind == Some(calc::damage::DpsKind::Tooltip)
                                && r.parts.len() == 1
                            {
                                p.rate.map(|rate| (rate, 1))
                            } else {
                                None
                            },
                        });
                        Hit {
                            scenario,
                            action: p.name.clone(),
                            types: p
                                .typed_damage
                                .iter()
                                .map(|t| (t.kind.label().into(), t.bounds))
                                .collect(),
                            rate: p.rate,
                            count: r.count,
                            freeze_cold_input,
                            roster_freeze_cold_input_per_second,
                            condition_references: normal
                                .as_ref()
                                .map(|e| {
                                    conditions::hit_references(
                                        e,
                                        &p.typed_damage,
                                        minion_hit,
                                        melee,
                                    )
                                })
                                .unwrap_or_default(),
                        }
                    })
                    .collect();
                if r.actor == Actor::Minion {
                    actions.extend(minion_special_actions(&g, r.effective_level));
                    if let Some(command) = &r.minion_command {
                        let command_hits =
                            command_condition_hits(c, &g, command, &report.global.minion);
                        if !command_hits.is_empty() {
                            hits.extend(command_hits);
                            notes.push("Separate landed command components: no automatic use rate, active count, condition consumption or target uptime inferred.".into());
                        }
                        if command.parts.iter().any(|p| p.requires_freeze) {
                            notes.push("Freeze-consuming explosion reference requires a Frozen enemy; not an unconditional hit.".into());
                        }
                        if command.weapon_context.as_ref().is_some_and(|w| {
                            w.ally_life_threshold.is_some() && w.eligible_ally != Some(true)
                        }) {
                            notes.push("Explosive Demise needs a verified eligible ally; no condition-hit damage inferred from the weapon-only reference.".into());
                        }
                        notes.extend(command.actor_effects.iter().cloned());
                    }
                }
                group_rows.push(Group {
                    id: g.id.clone(),
                    name: r.name.clone(),
                    actor,
                    effects,
                    hits,
                    notes,
                    actions,
                    curse_trigger_sources: None,
                });
            }
        }
        // This is source evidence for one direct parent, never a proxy's
        // or a trigger child's hit. Refuse ambiguous multiple parent rows.
        let mut parents = group_rows
            .iter_mut()
            .filter(|row| matches!(row.actor, "player" | "player / skill" | "catalog effect"));
        if let Some(parent) = parents.next()
            && parents.next().is_none()
        {
            parent.curse_trigger_sources = linked_curse_sources(c, &g);
        }
        report.groups.extend(group_rows);
    }
}
pub fn snapshot(data: &Value, release: &Path) -> Result<Report, Box<dyn std::error::Error>> {
    let fixture = builds::socket_projection::evaluate(data)?.fixture;
    snapshot_projected(&fixture, release)
}
pub fn snapshot_with_options(
    data: &Value,
    release: &Path,
    options: calc::minions::MinionOptions,
) -> Result<Report, Box<dyn std::error::Error>> {
    let fixture = builds::socket_projection::evaluate(data)?.fixture;
    snapshot_projected_with_options(&fixture, release, options)
}
pub fn snapshot_projected(
    fixture: &Value,
    release: &Path,
) -> Result<Report, Box<dyn std::error::Error>> {
    snapshot_projected_with_options(fixture, release, Default::default())
}
pub fn snapshot_projected_with_options(
    fixture: &Value,
    release: &Path,
    options: calc::minions::MinionOptions,
) -> Result<Report, Box<dyn std::error::Error>> {
    crate::skills::validate_minion_rage(release, options.minion_base_rage)?;
    crate::skills::validate_ice_armour_reference(release, options.ice_armour_recipient_hit)?;
    let items = crate::skills::planned_snapshot_skill_equipment(fixture)?;
    let reports = crate::skills::evaluate_snapshot_groups(fixture, release, options);
    snapshot_with_equipment(
        fixture,
        release,
        &items,
        calc::skill_system::GearContext::from_recorded(&items),
        &reports,
    )
}
/// Explicit alternate saved set. Each selected row must match either a
/// shared row independently verified against the complete original snapshot
/// or an exact native workspace item projection for Set II. Empty alternate
/// weapon slots remain empty. Never copy Set I hit or rank reports.
pub fn snapshot_selected(
    model: &Value,
    selected: &Value,
    workspace: Option<&builds::drafts::Workspace>,
    release: &Path,
) -> Result<Report, Box<dyn std::error::Error>> {
    snapshot_selected_with_options(model, selected, workspace, release, Default::default())
}
pub fn snapshot_selected_with_options(
    model: &Value,
    selected: &Value,
    workspace: Option<&builds::drafts::Workspace>,
    release: &Path,
    options: calc::minions::MinionOptions,
) -> Result<Report, Box<dyn std::error::Error>> {
    crate::skills::validate_minion_rage(release, options.minion_base_rage)?;
    crate::skills::validate_ice_armour_reference(release, options.ice_armour_recipient_hit)?;
    let fixture = builds::socket_projection::evaluate(model)?.fixture;
    let shared = crate::skills::planned_snapshot_skill_equipment(&fixture)?;
    let original = builds::reference_equipment::planned(model);
    let normalized = builds::reference_equipment::planned(&fixture);
    let native = workspace
        .map(|w| {
            let mut w = w.clone();
            w.weapon_view = 2;
            w.calculation_items(release)
        })
        .unwrap_or_default();
    let mut rows = Vec::new();
    for (slot, value) in selected
        .as_object()
        .ok_or("Missing explicit alternate equipment rows")?
    {
        let mut row = value.clone();
        row["slot"] = json!(slot);
        // Only non-weapon rows may be inherited across sets, and only when
        // the independently selected record agrees byte-for-byte.
        if slot != "main" && slot != "off" && (original[slot] == row || normalized[slot] == row) {
            rows.push(
                shared
                    .iter()
                    .find(|r| r["slot"] == *slot)
                    .ok_or("Unverified shared armour record")?
                    .clone(),
            );
        } else if let Some(item) = native.iter().find(|r| r["slot"] == *slot && **r == row) {
            rows.push(item.clone());
        } else {
            return Err(format!(
                "Set II equipment row {slot} lacks exact selected-source provenance"
            )
            .into());
        }
    }
    let gear = calc::skill_system::GearContext::from_selected_set(
        calc::skill_system::ActiveWeaponSet::II,
        &rows,
    );
    let reports = crate::skills::catalog_groups_projected(&fixture, vec![], release, options, gear);
    let mut report = snapshot_with_equipment(&fixture, release, &rows, gear, &reports)?;
    report.notes.push("Explicit Weapon Set II; empty weapon slots and exact shared item records retained; no Set I weapon or hit assumptions.".into());
    Ok(report)
}
fn snapshot_with_equipment(
    fixture: &Value,
    release: &Path,
    items: &[Value],
    gear: calc::skill_system::GearContext<'_>,
    reports: &[SkillReport],
) -> Result<Report, Box<dyn std::error::Error>> {
    let c = builds::drafts::Catalog::new(release);
    let mut report = Report::default();
    conditions::equipment(&mut report.global, items);
    let mut seen = std::collections::BTreeSet::new();
    for row in fixture["tree"]
        .as_array()
        .ok_or("Missing exact allocated tree")?
    {
        let id = row["id"].as_str().ok_or("Missing passive ID")?;
        if !seen.insert(id) {
            return Err("Duplicate passive ID in snapshot".into());
        }
        let name = format!("{} · #{}", row["name"].as_str().unwrap_or(id), id);
        for l in row["stats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            conditions::passive(
                &mut report.global,
                &name,
                &crate::game_text::clean_game_text(l),
            );
        }
    }
    let mut groups = Vec::new();
    for row in fixture["gems"].as_array().ok_or("Missing skill groups")? {
        if matches!(
            crate::skills::snapshot_grant_ownership(row, release, gear),
            crate::skills::GrantOwnership::Unresolved
                | crate::skills::GrantOwnership::ReferenceOnlyTriggered
        ) {
            report.notes.push(format!("{}: item-granted skill ownership or recorded rank for this equipment set is unverified.",row["name"].as_str().unwrap_or("Skill")));
            continue;
        }

        let (Some(id), Some(level)) = (row["id"].as_str(), row["lv"].as_u64()) else {
            continue;
        };
        if builds::drafts::granted_command::is_grant(id, &c) {
            continue;
        }

        let links = row["links"].as_array().and_then(|links| {
            links
                .iter()
                .filter(|v| !v.is_null())
                .map(|v| v["id"].as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        });
        let verified = links.filter(|ids| {
            // Magus sockets contain active spell gems as well as supports.
            // The ordinary support-only validator correctly refuses these;
            // require instead the checked child damage reports to attest every
            // saved child and every identity to be present in the catalog.
            if id == "Metadata/Items/Gems/SkillGemDemonMagus" {
                let modeled = reports
                    .iter()
                    .filter(|r| r.group_id == id && r.actor == Actor::DemonMagus)
                    .collect::<Vec<_>>();
                let children = ids
                    .iter()
                    .filter(|id| c.skill_detail(id).is_some())
                    .collect::<Vec<_>>();
                if !modeled.is_empty()
                    && modeled.len() == children.len()
                    && ids
                        .iter()
                        .all(|id| c.skill_detail(id).is_some() || c.support_detail(id).is_some())
                    && modeled
                        .iter()
                        .all(|r| calc::minions::magus_child_id(ids, r).is_some())
                {
                    return true;
                }
            }
            loadout::Draft::from_json(
                &json!({"schema":1,"gear":{},"skills":[{"gem":id,"supports":ids}]}),
                &c,
            )
            .ok()
            .and_then(|d| d.validate(&c).ok())
            .is_some_and(|d| d.is_empty())
        });
        if let Some(mut g) = group(&c, id, level, verified) {
            player_rank(&mut g, &c, gear);
            groups.push(g);
        }
    }
    if let (Some(class), Some(asc), Some(level)) = (
        fixture["character_class"].as_str(),
        fixture["ascendancy"].as_str(),
        fixture["level"].as_u64(),
    ) && c.granted_command_gem_ids().is_ok_and(|ids| !ids.is_empty())
        && let Ok(tree) = catalog::tree_for(release, class, Some(asc))
        && let Ok(graph) = passives::RouteGraph::with_ascendancy(&tree, class, asc)
        && let Ok(route) = graph.seed_snapshot(&fixture["tree"])
    {
        let ids = |id: &str| {
            let mut rows = fixture["gems"].as_array()?.iter().filter(|g| g["id"] == id);
            let Some(group) = rows.next() else {
                return Some(Vec::new());
            };
            if rows.next().is_some() || group["origin"].as_str().is_some_and(|o| o != "ascendancy")
            {
                return None;
            }
            crate::skills::snapshot_support_ids(group, id, &c)
        };
        for grant in builds::drafts::granted_command::GrantedCommand::allocated_on_graph(
            &tree, &graph, &route, &c,
        ) {
            if let Some(g) = granted_condition_group(&grant, level, &c, gear, &ids) {
                groups.push(g)
            }
        }
    }
    assemble(&mut report, &c, groups, reports);
    Ok(report)
}
pub fn workspace(
    w: &builds::drafts::Workspace,
    release: &Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
) -> Result<Report, Box<dyn std::error::Error>> {
    workspace_with_campaign(w, release, class, ascendancy, route, None)
}

pub fn workspace_with_campaign(
    w: &builds::drafts::Workspace,
    release: &Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    campaign: Option<&Value>,
) -> Result<Report, Box<dyn std::error::Error>> {
    workspace_with_campaign_and_options(
        w,
        release,
        class,
        ascendancy,
        route,
        campaign,
        Default::default(),
    )
}
pub fn workspace_with_campaign_and_options(
    w: &builds::drafts::Workspace,
    release: &Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    campaign: Option<&Value>,
    options: calc::minions::MinionOptions,
) -> Result<Report, Box<dyn std::error::Error>> {
    use builds::drafts::{Catalog, skill_slots::SlotState};
    let c = Catalog::new(release);
    let tree = catalog::tree_for(release, class, Some(ascendancy))?;
    let graph =
        passives::RouteGraph::with_ascendancy(&tree, class, ascendancy).map_err(|e| e.note())?;
    let saved = route
        .map(passives::RouteState::from_json)
        .transpose()?
        .unwrap_or_default();
    graph.validate(&saved).map_err(|e| e.note())?;
    let weapon_graph = w
        .weapon_scope
        .as_ref()
        .map(|_| builds::drafts::scoped_weapon_graph(release, &tree, class, w.jewels.as_ref()))
        .transpose()?;
    let active = crate::saved_calculation::active_passives(w, &saved, weapon_graph.as_ref())?;
    let gear = crate::workspace_equipment::project(w, release, &tree, &active)?;
    let mut report = Report::default();
    conditions::equipment(&mut report.global, gear.wearer_rows());
    if let Some(note) = gear.ownership_note() {
        report.notes.push(note.into());
    }
    let projection = crate::saved_calculation::effective_passives(
        w,
        release,
        &tree,
        weapon_graph.as_ref(),
        &active,
        None,
    )?;
    for node in &projection.nodes {
        for line in &node.stats {
            conditions::passive(
                &mut report.global,
                &format!("{} · #{}", node.name, node.id),
                line,
            );
        }
    }
    for effect in &projection.jewels {
        for line in &effect.source.stats {
            conditions::passive(&mut report.global, &effect.source.name, line);
        }
    }
    let diagnostics = w.loadout.validate(&c)?;
    let slots = w.skill_slots(&c);
    let mut groups = Vec::new();
    for (i, g) in w.loadout.groups().iter().enumerate() {
        if slots.rows.get(i) != Some(&SlotState::Equipped) {
            continue;
        }
        let Some(level) = g
            .level()
            .filter(|n| c.planned_gem_minimum(g.gem()).is_none_or(|m| *n >= m))
        else {
            report
                .notes
                .push(format!("{}: no verified saved gem level.", g.gem()));
            continue;
        };
        let verified = (!diagnostics.iter().any(|e| e.group == i)).then(|| g.supports().to_vec());
        if let Some(mut g) = group(&c, g.gem(), u64::from(level), verified) {
            player_rank(&mut g, &c, gear.context());
            if g.id == builds::drafts::BIND_SPECTRE {
                g.bound_spectre = w.bound_spectre().map(str::to_owned);
            }
            groups.push(g);
        }
    }
    for grant in w.item_grant_views(w.weapon_view, &c) {
        if let Some(rank) = grant.rank.filter(|_| grant.unique_action) {
            if let Some(g) = group(
                &c,
                &grant.owner.skill_id,
                u64::from(rank),
                Some(grant.supports.clone()),
            ) {
                groups.push(g);
            }
        } else {
            report.notes.push(format!(
                "{} / {}: no unique recorded item-grant rank in the selected weapon set.",
                grant.item_name, grant.skill_name
            ));
        }
    }
    let reports = crate::skills::evaluate_workspace_groups_with_campaign(
        w, release, class, ascendancy, route, campaign, options,
    )?;
    if reports
        .iter()
        .any(|r| r.group_id == crate::ascendancy_grants::HOUND_GEM)
        && let Some(base) = w.level.and_then(|n| {
            calc::minions::infernal_hound_grant_level_for(
                &c.skill_detail(crate::ascendancy_grants::HOUND_GEM)?,
                u64::from(n),
            )
        })
        && let Some(granted) = group(
            &c,
            crate::ascendancy_grants::HOUND_GEM,
            base,
            Some(
                w.hound_group_index()
                    .map_or_else(Vec::new, |i| w.loadout.groups()[i].supports().to_vec()),
            ),
        )
    {
        groups.push(granted);
    }
    if let Some(level) = w.level {
        let ids = |id: &str| {
            let mut rows = w
                .loadout
                .groups()
                .iter()
                .enumerate()
                .filter(|(_, g)| g.gem() == id);
            let Some((index, g)) = rows.next() else {
                return Some(Vec::new());
            };
            if rows.next().is_some() || diagnostics.iter().any(|d| d.group == index) {
                return None;
            }
            Some(g.supports().to_vec())
        };
        for grant in builds::drafts::granted_command::GrantedCommand::allocated_on_graph(
            &tree, &graph, &saved, &c,
        ) {
            if let Some(g) =
                granted_condition_group(&grant, u64::from(level), &c, gear.context(), &ids)
            {
                groups.push(g)
            }
        }
    }
    assemble(&mut report, &c, groups, &reports);
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    use calc::conditions::{Condition, Metric};
    #[test]
    #[ignore = "requires actual independently activated source v14"]
    fn current_ordinary_command_conditions_and_mana_use_exact_shared_action() {
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.level = Some(90);
        for (i, gem) in ["SkeletalBrute", "SkeletalSniper", "SkeletalArsonist"]
            .into_iter()
            .enumerate()
        {
            let id = format!("Metadata/Items/Gems/SkillGem{gem}");
            w.place_skill(i, &id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let brute_id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        let sniper_id = "Metadata/Items/Gems/SkillGemSkeletalSniper";
        let arsonist_id = "Metadata/Items/Gems/SkillGemSkeletalArsonist";
        w.loadout = w
            .loadout
            .add_support(0, "Metadata/Items/Gems/SupportGemGlaciation", &c)
            .unwrap();
        w.loadout = w
            .loadout
            .add_support(1, "Metadata/Items/Gems/SupportGemPinTwo", &c)
            .unwrap();
        let skills =
            crate::skills::evaluate_workspace_groups(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let command = |id| {
            skills
                .iter()
                .find(|r| r.group_id == id)
                .unwrap()
                .minion_command
                .as_ref()
                .unwrap()
        };
        let report = workspace(&w, &release, "Witch", "Infernalist", None).unwrap();
        let group = |id| report.groups.iter().find(|g| g.id == id).unwrap();
        let brute = command(brute_id);
        assert_eq!(
            (brute.base_mana, brute.mana_after_links),
            (Some(83.), Some(99.))
        );
        let brute_hits = &group(brute_id).hits;
        let cold = brute_hits
            .iter()
            .find(|h| h.action.contains("Shattering Roar"))
            .expect("Freeze-consuming command component");
        assert_eq!(
            cold.types,
            vec![(
                "Cold".into(),
                brute.parts[0].scoped_hit.as_ref().unwrap().hit_range
            )]
        );
        assert_eq!(cold.freeze_cold_input, Some([489., 733.5]));
        assert!(cold.rate.is_none() && cold.count.is_none());
        assert!(
            cold.scenario
                .as_ref()
                .unwrap()
                .action_facts
                .contains(&calc::conditions::conditional::Fact::MinionAction)
        );
        assert!(
            group(brute_id)
                .notes
                .iter()
                .any(|n| n.contains("requires a Frozen enemy"))
        );
        let sniper = command(sniper_id);
        assert_eq!(
            (sniper.base_mana, sniper.mana_after_links),
            (Some(85.), Some(110.))
        );
        let hits = &group(sniper_id).hits;
        for component in &sniper.parts {
            let h = hits
                .iter()
                .find(|h| h.action.ends_with(&component.name))
                .expect("exact command component");
            assert!(h.rate.is_none() && h.count.is_none());
            assert_eq!(
                h.types[0].1,
                component.scoped_hit.as_ref().unwrap().hit_range
            );
        }
        assert!(
            hits.iter()
                .find(|h| h.action.ends_with("Impact"))
                .unwrap()
                .condition_references
                .iter()
                .any(|r| r.condition == Condition::Pin && r.range[1] > 0.)
        );
        assert!(
            group(arsonist_id)
                .hits
                .iter()
                .all(|h| !h.action.contains("Explosive Demise"))
        );
        assert!(
            group(arsonist_id)
                .notes
                .iter()
                .any(|n| n.contains("eligible ally"))
        );
        let options = calc::minions::MinionOptions {
            command_ally: Some(calc::minion_commands::CommandAlly {
                maximum_life: 1200,
                current_life: 999,
                quality: 20,
                eligible_damageable_untargeted_minion: true,
            }),
            ..Default::default()
        };
        let report = workspace_with_campaign_and_options(
            &w,
            &release,
            "Witch",
            "Infernalist",
            None,
            None,
            options,
        )
        .unwrap();
        let hit = report
            .groups
            .iter()
            .find(|g| g.id == arsonist_id)
            .unwrap()
            .hits
            .iter()
            .find(|h| h.action.contains("Explosive Demise"))
            .expect("explicit ally command");
        assert_eq!(hit.types, vec![("Fire".into(), [441., 699.])]);
        assert!(hit.rate.is_none() && hit.count.is_none());
    }

    #[test]
    fn current_actor_condition_uses_exact_invariant_or_exact_rank_not_first_tooltip() {
        let set = json!({"static":{"stats":[
          {"id":"freeze","type":"constant","value":70},
          {"id":"stun","type":"additional","value":20}
        ],"stat_text":{"freeze":"70% more Freeze Buildup","stun":"20% more Stun Buildup"}},
        "perLevel":{"1":{"actor_level":1.0,"stats":[null,{"value":20}]},
                    "2":{"actor_level":40.0,"stats":[null,{"value":90}],"stat_text":{"stun":"90% more Stun Buildup"}}}});
        let at = current_condition_component(&set, 40, "exact source");
        assert_eq!(
            at.modifier(Condition::Freeze, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.7
        );
        assert_eq!(
            at.modifier(Condition::Stun, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.9
        );
        let unknown = current_condition_component(&set, 41, "exact source");
        assert!(unknown.modifier(Condition::Stun, Metric::Buildup).is_none());
        assert_eq!(
            unknown
                .modifier(Condition::Freeze, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.7
        );
    }

    #[test]
    #[ignore = "requires independently activated current actor-source v10 fixture"]
    fn current_actor_conditions_apply_to_shared_saved_primary_hits() {
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        for (slot, id) in ["SkeletalBrute", "SkeletalFrostMage", "SkeletalStormMage"]
            .iter()
            .enumerate()
        {
            let id = format!("Metadata/Items/Gems/SkillGem{id}");
            w.place_skill(slot, &id, &c).unwrap();
            w.set_planned_gem_level(slot, Some(20), &c).unwrap();
            w.record_reservation(1, &id, Some(2), &c).unwrap();
        }
        for support in ["SupportGemElementalArmy", "SupportGemFeedingFrenzyTwo"] {
            let id = format!("Metadata/Items/Gems/{support}");
            w.loadout = w.loadout.add_support(1, &id, &c).unwrap();
        }
        let skills =
            crate::skills::evaluate_workspace_groups(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let defence = |name| {
            skills
                .iter()
                .find(|r| r.name == name)
                .unwrap()
                .minion_defences
                .as_ref()
                .unwrap()
        };
        let brute = defence("Skeletal Brute");
        assert_eq!(brute.monster_level, Some(40));
        assert_eq!(brute.max_life, Some(2988.));
        assert_eq!(brute.armour, Some(293.));
        assert_eq!(brute.damage_taken_multiplier, 1.);
        let frost = defence("Skeletal Frost Mage");
        assert_eq!(frost.max_life, Some(1121.));
        assert_eq!(frost.energy_shield, Some(198.));
        let cold = &frost.resistances.as_ref().unwrap()[1];
        assert_eq!((cold.base, cold.uncapped, cold.effective), (50., 80., 75.));
        assert_eq!(frost.damage_taken_multiplier, 1.3);
        assert!(frost.life_regen_per_second.is_none());
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(release.join("manifest.json")).unwrap()).unwrap();
        if matches!(
            manifest["engine_contract"].as_str(),
            Some(
                "source-calculator-contract-v4"
                    | "source-calculator-contract-v5"
                    | "source-calculator-contract-v6"
                    | "source-calculator-contract-v7"
                    | "source-calculator-contract-v8"
                    | "source-calculator-contract-v9"
                    | "source-calculator-contract-v10"
                    | "source-calculator-contract-v11"
                    | "source-calculator-contract-v12"
                    | "source-calculator-contract-v13"
                    | "source-calculator-contract-v14"
            )
        ) {
            assert!(
                c.skill_detail("Metadata/Items/Gems/SkillGemSkeletalBrute")
                    .unwrap()
                    .get("sourceMinionCommands")
                    .is_some()
            );

            let brute = skills.iter().find(|r| r.name == "Skeletal Brute").unwrap();
            let command = brute.minion_command.as_ref().unwrap();
            assert_eq!(command.action_id, "ShatteringRoarSkeletalBruteMinion");
            assert_eq!(command.parts[0].hit_range, [326., 489.]);
            assert!(command.parts[0].requires_freeze);
            assert_eq!(command.child_cooldown_ms, Some(3000.));
            assert_eq!(brute.minion_roster_dps().unwrap().count, 2);
            let mut ranked = w.clone();
            ranked.loadout = ranked
                .loadout
                .add_support(0, "Metadata/Items/Gems/SupportGemMinionMastery", &c)
                .unwrap();
            let ranked_reports = crate::skills::evaluate_workspace_groups(
                &ranked,
                &release,
                "Witch",
                "Infernalist",
                None,
            )
            .unwrap();
            let ranked_brute = ranked_reports
                .iter()
                .find(|r| r.name == "Skeletal Brute")
                .unwrap();
            assert_eq!(ranked_brute.effective_level, 21);
            assert_eq!(
                ranked_brute.minion_command.as_ref().unwrap().effective_rank,
                21
            );
            assert_eq!(
                ranked_brute.minion_command.as_ref().unwrap().parts[0].hit_range,
                [370., 556.]
            );
            assert_eq!(ranked_brute.parts.len(), 1);
            assert_eq!(ranked_brute.minion_roster_dps().unwrap().count, 2);
            use calc::minion_commands::CommandDamageScope;
            let part = &ranked_brute.minion_command.as_ref().unwrap().parts[0];
            assert_eq!(part.damage_scope, CommandDamageScope::Secondary);
            assert_eq!(part.base_crit_chance, Some(12.));
            assert_eq!(part.scoped_hit.as_ref().unwrap().hit_range, [370., 556.]);
            ranked.loadout = ranked
                .loadout
                .add_support(0, "Metadata/Items/Gems/SupportGemFeedingFrenzyTwo", &c)
                .unwrap();
            let fed_reports = crate::skills::evaluate_workspace_groups(
                &ranked,
                &release,
                "Witch",
                "Infernalist",
                None,
            )
            .unwrap();
            let fed = fed_reports
                .iter()
                .find(|r| r.name == "Skeletal Brute")
                .unwrap();
            let part = &fed.minion_command.as_ref().unwrap().parts[0];
            let scoped = part.scoped_hit.as_ref().unwrap();
            assert!((scoped.hit_range[0] - 499.5).abs() < 1e-8);
            assert!((scoped.hit_range[1] - 750.6).abs() < 1e-8);
            if matches!(
                manifest["engine_contract"].as_str(),
                Some(
                    "source-calculator-contract-v5"
                        | "source-calculator-contract-v6"
                        | "source-calculator-contract-v7"
                        | "source-calculator-contract-v8"
                        | "source-calculator-contract-v9"
                        | "source-calculator-contract-v10"
                        | "source-calculator-contract-v11"
                        | "source-calculator-contract-v12"
                        | "source-calculator-contract-v13"
                        | "source-calculator-contract-v14"
                )
            ) {
                assert_eq!(scoped.crit_bonus, Some(100.));
                assert!((scoped.crit_weighted_average.unwrap() - 700.056).abs() < 1e-8);
            } else {
                assert!(scoped.crit_weighted_average.is_none());
            }
            ranked.loadout = ranked
                .loadout
                .add_support(0, "Metadata/Items/Gems/SupportGemBrutalityThree", &c)
                .unwrap();
            let constrained = crate::skills::evaluate_workspace_groups(
                &ranked,
                &release,
                "Witch",
                "Infernalist",
                None,
            )
            .unwrap();
            let part = &constrained
                .iter()
                .find(|r| r.name == "Skeletal Brute")
                .unwrap()
                .minion_command
                .as_ref()
                .unwrap()
                .parts[0];
            assert_eq!(part.scoped_hit.as_ref().unwrap().hit_range, [0., 0.]);
            assert_eq!(part.hit_range, [370., 556.]);
            let id = "Metadata/Items/Gems/SkillGemSkeletalSniper";
            let detail = c.skill_detail(id).unwrap();
            let command = calc::minion_commands::current_command(&detail, 20).unwrap();
            let impact = command.parts.iter().find(|p| p.name == "Impact").unwrap();
            assert!((impact.hit_range[0] - 131.2).abs() < 1e-8);
            assert!((impact.hit_range[1] - 243.2).abs() < 1e-8);
            let explosion = command
                .parts
                .iter()
                .find(|p| p.name == "Explosion")
                .unwrap();
            assert_eq!(explosion.element, "fire");
            assert!((explosion.hit_range[0] - 1033.2).abs() < 1e-8);
            assert!((explosion.hit_range[1] - 1915.2).abs() < 1e-8);
            assert!(command.parts.iter().all(|p| p.name != "Gas Cloud"));
            for (id, name, element, bounds, cooldown, uses) in [
                (
                    "Metadata/Items/Gem/SkillGemAscendancyCorpseBeetles",
                    "Sandblast",
                    "physical",
                    [489., 734.],
                    None,
                    None,
                ),
                (
                    "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound",
                    "Instability",
                    "fire",
                    [1632., 2447.],
                    None,
                    None,
                ),
                (
                    "Metadata/Items/Gems/SkillGemSkeletalStormMage",
                    "Death Storm",
                    "lightning",
                    [551., 3121.],
                    Some(5000.),
                    Some(1),
                ),
            ] {
                let detail = c.skill_detail(id).unwrap();
                let command = calc::minion_commands::current_command(&detail, 20).unwrap();
                assert_eq!(command.name, name);
                assert_eq!(command.parts[0].element, element);
                assert_eq!(command.parts[0].hit_range, bounds);
                assert_eq!(command.child_cooldown_ms, cooldown);
                assert_eq!(command.child_stored_uses, uses);
                if name == "Instability" {
                    assert_eq!(command.base_mana, Some(8.));
                }
            }
            let storm = skills
                .iter()
                .find(|r| r.name == "Skeletal Storm Mage")
                .unwrap();
            assert_eq!(
                storm.minion_command.as_ref().unwrap().parts[0].hit_range,
                [551., 3121.]
            );
        }
        let report = workspace(&w, &release, "Witch", "Infernalist", None).unwrap();
        for (name, condition, metric, expected) in [
            ("Skeletal Brute", Condition::Stun, Metric::Buildup, 1.5),
            (
                "Skeletal Frost Mage",
                Condition::Freeze,
                Metric::Buildup,
                2.,
            ),
            ("Skeletal Storm Mage", Condition::Shock, Metric::Chance, 2.),
        ] {
            let g = report.groups.iter().find(|g| g.name == name).unwrap();
            assert_eq!(
                g.effects.modifier(condition, metric).unwrap().multiplier(),
                expected,
                "{name}"
            );
            assert!(
                g.notes
                    .iter()
                    .any(|n| n.contains("Exact owned current primary action"))
            );
            assert!(!g.hits.is_empty());
        }
    }

    #[test]
    fn exact_catalog_cloud_necrotic_is_not_an_ordinary_hit_application() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        for id in [
            "Metadata/Items/Gem/SkillGemGasArrow",
            "Metadata/Items/Gem/SkillGemGasGrenade",
            "Metadata/Items/Gems/SkillGemCorpseCloud",
            "Metadata/Items/Gems/SkillGemPestilentVolley",
        ] {
            let d = c.skill_detail(id).unwrap();
            let a = skill_actions(&d, 20, &Effects::default(), true);
            assert!(
                a.iter().any(|a| a
                    .effects
                    .applications
                    .iter()
                    .any(|e| e.condition == Condition::NecroticPoison
                        && e.event == conditions::application::Event::SkillEffect
                        && e.chance_percent.is_none())),
                "{id}"
            );
            assert!(
                a.iter().all(|a| a
                    .effects
                    .applications
                    .iter()
                    .all(|e| e.condition != Condition::Poison
                        || e.event != conditions::application::Event::Hit)),
                "{id}"
            );
        }
    }

    #[test]
    fn exact_offering_wand_corrupted_blood_source_is_not_socketable_or_parent_linked() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gems/SkillGemExsanguinate";
        assert!(c.socketable_skill(id).is_none());
        let detail = c.skill_detail(id).unwrap();
        let actions = skill_actions(&detail, 20, &Effects::default(), true);
        let a = actions
            .iter()
            .find(|a| {
                a.id == "ExsanguinatePlayer"
                    && a.effects
                        .modifier(Condition::CorruptedBlood, Metric::CorruptedBloodDamageDealt)
                        .is_some()
            })
            .unwrap();
        let state = conditions::corrupted_blood::State {
            max_life: Some(1000.),
            stored: Some(200.),
            ..Default::default()
        };
        let r = state.apply(&a.effects, Some([100., 250.])).unwrap();
        assert_eq!(r.requested, Some([200., 500.]));
        assert_eq!(r.deposited, Some([200., 300.]));
        assert!(r.cannot_remove_on_this_hit);
        // Greatwolf's Bane's application belongs to its triggered beam,
        // not to the connected player's ordinary hit.
        let support = c
            .support_detail("Metadata/Items/Gems/SupportGemGreatwolfsBane")
            .unwrap();
        assert!(
            support["effects"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["supportRules"].is_object())
                .all(|e| !e["always"].to_string().contains("Inflicts Corrupted Blood"))
        );
        assert!(
            support["effects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "TriggeredSevirasWrathBeamPlayer"
                    && e["always"].to_string().contains("100% of Damage Dealt"))
        );
    }

    #[test]
    fn exact_shredding_force_route_counts_only_personal_pins() {
        use conditions::{conditional::Fact, scenario::Target};
        let root = catalog::default_release();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let node = tree.nodes.iter().find(|n| n.id == "5284").unwrap();
        let raw: Value = serde_json::from_str(&node.raw).unwrap();
        let lines: Vec<String> = raw["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| crate::game_text::clean_game_text(v.as_str().unwrap()))
            .collect();
        assert!(lines.iter().any(|l|l.eq_ignore_ascii_case("10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds")),"{lines:?}");
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let route = graph
            .apply_route(
                &initial,
                &graph.shortest_route(&initial, "5284").unwrap().unwrap(),
            )
            .unwrap();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemEntangle",
            "Metadata/Items/Gems/SkillGemSkeletalSniper",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let r = workspace(&w, &root, "Witch", "Infernalist", Some(&route.to_json())).unwrap();
        let h = r
            .groups
            .iter()
            .find(|g| g.actor == "player" && g.name == "Entangle")
            .unwrap()
            .hits[0]
            .scenario
            .as_ref()
            .unwrap();
        let base = h.crit_bonus.unwrap();
        assert!(
            h.preview(&[Fact::EnemyPinned], None).unwrap()["personally_pinned_crit_bonus"]
                .is_null()
        );
        let target = Target {
            player_recently_pinned_count: Some(3),
            ..Default::default()
        };
        let preview = h.preview_target(&[], None, target).unwrap();
        assert_eq!(
            preview["personally_pinned_crit_bonus"],
            base + 30.,
            "{preview}"
        );
        let capped = h
            .preview_target(
                &[],
                None,
                Target {
                    player_recently_pinned_count: Some(20),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(capped["personally_pinned_crit_bonus"], base + 50.);
        for g in r.groups.iter().filter(|g| g.actor == "minion") {
            assert!(
                g.effects
                    .modifier(
                        Condition::Pin,
                        Metric::CriticalDamageBonusPerPersonallyPinned
                    )
                    .is_none()
            );
            for h in g.hits.iter().filter_map(|h| h.scenario.as_ref()) {
                assert!(
                    h.preview_target(&[], None, target).unwrap()["personally_pinned_crit_bonus"]
                        .is_null()
                );
            }
        }
        let mut model = calc::planned();
        model["tree"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":node.id,"name":node.name,"stats":lines}));
        let s = snapshot(&model, &root).unwrap();
        let h = s
            .groups
            .iter()
            .find(|g| g.actor == "player" && g.name == "Entangle")
            .unwrap()
            .hits[0]
            .scenario
            .as_ref()
            .unwrap();
        assert_eq!(
            h.preview_target(&[], None, target).unwrap()["personally_pinned_crit_bonus"],
            h.crit_bonus.unwrap() + 30.
        );
    }
    #[test]
    fn exact_ossification_route_recalculates_player_hits_not_minions() {
        let root = catalog::default_release();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let node = tree.nodes.iter().find(|n| n.id == "58183").unwrap();
        let raw: Value = serde_json::from_str(&node.raw).unwrap();
        let lines: Vec<String> = raw["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| crate::game_text::clean_game_text(v.as_str().unwrap()))
            .collect();
        assert!(
            lines.iter().any(|l| l.eq_ignore_ascii_case(
                "Gain 15% of Damage as Extra Physical Damage against Pinned Enemies"
            )),
            "{lines:?}"
        );
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let route = graph
            .apply_route(
                &initial,
                &graph.shortest_route(&initial, "58183").unwrap().unwrap(),
            )
            .unwrap();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemEntangle",
            "Metadata/Items/Gems/SkillGemSkeletalSniper",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let r = workspace(&w, &root, "Witch", "Infernalist", Some(&route.to_json())).unwrap();
        let p = r
            .groups
            .iter()
            .find(|g| g.actor == "player" && g.name == "Entangle")
            .unwrap();
        let h = p.hits[0].scenario.as_ref().unwrap();
        let unpinned = h.preview(&[], None).unwrap();
        let pinned = h
            .preview(&[conditions::conditional::Fact::EnemyPinned], None)
            .unwrap();
        assert!(unpinned["conditional_gain_hit"].is_null());
        let total: f64 = h.parts.iter().map(|d| d.bounds[0]).sum();
        assert!(
            pinned["conditional_gain_hit"][0].as_f64().unwrap() > total,
            "{pinned}"
        );
        assert_eq!(
            pinned["conditional_hit_damage_requires_recalculation"],
            false
        );
        for minion in r.groups.iter().filter(|g| g.actor == "minion") {
            assert!(
                minion
                    .effects
                    .conditional
                    .iter()
                    .all(|m| m.metric != Metric::DamageGainAsPhysical)
            );
            for h in minion.hits.iter().filter_map(|h| h.scenario.as_ref()) {
                assert!(
                    h.preview(&[conditions::conditional::Fact::EnemyPinned], None)
                        .unwrap()["conditional_gain_hit"]
                        .is_null()
                );
            }
        }
        let mut model = calc::planned();
        model["tree"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":node.id,"name":node.name,"stats":lines}));
        let s = snapshot(&model, &root).unwrap();
        let h = s
            .groups
            .iter()
            .find(|g| g.actor == "player" && g.name == "Entangle")
            .unwrap()
            .hits[0]
            .scenario
            .as_ref()
            .unwrap();
        assert!(
            h.preview(&[conditions::conditional::Fact::EnemyPinned], None)
                .unwrap()["conditional_gain_hit"]
                .is_array()
        );
    }
    #[test]
    fn native_planned_freeze_and_draft_supports_share_rules() {
        let root = catalog::default_release();
        let model = calc::planned();
        let r = snapshot(&model, &root).unwrap();
        let entangle = r
            .groups
            .iter()
            .find(|r| r.actor == "player" && r.name == "Entangle")
            .unwrap();
        let freeze = entangle
            .effects
            .modifiers()
            .find(|m| m.condition == Condition::Freeze && m.metric == Metric::Buildup)
            .unwrap();
        assert_eq!(freeze.multiplier(), 2.625);
        let children = r
            .groups
            .iter()
            .filter(|g| g.actor == "demon magus")
            .collect::<Vec<_>>();
        assert_eq!(children.len(), 3);
        assert!(children.iter().all(|g| {
            g.notes
                .iter()
                .any(|n| n.contains("Exact socketed child action"))
        }));
        assert!(
            children
                .iter()
                .any(|g| g.hits.iter().any(|h| h.scenario.is_some()))
        );
        let mut w = builds::drafts::Workspace::default();
        let c = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        w.place_skill(0, id, &c).unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        // Exercise the same checked catalog support metadata across builds.
        let mut e = Effects::default();
        let input = group(
            &c,
            id,
            20,
            Some(vec!["Metadata/Items/Gems/SupportGemGlaciation".into()]),
        )
        .unwrap();
        e.merge(&effects(&c, &input, Some(20)));
        assert_eq!(e.modifiers().next().unwrap().multiplier(), 1.5);
        let r = workspace(&w, &root, "Sorceress", "", None).unwrap();
        assert!(r.groups.iter().any(|r| r.name == "Entangle"));
    }
    #[test]
    fn frost_mage_and_brute_intrinsics_are_applied_to_the_exact_owned_hits() {
        let root = catalog::default_release();
        let r = snapshot(&calc::planned(), &root).unwrap();
        let mage = r
            .groups
            .iter()
            .find(|r| r.name == "Skeletal Frost Mage")
            .unwrap();
        assert_eq!(
            mage.effects
                .modifier(Condition::Freeze, Metric::Buildup)
                .unwrap()
                .multiplier(),
            3.
        );
        assert!(mage.hits.iter().any(|h| h.freeze_cold_input.is_some()));
        let brute = r
            .groups
            .iter()
            .find(|r| r.name == "Skeletal Brute")
            .unwrap();
        assert_eq!(
            brute
                .effects
                .modifier(Condition::Stun, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.5
        );
        assert!(brute.hits.iter().any(|h| {
            h.condition_references
                .iter()
                .any(|r| r.condition == Condition::Stun)
        }));
        assert!(
            basic_minion_action(
                "Metadata/Items/Gems/SkillGemSkeletalBrute",
                "Frozen explosion"
            )
            .is_none()
        );
        assert!(
            basic_minion_action("Metadata/Items/Gems/SkillGemSkeletalSniper", "Basic Attack")
                .is_some_and(|(_, _, m, _)| !m)
        );
    }
    #[test]
    fn bound_spectre_is_included_in_shared_saved_condition_report() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, builds::drafts::BIND_SPECTRE, &c).unwrap();
        w.set_planned_gem_level(0, Some(17), &c).unwrap();
        let report = workspace(&w, &root, "Witch", "", None).unwrap();
        assert!(report.groups.iter().all(|g| g.hits.is_empty()));
        w.set_bound_spectre(Some("Metadata/Monsters/Anchorite/AnchoriteFlathead"))
            .unwrap();
        let report = workspace(&w, &root, "Witch", "", None).unwrap();
        let group = report
            .groups
            .iter()
            .find(|g| g.id == builds::drafts::BIND_SPECTRE)
            .unwrap();
        assert!(
            group
                .notes
                .iter()
                .any(|n| n.contains("MASExtraAttackDistance6"))
        );
        assert_eq!(group.hits.len(), 1);
        assert!(
            group.hits[0]
                .condition_references
                .iter()
                .any(|r| r.condition == Condition::Stun)
        );
        assert!(group.hits[0].rate.is_none());
    }
    #[test]
    fn exact_bonestorm_deposits_and_other_attack_extracts_without_double_scaling() {
        use conditions::{conditional::Fact, scenario::Target};
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemBonestorm",
            "Metadata/Items/Gems/SkillGemArmourBreaker",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
        let r = workspace(&w, &root, "Witch", "Infernalist", None).unwrap();
        let b = r
            .groups
            .iter()
            .find(|g| g.name == "Bonestorm" && g.actor == "player")
            .unwrap();
        let target = Target {
            prior_impales: conditions::impale::Pool::parse_user("physical:300,physical:100")
                .unwrap(),
            ..Default::default()
        };
        let result = b.json_with_target(None, &[], target);
        let deposit = result["hits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["condition_scenario"]["impale_normal"]["deposit"].is_object())
            .unwrap_or_else(|| panic!("{result}"));
        let hit = deposit["damage_types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["type"] == "Physical")
            .unwrap()["hit_range"][0]
            .as_f64()
            .unwrap();
        assert!(
            (deposit["condition_scenario"]["impale_normal"]["deposit"]["stored_per_impale"][0]
                .as_f64()
                .unwrap()
                - hit * 0.9)
                .abs()
                < 1e-8
        );
        assert!(deposit["condition_scenario"]["impale_normal"]["extraction"].is_null());
        let a = r
            .groups
            .iter()
            .find(|g| g.name == "Armour Breaker" && g.actor == "player")
            .unwrap();
        let result = a.json_with_target(None, &[Fact::EnemyPoisoned], target);
        assert!(
            result["hits"].as_array().unwrap().iter().any(
                |h| h["condition_scenario"]["impale_normal"]["extraction"]["physical_added"]
                    == 300.
            ),
            "{result}"
        );
        assert!(result["hits"].as_array().unwrap().iter().any(|h|h["condition_scenario"]["impale_normal"]["extraction"]["poisoned_secondary_physical"]==60.));
    }
    #[test]
    fn breaking_pin_selects_exact_supported_action_and_reaches_other_actors() {
        use conditions::{conditional::Fact, scenario::Target};
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemBoneCage",
            "Metadata/Items/Gems/SkillGemSkeletalSniper",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let support = "Metadata/Items/Gems/SupportGemBreakingPin";
        w.loadout = w.loadout.add_support(0, support, &c).unwrap();
        let report = workspace(&w, &root, "Witch", "Infernalist", None).unwrap();
        let sources = report.breaking_pin_sources();
        assert_eq!(sources.len(), 1, "{sources:?}");
        assert_eq!(sources[0].skill, "Bone Cage");
        assert_eq!(sources[0].source.flat_armour, 1639.);
        let minion = report
            .groups
            .iter()
            .find(|g| {
                g.actor == "minion"
                    && g.name == "Skeletal Sniper"
                    && g.hits.iter().any(|h| h.scenario.is_some())
            })
            .unwrap();
        let baseline = minion.json_with_facts(None, &[Fact::EnemyPinned]);
        assert!(baseline["hits"][0]["condition_scenario"]["active_breaking_pin"].is_null());
        let target = Target {
            breaking_pin_source: Some(0),
            ..Default::default()
        };
        let pin = report.resolve_breaking_pin(target).unwrap();
        let result = minion.json_with_target_and_pin(None, &[], target, pin);
        assert!(
            result["hits"].as_array().unwrap().iter().any(
                |h| h["condition_scenario"]["armour_break_per_hit"]["active_breaking_pin_flat"]
                    == 1639.
            ),
            "{result}"
        );
        assert!(
            report
                .resolve_breaking_pin(Target {
                    breaking_pin_source: Some(999),
                    ..Default::default()
                })
                .is_err()
        );
        w.loadout = w.loadout.remove_support(0, support, &c).unwrap();
        let removed = workspace(&w, &root, "Witch", "Infernalist", None).unwrap();
        assert!(removed.breaking_pin_sources().is_empty());
        assert!(removed.resolve_breaking_pin(target).is_err());
        // The inverse direction matters for minion builds: a supported
        // Skeletal Sniper causes the Pin, the player's Bone Cage hits it.
        w.loadout = w
            .loadout
            .add_support(1, "Metadata/Items/Gems/SupportGemPinTwo", &c)
            .unwrap();
        w.loadout = w.loadout.add_support(1, support, &c).unwrap();
        let r = workspace(&w, &root, "Witch", "Infernalist", None).unwrap();
        let sources = r.breaking_pin_sources();
        assert_eq!(sources.len(), 1, "{sources:?}");
        assert_eq!(sources[0].actor, "minion");
        assert_eq!(sources[0].skill, "Skeletal Sniper");
        let p = r
            .groups
            .iter()
            .find(|g| g.actor == "player" && g.name == "Bone Cage")
            .unwrap();
        let result =
            p.json_with_target_and_pin(None, &[], target, r.resolve_breaking_pin(target).unwrap());
        assert!(
            result["hits"].as_array().unwrap().iter().any(
                |h| h["condition_scenario"]["armour_break_per_hit"]["active_breaking_pin_flat"]
                    == 1639.
            ),
            "{result}"
        );
    }
    #[test]
    fn breaking_pin_uses_checked_rank_but_requires_pin_from_this_skill() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gems/SkillGemSkeletalSniper";
        let input = group(
            &c,
            id,
            20,
            Some(vec!["Metadata/Items/Gems/SupportGemBreakingPin".into()]),
        )
        .unwrap();
        for (rank, amount) in [(20, 1639.), (30, 3090.)] {
            let effects = effects(&c, &input, Some(rank));
            assert_eq!(
                effects
                    .modifier(
                        Condition::ArmourBreak,
                        Metric::ArmourBreakWhilePinnedBySkill
                    )
                    .unwrap()
                    .added,
                amount
            );
            let target = conditions::target::standard(&effects);
            assert!(
                target
                    .iter()
                    .any(|r| r.amount == amount && r.stacking.contains("this supported skill"))
            );
            assert!(
                effects
                    .modifier(Condition::ArmourBreak, Metric::PhysicalDamageAsArmourBreak)
                    .is_none()
            );
        }
        let no_rank = effects(&c, &input, None);
        assert!(
            no_rank
                .modifier(
                    Condition::ArmourBreak,
                    Metric::ArmourBreakWhilePinnedBySkill
                )
                .is_none()
        );
        assert!(
            no_rank
                .unresolved
                .iter()
                .any(|s| s.contains("Breaking Pin"))
        );
    }

    #[test]
    fn bone_cage_intrinsic_pin_is_assigned_to_the_actual_explosion() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemBoneCage";
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, id, &c).unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report = workspace(&w, &root, "Witch", "Infernalist", None).unwrap();
        let g = report.groups.iter().find(|g| g.id == id).unwrap();
        assert!(g.hits.iter().any(|h| {
            h.condition_references
                .iter()
                .any(|r| r.condition == Condition::Pin)
        }));
        assert!(g.actions.iter().any(|a| {
            a.effects
                .modifier(Condition::Pin, Metric::Buildup)
                .is_some_and(|m| (m.multiplier() - 1.5).abs() < 1e-9)
        }));
    }

    #[test]
    fn exact_rank_conditions_for_unrelated_catalog_skills() {
        let root = catalog::default_release();
        let c = builds::drafts::Catalog::new(&root);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gems/SkillGemIceNova",
            "Metadata/Items/Gem/SkillGemStormcallerArrow",
        ]
        .iter()
        .enumerate()
        {
            assert!(c.skill_detail(id).is_some());
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let r = workspace(&w, &root, "Sorceress", "", None).unwrap();
        let ice = r
            .groups
            .iter()
            .find(|g| g.name == "Ice Nova")
            .expect("Ice Nova exact identity");
        assert!(ice.actions.iter().any(|a| {
            a.effects
                .modifier(Condition::Freeze, Metric::Buildup)
                .is_some_and(|m| m.multiplier() >= 2.)
        }));
    }
    #[test]
    fn exact_alternate_snapshot_never_requires_or_copies_set_i_weapons() {
        let root = catalog::default_release();
        let data = calc::planned();
        let rows = builds::reference_equipment::planned_sets(&data);
        let report = snapshot_selected(&data, &rows[1], None, &root).unwrap();
        let group = report
            .groups
            .iter()
            .find(|g| g.name == "Entangle" && g.actor == "player")
            .unwrap();
        assert_eq!(
            group
                .effects
                .modifier(Condition::Freeze, Metric::Buildup)
                .unwrap()
                .multiplier(),
            2.625
        );
        assert!(report.notes.iter().any(|s| s.contains("Weapon Set II")));
        let mut forged = rows[1].clone();
        forged["main"] = rows[0]["main"].clone();
        assert!(snapshot_selected(&data, &forged, None, &root).is_err());
        let mut native = builds::reference_equipment::planned_seed(&root, &data);
        native.weapon_view = 2;
        let catalog = builds::drafts::Catalog::new(&root);
        native
            .equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                &catalog,
            )
            .unwrap();
        let alt = builds::reference_equipment::items(
            &root,
            &rows,
            &builds::reference_equipment::planned_seed(&root, &data),
            &native,
            2,
        );
        let alternate = snapshot_selected(&data, &alt, Some(&native), &root).unwrap();
        assert!(alternate.groups.iter().any(|g| g.name == "Entangle"));
        assert!(snapshot_selected(&data, &alt, None, &root).is_err());
    }
}

#[test]
#[ignore = "requires actual independently activated current v13 source"]
fn current_allocated_granted_command_conditions_and_spirit() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let class = "Sorceress";
    let asc = "Disciple of Varashta";
    let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
    let mut route = passives::RouteState::default();
    for target in ["32705", "10561"] {
        let path = graph.shortest_route(&route, target).unwrap().unwrap();
        route = graph.apply_route(&route, &path).unwrap();
    }
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let primary = "Metadata/Items/Gem/SkillGemAscendancySummonWaterDjinn";
    let fracture = "Metadata/Items/Gem/SkillGemAscendancyCommandWaterDjinnGroundBurst";
    let report = workspace(&w, &release, class, asc, Some(&route.to_json())).unwrap();
    let water = report
        .groups
        .iter()
        .find(|r| r.id == primary)
        .expect("allocated utility grant");
    assert_eq!(water.actor, "minion");
    assert!(water.hits.is_empty());
    assert!(
        water
            .actions
            .iter()
            .all(|a| a.id != "ChilledGroundBurstWaterDjinn")
    );
    let f = report
        .groups
        .iter()
        .find(|r| r.id == fracture)
        .expect("allocated damaging grant");
    assert_eq!(f.actor, "minion");
    assert_eq!(f.hits.len(), 1);
    assert_eq!(
        f.hits[0].freeze_cold_input,
        Some([6975., 10464.]),
        "{:?}",
        f.hits[0]
    );
    assert!(
        f.hits[0].rate.is_none()
            && f.hits[0].count.is_none()
            && f.hits[0].roster_freeze_cold_input_per_second.is_none()
    );
    assert!(
        f.actions
            .iter()
            .all(|a| a.id != "ESRechargeForceRestartWaterDjinn")
    );
    let (_, budget) = crate::saved_calculation::evaluate_saved_workspace(
        &w,
        &release,
        class,
        asc,
        Some(&route.to_json()),
        None,
    )
    .unwrap();
    assert_eq!(budget.known_reserved, Some(0.), "{budget:?}");
    assert!(
        budget
            .lines
            .iter()
            .any(|l| l.contains("Navira, the Last Mirage: 0 Spirit")),
        "{budget:?}"
    );
    assert!(
        budget
            .lines
            .iter()
            .any(|l| l.contains("Navira's Fracturing: 0 Spirit")),
        "{budget:?}"
    );
    assert!(
        !budget
            .unresolved
            .iter()
            .any(|v| v.contains("allocated passive grants a skill")),
        "{budget:?}"
    );
    let rows = route
        .all_allocated()
        .iter()
        .map(|id| json!({"id":id,"allocation":"asc"}))
        .collect::<Vec<_>>();
    let data = json!({"character_class":class,"ascendancy":asc,"level":90,"tree":rows,"gems":[],"items":[]});
    // The test fixture has intentionally empty equipment. Use the exact
    // selected-source adapter, not the reviewed reference-equipment loader.
    let gear = calc::skill_system::GearContext::from_recorded(&[]);
    let damage =
        crate::skills::catalog_groups_projected(&data, vec![], &release, Default::default(), gear);
    let observed = snapshot_with_equipment(&data, &release, &[], gear, &damage).unwrap();
    let f2 = observed.groups.iter().find(|g| g.id == fracture).unwrap();
    assert_eq!(f2.hits[0].freeze_cold_input, f.hits[0].freeze_cold_input);
}
