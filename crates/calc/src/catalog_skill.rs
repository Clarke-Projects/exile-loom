//! Conservative, exact-level projection of the native pinned skill catalog.
//!
//! These are intrinsic tooltip values, not build totals. Never fold alternative
//! stat sets together, assume how many projectiles land, or turn the advertised
//! cast time, cooldown, or duration into combat DPS. Unrecognized or qualified
//! lines remain attributable game text, with no numerical value inferred.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DamageType {
    Physical,
    Fire,
    Cold,
    Lightning,
    Chaos,
}
impl DamageType {
    fn parse(token: &str) -> Option<Self> {
        Some(match token {
            "Physical" => Self::Physical,
            "Fire" => Self::Fire,
            "Cold" => Self::Cold,
            "Lightning" => Self::Lightning,
            "Chaos" => Self::Chaos,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IntrinsicDamage {
    /// An exact "Deals ... Damage" range within this one stat set.
    Hit {
        element: DamageType,
        low: f64,
        high: f64,
    },
    /// A named base damage contribution, not a complete hit.
    BaseContribution {
        element: DamageType,
        low: f64,
        high: f64,
    },
    /// The listed skill effect's explicit damage rate, not total combat DPS.
    DamageOverTime {
        element: DamageType,
        per_second: f64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    MinionCommand,
    MinionCreation,
    ProxyUse,
    ProxyCreation,
    Triggered,
    Attack,
    Spell,
    Other,
}

impl Activity {
    pub fn label(self) -> &'static str {
        match self {
            Self::MinionCommand => "minion command",
            Self::MinionCreation => "minion creation",
            Self::ProxyCreation => "proxy creation",
            Self::ProxyUse => "proxy action",
            Self::Triggered => "triggered action",
            Self::Attack => "attack",
            Self::Spell => "spell",
            Self::Other => "skill effect",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionTiming {
    pub action_id: String,
    pub name: String,
    pub activity: Activity,
    pub listed_action_ms: Option<f64>,
    pub cooldown_ms: Option<f64>,
    pub stored_uses: Option<u16>,
}

#[derive(Debug, PartialEq)]
pub struct Component {
    /// Keep RePoE's exact stat-set label, which may represent an alternate or a
    /// conditional effect (e.g. Base vs ColdInfused), not simultaneous hits.
    pub label: String,
    pub damage: Vec<IntrinsicDamage>,
    /// Original lines, including any unsupported conditions and mechanics.
    pub lines: Vec<String>,
    /// Exact source stat-set identity and resolved rank-specific values. Old
    /// snapshots have no such fields and retain their historical rules.
    pub source_stat_set_id: Option<String>,
    pub source_stats: BTreeMap<String, i64>,
    pub source_crit_pct: Option<f64>,
    pub source_weapon_damage_percent: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub types: Vec<String>,
    pub weapon_restrictions: Vec<String>,
    pub activity: Activity,
    /// Catalog cast time, not measured cadence (may be trap/command/placement).
    pub listed_cast_ms: Option<f64>,
    pub cooldown_ms: Option<f64>,
    pub stored_uses: Option<u16>,
    pub has_exact_level: bool,
    pub costs: BTreeMap<String, f64>,
    pub reservations: BTreeMap<String, f64>,
    pub always: Vec<String>,
    pub components: Vec<Component>,
}

impl Action {
    pub fn timing(&self) -> Option<ActionTiming> {
        (self.has_exact_level
            && (self.listed_cast_ms.is_some()
                || self.cooldown_ms.is_some()
                || self.stored_uses.is_some()))
        .then(|| ActionTiming {
            action_id: self.id.clone(),
            name: self.name.clone(),
            activity: self.activity,
            listed_action_ms: self.listed_cast_ms,
            cooldown_ms: self.cooldown_ms,
            stored_uses: self.stored_uses,
        })
    }

    pub fn has_type(&self, name: &str) -> bool {
        self.types.iter().any(|tag| tag == name)
    }

    /// The tooltip belongs to the acting entity, not every effect nested
    /// inside the same gem record. An action can be Spell-typed without
    /// being a directly cast player spell.
    pub fn is_direct_player_spell(&self) -> bool {
        self.activity == Activity::Spell
            && !["Minion", "MinionSkill", "SkillGrantedBySupport"]
                .into_iter()
                .any(|tag| self.has_type(tag))
    }
}

#[derive(Debug, PartialEq)]
pub struct CatalogSkill {
    pub exact_level: u64,
    pub actions: Vec<Action>,
}

fn finite_nonnegative(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.).then_some(value)
}

fn number(text: &str) -> Option<f64> {
    if text.is_empty() || !text.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return None;
    }
    finite_nonnegative(text.parse().ok()?)
}

fn intrinsic(line: &str) -> Option<IntrinsicDamage> {
    // Match the entire, unqualified sentence; no fuzzy keyword matching.
    let words = line.split(' ').collect::<Vec<_>>();
    match words.as_slice() {
        ["Deals", low, "to", high, element, "Damage"] => {
            let (low, high) = (number(low)?, number(high)?);
            (low <= high).then_some(IntrinsicDamage::Hit {
                element: DamageType::parse(element)?,
                low,
                high,
            })
        }
        [low, "to", high, "base" | "Base", element, "Damage"] => {
            let (low, high) = (number(low)?, number(high)?);
            (low <= high).then_some(IntrinsicDamage::BaseContribution {
                element: DamageType::parse(element)?,
                low,
                high,
            })
        }
        [
            "Deals",
            amount,
            element,
            "damage" | "Damage",
            "per",
            "second",
        ] => Some(IntrinsicDamage::DamageOverTime {
            element: DamageType::parse(element)?,
            per_second: number(amount)?,
        }),
        _ => None,
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn amounts(v: &Value) -> BTreeMap<String, f64> {
    v.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, amount)| Some((name.clone(), finite_nonnegative(amount.as_f64()?)?)))
        .collect()
}

fn activity(types: &[String]) -> Activity {
    let has = |kind| types.iter().any(|t| t == kind);
    if has("CommandsMinions") {
        Activity::MinionCommand
    } else if has("CreatesMinion") {
        Activity::MinionCreation
    } else if has("UsedByProxy") || has("UsedByTotem") || has("TriggeredByTrap") {
        Activity::ProxyUse
    } else if has("SummonsTotem") || has("ThrowsTrap") {
        Activity::ProxyCreation
    } else if has("Triggered") || has("InbuiltTrigger") {
        Activity::Triggered
    } else if has("Attack") {
        Activity::Attack
    } else if has("Spell") {
        Activity::Spell
    } else {
        Activity::Other
    }
}

/// Read the exact level from a single pinned Catalog Skill record's parsed
/// `detail_json`. Missing levels never use neighbours, and static or tag-only
/// actions are returned without implying that their damage is zero.
pub fn evaluate(detail: &Value, exact_level: u64) -> Result<CatalogSkill, &'static str> {
    if exact_level == 0 {
        return Err("Skill level must be positive");
    }
    let effects = detail["effects"]
        .as_array()
        .filter(|effects| !effects.is_empty())
        .ok_or("No effects recorded for this skill")?;
    let key = exact_level.to_string();
    let mut actions = Vec::with_capacity(effects.len());
    for effect in effects {
        let id = effect["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing skill action ID")?;
        let types = strings(&effect["types"]);
        let exact = effect
            .get("levels")
            .and_then(|levels| levels.get(&key))
            .filter(|v| v.is_object());
        let components = exact
            .and_then(|level| level["effects"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|effect| {
                let label = effect["set"].as_str()?.to_owned();
                let lines = strings(&effect["lines"]);
                let damage = lines.iter().filter_map(|line| intrinsic(line)).collect();
                Some(Component {
                    label,
                    damage,
                    lines,
                    source_stat_set_id: effect["sourceStatSetId"].as_str().map(str::to_owned),
                    source_stats: effect["sourceStats"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(id, v)| Some((id.clone(), v.as_i64()?)))
                        .collect(),
                    source_crit_pct: effect["sourceCritPct"]
                        .as_f64()
                        .filter(|n| (0. ..=100.).contains(n)),
                    source_weapon_damage_percent: effect["sourceWeaponDamagePercent"].as_u64(),
                })
            })
            .collect();
        actions.push(Action {
            id: id.into(),
            name: effect["name"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(id)
                .into(),
            activity: activity(&types),
            types,
            weapon_restrictions: strings(&effect["weapons"]),
            listed_cast_ms: effect["castMs"]
                .as_f64()
                .filter(|ms| (1. ..=3_600_000.).contains(ms)),
            cooldown_ms: exact.and_then(|row| {
                row.get("cooldown")
                    .unwrap_or(&effect["static"]["cooldown"])
                    .as_f64()
                    .filter(|ms| (1. ..=3_600_000.).contains(ms))
            }),
            stored_uses: exact.and_then(|row| {
                row.get("stored_uses")
                    .unwrap_or(&effect["static"]["stored_uses"])
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|n| *n > 0)
            }),
            has_exact_level: exact.is_some(),
            costs: exact.map_or_else(BTreeMap::new, |level| {
                amounts(level.get("costs").unwrap_or(&effect["static"]["costs"]))
            }),
            reservations: exact.map_or_else(BTreeMap::new, |level| {
                amounts(
                    level
                        .get("reservations")
                        .unwrap_or(&effect["static"]["reservations"]),
                )
            }),
            always: strings(&effect["always"]),
            components,
        });
    }
    Ok(CatalogSkill {
        exact_level,
        actions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_rank_timing_prefers_level_without_defaulting_invalid_or_missing_data() {
        let detail = serde_json::json!({"effects":[
            {"id":"Command","name":"Command","types":["CommandsMinions"],"castMs":1250,
             "static":{"cooldown":6000,"stored_uses":2},
             "levels":{"1":{},"2":{"cooldown":4500,"stored_uses":1},"3":{"cooldown":0,"stored_uses":0}}}
        ]});
        let timing = |level| evaluate(&detail, level).unwrap().actions[0].timing();
        assert_eq!(timing(1).unwrap().cooldown_ms, Some(6000.));
        let at_two = timing(2).unwrap();
        assert_eq!(at_two.cooldown_ms, Some(4500.));
        assert_eq!(at_two.stored_uses, Some(1));
        assert_eq!(at_two.activity, Activity::MinionCommand);
        assert_eq!(timing(3).unwrap().cooldown_ms, None);
        assert_eq!(timing(3).unwrap().stored_uses, None);
        assert_eq!(timing(4), None);
    }

    #[test]
    fn exact_intrinsic_dot_and_hit_do_not_mix_or_infer_decay() {
        // Native pinned Essence Drain, level 20 (separate projectile and debuff).
        let row = json!({"effects": [{
            "id": "EssenceDrainPlayer", "name": "Essence Drain", "types": ["Spell"],
            "castMs": 800, "always": ["Debuff duration is 4 seconds"],
            "levels": {"20": {"costs": {"Mana": 57}, "effects": [
                {"set":"Projectile", "lines":["Deals 138 to 257 Chaos Damage"]},
                {"set":"DamageOverTime", "lines":["Deals 454.8 Chaos damage per second","Inflicts 227.4 Decay per second"]}
            ]}}
        }]});
        let report = evaluate(&row, 20).unwrap();
        let a = &report.actions[0];
        assert_eq!(a.activity, Activity::Spell);
        assert_eq!(a.costs["Mana"], 57.);
        assert_eq!(
            a.components[0].damage,
            [IntrinsicDamage::Hit {
                element: DamageType::Chaos,
                low: 138.,
                high: 257.
            }]
        );
        assert_eq!(
            a.components[1].damage,
            [IntrinsicDamage::DamageOverTime {
                element: DamageType::Chaos,
                per_second: 454.8
            }]
        );
        assert_eq!(a.components[1].lines[1], "Inflicts 227.4 Decay per second");
        let missing = &evaluate(&row, 19).unwrap().actions[0];
        assert!(!missing.has_exact_level);
        assert!(missing.components.is_empty() && missing.costs.is_empty());
    }

    #[test]
    fn alternate_spark_sets_and_proxy_roles_stay_separate() {
        let report = evaluate(&json!({"effects": [{
            "id":"SparkPlayer","types":["Spell"],
            "levels":{"20":{"effects":[
                {"set":"Base","lines":["Deals 11 to 216 Lightning Damage","Fires 9 Projectiles"]},
                {"set":"ColdInfused","lines":["Deals 207 to 310 Cold Damage","Deals 13 to 245 Lightning Damage"]}
            ]}}
        }, {"id":"trap","types":["Attack","Triggered","TriggeredByTrap"]},
           {"id":"summon","types":["Minion","CreatesMinion"]},
           {"id":"command","types":["CommandsMinions","Spell"]},
           {"id":"totem","types":["SummonsTotem","Spell"]},
           {"id":"trigger","types":["InbuiltTrigger","Spell"]}]}),20).unwrap();
        let activities = report
            .actions
            .iter()
            .map(|a| a.activity)
            .collect::<Vec<_>>();
        assert_eq!(
            activities,
            [
                Activity::Spell,
                Activity::ProxyUse,
                Activity::MinionCreation,
                Activity::MinionCommand,
                Activity::ProxyCreation,
                Activity::Triggered
            ]
        );
        assert_eq!(report.actions[0].components[0].damage.len(), 1);
        assert_eq!(report.actions[0].components[1].damage.len(), 2);
    }

    #[test]
    fn ambiguous_and_invalid_values_stay_raw() {
        for line in [
            "Deals +10 Chaos damage per second if target has Decay",
            "Ignites as though dealing 4 to 7 Fire damage",
            "Deals 10 to 3 Fire Damage",
            "Deals 1e2 to 200 Fire Damage",
            "Inflicts 10 Decay per second",
            "42% of Physical Damage",
            "Deals 10 to 30 Unknown Damage",
        ] {
            assert_eq!(intrinsic(line), None, "{line}");
        }
        assert_eq!(
            intrinsic("2 to 5 base Physical Damage"),
            Some(IntrinsicDamage::BaseContribution {
                element: DamageType::Physical,
                low: 2.,
                high: 5.
            })
        );
        assert!(evaluate(&json!({"effects":[]}), 20).is_err());
        assert!(evaluate(&json!({}), 0).is_err());
    }
    #[test]
    fn only_direct_player_spell_actions_can_supply_player_inputs() {
        let detail = serde_json::json!({"effects": [
            {"id":"Direct","types":["Spell","Hit","Plant"]},
            {"id":"Triggered","types":["Spell","Hit","InbuiltTrigger"]},
            {"id":"Totem","types":["Spell","Hit","UsedByTotem"]},
            {"id":"Command","types":["Spell","Hit","CommandsMinions"]},
            {"id":"Minion","types":["Spell","Hit","MinionSkill"]},
            {"id":"Support","types":["Spell","Hit","SkillGrantedBySupport"]},
            {"id":"Trap","types":["Spell","Hit","TriggeredByTrap"]},
            {"id":"CastableTrap","types":["Spell","ThrowsTrap"]},
            {"id":"Attack","types":["Attack","Hit"]}
        ]});
        let catalog = evaluate(&detail, 9).unwrap();
        assert_eq!(
            catalog
                .actions
                .iter()
                .filter(|a| a.is_direct_player_spell())
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["Direct"]
        );
        assert!(catalog.actions[0].has_type("Plant"));
    }
}
