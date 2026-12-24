//! Exact gem identity + selected build inputs. No build name, class or saved
//! example is required. Each action/stat set is independently attributable.
use crate::{
    catalog_skill::{self, Activity, DamageType, IntrinsicDamage},
    skill_modifiers::{self, HitModifiers},
    skill_resources::{self, Support},
};
use serde_json::Value;

/// Origin of the equipment projection. A recorded snapshot need not encode
/// an actual weapon-set index; it must not be relabelled as Set I.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GearScope {
    SetI,
    SetII,
    Recorded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActiveWeaponSet {
    I,
    II,
}

impl TryFrom<u8> for ActiveWeaponSet {
    type Error = &'static str;

    fn try_from(index: u8) -> Result<Self, Self::Error> {
        match index {
            1 => Ok(Self::I),
            2 => Ok(Self::II),
            _ => Err("Invalid active weapon set; skill calculations unavailable."),
        }
    }
}

/// A single equipment projection, already selected and verified by the
/// workspace or snapshot adapter. All ordinary item modifiers are still
/// owned by the wearer. A minion may receive a benefit from a wearer mod
/// only when its typed stat specifically allows that; it never owns these rows.
#[derive(Clone, Copy)]
pub struct GearContext<'a> {
    rows: &'a [Value],
    scope: GearScope,
    recipient: Option<&'a crate::ownership_redirect::RecipientMods>,
    recorded_item_rank: bool,
}

impl<'a> GearContext<'a> {
    pub fn from_selected_set(set: ActiveWeaponSet, rows: &'a [Value]) -> Self {
        let scope = match set {
            ActiveWeaponSet::I => GearScope::SetI,
            ActiveWeaponSet::II => GearScope::SetII,
        };
        Self {
            rows,
            scope,
            recipient: None,
            recorded_item_rank: false,
        }
    }

    /// Legacy recorded builds have no active-set selector, but still must
    /// contain at most one owner record per exact equipment position.
    /// This validates identity/shape, not the mod rolls or item ID.
    pub fn from_snapshot(snapshot: &'a Value) -> Result<Self, &'static str> {
        Self::checked_recorded(
            snapshot["items"]
                .as_array()
                .ok_or("Missing recorded equipment.")?,
        )
    }

    pub(crate) fn checked_recorded(rows: &'a [Value]) -> Result<Self, &'static str> {
        let mut seen = std::collections::BTreeSet::new();
        for row in rows {
            let slot = row["slot"]
                .as_str()
                .ok_or("Recorded equipment is missing a slot.")?;
            if !loadout::Slot::ALL
                .into_iter()
                .any(|known| known.calculation_key() == slot)
            {
                return Err("Unknown recorded equipment slot.");
            }
            if !seen.insert(slot) {
                return Err("Duplicate recorded equipment slot.");
            }
        }
        Self::check_hand_rows(rows)?;
        Ok(Self::from_recorded(rows))
    }

    fn check_hand_rows(rows: &[Value]) -> Result<(), &'static str> {
        let row = |slot| rows.iter().find(|r| r["slot"] == slot);
        let hand = |r: &Value| {
            let class = loadout::GearClass::from_base_category(r["category"].as_str()?)?;
            let rule = loadout::HandPolicy::from_source(r.get("source_hand_policy"), class);
            Some((class, rule))
        };
        let (main, off) = (row("main"), row("off"));
        let (m, o) = (main.and_then(hand), off.and_then(hand));
        // A missing classification must not make an occupied hand disappear
        // from a verified restricted pairing.
        if let (Some(main), Some(off)) = (main, off)
            && (main.get("source_hand_policy").is_some() || off.get("source_hand_policy").is_some())
            && (m.is_none() || o.is_none())
        {
            return Err("Selected hand pairing is not verified for calculation.");
        }
        loadout::check_hand_policy(m, o)
            .map_err(|_| "Selected hand pairing is not verified for calculation.")
    }
    pub(crate) fn validate_slots(self) -> Result<(), &'static str> {
        Self::checked_recorded(self.rows).map(|_| ())
    }

    pub fn from_recorded(rows: &'a [Value]) -> Self {
        Self {
            rows,
            scope: GearScope::Recorded,
            recipient: None,
            recorded_item_rank: false,
        }
    }

    pub fn with_recipient(
        mut self,
        approval: &'a crate::ownership_redirect::RecipientMods,
    ) -> Result<Self, &'static str> {
        if self.scope != approval.scope() {
            return Err(
                "Transferred equipment modifier scope does not match the active weapon set.",
            );
        }
        self.recipient = Some(approval);
        Ok(self)
    }

    pub(crate) fn recipient_rows(self) -> &'a [(String, i32, crate::equipment_effects::Route)] {
        self.recipient
            .map_or(&[], crate::ownership_redirect::RecipientMods::rows)
    }

    /// The caller has proved a selected item owns the recorded grant. The
    /// supplied rank is the recording, not an ordinary base gem rank. Never
    /// apply level modifiers twice to it.
    pub fn with_recorded_item_rank(mut self) -> Self {
        self.recorded_item_rank = true;
        self
    }
    pub fn item_identities(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.rows
            .iter()
            .filter_map(|row| Some((row["slot"].as_str()?, row["id"].as_str()?)))
    }
    pub fn scope(self) -> GearScope {
        self.scope
    }

    pub(crate) fn wearer_rows(self) -> &'a [Value] {
        self.rows
    }

    pub(crate) fn wearer_grant_sources(self) -> &'a [Value] {
        // The current minion evaluator interprets only exact typed benefits
        // from these sources (not generic player-only spell/attack modifiers).
        self.rows
    }
}

pub struct Input<'a> {
    pub detail: &'a Value,
    pub base: u64,
    pub equipment: GearContext<'a>,
    /// None means the editor could not verify the full link group.
    pub links: Option<&'a [Support<'a>]>,
    pub passives: &'a HitModifiers,
}

#[derive(Debug)]
pub struct SkillRank {
    pub effective: u64,
    pub sources: Vec<String>,
    /// Exact linked support IDs that contributed to this rank. Presentation
    /// strings are never used to decide whether a modifier has been applied.
    pub(crate) applied_supports: Vec<String>,
}

#[derive(Debug)]
pub struct IntrinsicPart {
    pub action: String,
    pub component: String,
    pub activity: Activity,
    pub scope: crate::damage::Actor,
    pub amount: IntrinsicDamage,
    pub hit_subtotal: Option<[f64; 2]>,
    pub typed_damage: Vec<crate::damage::TypedDamage>,
    pub hit_basis: Option<crate::damage::PlayerHitBasis>,
    pub dot_subtotal: Option<f64>,
    pub timed_dot: Option<crate::timed_dot::Output>,
    pub scheduled_hit: Option<crate::scheduled_hit::Output>,
}

pub struct Report {
    pub rank: SkillRank,
    pub parts: Vec<IntrinsicPart>,
    pub resources: skill_resources::Report,
    pub subtotal_sources: Vec<String>,
    pub action_timing: Vec<catalog_skill::ActionTiming>,
    pub repeatable: Option<crate::repeatable_player::Output>,
    /// Exact linked curse-support source evidence; never a guessed child rank.
    pub curse_trigger_sources: Option<crate::curse_triggers::LinkedCurseEvidence>,
}

pub(crate) fn stat_applies(key: &str, has: impl Fn(&str) -> bool) -> bool {
    match key {
        "all_skill_gem_level_+" => true,
        "spell_skill_gem_level_+" => has("spell"),
        "physical_spell_skill_gem_level_+" => has("spell") && has("physical"),
        "fire_spell_skill_gem_level_+" => has("spell") && has("fire"),
        "cold_spell_skill_gem_level_+" => has("spell") && has("cold"),
        "lightning_spell_skill_gem_level_+" => has("spell") && has("lightning"),
        "chaos_spell_skill_gem_level_+" => has("spell") && has("chaos"),
        "attack_skill_gem_level_+" => has("attack"),
        "melee_skill_gem_level_+" => has("melee"),
        "minion_skill_gem_level_+" => has("minion"),
        "projectile_skill_gem_level_+" => has("projectile"),
        "fire_skill_gem_level_+" => has("fire"),
        "cold_skill_gem_level_+" => has("cold"),
        "lightning_skill_gem_level_+" => has("lightning"),
        "physical_skill_gem_level_+" => has("physical"),
        "chaos_skill_gem_level_+" => has("chaos"),
        "trap_skill_gem_level_+" => has("trap"),
        "mark_skill_gem_level_+" => has("mark"),
        "curse_skill_gem_level_+" => has("curse"),
        "warcry_skill_gem_level_+" => has("warcry"),
        "sword_skill_gem_level_+" => has("sword"),
        "storm_skill_gem_level_+" => has("storm"),
        "wind_skill_gem_level_+" => has("wind"),
        "plant_skill_gem_level_+" => has("plant"),
        "hazard_skill_gem_level_+" => has("hazard"),
        "grenade_skill_gem_level_+" => has("grenade"),
        "slam_skill_gem_level_+" => has("slam"),
        "nova_skill_gem_level_+" => has("nova"),
        "strike_skill_gem_level_+" => has("strike"),
        "herald_skill_gem_level_+" => has("herald"),
        "totem_skill_gem_level_+" => has("totem"),
        _ => false,
    }
}

fn mastery(link: &Support<'_>, has: impl Fn(&str) -> bool) -> Option<String> {
    let (tag, line) = match link.id {
        "Metadata/Items/Gems/SupportGemPhysicalMastery" => {
            ("physical", "+1 to Level of Supported Physical Skills")
        }
        "Metadata/Items/Gems/SupportGemMinionMastery" => {
            ("minion", "+1 to Level of Supported Minion Skills")
        }
        "Metadata/Items/Gems/SupportGemFireMastery" => {
            ("fire", "+1 to Level of Supported Fire Skills")
        }
        "Metadata/Items/Gems/SupportGemColdMastery" => {
            ("cold", "+1 to Level of Supported Cold Skills")
        }
        "Metadata/Items/Gems/SupportGemLightningMastery" => {
            ("lightning", "+1 to Level of Supported Lightning Skills")
        }
        "Metadata/Items/Gems/SupportGemChaosMastery" => {
            ("chaos", "+1 to Level of Supported Chaos Skills")
        }
        _ => return None,
    };
    let detail = link.detail.filter(|d| d["state"] == "released")?;
    let exact = detail["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["supportRules"].is_object())
        .flat_map(|e| e["always"].as_array().into_iter().flatten())
        .any(|value| value == line);
    (exact && has(tag)).then(|| format!("{}: {line}", link.name))
}

/// Current-version support rank modifiers are typed raw stat IDs, not
/// fixed mastery name strings. The editor has already validated the link.
fn source_mastery(link: &Support<'_>, has: impl Fn(&str) -> bool) -> Option<(u64, String)> {
    let detail = link
        .detail
        .filter(|d| d["state"] == "released" && d.get("sourceRequirements").is_some())?;
    let mut matched = Vec::new();
    for effect in detail["effects"].as_array()? {
        if !effect["supportRules"].is_object() {
            continue;
        }
        // Support gem cutting requirements can have twenty rows even
        // when the actual linked stat set is fixed at one rank.
        if effect["levels"].as_object()?.len() != 1 {
            continue;
        }
        for set in effect["levels"]["1"]["effects"].as_array()? {
            for (key, value) in set["sourceStats"].as_object()? {
                let Some(tag) = key
                    .strip_prefix("supported_")
                    .and_then(|v| v.strip_suffix("_skill_gem_level_+"))
                else {
                    continue;
                };
                if !matches!(
                    tag,
                    "physical" | "minion" | "fire" | "cold" | "lightning" | "chaos"
                ) || !has(tag)
                {
                    continue;
                }
                let levels = value.as_u64().filter(|v| (1..=20).contains(v))?;
                matched.push((
                    levels,
                    format!(
                        "{}: +{levels} supported {tag} skill levels (current exact stat {key})",
                        link.name
                    ),
                ));
            }
        }
    }
    let [single] = matched.as_slice() else {
        return None;
    };
    Some(single.clone())
}

pub fn rank(input: &Input<'_>) -> SkillRank {
    if GearContext::check_hand_rows(input.equipment.wearer_rows()).is_err() {
        return SkillRank {
            effective: input.base,
            sources: vec![
                "Selected hand pairing is invalid; gear rank modifiers not applied.".into(),
            ],
            applied_supports: Vec::new(),
        };
    }
    if input.equipment.recorded_item_rank {
        return SkillRank {
            effective: input.base,
            sources: vec!["Recorded item-granted skill rank; no inferred bonus levels.".into()],
            applied_supports: Vec::new(),
        };
    }
    let tags = input.detail["tags"].as_array();
    let has = |tag: &str| tags.is_some_and(|tags| tags.iter().any(|t| t == tag));
    let mut ext = 0u64;
    let mut sources = Vec::new();
    let mut visited = std::collections::BTreeSet::new();
    for item in input.equipment.wearer_rows() {
        let Some(slot) = item["slot"].as_str() else {
            continue;
        };
        if !matches!(
            slot,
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
        ) || item["catalog_base_units"] != true
        {
            continue;
        }
        // Duplicate records from a malformed caller should never double-stack.
        if !visited.insert(slot) {
            return SkillRank {
                effective: input.base,
                sources: vec!["Ambiguous equipment slot; level modifiers not applied.".into()],
                applied_supports: Vec::new(),
            };
        }
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for (field, evidence) in [
            // Snapshot adapter merges independently verified socket suffixes
            // into this exact typed field. Avoid labelling those as craft rolls.
            ("craft_stats", "checked equipped stat"),
            ("fixed_implicit_stats", "fixed base implicit"),
            ("socket_stats", "checked socket"),
        ] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for stat in item[field].as_array().into_iter().flatten() {
                let Some(key) = stat[0].as_str().filter(|key| stat_applies(key, has)) else {
                    continue;
                };
                if let Some(value) = stat[1].as_u64().filter(|x| (1..=20).contains(x)) {
                    ext = ext.saturating_add(value);
                    let family = key
                        .strip_suffix("_skill_gem_level_+")
                        .unwrap_or(key)
                        .replace('_', " ");
                    let label = stat[2].as_str().unwrap_or(key);
                    sources.push(format!(
                        "{name}: +{value} {family} skill levels ({evidence}). Source: {label}"
                    ));
                }
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut applied_supports = Vec::new();
    for link in input
        .links
        .into_iter()
        .flatten()
        .filter(|l| seen.insert(l.id))
    {
        let bonus = if input.detail.get("sourceRequirements").is_some() {
            source_mastery(link, has)
        } else {
            mastery(link, has).map(|line| (1, line))
        };
        if let Some((levels, line)) = bonus {
            ext = ext.saturating_add(levels);
            applied_supports.push(link.id.to_owned());
            sources.push(line);
        }
    }
    SkillRank {
        effective: input.base.saturating_add(ext),
        sources,
        applied_supports,
    }
}

pub(crate) fn damage_type(t: DamageType) -> skill_modifiers::DamageType {
    use skill_modifiers::DamageType as Out;
    match t {
        DamageType::Physical => Out::Physical,
        DamageType::Fire => Out::Fire,
        DamageType::Cold => Out::Cold,
        DamageType::Lightning => Out::Lightning,
        DamageType::Chaos => Out::Chaos,
    }
}

/// A complete calculation for one exact gem and its selected build inputs.
pub struct GroupReport {
    pub catalog: Report,
    pub damage: Result<crate::damage::SkillReport, &'static str>,
    /// Separate current command reference at exactly the shared effective rank.
    /// No command is automatically added to the per-minion primary DPS.
    pub minion_command: Option<crate::minion_commands::CurrentCommand>,
}

/// How far this exact input was projected. A scoped subtotal is not a
/// claim that every support, target condition or secondary action is modeled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    ScopedCalculation,
    IntrinsicEvidence,
    ResourceEvidence,
    RecordedEffects,
}

impl Coverage {
    pub fn caption(self) -> &'static str {
        match self {
            Self::ScopedCalculation => "Calculated for the verified inputs and actions shown.",
            Self::IntrinsicEvidence => {
                "Catalog damage components and verified direct subtotals only; no full skill result."
            }
            Self::ResourceEvidence => {
                "Checked costs or reservation; no verified combat calculation for this input."
            }
            Self::RecordedEffects => {
                "Recorded effects only; damage and resource results are not verified for this input."
            }
        }
    }
}

impl GroupReport {
    pub fn coverage(&self) -> Coverage {
        use crate::damage::Basis;
        if self.catalog.repeatable.is_some()
            || self
                .catalog
                .parts
                .iter()
                .any(|part| part.timed_dot.is_some() || part.scheduled_hit.is_some())
        {
            return Coverage::ScopedCalculation;
        }
        if !self.prefers_catalog()
            && let Ok(damage) = &self.damage
            && damage
                .parts
                .iter()
                .any(|part| part.kind != Basis::BaseReference)
        {
            Coverage::ScopedCalculation
        } else if self.minion_command.is_some()
            || !self.catalog.parts.is_empty()
            || self
                .damage
                .as_ref()
                .is_ok_and(|report| !report.parts.is_empty())
        {
            Coverage::IntrinsicEvidence
        } else if !self.catalog.resources.actions.is_empty() {
            Coverage::ResourceEvidence
        } else {
            Coverage::RecordedEffects
        }
    }

    pub fn prefers_catalog(&self) -> bool {
        use crate::damage::{Actor, Basis};
        !self.catalog.parts.is_empty()
            && self.damage.as_ref().map_or_else(
                |_| true,
                |report| {
                    report.group_id != "Metadata/Items/Gems/SkillGemBladePlunge"
                        && report.actor != Actor::Minion
                        && report
                            .parts
                            .iter()
                            .all(|part| part.kind == Basis::BaseReference)
                },
            )
    }
}

pub fn evaluate_group(skill_id: &str, input: Input<'_>) -> GroupReport {
    evaluate_group_with_options(skill_id, input, crate::minions::MinionOptions::default())
}

/// Preview an explicit minion scenario. Player damage and reservation remain
/// unchanged; no circumstances are inferred from the class or selected gem.
pub fn evaluate_group_with_options(
    skill_id: &str,
    input: Input<'_>,
    minion_options: crate::minions::MinionOptions,
) -> GroupReport {
    let mut catalog = evaluate_for_id(Some(skill_id), Input { ..input });
    if let Err(reason) = GearContext::check_hand_rows(input.equipment.wearer_rows()) {
        return GroupReport {
            catalog,
            damage: Err(reason),
            minion_command: None,
        };
    }
    let support_ids = input
        .links
        .into_iter()
        .flatten()
        .map(|link| link.id.to_owned())
        .collect::<Vec<_>>();
    let mut damage = if input.detail["sourceGrantedCommand"]["schema"] == 1 {
        Err("Granted command requires the checked class allocation path.")
    } else if crate::minion_commands::is_current_hound_grant(input.detail) {
        Err("Infernal Hound requires the checked class allocation path.")
    } else if input.detail.get("sourceRequirements").is_some() {
        // Selected-version weapon rows use exact source coefficients;
        // never silently consult an older compiled curve.
        if let Some(minion) = crate::minion_commands::checked_fixed_companion_basic(
            skill_id,
            &input,
            catalog.rank.effective,
            minion_options,
        )
        .or_else(|| {
            crate::damage::checked_versioned_minion_basic(
                skill_id,
                &input,
                &catalog.rank,
                minion_options,
            )
        }) {
            Ok(minion)
        } else {
            crate::damage::weapon_attacks::evaluate_versioned(skill_id, &input, &catalog.rank)
        }
    } else if let Some(minion) =
        crate::damage::checked_minion_basic(skill_id, &input, &catalog.rank, minion_options)
    {
        Ok(minion)
    } else {
        crate::damage::draft_with_build_effects(
            skill_id,
            Some(input.base),
            &support_ids,
            Some(input.detail),
            input.equipment.wearer_rows(),
            crate::damage::DraftEffects {
                passive_hits: input.passives,
                rank: Some(&catalog.rank),
                checked_links: input.links,
                catalog_links_requested: true,
            },
        )
    };
    let minion_command = if input.detail["sourceGrantedCommand"]["schema"] == 1
        || crate::minion_commands::is_current_hound_grant(input.detail)
    {
        // A class grant needs the validated allocation path, not an ordinary
        // gem group. Its command is attached by checked_infernal_hound_basic.
        None
    } else {
        crate::minion_commands::current_command_with_inputs(
            &input,
            catalog.rank.effective,
            minion_options,
        )
    };
    if let Ok(report) = &mut damage {
        crate::damage::apply_checked_action_costs(report, &input);
        if report.actor == crate::damage::Actor::Minion {
            report.minion_command = minion_command.clone();
        }
    }
    catalog.repeatable =
        crate::repeatable_player::evaluate(skill_id, &input, &catalog, damage.as_ref().ok());
    if let Ok(scored) = &mut damage
        && scored.actor == crate::damage::Actor::Player
    {
        scored.repeatable = catalog.repeatable.clone();
    }
    GroupReport {
        catalog,
        damage,
        minion_command,
    }
}

fn spell_modifiers_apply_to_dot(action: &str, component: &str) -> bool {
    static SETS: std::sync::LazyLock<Vec<[String; 2]>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("spell-dot-sets.json"))
            .expect("build-verified spell damage-over-time stat sets")
    });
    SETS.binary_search_by(|[a, c]| (a.as_str(), c.as_str()).cmp(&(action, component)))
        .is_ok()
}

pub fn evaluate(input: Input<'_>) -> Report {
    evaluate_for_id(None, input)
}
fn evaluate_for_id(id: Option<&str>, input: Input<'_>) -> Report {
    let rank = rank(&input);
    if let Err(reason) = GearContext::check_hand_rows(input.equipment.wearer_rows()) {
        return Report {
            rank,
            parts: Vec::new(),
            resources: skill_resources::Report {
                sources: vec![reason.into()],
                ..Default::default()
            },
            subtotal_sources: vec![reason.into()],
            action_timing: Vec::new(),
            repeatable: None,
            curse_trigger_sources: None,
        };
    }
    let mut parts = Vec::new();
    let mut action_timing = Vec::new();
    let mut scale = None;
    let mut spell_dot_sources = std::collections::BTreeSet::new();
    if let Ok(catalog) = catalog_skill::evaluate(input.detail, rank.effective) {
        for action in catalog.actions {
            if crate::secondary_trigger::scenario_only(&action.id)
                || crate::heralds::scenario_only(&action.id, input.detail, rank.effective)
            {
                continue;
            }
            if let Some(timing) = action.timing() {
                action_timing.push(timing);
            }
            let player_spell = action.is_direct_player_spell() && action.has_type("Hit");
            let plant = action.has_type("Plant");
            use crate::damage::Actor;
            let scope = match action.activity {
                Activity::MinionCommand | Activity::MinionCreation => Actor::Minion,
                Activity::ProxyCreation | Activity::ProxyUse => Actor::ProxyAction,
                Activity::Triggered => Actor::TriggeredAction,
                Activity::Spell | Activity::Attack
                    if action.has_type("Minion") || action.has_type("MinionSkill") =>
                {
                    Actor::Minion
                }
                Activity::Spell | Activity::Attack if action.has_type("SkillGrantedBySupport") => {
                    Actor::CatalogEffect
                }
                Activity::Spell | Activity::Attack => Actor::Player,
                Activity::Other => Actor::CatalogEffect,
            };
            for component in &action.components {
                if crate::damage::hidden_reviewed_component(&action.id, &component.label) {
                    continue;
                }
                for &amount in &component.damage {
                    let mut hit_basis = None;
                    let typed_damage = match amount {
                        IntrinsicDamage::Hit { element, low, high }
                            if player_spell
                                && component.damage.len() == 1
                                && input.detail["state"] == "released" =>
                        {
                            let basis = scale
                                .get_or_insert_with(|| {
                                    crate::damage::IntrinsicSpellScale::from_inputs(&input)
                                })
                                .basis([low, high], damage_type(element), &action, input.passives);
                            let typed = basis.project(0.);
                            hit_basis = Some(basis);
                            typed
                        }
                        IntrinsicDamage::Hit { element, low, high } => {
                            let kind = damage_type(element);
                            let multiplier = if player_spell {
                                // A mixed catalog component does not prove Area scope or global gain.
                                input
                                    .passives
                                    .scoped_spell_multiplier(kind, plant, false, 0.)
                            } else {
                                1.
                            };
                            let bounds = if multiplier != 1. {
                                crate::hit_rules::Component {
                                    share: 1.,
                                    increased_multiplier: multiplier,
                                    more: 1.,
                                    maximum_only: 1.,
                                }
                                .hit([low, high])
                            } else {
                                [low, high]
                            };
                            vec![crate::damage::TypedDamage {
                                kind,
                                share_bps: None,
                                bounds,
                            }]
                        }
                        _ => Vec::new(),
                    };
                    let hit_subtotal = match amount {
                        IntrinsicDamage::Hit { low, high, .. } => {
                            let total = crate::damage::total_typed(&typed_damage);
                            (total != [low, high]).then_some(total)
                        }
                        _ => None,
                    };
                    let dot_subtotal = match amount {
                        IntrinsicDamage::DamageOverTime {
                            element,
                            per_second,
                        } if action.is_direct_player_spell()
                            && input.detail["state"] == "released" =>
                        {
                            let spell_scales =
                                spell_modifiers_apply_to_dot(&action.id, &component.label);
                            let scale = scale.get_or_insert_with(|| {
                                crate::damage::IntrinsicSpellScale::from_inputs(&input)
                            });
                            let subtotal = scale.dot(
                                per_second,
                                damage_type(element),
                                input.passives,
                                spell_scales,
                            );
                            if spell_scales && subtotal != per_second {
                                spell_dot_sources.insert(format!("{} · {}: pinned stat set permits Spell Damage modifiers on damage over time.", action.name, component.label));
                            }
                            (subtotal != per_second).then_some(subtotal)
                        }
                        _ => None,
                    };
                    let timed_dot =
                        if let (Some(id), IntrinsicDamage::DamageOverTime { per_second, .. }) =
                            (id, amount)
                        {
                            crate::timed_dot::evaluate(
                                id,
                                &input,
                                &action,
                                component,
                                dot_subtotal.unwrap_or(per_second),
                            )
                        } else {
                            None
                        };
                    let scheduled_hit = if let (Some(gem), Some(scale)) = (id, scale.as_ref()) {
                        crate::scheduled_hit::evaluate(
                            gem,
                            rank.effective,
                            &input,
                            &action,
                            component,
                            &typed_damage,
                            scale,
                        )
                    } else {
                        None
                    };
                    parts.push(IntrinsicPart {
                        action: action.name.clone(),
                        component: component.label.clone(),
                        activity: action.activity,
                        scope,
                        amount,
                        hit_subtotal,
                        typed_damage,
                        hit_basis,
                        dot_subtotal,
                        timed_dot,
                        scheduled_hit,
                    });
                }
            }
        }
    }
    let resources = skill_resources::evaluate(input.detail, Some(rank.effective), input.links);
    let mut subtotal_sources = Vec::new();
    if parts.iter().any(|p| p.hit_subtotal.is_some()) {
        subtotal_sources.extend(
            input
                .passives
                .sources()
                .iter()
                .chain(scale.iter().flat_map(|s| s.sources()))
                .map(|s| format!("Hit inputs: {s}")),
        );
    }
    if parts.iter().any(|p| p.dot_subtotal.is_some()) {
        subtotal_sources.extend(
            input
                .passives
                .dot_sources()
                .iter()
                .chain(scale.iter().flat_map(|s| s.dot_sources()))
                .map(|s| format!("Damage-over-time inputs: {s}")),
        );
    }
    if !spell_dot_sources.is_empty() {
        subtotal_sources.extend(spell_dot_sources);
        subtotal_sources.extend(
            scale
                .iter()
                .flat_map(|s| s.explicit_spell_dot_sources(input.passives))
                .map(|s| format!("Flagged spell damage-over-time inputs: {s}")),
        );
    }
    Report {
        rank,
        parts,
        resources,
        subtotal_sources,
        action_timing,
        repeatable: None,
        curse_trigger_sources: crate::curse_triggers::linked_curse_evidence(&input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restricted_hand_pair_never_produces_skill_damage_or_cost() {
        let detail = json!({"state":"released","tags":["spell"],"effects":[{
            "id":"SpellPlayer","name":"Spell","types":["Spell","Hit"],
            "levels":{"20":{"effects":[{"set":"Base","lines":["Deals 20 to 40 Cold Damage"]}]}}
        }]});
        let passives = HitModifiers::from_passives(&[]);
        let claw = json!({"slot":"main","category":"Claws",
            "source_hand_policy":{"schema":1,"class":"Claw","rule":"onlyClaw"}});
        for off in [
            json!({"slot":"off","category":"Tower Shields"}),
            json!({"slot":"off"}),
        ] {
            let rows = [claw.clone(), off];
            for set in [ActiveWeaponSet::I, ActiveWeaponSet::II] {
                let input = Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_selected_set(set, &rows),
                    links: Some(&[]),
                    passives: &passives,
                };
                let group = evaluate_group("spell", input);
                assert!(group.damage.is_err());
                assert!(group.catalog.parts.is_empty());
                assert!(group.catalog.resources.actions.is_empty());
                assert!(!group.catalog.resources.sources.is_empty());
                assert!(group.catalog.action_timing.is_empty());
                assert!(group.catalog.repeatable.is_none());
                assert!(group.minion_command.is_none());
            }
            assert!(GearContext::checked_recorded(&rows).is_err());
        }
        let rows = [
            claw,
            json!({"slot":"off","category":"Claws",
            "source_hand_policy":{"schema":1,"class":"Claw","rule":"onlyClaw"}}),
        ];
        assert!(GearContext::checked_recorded(&rows).is_ok());
    }
    #[test]
    fn exact_rank_and_passive_modifiers_are_build_independent_and_direct_only() {
        let detail = json!({"tags":["spell","cold"],"effects":[
            {"id":"SpellPlayer","name":"Cold spell","types":["Spell","Hit"],"levels":{"11":{"effects":[
                {"set":"Base","lines":["Deals 20 to 40 Cold Damage","Deals 8 Cold damage per second"]},
                {"set":"Alternate","lines":["Deals 10 to 20 Cold Damage"]}
            ]}}},
            {"id":"Proxy","name":"Triggered proxy","types":["Spell","Hit","UsedByProxy"],"levels":{"11":{"effects":[
                {"set":"Base","lines":["Deals 7 to 9 Cold Damage"]}
            ]}}}
        ]});
        let gear = [
            json!({"slot":"main","catalog_base_units":true,"craft_exact":true,"craft_stats":[
                ["cold_spell_skill_gem_level_+",1,"cold wand"],
                ["fire_spell_skill_gem_level_+",4,"not a fire spell"],
                ["attack_skill_gem_level_+",2,"not an attack"]
            ]}),
        ];
        let passives = HitModifiers::from_passives(&[(
            "passive".into(),
            vec![
                "25% increased Spell Damage".into(),
                "20% increased Fire Damage".into(),
            ],
        )]);
        let report = evaluate(Input {
            detail: &detail,
            base: 10,
            equipment: GearContext::from_recorded(&gear),
            links: Some(&[]),
            passives: &passives,
        });
        assert_eq!(report.rank.effective, 11);
        assert_eq!(report.parts.len(), 4);
        assert_eq!(report.parts[0].hit_subtotal, Some([25., 50.]));
        assert_eq!(report.parts[1].hit_subtotal, None);
        assert_eq!(report.parts[2].component, "Alternate");
        assert_eq!(report.parts[3].hit_subtotal, None);
    }
    #[test]
    fn exact_damage_over_time_separates_hit_modifiers_and_provenance() {
        let detail = json!({"state":"released","tags":["spell","chaos"],"effects":[{
            "id":"EssenceDrainPlayer","name":"Essence Drain","types":["Spell","Hit"],
            "levels":{"20":{"effects":[
                {"set":"Projectile","lines":["Deals 100 to 200 Chaos Damage"]},
                {"set":"DamageOverTime","lines":["Deals 454.8 Chaos damage per second"]},
                {"set":"Unflagged alternative","lines":["Deals 454.8 Chaos damage per second"]}
            ]}}
        }]});
        let gear = [json!({"name":"Recorded wand","catalog_base_units":true,
            "craft_exact":true,"craft_stats":[["spell_damage_+%",999],
            ["damage_over_time_+%",50]]})];
        let passives = HitModifiers::from_passives(&[(
            "Chaos passive".into(),
            vec!["20% increased Chaos Damage".into()],
        )]);
        let report = evaluate(Input {
            detail: &detail,
            base: 20,
            equipment: GearContext::from_recorded(&gear),
            links: Some(&[]),
            passives: &passives,
        });
        let hit = report.parts.iter().find_map(|p| p.hit_subtotal).unwrap();
        assert!((hit[0] - 1119.).abs() < 1e-8);
        let dots: Vec<_> = report.parts.iter().filter_map(|p| p.dot_subtotal).collect();
        assert_eq!(dots.len(), 2);
        assert!((dots[0] - 454.8 * 11.69).abs() < 1e-8);
        assert!((dots[1] - 454.8 * 1.7).abs() < 1e-8);
        assert!(
            report.subtotal_sources.iter().any(
                |s| s.starts_with("Damage-over-time inputs:") && s.contains("damage_over_time")
            )
        );
        assert!(
            !report
                .subtotal_sources
                .iter()
                .any(|s| s.starts_with("Damage-over-time inputs:") && s.contains("spell_damage"))
        );
    }
}
